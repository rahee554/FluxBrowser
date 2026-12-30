//! The secret profile at rest (OD-030). Its folder, and the addresses of its tabs in Flux's database, are encrypted
//! whenever it is locked and nothing of it runs.
//!
//! A key pair makes that possible without asking for the PIN: anything can be sealed to the public half, also at the
//! next start after a crash, and only the private half opens it. The private half is stored encrypted with a key made
//! from the PIN (Argon2id), and that again by Windows for this user, so that a copied disk cannot be used to try PINs.
//!
//! Folder states, all inside the data folder (`settle` brings any crash back to one of the first two):
//! `<name>` in use, or left by a crash · `<name>.vault` sealed · `<name>.sealing` closed, being written to the vault ·
//! `<name>.vault.tmp`, `<name>.opening` unfinished, worth nothing.
use crate::crypt::wipe;
use argon2::{Algorithm, Argon2, Params, Version};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use chacha20poly1305::aead::{Aead, Generate, KeyInit, Payload};
use chacha20poly1305::{ChaCha20Poly1305, Nonce};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::SyncSender;
use std::sync::Mutex;
use x25519_dalek::{PublicKey, StaticSecret};

/// Argon2id cost: 64 MiB, 3 passes.
const KDF: (u32, u32, u32) = (64 * 1024, 3, 1);
const MAGIC: &[u8; 8] = b"FLUXVLT1";
const CHUNK: usize = 256 * 1024;
const TAG: usize = 16;
/// In a folder that came out of its vault: it is newer than a vault that a crash left beside it.
const OPENED: &str = ".flux-opened";
/// How a sealed text begins.
pub const SEALED: &str = "sealed:";
/// Made again when they are missing, so they are deleted and not sealed. Crash reports can hold parts of pages.
const CACHES: &[&str] = &[
    "Cache",
    "Code Cache",
    "GPUCache",
    "GPUPersistentCache",
    "DawnGraphiteCache",
    "DawnWebGPUCache",
    "GraphiteDawnCache",
    "GrShaderCache",
    "ShaderCache",
    "component_crx_cache",
    "extensions_crx_cache",
    "Crashpad",
    "BrowserMetrics",
];

/// One thread at a time works on the folder.
static WORK: Mutex<()> = Mutex::new(());
/// Flux is closing: a folder that is still sealed stays so.
static CLOSING: AtomicBool = AtomicBool::new(false);

/// Before the last `seal_soon`. From here on `open_dir` refuses.
pub fn closing() {
    CLOSING.store(true, Ordering::SeqCst);
}

fn bad(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what.to_string())
}

/// Opens what was sealed. Wiped from memory when dropped.
#[derive(Clone)]
pub struct Private(StaticSecret);

impl Private {
    pub fn new() -> Self {
        Private(StaticSecret::from(<[u8; 32]>::generate()))
    }
}

impl std::fmt::Debug for Private {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("[redacted]")
    }
}

pub type Public = [u8; 32];

/// What is stored of the PIN: enough to check it, and to seal without it.
#[derive(Serialize, Deserialize, Clone)]
pub struct Record {
    m: u32,
    t: u32,
    p: u32,
    salt: String,
    public: String,
    /// The private half, encrypted with the key from the PIN; and by Windows, when `windows`.
    private: String,
    windows: bool,
}

fn pin_key(pass: &str, salt: &[u8], (m, t, p): (u32, u32, u32)) -> Result<[u8; 32], String> {
    let params = Params::new(m, t, p, Some(32)).map_err(|e| e.to_string())?;
    let mut key = [0u8; 32];
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(pass.as_bytes(), salt, &mut key)
        .map_err(|e| e.to_string())?;
    Ok(key)
}

impl Record {
    /// A new key pair behind `pass`. `windows` = also bind it to this Windows user (not for a copy that is carried
    /// between computers).
    #[cfg(test)]
    pub fn create(pass: &str, windows: bool) -> Result<Self, String> {
        Self::wrap(&Private::new(), pass, windows)
    }

    /// The same key pair behind another password.
    pub fn wrap(private: &Private, pass: &str, windows: bool) -> Result<Self, String> {
        let salt = <[u8; 16]>::generate();
        let mut key = pin_key(pass, &salt, KDF)?;
        let cipher = ChaCha20Poly1305::new_from_slice(&key).map_err(|e| e.to_string())?;
        wipe(&mut key);
        let public = PublicKey::from(&private.0).to_bytes();
        let mut raw = private.0.to_bytes();
        // The key is used once: every wrap has a salt of its own.
        let body = cipher.encrypt(
            &Nonce::default(),
            Payload {
                msg: &raw,
                aad: &public,
            },
        );
        wipe(&mut raw);
        let mut body = body.map_err(|_| "encryption failed")?;
        if windows {
            body = crate::crypt::dpapi_protect(&body)?;
        }
        let (m, t, p) = KDF;
        Ok(Self {
            m,
            t,
            p,
            salt: B64.encode(salt),
            public: B64.encode(public),
            private: B64.encode(body),
            windows,
        })
    }

    /// `Ok(None)` = the wrong password. `Err` = no password can open it: another Windows user, or a damaged record.
    pub fn open(&self, pass: &str) -> Result<Option<Private>, String> {
        const DAMAGED: &str = "its record is damaged";
        let cost = (8 * 1024..=256 * 1024).contains(&self.m)
            && (1..=10).contains(&self.t)
            && (1..=8).contains(&self.p);
        let salt = B64.decode(&self.salt).map_err(|_| DAMAGED)?;
        let mut body = B64.decode(&self.private).map_err(|_| DAMAGED)?;
        let public = self.public().ok_or(DAMAGED)?;
        if !cost || !(8..=64).contains(&salt.len()) {
            return Err(DAMAGED.into());
        }
        if self.windows {
            body = crate::crypt::dpapi_unprotect(&body)
                .map_err(|_| "it was made by another Windows user or on another computer")?;
        }
        let mut key = pin_key(pass, &salt, (self.m, self.t, self.p))?;
        let cipher = ChaCha20Poly1305::new_from_slice(&key).map_err(|e| e.to_string())?;
        wipe(&mut key);
        let msg = Payload {
            msg: &body,
            aad: &public,
        };
        let Ok(mut raw) = cipher.decrypt(&Nonce::default(), msg) else {
            return Ok(None);
        };
        let private = <[u8; 32]>::try_from(raw.as_slice()).map(StaticSecret::from);
        wipe(&mut raw);
        let private = private.map_err(|_| DAMAGED)?;
        if PublicKey::from(&private).to_bytes() != public {
            return Err(DAMAGED.into());
        }
        Ok(Some(Private(private)))
    }

    #[cfg(test)]
    pub fn windows(&self) -> bool {
        self.windows
    }

    pub fn public(&self) -> Option<Public> {
        B64.decode(&self.public).ok()?.try_into().ok()
    }
}

/// The key of one sealed thing, from both ends of the exchange.
fn exchange(shared: x25519_dalek::SharedSecret, once: &Public, to: &Public) -> Option<[u8; 32]> {
    let mut h = Sha256::new();
    h.update(b"flux vault 1");
    h.update(shared.as_bytes());
    h.update(once);
    h.update(to);
    shared.was_contributory().then(|| h.finalize().into())
}

/// (what the opener needs, cipher with a key that is never used again)
fn sealer(to: &Public) -> Result<(Public, ChaCha20Poly1305), String> {
    let once = StaticSecret::from(<[u8; 32]>::generate());
    let public = PublicKey::from(&once).to_bytes();
    let shared = once.diffie_hellman(&PublicKey::from(*to));
    let mut key = exchange(shared, &public, to).ok_or("unusable key")?;
    let c = ChaCha20Poly1305::new_from_slice(&key).map_err(|e| e.to_string());
    wipe(&mut key);
    Ok((public, c?))
}

fn opener(private: &Private, once: &Public) -> Option<ChaCha20Poly1305> {
    let shared = private.0.diffie_hellman(&PublicKey::from(*once));
    let mut key = exchange(shared, once, &PublicKey::from(&private.0).to_bytes())?;
    let c = ChaCha20Poly1305::new_from_slice(&key).ok();
    wipe(&mut key);
    c
}

/// `about` says what the text belongs to, so that it cannot be put in the place of another one.
pub fn seal_text(to: &Public, about: &str, text: &str) -> Result<String, String> {
    let (once, c) = sealer(to)?;
    let msg = Payload {
        msg: text.as_bytes(),
        aad: about.as_bytes(),
    };
    let body = c.encrypt(&Nonce::default(), msg);
    let mut out = once.to_vec();
    out.extend(body.map_err(|_| "encryption failed")?);
    Ok(format!("{SEALED}{}", B64.encode(out)))
}

pub fn open_text(private: &Private, about: &str, sealed: &str) -> Option<String> {
    let raw = B64.decode(sealed.strip_prefix(SEALED)?).ok()?;
    let (once, body) = raw.split_first_chunk::<32>()?;
    let msg = Payload {
        msg: body,
        aad: about.as_bytes(),
    };
    let plain = opener(private, once)?.decrypt(&Nonce::default(), msg);
    String::from_utf8(plain.ok()?).ok()
}

/// Nonce of chunk `n`. The last one is marked, so that a shortened file is noticed.
fn nonce(n: u64, last: bool) -> Nonce {
    let mut b = [0u8; 12];
    b[..8].copy_from_slice(&n.to_le_bytes());
    b[8] = last as u8;
    b.into()
}

struct SealWriter<W: Write> {
    out: W,
    c: ChaCha20Poly1305,
    buf: Vec<u8>,
    n: u64,
}

impl<W: Write> SealWriter<W> {
    fn new(mut out: W, to: &Public) -> io::Result<Self> {
        let (once, c) = sealer(to).map_err(io::Error::other)?;
        out.write_all(MAGIC)?;
        out.write_all(&once)?;
        Ok(Self {
            out,
            c,
            buf: Vec::with_capacity(CHUNK),
            n: 0,
        })
    }

    fn chunk(&mut self, last: bool) -> io::Result<()> {
        let body = self
            .c
            .encrypt(&nonce(self.n, last), self.buf.as_slice())
            .map_err(|_| io::Error::other("encryption failed"))?;
        self.out.write_all(&body)?;
        self.buf.clear();
        self.n += 1;
        Ok(())
    }

    fn finish(mut self) -> io::Result<W> {
        self.chunk(true)?;
        self.out.flush()?;
        Ok(self.out)
    }
}

impl<W: Write> Write for SealWriter<W> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        // A full buffer waits for more: only `finish` knows which chunk is the last one.
        if self.buf.len() == CHUNK {
            self.chunk(false)?;
        }
        let n = data.len().min(CHUNK - self.buf.len());
        self.buf.extend_from_slice(&data[..n]);
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

struct OpenReader<R: Read> {
    from: R,
    c: ChaCha20Poly1305,
    buf: Vec<u8>,
    at: usize,
    n: u64,
    end: bool,
}

impl<R: Read> OpenReader<R> {
    fn new(mut from: R, private: &Private) -> io::Result<Self> {
        let (mut magic, mut once) = ([0u8; 8], [0u8; 32]);
        from.read_exact(&mut magic)?;
        from.read_exact(&mut once)?;
        if &magic != MAGIC {
            return Err(bad("not a vault"));
        }
        let c = opener(private, &once).ok_or_else(|| bad("unusable key"))?;
        Ok(Self {
            from,
            c,
            buf: vec![],
            at: 0,
            n: 0,
            end: false,
        })
    }

    fn chunk(&mut self) -> io::Result<()> {
        let mut raw = Vec::with_capacity(CHUNK + TAG);
        (&mut self.from)
            .take((CHUNK + TAG) as u64)
            .read_to_end(&mut raw)?;
        // Not the last one: try it first, most are not. A short one can only be the last.
        let full = raw.len() == CHUNK + TAG;
        let open = |last| self.c.decrypt(&nonce(self.n, last), raw.as_slice()).ok();
        self.buf = match full.then(|| open(false)).flatten() {
            Some(b) => b,
            None => {
                self.end = true;
                open(true).ok_or_else(|| bad("damaged, or not for this key"))?
            }
        };
        (self.at, self.n) = (0, self.n + 1);
        Ok(())
    }
}

impl<R: Read> Read for OpenReader<R> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        while self.at == self.buf.len() {
            if self.end {
                return Ok(0);
            }
            self.chunk()?;
        }
        let n = out.len().min(self.buf.len() - self.at);
        out[..n].copy_from_slice(&self.buf[self.at..self.at + n]);
        self.at += n;
        Ok(n)
    }
}

const DIR: u8 = 1;
const FILE: u8 = 2;
const END: u8 = 0;

/// Stops with an error once `stop` is set.
fn pack(root: &Path, at: &Path, w: &mut impl Write, stop: &AtomicBool) -> io::Result<()> {
    let mut all = fs::read_dir(at)?.collect::<io::Result<Vec<_>>>()?;
    all.sort_by_key(|e| e.file_name());
    for e in all {
        if stop.load(Ordering::SeqCst) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let (path, kind) = (e.path(), e.file_type()?);
        let name = e.file_name();
        let name = name.to_str().ok_or_else(|| bad("a file name"))?;
        if name == OPENED && at == root {
            continue;
        }
        let rel = path.strip_prefix(root).map_err(|_| bad("a path"))?;
        let rel = rel.to_str().ok_or_else(|| bad("a file name"))?;
        let head = |w: &mut dyn Write, kind: u8| -> io::Result<()> {
            w.write_all(&[kind])?;
            w.write_all(&(rel.len() as u32).to_le_bytes())?;
            w.write_all(rel.as_bytes())
        };
        if kind.is_dir() {
            if !CACHES.contains(&name) {
                head(w, DIR)?;
                pack(root, &path, w, stop)?;
            }
        } else if kind.is_file() {
            let mut f = fs::File::open(&path)?;
            let len = f.metadata()?.len();
            head(w, FILE)?;
            w.write_all(&len.to_le_bytes())?;
            // Nobody else has the folder: a length that changes is a reason to stop, not to go on.
            if io::copy(&mut (&mut f).take(len), w)? != len || f.read(&mut [0u8])? != 0 {
                return Err(bad("a file changed meanwhile"));
            }
        }
        // Links are left out: they could point anywhere.
    }
    Ok(())
}

/// Threads that write what comes out of a vault. Windows confirms each file by itself, so one after another is slow.
const HANDS: usize = 16;
/// Files up to this size are handed to them whole; a larger one is written as it is read.
const WHOLE: u64 = 1024 * 1024;

/// A file on its way to the disk: still to be written, or written and only to be confirmed.
enum Job {
    Write(PathBuf, Vec<u8>),
    Confirm(fs::File),
}

impl Job {
    /// The vault is deleted after this: Windows may otherwise keep the names and lose the contents.
    fn run(self) -> io::Result<()> {
        let f = match self {
            Job::Write(path, body) => {
                let mut f = fs::File::create_new(path)?;
                f.write_all(&body)?;
                f
            }
            Job::Confirm(f) => f,
        };
        f.sync_all()
    }
}

/// When this is `Ok`, every file is there and safely on disk.
fn unpack(r: &mut impl Read, to: &Path) -> io::Result<()> {
    let (tx, rx) = std::sync::mpsc::sync_channel::<Job>(2 * HANDS);
    let rx = Mutex::new(rx);
    let work = || {
        let mut all = Ok(());
        loop {
            let job = rx.lock().unwrap_or_else(|e| e.into_inner()).recv();
            let Ok(job) = job else { return all };
            // After an error it only empties the queue, so that the reader never waits for ever.
            if all.is_ok() {
                all = job.run();
            }
        }
    };
    std::thread::scope(|s| {
        let hands: Vec<_> = (0..HANDS).map(|_| s.spawn(work)).collect();
        let mut all = unpack_to(r, to, &tx);
        drop(tx);
        for h in hands {
            let done = h.join().unwrap_or_else(|_| Err(bad("a writer")));
            all = all.and(done);
        }
        all
    })
}

fn unpack_to(r: &mut impl Read, to: &Path, jobs: &SyncSender<Job>) -> io::Result<()> {
    loop {
        let mut kind = [0u8];
        r.read_exact(&mut kind)?;
        if kind[0] == END {
            // Nothing follows, and the last chunk was looked at.
            return match r.read(&mut [0u8])? {
                0 => Ok(()),
                _ => Err(bad("more than expected")),
            };
        }
        let mut n = [0u8; 4];
        r.read_exact(&mut n)?;
        let n = u32::from_le_bytes(n) as usize;
        if n > 32 * 1024 {
            return Err(bad("a path"));
        }
        let mut name = vec![0u8; n];
        r.read_exact(&mut name)?;
        let name = PathBuf::from(String::from_utf8(name).map_err(|_| bad("a path"))?);
        let inside = |c: Component| matches!(c, Component::Normal(_));
        if n == 0 || !name.components().all(inside) {
            return Err(bad("a path"));
        }
        let path = to.join(name);
        match kind[0] {
            DIR => fs::create_dir(&path)?,
            FILE => {
                let mut len = [0u8; 8];
                r.read_exact(&mut len)?;
                let len = u64::from_le_bytes(len);
                let (got, job) = if len <= WHOLE {
                    let mut body = Vec::with_capacity(len as usize);
                    (
                        r.take(len).read_to_end(&mut body)? as u64,
                        Job::Write(path, body),
                    )
                } else {
                    // In large pieces: `io::copy` takes the buffer of the writer.
                    let mut f = BufWriter::with_capacity(CHUNK, fs::File::create_new(&path)?);
                    let n = io::copy(&mut r.take(len), &mut f)?;
                    (n, Job::Confirm(f.into_inner().map_err(|e| e.into_error())?))
                };
                if got != len {
                    return Err(bad("a file is cut off"));
                }
                jobs.send(job).map_err(|_| bad("a writer"))?;
            }
            _ => return Err(bad("an entry")),
        }
    }
}

/// The names one folder can have.
struct Paths {
    plain: PathBuf,
    vault: PathBuf,
    tmp: PathBuf,
    sealing: PathBuf,
    opening: PathBuf,
}

impl Paths {
    fn of(plain: &Path) -> Self {
        let with = |ext: &str| {
            let mut s = plain.as_os_str().to_os_string();
            s.push(ext);
            PathBuf::from(s)
        };
        Self {
            plain: plain.into(),
            vault: with(".vault"),
            tmp: with(".vault.tmp"),
            sealing: with(".sealing"),
            opening: with(".opening"),
        }
    }

    fn gone(r: io::Result<()>) -> io::Result<()> {
        match r {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }

    /// After a crash at any point: finish what can be finished, and drop what is worth nothing.
    fn settle(&self) -> io::Result<()> {
        Self::gone(fs::remove_dir_all(&self.opening))?;
        Self::gone(fs::remove_file(&self.tmp))?;
        let vault = self.vault.exists();
        if self.plain.exists() && vault {
            if self.plain.join(OPENED).exists() {
                fs::remove_file(&self.vault)?; // it came out of this very vault
            } else {
                fs::remove_dir_all(&self.plain)?; // nothing may use the name while the vault is closed (`usable`)
            }
        }
        if self.sealing.exists() {
            if self.vault.exists() || self.plain.exists() {
                fs::remove_dir_all(&self.sealing)?; // sealed already, only the deletion was cut short
            } else {
                fs::rename(&self.sealing, &self.plain)?;
            }
        }
        Ok(())
    }
}

/// Something of the folder is readable on disk now.
pub fn exposed(plain: &Path) -> bool {
    let p = Paths::of(plain);
    p.plain.exists() || p.sealing.exists() || p.opening.exists()
}

/// Nothing may be started in this folder: what belongs there is in the vault.
pub fn closed(plain: &Path) -> bool {
    Paths::of(plain).vault.exists() && !plain.join(OPENED).exists()
}

/// Encrypt the folder. `Ok(false)` = somebody still uses it (a browser process that has not ended): try again.
/// Once `stop` is set it gives up and leaves the folder as it was: whoever sets it is about to open the folder.
pub fn seal_dir(plain: &Path, to: &Public, stop: &AtomicBool) -> io::Result<bool> {
    let _one = WORK.lock().unwrap_or_else(|e| e.into_inner());
    if stop.load(Ordering::SeqCst) {
        return Ok(false);
    }
    let p = Paths::of(plain);
    p.settle()?;
    if !p.plain.exists() {
        return Ok(true);
    }
    // Windows refuses this while any file in it is open. After it, nobody finds the folder any more.
    if fs::rename(&p.plain, &p.sealing).is_err() {
        return Ok(false);
    }
    let write = || -> io::Result<()> {
        let out = BufWriter::new(fs::File::create(&p.tmp)?);
        let mut w = SealWriter::new(out, to)?;
        pack(&p.sealing, &p.sealing, &mut w, stop)?;
        w.write_all(&[END])?;
        let out = w.finish()?.into_inner().map_err(|e| e.into_error())?;
        out.sync_all()?;
        drop(out);
        fs::rename(&p.tmp, &p.vault)
    };
    if let Err(e) = write() {
        // Better readable than lost.
        let _ = fs::remove_file(&p.tmp);
        let _ = fs::rename(&p.sealing, &p.plain);
        if stop.load(Ordering::SeqCst) {
            return Ok(false);
        }
        return Err(e);
    }
    fs::remove_dir_all(&p.sealing)?;
    Ok(true)
}

/// Decrypt the folder. Waits for a `seal_dir` that is under way.
pub fn open_dir(plain: &Path, private: &Private) -> io::Result<()> {
    let _one = WORK.lock().unwrap_or_else(|e| e.into_inner());
    if CLOSING.load(Ordering::SeqCst) {
        return Err(bad("Flux is closing"));
    }
    let p = Paths::of(plain);
    p.settle()?;
    if p.plain.exists() || !p.vault.exists() {
        return Ok(());
    }
    let read = || -> io::Result<()> {
        fs::create_dir(&p.opening)?;
        let from = BufReader::new(fs::File::open(&p.vault)?);
        unpack(&mut OpenReader::new(from, private)?, &p.opening)?;
        // Last: it says that everything before it is there.
        fs::File::create(p.opening.join(OPENED))?.sync_all()?;
        fs::rename(&p.opening, &p.plain)
    };
    if let Err(e) = read() {
        let _ = fs::remove_dir_all(&p.opening);
        return Err(e);
    }
    let _ = fs::remove_file(&p.vault); // `settle` tries again
    Ok(())
}

/// Delete everything of the folder, sealed or not. Fails while a browser process still has it.
pub fn remove(plain: &Path) -> io::Result<()> {
    let _one = WORK.lock().unwrap_or_else(|e| e.into_inner());
    let p = Paths::of(plain);
    for d in [&p.plain, &p.sealing, &p.opening] {
        Paths::gone(fs::remove_dir_all(d))?;
    }
    for f in [&p.vault, &p.tmp] {
        Paths::gone(fs::remove_file(f))?;
    }
    Ok(())
}

/// `seal_dir` until it works or `tries` are used up, half a second apart: browser processes need a moment to end.
pub fn seal_soon(plain: &Path, to: &Public, stop: &AtomicBool, tries: u32) -> io::Result<bool> {
    let mut last = Ok(false);
    for _ in 0..tries {
        // An error may pass as well: a virus scanner that holds one file.
        last = seal_dir(plain, to, stop);
        if matches!(last, Ok(true)) {
            return last;
        }
        if stop.load(Ordering::SeqCst) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    last
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The time to open a folder like a used profile: `cargo test --release -p flux --bins opening_time -- --ignored --nocapture`.
    #[test]
    #[ignore = "a measurement"]
    fn opening_time() {
        let root = std::env::temp_dir().join(format!("flux-vault-time-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let plain = root.join("secret-x");
        fs::create_dir_all(&plain).unwrap();
        // 996 files, 183 MB: 698 small ones, 260 of 100 to 200 KB, 38 large ones.
        for i in 0..996usize {
            let d = plain.join(format!("d{}", i % 60));
            fs::create_dir_all(&d).unwrap();
            let n = match i {
                0..698 => 500 + (i * 37) % 15_000,
                698..958 => 100_000 + (i * 911) % 100_000,
                _ => 3_600_000,
            };
            fs::write(d.join(format!("f{i}")), vec![(i % 251) as u8; n]).unwrap();
        }
        let key = Private::new();
        let to = PublicKey::from(&key.0).to_bytes();
        let t = std::time::Instant::now();
        let r = Record::wrap(&key, "1234", true).unwrap();
        println!("make record {:?}", t.elapsed());
        for _ in 0..3 {
            let t = std::time::Instant::now();
            assert!(super::seal_dir(&plain, &to, &AtomicBool::new(false)).unwrap());
            let sealed = t.elapsed();
            let t = std::time::Instant::now();
            assert!(r.open("1234").unwrap().is_some());
            let pin = t.elapsed();
            let v = fs::read(Paths::of(&plain).vault).unwrap();
            let t = std::time::Instant::now();
            io::copy(&mut OpenReader::new(&v[..], &key).unwrap(), &mut io::sink()).unwrap();
            let decrypt = t.elapsed();
            let t = std::time::Instant::now();
            open_dir(&plain, &key).unwrap();
            println!(
                "seal {sealed:?} | check the PIN {pin:?} | decrypt alone {decrypt:?} | open {:?}",
                t.elapsed()
            );
        }
        fs::remove_dir_all(&root).unwrap();
    }

    fn seal_dir(d: &Path, p: &Public) -> io::Result<bool> {
        super::seal_dir(d, p, &AtomicBool::new(false))
    }

    #[test]
    fn a_stopped_seal_touches_nothing() {
        let (root, d) = folder("stop");
        let (_, p) = keys();
        assert!(!super::seal_dir(&d, &p, &AtomicBool::new(true)).unwrap());
        assert!(!seal_soon(&d, &p, &AtomicBool::new(true), 9).unwrap());
        assert!(exposed(&d) && !closed(&d));
        // Also when it has begun: unlocking must not wait for the rest.
        let r = pack(&d, &d, &mut io::sink(), &AtomicBool::new(true));
        assert_eq!(r.unwrap_err().kind(), io::ErrorKind::Interrupted);
        let stop = AtomicBool::new(false);
        for i in 0..200 {
            fs::write(d.join(format!("n{i}")), vec![7u8; 50_000]).unwrap();
        }
        std::thread::scope(|s| {
            let t = s.spawn(|| super::seal_dir(&d, &p, &stop));
            while !Paths::of(&d).sealing.exists() && !t.is_finished() {
                std::thread::yield_now();
            }
            stop.store(true, Ordering::SeqCst);
            assert!(!t.join().unwrap().unwrap());
        });
        assert!(exposed(&d) && !closed(&d) && !Paths::of(&d).tmp.exists());
        assert_eq!(cookies(&d).as_deref(), Some("MARKER-session-cookie"));
        assert!(d.join("n199").exists());
        let _ = fs::remove_dir_all(&root);
    }

    fn keys() -> (Private, Public) {
        let k = StaticSecret::from(<[u8; 32]>::generate());
        let p = PublicKey::from(&k).to_bytes();
        (Private(k), p)
    }

    /// A folder with a marker text in it, and the place to clean up.
    fn folder(name: &str) -> (PathBuf, PathBuf) {
        let root = std::env::temp_dir().join(format!("flux-vault-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let d = root.join("secret-1");
        fs::create_dir_all(d.join("EBWebView/Default/Network")).unwrap();
        fs::create_dir_all(d.join("EBWebView/Default/empty")).unwrap();
        fs::create_dir_all(d.join("EBWebView/Default/Cache/Cache_Data")).unwrap();
        fs::write(d.join("EBWebView/Default/Cache/Cache_Data/f"), "x").unwrap();
        let cookies = "MARKER-session-cookie";
        fs::write(d.join("EBWebView/Default/Network/Cookies"), cookies).unwrap();
        // Longer than two chunks, and exactly on a chunk's edge somewhere.
        let big: Vec<u8> = (0..CHUNK * 2 + 77).map(|i| (i % 251) as u8).collect();
        fs::write(d.join("EBWebView/big"), big).unwrap();
        fs::write(d.join("EBWebView/none"), "").unwrap();
        (root, d)
    }

    fn cookies(d: &Path) -> Option<String> {
        fs::read_to_string(d.join("EBWebView/Default/Network/Cookies")).ok()
    }

    fn anywhere(root: &Path, what: &[u8]) -> bool {
        fs::read_dir(root).unwrap().flatten().any(|e| {
            if e.path().is_dir() {
                return anywhere(&e.path(), what);
            }
            let b = fs::read(e.path()).unwrap();
            b.windows(what.len()).any(|w| w == what)
        })
    }

    #[test]
    fn a_sealed_folder_shows_nothing_and_comes_back() {
        let (root, d) = folder("round");
        let (k, p) = keys();
        assert!(anywhere(&root, b"MARKER") && exposed(&d) && !closed(&d));
        assert!(seal_dir(&d, &p).unwrap());
        assert!(!exposed(&d) && closed(&d));
        assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
        for what in [&b"MARKER"[..], b"Cookies", b"EBWebView"] {
            assert!(!anywhere(&root, what));
        }
        // Another key gets nothing, and the vault stays.
        assert!(open_dir(&d, &keys().0).is_err());
        assert!(!exposed(&d) && closed(&d));
        open_dir(&d, &k).unwrap();
        assert!(!closed(&d));
        assert_eq!(cookies(&d).as_deref(), Some("MARKER-session-cookie"));
        assert!(d.join("EBWebView/Default/empty").is_dir());
        assert_eq!(fs::read(d.join("EBWebView/none")).unwrap().len(), 0);
        let big = fs::read(d.join("EBWebView/big")).unwrap();
        assert!(big.len() == CHUNK * 2 + 77 && big[300_000] == (300_000 % 251) as u8);
        assert!(!d.join("EBWebView/Default/Cache").exists()); // caches are not worth sealing
                                                              // Again, with what changed since.
        fs::write(d.join("EBWebView/Default/Network/Cookies"), "MARKER-2").unwrap();
        assert!(seal_dir(&d, &p).unwrap());
        open_dir(&d, &k).unwrap();
        assert_eq!(cookies(&d).as_deref(), Some("MARKER-2"));
        remove(&d).unwrap();
        assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_folder_in_use_is_left_alone() {
        let (root, d) = folder("busy");
        let (_, p) = keys();
        let held = fs::File::open(d.join("EBWebView/big")).unwrap();
        assert!(!seal_dir(&d, &p).unwrap());
        assert!(cookies(&d).is_some() && !closed(&d));
        drop(held);
        assert!(seal_dir(&d, &p).unwrap());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_damaged_vault_is_refused_and_kept() {
        let (root, d) = folder("damage");
        let (k, p) = keys();
        assert!(seal_dir(&d, &p).unwrap());
        let v = Paths::of(&d).vault;
        let good = fs::read(&v).unwrap();
        let mut flipped = good.clone();
        flipped[good.len() / 2] ^= 1;
        // Cut in the middle, cut exactly between two chunks, one bit changed, something added.
        let edge = 40 + CHUNK + TAG;
        let longer = [&good[..], b"x"].concat();
        for b in [&good[..good.len() - 9], &good[..edge], &flipped, &longer] {
            fs::write(&v, b).unwrap();
            assert!(open_dir(&d, &k).is_err());
            assert!(!exposed(&d) && closed(&d));
        }
        fs::write(&v, &good).unwrap();
        open_dir(&d, &k).unwrap();
        assert!(cookies(&d).is_some());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_crash_at_any_point_loses_nothing() {
        let (root, d) = folder("crash");
        let (k, p) = keys();
        let at = Paths::of(&d);
        // While the vault was written: the folder is whole, the vault is not.
        fs::rename(&d, &at.sealing).unwrap();
        fs::write(&at.tmp, "half").unwrap();
        assert!(exposed(&d));
        assert!(seal_dir(&d, &p).unwrap());
        assert!(!at.tmp.exists() && !at.sealing.exists() && at.vault.exists());
        // While the folder was deleted after sealing.
        fs::create_dir_all(at.sealing.join("EBWebView")).unwrap();
        assert!(seal_dir(&d, &p).unwrap() && !exposed(&d));
        // While the folder came out.
        fs::create_dir_all(at.opening.join("EBWebView")).unwrap();
        open_dir(&d, &k).unwrap();
        assert!(cookies(&d).is_some() && !at.opening.exists());
        // Before the old vault was deleted: the folder in use is the newer one.
        fs::write(d.join("EBWebView/Default/Network/Cookies"), "newer").unwrap();
        fs::write(&at.vault, "old").unwrap();
        assert!(!closed(&d));
        assert!(seal_dir(&d, &p).unwrap());
        // An empty folder of the same name never replaces what is in the vault.
        fs::create_dir_all(d.join("EBWebView")).unwrap();
        assert!(closed(&d));
        assert!(seal_dir(&d, &p).unwrap());
        open_dir(&d, &k).unwrap();
        assert_eq!(cookies(&d).as_deref(), Some("newer"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn paths_stay_inside() {
        let d = std::env::temp_dir().join(format!("flux-vault-path-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("in")).unwrap();
        for name in ["../out", "/out", "C:\\out", "a/../../out", ""] {
            let mut b = vec![FILE];
            b.extend((name.len() as u32).to_le_bytes());
            b.extend(name.as_bytes());
            b.extend(1u64.to_le_bytes());
            b.extend([b'x', END]);
            assert!(unpack(&mut b.as_slice(), &d.join("in")).is_err(), "{name}");
        }
        assert!(!d.join("out").exists());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn the_password_opens_the_key_and_nothing_else_does() {
        let r = Record::create("hunter22", false).unwrap();
        let p = r.public().unwrap();
        let j = serde_json::to_string(&r).unwrap();
        assert!(!j.contains("hunter22"));
        let r: Record = serde_json::from_str(&j).unwrap();
        assert!(r.open("hunter23").unwrap().is_none());
        assert!(r.open("").unwrap().is_none());
        let k = r.open("hunter22").unwrap().unwrap();
        // Another password: the same key pair, so what was sealed stays readable.
        let r2 = Record::wrap(&k, "other-pin", false).unwrap();
        assert_eq!(r2.public().unwrap(), p);
        assert!(r2.open("hunter22").unwrap().is_none());
        let k2 = r2.open("other-pin").unwrap().unwrap();
        let t = seal_text(&p, "tab:1", "https://bank.example/?a=1").unwrap();
        assert!(t.starts_with(SEALED) && !t.contains("bank"));
        let open = |k, about| open_text(k, about, &t);
        assert_eq!(
            open(&k2, "tab:1").as_deref(),
            Some("https://bank.example/?a=1")
        );
        assert_eq!(open(&k2, "tab:2"), None);
        assert_eq!(open(&keys().0, "tab:1"), None);
        // A public half that was exchanged does not pass.
        let mut swapped = r.clone();
        swapped.public = B64.encode(keys().1);
        assert!(!matches!(swapped.open("hunter22"), Ok(Some(_))));
        // Costs outside the limits are not tried.
        let mut dear = r;
        dear.m = u32::MAX;
        assert!(dear.open("hunter22").is_err());
    }

    #[test]
    fn windows_binds_the_key_to_the_user() {
        let r = Record::create("4711", true).unwrap();
        assert!(r.windows() && r.open("4711").unwrap().is_some());
        assert!(r.open("4712").unwrap().is_none());
        let mut moved = r;
        moved.private = B64.encode(vec![7u8; 200]);
        assert!(moved.open("4711").is_err());
    }
}
