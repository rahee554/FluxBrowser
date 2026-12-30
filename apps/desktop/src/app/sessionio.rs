//! Session import/export and cookie import/export (docs/SESSION_IO.md).
//!
//! `.flux-session` files are bearer credentials (live cookies): encrypted by default with a passphrase
//! (Argon2id -> XChaCha20-Poly1305). Cookie values, passphrases and key material are never logged; messages
//! only carry counts and paths. Everything touching a WebView runs on the UI thread; CDP completions
//! continue the flow (`Done` is called exactly once).
use super::*;
use crate::cookie::Cookie;
use argon2::{Algorithm, Argon2, Params, Version};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use chacha20poly1305::{
    aead::{Aead, Generate, KeyInit, Payload as AeadPayload},
    XChaCha20Poly1305, XNonce,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::VecDeque,
    io::Write,
    path::{Path, PathBuf},
};

pub type Done = Box<dyn FnOnce(&mut App, Result<Value, String>)>;

// ---------- wire types (used by ipc.rs) ----------

/// A secret string from the wire: `Debug` never prints it.
#[derive(Deserialize, Clone)]
#[serde(transparent)]
pub struct Secret(String);

impl Secret {
    pub(super) fn text(&self) -> &str {
        &self.0
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        crate::crypt::wipe(&mut std::mem::take(&mut self.0).into_bytes());
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("[redacted]")
    }
}

#[derive(Deserialize, Debug, Clone)]
#[serde(default, deny_unknown_fields)]
pub struct Include {
    pub cookies: bool,
    pub tabs: bool,
    /// Reserved: localStorage export is not implemented; a non-empty list is rejected.
    pub local_storage_origins: Option<Vec<String>>,
}

impl Default for Include {
    fn default() -> Self {
        Self {
            cookies: true,
            tabs: true,
            local_storage_origins: None,
        }
    }
}

#[derive(Deserialize, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum CookieFormat {
    Netscape,
    Json,
}

#[derive(Deserialize, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum UaScope {
    All,
    Tabs,
    Session,
}

#[derive(Deserialize, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum PickPurpose {
    Export,
    Import,
}

#[derive(Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub struct FileFilter {
    pub name: String,
    pub extensions: Vec<String>,
}

// ---------- file format ----------

const VERSION: u32 = 1;
const MAX_FILE: u64 = 64 << 20;
const MAX_TABS: usize = 200;
/// Argon2id cost: 64 MiB, 3 passes, 1 lane (blocks the UI thread ~0.2 s per export/import).
pub(super) const KDF_M: u32 = 64 * 1024;
pub(super) const KDF_T: u32 = 3;
pub(super) const KDF_P: u32 = 1;
const MIN_PASSPHRASE: usize = 8;

#[derive(Serialize, Deserialize, PartialEq)]
pub struct SessionCfg {
    pub name: String,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub user_agent: Option<String>,
    /// Never contains credentials (`valid_proxy` rejects them).
    #[serde(default)]
    pub proxy: Option<String>,
}

/// The decrypted payload. No `Debug`: it holds cookie values.
#[derive(Serialize, Deserialize, PartialEq)]
pub struct SessionFile {
    pub exported_at: i64,
    pub app_version: String,
    pub session: SessionCfg,
    #[serde(default)]
    pub cookies: Vec<Cookie>,
    #[serde(default)]
    pub tabs: Vec<String>,
}

pub(super) fn kdf(pass: &str, salt: &[u8], m: u32, t: u32, p: u32) -> Result<[u8; 32], String> {
    let params = Params::new(m, t, p, Some(32)).map_err(|e| e.to_string())?;
    let mut key = [0u8; 32];
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(pass.as_bytes(), salt, &mut key)
        .map_err(|e| e.to_string())?;
    Ok(key)
}

/// Header fields are authenticated too, so they cannot be altered without detection.
fn aad(name: &str, m: u32, t: u32, p: u32) -> Vec<u8> {
    format!("{name}-session/{VERSION};argon2id;m={m};t={t};p={p};xchacha20poly1305").into_bytes()
}

/// Envelope JSON. `pass = None` writes the payload in plaintext (callers require explicit consent).
pub fn seal(file: &SessionFile, pass: Option<&str>) -> Result<Value, String> {
    let Some(pass) = pass else {
        return Ok(json!({"flux_session": VERSION, "encrypted": false, "payload": file}));
    };
    let plain = serde_json::to_vec(file).map_err(|e| e.to_string())?;
    let salt = <[u8; 16]>::generate();
    let mut key = kdf(pass, &salt, KDF_M, KDF_T, KDF_P)?;
    let cipher = XChaCha20Poly1305::new_from_slice(&key).map_err(|e| e.to_string())?;
    key.fill(0); // best effort
    let nonce = XNonce::generate();
    let ct = cipher
        .encrypt(
            &nonce,
            AeadPayload {
                msg: &plain,
                aad: &aad("flux", KDF_M, KDF_T, KDF_P),
            },
        )
        .map_err(|_| "encryption failed".to_string())?;
    Ok(json!({
        "flux_session": VERSION, "encrypted": true,
        "kdf": {"alg": "argon2id", "m_kib": KDF_M, "t": KDF_T, "p": KDF_P, "salt": B64.encode(salt)},
        "cipher": {"alg": "xchacha20poly1305", "nonce": B64.encode(nonce)},
        "ciphertext": B64.encode(ct),
    }))
}

/// Parse (and decrypt) an envelope. A wrong passphrase and a modified file are indistinguishable.
pub fn open(env: &Value, pass: Option<&str>) -> Result<SessionFile, String> {
    // Files written under the browser's former name open as well.
    let name = if env["dotlane_session"] == VERSION {
        "dotlane"
    } else if env["flux_session"] == VERSION {
        "flux"
    } else {
        return Err("not a Flux session file (or an unsupported version)".into());
    };
    if env["encrypted"] != true {
        return serde_json::from_value(env["payload"].clone())
            .map_err(|e| format!("corrupt session file: {e}"));
    }
    let pass = pass.ok_or("this file is encrypted: a passphrase is required")?;
    let bad = || "wrong passphrase, or the file was modified".to_string();
    let u = |k: &str| env["kdf"][k].as_u64().and_then(|v| u32::try_from(v).ok());
    let (Some(m), Some(t), Some(p)) = (u("m_kib"), u("t"), u("p")) else {
        return Err("corrupt session file (kdf)".into());
    };
    // Bounds keep a crafted file from demanding gigabytes or minutes of work.
    if env["kdf"]["alg"] != "argon2id"
        || env["cipher"]["alg"] != "xchacha20poly1305"
        || !(8 * 1024..=256 * 1024).contains(&m)
        || !(1..=10).contains(&t)
        || !(1..=8).contains(&p)
    {
        return Err("unsupported or corrupt session file (kdf/cipher)".into());
    }
    let dec = |v: &Value| v.as_str().and_then(|s| B64.decode(s).ok());
    let (Some(salt), Some(nonce), Some(ct)) = (
        dec(&env["kdf"]["salt"]),
        dec(&env["cipher"]["nonce"]),
        dec(&env["ciphertext"]),
    ) else {
        return Err("corrupt session file (encoding)".into());
    };
    if !(8..=64).contains(&salt.len()) || nonce.len() != 24 {
        return Err("corrupt session file (salt/nonce)".into());
    }
    let mut key = kdf(pass, &salt, m, t, p)?;
    let cipher = XChaCha20Poly1305::new_from_slice(&key).map_err(|e| e.to_string())?;
    key.fill(0);
    let plain = cipher
        .decrypt(
            &XNonce::try_from(&nonce[..]).map_err(|_| bad())?,
            AeadPayload {
                msg: &ct,
                aad: &aad(name, m, t, p),
            },
        )
        .map_err(|_| bad())?;
    serde_json::from_slice(&plain).map_err(|_| bad())
}

// ---------- cookie formats ----------

const NETSCAPE_HEAD: &str = "# Netscape HTTP Cookie File\n# Exported by Flux. Contains login credentials: keep it private.\n";

fn clean(s: &str) -> bool {
    !s.contains(['\t', '\r', '\n'])
}

/// Netscape cookies.txt. Cookies with tab/newline in a field cannot be represented and are skipped.
pub fn to_netscape(c: &[Cookie]) -> (String, usize) {
    let mut out = String::from(NETSCAPE_HEAD);
    let mut skipped = 0;
    for k in c {
        if ![&k.name, &k.value, &k.domain, &k.path]
            .iter()
            .all(|s| clean(s))
        {
            skipped += 1;
            continue;
        }
        out += &format!(
            "{}{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            if k.http_only { "#HttpOnly_" } else { "" },
            k.domain,
            if k.domain.starts_with('.') {
                "TRUE"
            } else {
                "FALSE"
            },
            k.path,
            if k.secure { "TRUE" } else { "FALSE" },
            k.expires.map_or(0, |e| e as i64),
            k.name,
            k.value
        );
    }
    (out, skipped)
}

/// Lenient parse (tab separated, falling back to whitespace). Returns the cookies and the count of bad lines.
pub fn from_netscape(text: &str) -> (Vec<Cookie>, usize) {
    let (mut out, mut bad) = (vec![], 0);
    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        let (line, http_only) = match line.strip_prefix("#HttpOnly_") {
            Some(l) => (l, true),
            None => (line, false),
        };
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        let f: Vec<&str> = if line.contains('\t') {
            line.splitn(7, '\t').collect()
        } else {
            line.splitn(7, char::is_whitespace).collect()
        };
        let [dom, sub, path, secure, exp, name, value] = f[..] else {
            bad += 1;
            continue;
        };
        let (Ok(exp), false) = (exp.trim().parse::<f64>(), name.is_empty() || dom.is_empty())
        else {
            bad += 1;
            continue;
        };
        let host = dom.trim_start_matches('.');
        out.push(Cookie {
            name: name.into(),
            value: value.into(),
            domain: if sub.eq_ignore_ascii_case("TRUE") {
                format!(".{host}")
            } else {
                host.into()
            },
            path: if path.is_empty() {
                "/".into()
            } else {
                path.into()
            },
            expires: (exp > 0.0).then_some(exp),
            http_only,
            secure: secure.eq_ignore_ascii_case("TRUE"),
            same_site: None,
        });
    }
    (out, bad)
}

/// EditThisCookie-compatible JSON array.
pub fn to_json(c: &[Cookie]) -> String {
    let rows: Vec<Value> = c
        .iter()
        .enumerate()
        .map(|(i, k)| {
            let ss = match k.same_site.as_deref() {
                Some("None") => "no_restriction",
                Some("Lax") => "lax",
                Some("Strict") => "strict",
                _ => "unspecified",
            };
            let mut v = json!({"domain": k.domain, "hostOnly": !k.domain.starts_with('.'), "httpOnly": k.http_only,
                "name": k.name, "path": k.path, "sameSite": ss, "secure": k.secure,
                "session": k.expires.is_none(), "storeId": "0", "value": k.value, "id": i + 1});
            if let Some(e) = k.expires {
                v["expirationDate"] = json!(e);
            }
            v
        })
        .collect();
    serde_json::to_string_pretty(&rows).unwrap_or_default()
}

pub fn from_json(text: &str) -> Result<(Vec<Cookie>, usize), String> {
    let rows: Vec<Value> =
        serde_json::from_str(text).map_err(|_| "not a JSON array of cookies".to_string())?;
    let (mut out, mut bad) = (vec![], 0);
    for r in &rows {
        let (Some(name), Some(domain), Some(value)) = (
            r["name"].as_str().filter(|n| !n.is_empty()),
            r["domain"].as_str().filter(|d| !d.is_empty()),
            r["value"].as_str(),
        ) else {
            bad += 1;
            continue;
        };
        let host = domain.trim_start_matches('.');
        let host_only = r["hostOnly"].as_bool().unwrap_or(!domain.starts_with('.'));
        let session = r["session"].as_bool().unwrap_or(false);
        let exp = r["expirationDate"]
            .as_f64()
            .or_else(|| r["expires"].as_f64())
            .filter(|e| *e > 0.0 && !session);
        out.push(Cookie {
            name: name.into(),
            value: value.into(),
            domain: if host_only {
                host.into()
            } else {
                format!(".{host}")
            },
            path: r["path"]
                .as_str()
                .filter(|p| !p.is_empty())
                .unwrap_or("/")
                .into(),
            expires: exp,
            http_only: r["httpOnly"].as_bool().unwrap_or(false),
            secure: r["secure"].as_bool().unwrap_or(false),
            same_site: match r["sameSite"]
                .as_str()
                .map(str::to_ascii_lowercase)
                .as_deref()
            {
                Some("no_restriction" | "none") => Some("None".into()),
                Some("lax") => Some("Lax".into()),
                Some("strict") => Some("Strict".into()),
                _ => None,
            },
        });
    }
    Ok((out, bad))
}

/// `Network.setCookie` params. Host-only cookies are set by url (no `domain`) so they stay host-only and
/// `__Host-` cookies are accepted; domain cookies use `domain`.
fn set_params(c: &Cookie) -> Value {
    if c.domain.starts_with('.') || c.domain.contains([':', '/', ' ']) {
        return c.to_cdp();
    }
    let mut v = c.to_cdp();
    let o = v.as_object_mut().expect("object");
    o.remove("domain");
    o.insert(
        "url".into(),
        json!(format!(
            "{}://{}/",
            if c.secure { "https" } else { "http" },
            c.domain
        )),
    );
    v
}

// ---------- paths ----------

fn inside(p: &Path, dir: &Path) -> bool {
    match (p.canonicalize(), dir.canonicalize()) {
        (Ok(p), Ok(d)) => p.starts_with(d),
        _ => false,
    }
}

fn path_basic(path: &str) -> Result<PathBuf, String> {
    let p = Path::new(path);
    if path.starts_with(r"\\") || path.starts_with("//") {
        return Err("network and device paths are not allowed".into());
    }
    if !p.is_absolute() {
        return Err("path must be absolute".into());
    }
    if p.components()
        .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err("path must not contain '..'".into());
    }
    Ok(p.to_path_buf())
}

/// Where an export may be written: absolute, right extension, existing folder outside the app's browser data.
pub fn check_out_path(path: &str, data_dir: &Path, ext: &str) -> Result<PathBuf, String> {
    let p = path_basic(path)?;
    if !p
        .extension()
        .is_some_and(|e| e.to_string_lossy().eq_ignore_ascii_case(ext))
    {
        return Err(format!("file name must end in .{ext}"));
    }
    let parent = p.parent().ok_or("invalid path")?;
    if !parent.is_dir() {
        return Err("the folder does not exist".into());
    }
    if inside(parent, data_dir) {
        return Err("exports cannot be written inside the browser data folder".into());
    }
    Ok(p)
}

/// A file that may be imported: absolute, existing regular file, size-capped, outside the browser data.
pub fn check_in_path(path: &str, data_dir: &Path) -> Result<PathBuf, String> {
    let p = path_basic(path)?;
    let meta = std::fs::metadata(&p).map_err(|_| "file not found".to_string())?;
    if !meta.is_file() {
        return Err("not a file".into());
    }
    if meta.len() > MAX_FILE {
        return Err("file is too large".into());
    }
    if inside(&p, data_dir) {
        return Err("cannot import from the browser data folder".into());
    }
    Ok(p)
}

fn write_new(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::AlreadyExists {
                "that file already exists; choose another name".to_string()
            } else {
                e.to_string()
            }
        })?;
    f.write_all(bytes).map_err(|e| e.to_string())
}

fn slug(s: &str) -> String {
    let t: String = s
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .take(24)
        .collect();
    t.trim_matches('-').to_string()
}

fn passphrase(p: &Option<Secret>) -> Result<&str, String> {
    let p = p.as_ref().map(|s| s.0.as_str()).unwrap_or("");
    if p.chars().count() < MIN_PASSPHRASE {
        return Err(format!(
            "a passphrase of at least {MIN_PASSPHRASE} characters is required (or set plaintext:true)"
        ));
    }
    Ok(p)
}

fn imported_cfg(raw: &str) -> String {
    let n: String = raw.chars().filter(|c| !c.is_control()).take(64).collect();
    let n = n.trim();
    if n.is_empty() { "Imported session" } else { n }.to_string()
}

fn valid_color(c: &str) -> bool {
    c.len() == 7 && c.starts_with('#') && c[1..].bytes().all(|b| b.is_ascii_hexdigit())
}

// ---------- App wiring ----------

impl App {
    fn exports_dir(&self) -> PathBuf {
        self.views.data_dir.with_file_name("exports")
    }

    /// Validated destination: the chosen path, or a fresh name in `<data root>/exports/`.
    fn export_dest(&self, path: Option<&str>, stem: &str, ext: &str) -> Result<PathBuf, String> {
        match path.filter(|p| !p.trim().is_empty()) {
            Some(p) => check_out_path(p, &self.views.data_dir, ext),
            None => {
                let dir = self.exports_dir();
                std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                Ok(dir.join(format!("{stem}-{}.{ext}", now_ms())))
            }
        }
    }

    /// UI entry: the outcome becomes a toast.
    pub(super) fn io_ui(&mut self, cmd: Cmd) {
        self.io_cmd(
            cmd,
            Box::new(|app, r| match r {
                Ok(v) => app.toast("info", v["message"].as_str().unwrap_or("Done")),
                Err(e) => app.toast("error", &e),
            }),
        );
    }

    pub(super) fn io_cmd(&mut self, cmd: Cmd, done: Done) {
        match cmd {
            Cmd::SessionExport {
                id,
                path,
                passphrase,
                plaintext,
                include,
            } => self.session_export(
                id,
                path,
                passphrase,
                plaintext,
                include.unwrap_or_default(),
                done,
            ),
            Cmd::SessionImport {
                path,
                passphrase,
                into_session_id,
                confirm,
            } => self.session_import(path, passphrase, into_session_id, confirm, done),
            Cmd::CookiesExport {
                session_id,
                format,
                path,
            } => self.cookies_export(session_id, format, path, done),
            Cmd::CookiesImport {
                session_id,
                format,
                path,
            } => self.cookies_import(session_id, format, path, done),
            _ => done(self, Err("not an import/export command".into())),
        }
    }

    /// Native file dialog (blocks the UI thread while open, like any modal dialog).
    pub(super) fn pick_file(&mut self, purpose: PickPurpose, filters: Option<Vec<FileFilter>>) {
        let mut d = rfd::FileDialog::new().set_parent(&self.win);
        let dir = self.exports_dir();
        if dir.is_dir() {
            d = d.set_directory(dir);
        }
        for f in filters.unwrap_or_default().iter().take(8) {
            let ext: Vec<&str> = f
                .extensions
                .iter()
                .map(String::as_str)
                .filter(|e| {
                    !e.is_empty() && e.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
                })
                .collect();
            d = d.add_filter(f.name.chars().take(40).collect::<String>(), &ext);
        }
        let (name, picked) = match purpose {
            PickPurpose::Export => ("export", d.save_file()),
            PickPurpose::Import => ("import", d.pick_file()),
        };
        self.send(&Msg::FilePicked {
            purpose: name,
            path: picked.as_ref().and_then(|p| p.to_str()),
        });
    }

    pub(super) fn pick_background(&mut self) {
        let picked = rfd::FileDialog::new()
            .set_parent(&self.win)
            .add_filter("Pictures", &["jpg", "jpeg", "png", "webp", "avif", "gif"])
            .pick_file();
        let Some(file) = picked else { return };
        match crate::assets::save_background(&file) {
            Ok(()) => {
                self.b.settings.page_background = "image".into();
                self.b.dirty = true;
            }
            Err(e) => self.toast("error", &format!("Could not use that picture: {e}")),
        }
    }

    // ---- carrier tab: any CDP-capable view of the session ----

    /// A live tab of the session, else a short-lived hidden blank tab (`true` = remove with `release`).
    fn carrier(&mut self, sid: &str) -> Result<(String, bool), String> {
        let sess = self.b.session(sid).ok_or("unknown session")?;
        if sess.temporary {
            return Err("Cookie tools are unavailable in private sessions".into());
        }
        let profile = sess.profile.clone();
        if let Some(t) = self.views.tab_of_profile(&profile) {
            return Ok((t, false));
        }
        let id = self.b.restore_tab(crate::browser::HELPER, sid, now_ms());
        self.b.wake(std::slice::from_ref(&id));
        self.finish();
        if self.views.get(&id).is_some() {
            Ok((id, true))
        } else {
            self.release(&id, true);
            Err("could not start a browser view for this session".into())
        }
    }

    fn release(&mut self, tab: &str, helper: bool) {
        if helper {
            self.b.close_tabs(&[tab.to_string()], now_ms());
            self.finish();
        }
    }

    fn cookies_raw(
        &mut self,
        sid: &str,
        k: impl FnOnce(&mut App, Result<Vec<Cookie>, String>) + 'static,
    ) {
        let (tab, helper) = match self.carrier(sid) {
            Ok(x) => x,
            Err(e) => return k(self, Err(e)),
        };
        let t = tab.clone();
        self.cdp(&tab, "Network.getAllCookies", json!({}), move |app, r| {
            app.release(&t, helper);
            k(
                app,
                r.map(|v| {
                    v["cookies"]
                        .as_array()
                        .map(|a| a.iter().map(Cookie::from_cdp).collect())
                        .unwrap_or_default()
                }),
            )
        });
    }

    /// Set cookies one by one; `k` gets (set, rejected), the carrier tab and whether it is a helper tab.
    /// A helper (blank) tab is NOT closed: session cookies live only while a view of the profile exists.
    /// Values are never logged.
    fn set_cookies_raw(
        &mut self,
        sid: &str,
        cookies: Vec<Cookie>,
        k: impl FnOnce(&mut App, Result<(usize, usize), String>, String, bool) + 'static,
    ) {
        let (tab, helper) = match self.carrier(sid) {
            Ok(x) => x,
            Err(e) => return k(self, Err(e), String::new(), false),
        };
        let q: VecDeque<Cookie> = cookies.into();
        self.set_seq(tab.clone(), q, 0, 0, move |app, r| k(app, r, tab, helper));
    }

    pub(super) fn set_seq(
        &mut self,
        tab: String,
        mut q: VecDeque<Cookie>,
        ok: usize,
        bad: usize,
        k: impl FnOnce(&mut App, Result<(usize, usize), String>) + 'static,
    ) {
        let Some(c) = q.pop_front() else {
            return k(self, Ok((ok, bad)));
        };
        let t = tab.clone();
        self.cdp(
            &tab,
            "Network.setCookie",
            set_params(&c),
            move |app, r| match r {
                Err(_) => k(app, Ok((ok, bad + 1 + q.len()))), // view gone: the rest cannot be set
                Ok(v) => {
                    let good = v["success"] == true;
                    app.set_seq(t, q, ok + good as usize, bad + !good as usize, k)
                }
            },
        );
    }

    // ---- cookies only (dev) ----

    fn cookies_export(
        &mut self,
        sid: String,
        format: CookieFormat,
        path: Option<String>,
        done: Done,
    ) {
        let (ext, label) = match format {
            CookieFormat::Netscape => ("txt", "cookies.txt"),
            CookieFormat::Json => ("json", "JSON"),
        };
        let Some(name) = self.b.session(&sid).map(|s| s.name.clone()) else {
            return done(self, Err("unknown session".into()));
        };
        let dest = match self.export_dest(path.as_deref(), &format!("cookies-{}", slug(&name)), ext)
        {
            Ok(d) => d,
            Err(e) => return done(self, Err(e)),
        };
        self.cookies_raw(&sid, move |app, r| {
            let r = r.and_then(|c| {
                let (text, skipped) = match format {
                    CookieFormat::Netscape => to_netscape(&c),
                    CookieFormat::Json => (to_json(&c), 0),
                };
                write_new(&dest, text.as_bytes())?;
                Ok(json!({"path": dest, "count": c.len() - skipped, "skipped": skipped,
                    "message": format!("Exported {} cookies ({label}) to {} - this file contains login credentials, keep it private",
                        c.len() - skipped, dest.display())}))
            });
            done(app, r);
        });
    }

    fn cookies_import(&mut self, sid: String, format: CookieFormat, path: String, done: Done) {
        let parsed = check_in_path(&path, &self.views.data_dir)
            .and_then(|p| {
                std::fs::read_to_string(p)
                    .map_err(|_| "could not read the file as text".to_string())
            })
            .and_then(|t| match format {
                CookieFormat::Netscape => Ok(from_netscape(&t)),
                CookieFormat::Json => from_json(&t),
            });
        let (cookies, skipped) = match parsed {
            Ok(x) => x,
            Err(e) => return done(self, Err(e)),
        };
        if cookies.is_empty() {
            return done(self, Err("no cookies found in the file".into()));
        }
        self.set_cookies_raw(&sid.clone(), cookies, move |app, r, _, _| {
            done(
                app,
                r.map(|(ok, bad)| {
                    json!({"imported": ok, "failed": bad, "skipped": skipped,
                    "message": format!("Imported {ok} cookies ({bad} rejected, {skipped} unreadable lines)")})
                }),
            );
            // The cookie panel shows what is there now.
            let s = sid.clone();
            app.cookies_list(&sid, None, move |app, r| app.cookies_msg(&s, r));
        });
    }

    // ---- whole sessions ----

    fn session_export(
        &mut self,
        id: String,
        path: Option<String>,
        pass: Option<Secret>,
        plaintext: bool,
        inc: Include,
        done: Done,
    ) {
        // Cookies leave the app only with Developer Mode's cookie tools on (before cookies_raw is called).
        let eff = self.b.settings.effective();
        let dev_on = self.b.settings.developer_mode;
        let mut inc = inc;
        inc.cookies = export_cookies_allowed(inc.cookies, eff.cookie_tools);
        let prep = (|| {
            if inc
                .local_storage_origins
                .as_ref()
                .is_some_and(|o| !o.is_empty())
            {
                return Err(
                    "localStorage export is not supported yet (cookies and tabs only)".to_string(),
                );
            }
            let s = self.b.session(&id).ok_or("unknown session")?;
            if s.temporary {
                return Err("Private sessions can't be exported".to_string());
            }
            let key = if plaintext {
                None
            } else {
                Some(passphrase(&pass)?.to_string())
            };
            let dest = self.export_dest(
                path.as_deref(),
                &format!("session-{}", slug(&s.name)),
                "flux-session",
            )?;
            let cfg = SessionCfg {
                name: s.name.clone(),
                color: s.color.clone(),
                user_agent: s.user_agent.clone().filter(|_| dev_on),
                proxy: s.proxy.clone().filter(|_| dev_on),
            };
            let tabs: Vec<String> = if inc.tabs {
                self.b
                    .tabs
                    .iter()
                    .filter(|t| t.session_id == id && web_url(&t.url))
                    .map(|t| t.url.clone())
                    .take(MAX_TABS)
                    .collect()
            } else {
                vec![]
            };
            Ok((dest, key, cfg, tabs))
        })();
        let (dest, key, cfg, tabs) = match prep {
            Ok(x) => x,
            Err(e) => return done(self, Err(e)),
        };
        let build = move |app: &mut App, cookies: Result<Vec<Cookie>, String>| {
            let r = cookies.and_then(|cookies| {
                let (nc, nt) = (cookies.len(), tabs.len());
                let file = SessionFile {
                    exported_at: now_ms(),
                    app_version: env!("CARGO_PKG_VERSION").into(),
                    session: cfg,
                    cookies,
                    tabs,
                };
                let env = seal(&file, key.as_deref())?;
                write_new(&dest, env.to_string().as_bytes())?;
                let warn = if key.is_none() {
                    " WARNING: NOT ENCRYPTED - anyone with this file can use your logged-in sessions"
                } else {
                    ""
                };
                Ok(json!({"path": dest, "cookies": nc, "tabs": nt, "encrypted": key.is_some(),
                    "message": format!("Session exported to {} ({nc} cookies, {nt} tabs).{warn}", dest.display())}))
            });
            done(app, r);
        };
        if inc.cookies {
            self.cookies_raw(&id, build);
        } else {
            build(self, Ok(vec![]));
        }
    }

    fn session_import(
        &mut self,
        path: String,
        pass: Option<Secret>,
        into: Option<String>,
        confirm: bool,
        done: Done,
    ) {
        let loaded = (|| {
            if let Some(i) = &into {
                if self.b.session(i).is_none() {
                    return Err("unknown session".to_string());
                }
                if !confirm {
                    return Err(
                        "importing into an existing session changes it: confirm:true is required"
                            .into(),
                    );
                }
            }
            let p = check_in_path(&path, &self.views.data_dir)?;
            let text = std::fs::read_to_string(p)
                .map_err(|_| "could not read the file as text".to_string())?;
            let env: Value =
                serde_json::from_str(&text).map_err(|_| "not a Flux session file".to_string())?;
            open(&env, pass.as_ref().map(|s| s.0.as_str()))
        })();
        let file = match loaded {
            Ok(f) => f,
            Err(e) => return done(self, Err(e)),
        };
        let now = now_ms();
        let mut notes = vec![];
        let color = file.session.color.clone().filter(|c| valid_color(c));
        let ua = file
            .session
            .user_agent
            .as_deref()
            .map(crate::model::valid_ua);
        let px = file.session.proxy.as_deref().map(crate::model::valid_proxy);
        if matches!(ua, Some(Err(_))) {
            notes.push("ignored an invalid user agent");
        }
        if matches!(px, Some(Err(_))) {
            notes.push("ignored an invalid proxy");
        }
        let (ua, px) = (ua.and_then(Result::ok), px.and_then(Result::ok));
        // Per-session UA / proxy are Developer Mode features: with it off a file only brings tabs + cookies.
        let eff = self.b.settings.effective();
        let ua = ua.filter(|_| eff.per_tab_ua);
        let px = px.filter(|_| eff.isolated_accounts);
        let sid = match &into {
            Some(sid) => {
                // Merge into an existing session: provided settings replace the current ones.
                let old = self.with_dns_sessions(sid);
                let r = self
                    .b
                    .update_session(sid, None, color, ua.map(Some), px.map(Some));
                if let Err(e) = r {
                    return done(self, Err(e));
                }
                self.sessions_net_changed(old);
                sid.clone()
            }
            None => {
                let mut name = imported_cfg(&file.session.name);
                while self.b.sessions.iter().any(|s| s.name == name) {
                    name = format!("{name} (imported)");
                }
                let sid = match self.b.create_session(&name, color, false, now) {
                    Ok(s) => s,
                    Err(e) => return done(self, Err(e)),
                };
                let _ = self
                    .b
                    .update_session(&sid, None, None, ua.map(Some), px.map(Some));
                sid
            }
        };
        let urls: Vec<String> = file
            .tabs
            .iter()
            .filter(|u| web_url(u))
            .take(MAX_TABS)
            .cloned()
            .collect();
        let tabs = urls.len();
        // Public build: a file's cookies are ignored unless the cookie tools are on.
        let mut file = file;
        if !self.b.settings.effective().cookie_tools && !file.cookies.is_empty() {
            file.cookies.clear();
            notes.push("cookies ignored (cookie tools are off)");
        }
        let total = file.cookies.len();
        let note = notes.join("; ");
        let msg = move |ok: usize, bad: usize| {
            format!(
                "Session imported ({ok}/{total} cookies, {tabs} tabs{}{note}). Tabs load when opened.",
                if bad > 0 { format!(", {bad} cookies rejected") } else { String::new() },
            )
        };
        let s2 = sid.clone();
        // Tabs are restored after the cookies are in. If a blank helper tab had to be opened to hold the
        // session's cookies, it becomes the first restored tab (so no stray blank tab remains).
        let restore = move |app: &mut App, helper: Option<String>| {
            let mut urls = urls.into_iter();
            if let Some(h) = helper {
                // With no tab to restore the blank tab stays: closing it would drop the session cookies.
                if let Some(u) = urls.next() {
                    if let Ok(u) = app.b.navigate(&h, &u, now_ms())
                        && let Some(v) = app.views.get(&h)
                    {
                        let _ = v.load_url(&u);
                    }
                } else if let Some(t) = app.b.tabs.iter_mut().find(|t| t.id == h) {
                    t.url = crate::browser::BLANK.into(); // and gets a place in the tab strip
                }
            }
            for u in urls {
                app.b.restore_tab(&u, &s2, now_ms());
            }
            app.finish();
        };
        if file.cookies.is_empty() {
            restore(self, None);
            let m = msg(0, 0);
            return done(
                self,
                Ok(
                    json!({"session_id": sid, "cookies": 0, "failed": 0, "tabs": tabs, "message": m}),
                ),
            );
        }
        let s3 = sid.clone();
        self.set_cookies_raw(&sid, file.cookies, move |app, r, tab, helper| {
            restore(app, helper.then_some(tab));
            done(
                app,
                r.map(|(ok, bad)| {
                    json!({"session_id": s3, "cookies": ok, "failed": bad, "tabs": tabs, "message": msg(ok, bad)})
                }),
            )
        });
    }
}

/// Cookies may be exported only when the caller asked for them AND the cookie tools are on.
fn export_cookies_allowed(requested: bool, cookie_tools: bool) -> bool {
    requested && cookie_tools
}

fn web_url(u: &str) -> bool {
    let l = u.to_ascii_lowercase();
    (l.starts_with("http://") || l.starts_with("https://")) && crate::webviews::allowed_nav(u)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_cookies_need_cookie_tools() {
        assert!(!export_cookies_allowed(true, false));
        assert!(!export_cookies_allowed(false, true));
        assert!(export_cookies_allowed(true, true));
    }

    fn ck(name: &str, domain: &str) -> Cookie {
        Cookie {
            name: name.into(),
            value: "v=al;ue".into(),
            domain: domain.into(),
            path: "/p".into(),
            expires: Some(1900000000.0),
            http_only: true,
            secure: true,
            same_site: Some("Lax".into()),
        }
    }

    fn file() -> SessionFile {
        SessionFile {
            exported_at: 1,
            app_version: "0".into(),
            session: SessionCfg {
                name: "Work".into(),
                color: Some("#112233".into()),
                user_agent: Some("UA/1".into()),
                proxy: Some("http://h:1".into()),
            },
            cookies: vec![ck("sid", ".example.com"), ck("x", "host.test")],
            tabs: vec!["https://example.com/a".into()],
        }
    }

    #[test]
    fn envelope_roundtrip_and_failures() {
        let f = file();
        let env = seal(&f, Some("correct horse")).unwrap();
        assert_eq!(env["encrypted"], true);
        let text = env.to_string();
        assert!(
            !text.contains("example.com") && !text.contains("al;ue"),
            "plaintext leaked"
        );
        assert!(open(&env, Some("correct horse")).unwrap() == f);
        // wrong / missing passphrase
        assert!(open(&env, Some("wrong horse!!")).is_err());
        assert!(open(&env, None).err().unwrap().contains("passphrase"));
        // two seals of the same payload differ (random salt + nonce)
        assert_ne!(
            seal(&f, Some("correct horse")).unwrap()["ciphertext"],
            env["ciphertext"]
        );
        // tamper: ciphertext byte, nonce, salt, kdf params, version
        let flip = |env: &Value, path: &[&str]| {
            let mut e = env.clone();
            let mut cur = &mut e;
            for k in path {
                cur = &mut cur[*k];
            }
            let mut b = B64.decode(cur.as_str().unwrap()).unwrap();
            b[0] ^= 1;
            *cur = json!(B64.encode(b));
            e
        };
        for p in [&["ciphertext"][..], &["cipher", "nonce"], &["kdf", "salt"]] {
            assert!(
                open(&flip(&env, p), Some("correct horse")).is_err(),
                "{p:?}"
            );
        }
        let mut e = env.clone();
        e["kdf"]["t"] = json!(2);
        assert!(open(&e, Some("correct horse")).is_err());
        let mut e = env.clone();
        e["kdf"]["m_kib"] = json!(4_000_000);
        assert!(open(&e, Some("correct horse"))
            .err()
            .unwrap()
            .contains("unsupported"));
        let mut e = env.clone();
        e["flux_session"] = json!(2);
        assert!(open(&e, Some("correct horse")).is_err());
    }

    /// Known answer written with argon2 0.5.3 and chacha20poly1305 0.10.1: a later crypto crate must
    /// still derive the same key and open the same bytes.
    #[test]
    fn a_file_sealed_by_the_old_crypto_crates_opens() {
        let env = json!({
            "flux_session": 1, "encrypted": true,
            "kdf": {"alg": "argon2id", "m_kib": 65536, "t": 3, "p": 1, "salt": "BwcHBwcHBwcHBwcHBwcHBw=="},
            "cipher": {"alg": "xchacha20poly1305", "nonce": "CQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJ"},
            "ciphertext": "WBzNStdEJERb0jby23PmY+nfcoX4sXsrI7SYst/hAq+Y8l1iTb6sCQTOdePOPxhWN4i+HLx+IsttbnudG3yOk9sRi+Q5NcR5+vahzEIcFLIGXLIO6hIhk+OuoHY3KdG202ZQ66Cs9BBmlGA5jTY=",
        });
        let f = open(&env, Some("correct horse")).unwrap();
        assert_eq!(f.session.name, "Work");
        assert_eq!(f.tabs, ["https://example.com/a"]);
    }

    /// A file from before the new name: same format, other key and associated data.
    #[test]
    fn a_file_under_the_former_name_opens() {
        let (f, pass) = (file(), "correct horse");
        let mut env = seal(&f, Some(pass)).unwrap();
        let salt = B64.decode(env["kdf"]["salt"].as_str().unwrap()).unwrap();
        let nonce = B64
            .decode(env["cipher"]["nonce"].as_str().unwrap())
            .unwrap();
        let key = kdf(pass, &salt, KDF_M, KDF_T, KDF_P).unwrap();
        let ct = XChaCha20Poly1305::new_from_slice(&key)
            .unwrap()
            .encrypt(
                &XNonce::try_from(&nonce[..]).unwrap(),
                AeadPayload {
                    msg: &serde_json::to_vec(&f).unwrap(),
                    aad: format!("dotlane-session/1;argon2id;m={KDF_M};t={KDF_T};p={KDF_P};xchacha20poly1305")
                        .as_bytes(),
                },
            )
            .unwrap();
        let o = env.as_object_mut().unwrap();
        o.insert("ciphertext".into(), json!(B64.encode(ct)));
        let v = o.remove("flux_session").unwrap();
        o.insert("dotlane_session".into(), v);
        assert!(open(&env, Some(pass)).unwrap() == f);
        assert!(open(&env, Some("wrong horse!!")).is_err());
    }

    #[test]
    fn plaintext_envelope_roundtrip() {
        let f = file();
        let env = seal(&f, None).unwrap();
        assert_eq!(env["encrypted"], false);
        assert!(open(&env, None).unwrap() == f);
    }

    #[test]
    fn secret_is_redacted_and_passphrase_rules() {
        let s: Secret = serde_json::from_str("\"hunter2hunter2\"").unwrap();
        assert_eq!(format!("{s:?}"), "[redacted]");
        assert!(passphrase(&None).is_err());
        assert!(passphrase(&Some(Secret("short".into()))).is_err());
        assert!(passphrase(&Some(s)).is_ok());
    }

    #[test]
    fn netscape_roundtrip() {
        let c = vec![ck("sid", ".example.com"), ck("x", "host.test")];
        let (t, skipped) = to_netscape(&c);
        assert_eq!(skipped, 0);
        assert!(t.contains("#HttpOnly_.example.com\tTRUE\t/p\tTRUE\t1900000000\tsid\tv=al;ue"));
        let (back, bad) = from_netscape(&t);
        assert_eq!(bad, 0);
        assert_eq!(back.len(), 2);
        for (a, b) in c.iter().zip(&back) {
            assert!(
                (
                    &a.name,
                    &a.value,
                    &a.domain,
                    &a.path,
                    a.expires,
                    a.http_only,
                    a.secure
                ) == (
                    &b.name,
                    &b.value,
                    &b.domain,
                    &b.path,
                    b.expires,
                    b.http_only,
                    b.secure
                )
            );
            assert_eq!(b.same_site, None); // the format cannot carry it
        }
        // session cookie, bad line, comment, unrepresentable value
        let (b, bad) = from_netscape("# c\n\nex.com\tFALSE\t/\tFALSE\t0\ta\tb\nbroken line\n");
        assert_eq!((b.len(), bad), (1, 1));
        assert!(b[0].expires.is_none() && b[0].domain == "ex.com");
        let mut evil = ck("n", "d.test");
        evil.value = "a\nb".into();
        assert_eq!(to_netscape(&[evil]).1, 1);
    }

    #[test]
    fn json_roundtrip_and_editthiscookie_input() {
        let c = vec![ck("sid", ".example.com"), ck("x", "host.test")];
        let (back, bad) = from_json(&to_json(&c)).unwrap();
        assert_eq!(bad, 0);
        assert!(back == c);
        let (b, bad) = from_json(
            r#"[{"domain":".a.com","name":"n","value":"v","hostOnly":false,"session":true,"expirationDate":5,"sameSite":"no_restriction","storeId":"0"},{"name":"","domain":"x","value":""}]"#,
        )
        .unwrap();
        assert_eq!(bad, 1);
        assert!(
            b[0].expires.is_none() && b[0].same_site.as_deref() == Some("None") && b[0].path == "/"
        );
        assert!(from_json("{}").is_err());
    }

    #[test]
    fn host_only_cookies_set_by_url() {
        let p = set_params(&ck("a", "host.test"));
        assert!(p.get("domain").is_none() && p["url"] == "https://host.test/");
        let p = set_params(&ck("a", ".example.com"));
        assert_eq!(p["domain"], ".example.com");
    }

    #[test]
    fn export_paths_are_validated() {
        let d = std::env::temp_dir().join(format!("dl-sio-{}", std::process::id()));
        let data = d.join("WebView2");
        std::fs::create_dir_all(&data).unwrap();
        let s = |p: &Path| p.to_string_lossy().into_owned();
        let ok = d.join("a.flux-session");
        assert!(check_out_path(&s(&ok), &data, "flux-session").is_ok());
        assert!(check_out_path("relative.flux-session", &data, "flux-session").is_err());
        assert!(check_out_path(&s(&d.join("a.exe")), &data, "flux-session").is_err());
        assert!(check_out_path(
            &s(&d.join("nope").join("a.flux-session")),
            &data,
            "flux-session"
        )
        .is_err());
        assert!(check_out_path(&s(&data.join("a.flux-session")), &data, "flux-session").is_err());
        let sneaky = format!("{}\\..\\WebView2\\a.flux-session", s(&d));
        assert!(check_out_path(&sneaky, &data, "flux-session").is_err());
        assert!(check_out_path(r"\\server\share\a.flux-session", &data, "flux-session").is_err());
        // import: must exist, not inside data
        std::fs::write(&ok, "{}").unwrap();
        std::fs::write(data.join("x"), "{}").unwrap();
        assert!(check_in_path(&s(&ok), &data).is_ok());
        assert!(check_in_path(&s(&data.join("x")), &data).is_err());
        assert!(check_in_path(&s(&d.join("missing")), &data).is_err());
        // export never overwrites
        assert!(write_new(&ok, b"x").is_err());
        let _ = std::fs::remove_dir_all(&d);
    }
}
