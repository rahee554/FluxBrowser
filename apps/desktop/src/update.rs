//! Flux's own updates, from the releases of its GitHub repository (OD-026, docs/AUTO_UPDATE.md).
//!
//! A check asks GitHub for the newest release. A newer one is downloaded in the background into `<data>/updates` and
//! compared with the SHA-256 GitHub gives for it. It is put in place when Flux closes: the installed copy runs its
//! installer silently, the portable copy exchanges its own files. A copy of neither kind is never touched.
use crate::Ev;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};
use tao::event_loop::EventLoopProxy;

const API: &str = "https://api.github.com/repos/rahee554/FluxBrowser/releases/latest";
const FILES: &str = "https://github.com/rahee554/FluxBrowser/releases/download";
const AGENT: &str = "Flux-Update/1";
const MAX_BYTES: u64 = 200 << 20;
/// Not in the busy first seconds.
const FIRST: Duration = Duration::from_secs(15);
const EVERY: Duration = Duration::from_secs(6 * 3600);
/// In the data folder: the version an update was started for.
const TRIED: &str = "update-tried";
pub const CURRENT: &str = env!("CARGO_PKG_VERSION");

/// How this copy got onto the computer, which decides how it is updated.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Copy {
    Installed,
    Portable,
    /// Built from source, or only the program file: not ours to replace.
    Source,
}

fn copy_in(dir: &Path) -> Copy {
    if flux_mcp::portable_root(dir).is_some() {
        Copy::Portable
    } else if dir.join("unins000.exe").is_file() {
        Copy::Installed
    } else {
        Copy::Source
    }
}

fn exe_dir() -> Option<PathBuf> {
    Some(std::env::current_exe().ok()?.parent()?.to_path_buf())
}

/// What the UI shows (`State.update`).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct View {
    pub current: &'static str,
    pub copy: Copy,
    /// "idle" (not asked yet), "checking", "latest", "downloading", "ready" (in place after a restart), "error"
    pub state: &'static str,
    /// The new version, while downloading and when ready.
    pub version: Option<String>,
    pub percent: u8,
    pub error: Option<String>,
}

/// From the worker thread.
#[derive(Debug)]
pub enum Step {
    Latest,
    Progress(String, u8),
    Ready(Package),
    Failed(String),
}

/// A downloaded and checked file.
#[derive(Clone, Debug)]
pub struct Package {
    version: String,
    file: PathBuf,
    sha256: String,
}

struct Found {
    version: String,
    name: String,
    url: String,
    sha256: String,
}

pub struct Updater {
    pub view: View,
    dir: PathBuf,
    next: Instant,
    ready: Option<Package>,
    /// Start again after the update.
    pub relaunch: bool,
}

impl Updater {
    pub fn new(root: &Path) -> Self {
        let dir = root.join("updates");
        let _ = std::fs::remove_dir_all(&dir); // of an earlier run: used by now, or never finished
        let home = exe_dir();
        let copy = home.as_deref().map_or(Copy::Source, copy_in);
        if let Some(h) = home.filter(|_| copy != Copy::Source) {
            sweep(&h);
        }
        // The last run closed to put this version in place, and it is not here.
        let tried = root.join(TRIED);
        let missed = std::fs::read_to_string(&tried)
            .ok()
            .filter(|v| plain_version(v) && crate::ext::version_gt(v, CURRENT));
        let _ = std::fs::remove_file(&tried);
        Self {
            view: View {
                current: CURRENT,
                copy,
                state: if missed.is_some() { "error" } else { "idle" },
                version: None,
                percent: 0,
                error: missed.as_ref().map(|v| {
                    format!(
                        "Version {v} could not be put in place. Try again, or install it by hand"
                    )
                }),
            },
            dir,
            // Not again at once, and with the same end.
            next: Instant::now() + if missed.is_some() { EVERY } else { FIRST },
            ready: None,
            relaunch: false,
        }
    }

    pub fn due(&self) -> bool {
        Instant::now() >= self.next
    }

    /// Look for a newer version and fetch it. Does nothing while one is on its way or waits.
    pub fn check(&mut self, proxy: EventLoopProxy<Ev>) {
        self.next = Instant::now() + EVERY;
        if self.view.copy == Copy::Source
            || matches!(self.view.state, "checking" | "downloading" | "ready")
        {
            return;
        }
        (self.view.state, self.view.error) = ("checking", None);
        let (copy, dir) = (self.view.copy, self.dir.clone());
        std::thread::spawn(move || {
            let step = match work(copy, &dir, &proxy) {
                Ok(Some(p)) => Step::Ready(p),
                Ok(None) => Step::Latest,
                Err(e) => Step::Failed(e),
            };
            let _ = proxy.send_event(Ev::Update(step));
        });
    }

    pub fn step(&mut self, s: Step) {
        let v = &mut self.view;
        match s {
            Step::Latest => v.state = "latest",
            Step::Progress(version, percent) => {
                (v.state, v.version, v.percent) = ("downloading", Some(version), percent);
            }
            Step::Ready(p) => {
                tracing::info!("update {} is ready", p.version);
                (v.state, v.version) = ("ready", Some(p.version.clone()));
                self.ready = Some(p);
            }
            Step::Failed(e) => {
                tracing::warn!("update check failed: {e}");
                (v.state, v.version, v.error) = ("error", None, Some(e));
            }
        }
    }

    /// What to do once everything is closed.
    pub fn pending(&self) -> Option<(Package, Copy, bool)> {
        Some((self.ready.clone()?, self.view.copy, self.relaunch))
    }
}

/// Debug builds can be pointed at a test server. Not in the released program.
fn test_server() -> Option<String> {
    if cfg!(debug_assertions) {
        std::env::var("FLUX_UPDATE_TEST").ok()
    } else {
        None
    }
}

fn work(copy: Copy, dir: &Path, proxy: &EventLoopProxy<Ev>) -> Result<Option<Package>, String> {
    let (api, files) = match test_server() {
        Some(s) => (format!("{s}/latest"), format!("{s}/download")),
        None => (API.into(), FILES.into()),
    };
    let body = match crate::ext::get_with(&api, AGENT, 2 << 20, &mut |_, _| true) {
        Ok(b) => b,
        // No release has been published.
        Err(e) if e.ends_with("HTTP 404") => return Ok(None),
        Err(e) => return Err(e),
    };
    let body = serde_json::from_slice(&body).map_err(|_| "GitHub's answer was not understood")?;
    let Some(f) = pick(&body, copy, CURRENT, &files)? else {
        return Ok(None);
    };
    let mut shown = 101;
    let data = crate::ext::get_with(&f.url, AGENT, MAX_BYTES, &mut |n, all| {
        let p = all.map_or(0, |a| (n * 100 / a.max(1)).min(100)) as u8;
        if p != shown {
            shown = p;
            let _ = proxy.send_event(Ev::Update(Step::Progress(f.version.clone(), p)));
        }
        true
    })?;
    if hex(&Sha256::digest(&data)) != f.sha256 {
        return Err("The downloaded update is damaged. Nothing was changed".into());
    }
    let file = dir.join(&f.name);
    std::fs::create_dir_all(dir)
        .and_then(|_| std::fs::write(&file, &data))
        .map_err(|e| format!("The update could not be saved: {e}"))?;
    Ok(Some(Package {
        version: f.version,
        file,
        sha256: f.sha256,
    }))
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02x}")).collect()
}

fn plain_version(v: &str) -> bool {
    let parts: Vec<_> = v.split('.').collect();
    (2..=4).contains(&parts.len())
        && parts
            .iter()
            .all(|p| (1..=6).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit()))
}

/// The file for this copy in GitHub's description of the newest release, if that is newer than `have`.
/// The address and the name are the ones we expect, never whatever the answer says.
fn pick(
    r: &serde_json::Value,
    copy: Copy,
    have: &str,
    files: &str,
) -> Result<Option<Found>, String> {
    let tag = r["tag_name"].as_str().unwrap_or_default();
    let v = tag
        .strip_prefix('v')
        .filter(|v| plain_version(v))
        .ok_or("The newest release has no usable version number")?;
    if r["draft"] == true || r["prerelease"] == true || !crate::ext::version_gt(v, have) {
        return Ok(None);
    }
    let name = match copy {
        Copy::Installed => format!("FluxBrowserSetup-{v}.exe"),
        Copy::Portable => format!("FluxBrowser-{v}-portable-x64.zip"),
        Copy::Source => return Ok(None),
    };
    let sha256 = r["assets"]
        .as_array()
        .and_then(|a| a.iter().find(|a| a["name"] == name.as_str()))
        .ok_or_else(|| format!("Version {v} has no file for this copy of Flux"))?["digest"]
        .as_str()
        .and_then(|d| d.strip_prefix("sha256:"))
        .filter(|d| d.len() == 64 && d.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or_else(|| format!("Version {v} has no checksum, so it was not downloaded"))?
        .to_ascii_lowercase();
    Ok(Some(Found {
        url: format!("{files}/v{v}/{name}"),
        version: v.into(),
        name,
        sha256,
    }))
}

/// Put the update in place. Call last: the database is closed and the pages are gone.
pub fn apply(root: &Path, (p, copy, relaunch): (Package, Copy, bool)) {
    let _ = std::fs::write(root.join(TRIED), &p.version);
    let r = exe_dir()
        .ok_or_else(|| "the program folder is unknown".to_string())
        .and_then(|dir| {
            let data = std::fs::read(&p.file).map_err(|e| e.to_string())?;
            // It lay on the disk since the first check.
            if hex(&Sha256::digest(&data)) != p.sha256 {
                return Err("the file changed after the download".into());
            }
            match copy {
                Copy::Installed => setup(root, &p.file, &dir, relaunch),
                Copy::Portable => {
                    // SAFETY: a static NUL-terminated name. The handle is left open: it ends with this process, which
                    // exits right after this.
                    let _busy = unsafe {
                        windows::Win32::System::Threading::CreateMutexW(None, false, SWAP)
                    };
                    swap(&dir, &data)?;
                    if relaunch {
                        restart(&dir)?;
                    }
                    Ok(())
                }
                Copy::Source => Ok(()),
            }
        });
    match r {
        Ok(()) => tracing::info!("update {} handed over", p.version),
        Err(e) => {
            tracing::error!("update {} not applied: {e}", p.version);
            // The user asked for a restart: they get one, with the version they had.
            if let (true, Some(dir)) = (relaunch, exe_dir()) {
                let _ = restart(&dir);
            }
        }
    }
}

fn restart(dir: &Path) -> Result<(), String> {
    Command::new(dir.join("flux.exe"))
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// The installer replaces the files after this process has ended (installer/flux.iss).
fn setup(root: &Path, file: &Path, dir: &Path, relaunch: bool) -> Result<(), String> {
    let mut c = Command::new(file);
    c.args([
        "/VERYSILENT",
        "/SUPPRESSMSGBOXES",
        "/NORESTART",
        "/NOCLOSEAPPLICATIONS",
    ])
    .arg(format!("/DIR={}", dir.display()))
    .arg(format!("/WAITPID={}", std::process::id()))
    .arg(format!("/LOG={}", root.join("logs/update.log").display()));
    if relaunch {
        c.arg("/RELAUNCH=1");
    }
    c.spawn().map_err(|e| e.to_string())?;
    // From here on a Flux that is opened waits for it.
    wait_busy(SETUP, true, Duration::from_secs(5));
    Ok(())
}

const OLD: &str = ".flux-old";
/// What a portable update may replace. The data folder is not among it.
/// The program comes last: cut off before it, the old one starts and updates again.
const PARTS: [&str; 5] = [
    "LICENSE-MIT.txt",
    "LICENSE-APACHE.txt",
    "portable.txt",
    "ui",
    "flux.exe",
];

/// Exchange the program files in `dir` for the ones in the zip. All of them, or none.
fn swap(dir: &Path, zip: &[u8]) -> Result<(), String> {
    sweep(dir);
    let new = dir.join("update.flux-old");
    crate::ext::crx::unzip(zip, &new)?;
    let from = new.join("Flux Browser");
    let done = if from.join("flux.exe").is_file() && from.join("ui/dist/index.html").is_file() {
        exchange(dir, &from)
    } else {
        Err("the package is not complete".into())
    };
    let _ = std::fs::remove_dir_all(&new);
    done
}

fn exchange(dir: &Path, from: &Path) -> Result<(), String> {
    let mut moved: Vec<(PathBuf, PathBuf, bool)> = vec![];
    for name in PARTS {
        let (src, to) = (from.join(name), dir.join(name));
        if !src.exists() {
            continue;
        }
        // A running program cannot be deleted or overwritten, but it can be renamed. The number is for a copy that
        // another process still runs (an agent's `flux.exe --mcp`).
        let old = (0..100)
            .map(|n| dir.join(format!("{name}.{n}{OLD}")))
            .find(|p| !p.exists())
            .ok_or("old files are in the way")?;
        let had = to.exists();
        let r = if had {
            std::fs::rename(&to, &old)
        } else {
            Ok(())
        };
        let r = r.and_then(|_| {
            std::fs::rename(&src, &to).inspect_err(|_| {
                if had {
                    let _ = std::fs::rename(&old, &to);
                }
            })
        });
        if let Err(e) = r {
            for (to, old, had) in moved.iter().rev() {
                let _ = std::fs::rename(to, from.join(to.file_name().unwrap_or_default()));
                if *had {
                    let _ = std::fs::rename(old, to);
                }
            }
            return Err(format!("{name}: {e}"));
        }
        moved.push((to, old, had));
    }
    sweep(dir);
    Ok(())
}

/// Tidy up after an earlier update. A part that is missing was interrupted halfway: the old one comes back. The rest is
/// deleted; a file still in use stays for the next time.
fn sweep(dir: &Path) {
    for name in PARTS {
        if dir.join(name).exists() {
            continue;
        }
        let last = (0..100)
            .rev()
            .map(|n| dir.join(format!("{name}.{n}{OLD}")))
            .find(|p| p.exists());
        if let Some(old) = last {
            let _ = std::fs::rename(old, dir.join(name));
        }
    }
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if e.file_name().to_string_lossy().ends_with(OLD) {
            let p = e.path();
            let _ = if p.is_dir() {
                std::fs::remove_dir_all(&p)
            } else {
                std::fs::remove_file(&p)
            };
        }
    }
}

/// Exists while a setup runs (`SetupMutex` in installer/flux.iss).
const SETUP: windows::core::PCWSTR = windows::core::w!("FluxBrowserSetup");
/// Exists while a portable copy exchanges its files.
const SWAP: windows::core::PCWSTR = windows::core::w!("FluxBrowserSwap");

fn busy(name: windows::core::PCWSTR) -> bool {
    use windows::Win32::{Foundation::CloseHandle, System::Threading::*};
    // SAFETY: a static NUL-terminated name; the handle is ours and closed once.
    unsafe {
        OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, name)
            .map(|h| CloseHandle(h))
            .is_ok()
    }
}

fn wait_busy(name: windows::core::PCWSTR, want: bool, at_most: Duration) {
    let end = Instant::now() + at_most;
    while busy(name) != want && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Flux was opened again while its update is put in place: wait, or it would run half old, half new.
pub fn wait_for_setup() {
    let name = match exe_dir().as_deref().map_or(Copy::Source, copy_in) {
        Copy::Installed => SETUP,
        Copy::Portable => SWAP,
        Copy::Source => return,
    };
    wait_busy(name, false, Duration::from_secs(60));
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn release(tag: &str, name: &str, digest: serde_json::Value) -> serde_json::Value {
        json!({"tag_name": tag, "draft": false, "prerelease": false, "assets": [
            {"name": "SHA256SUMS.txt", "digest": null},
            {"name": name, "digest": digest, "browser_download_url": "https://evil.example/x.exe"}]})
    }

    #[test]
    fn picks_only_a_newer_checked_file_from_our_address() {
        let d = json!(format!("sha256:{}", "Ab".repeat(32)));
        let exe = "FluxBrowserSetup-0.2.0.exe";
        let get = |r: &serde_json::Value, c| pick(r, c, "0.1.0", "https://x/dl");
        let f = get(&release("v0.2.0", exe, d.clone()), Copy::Installed)
            .unwrap()
            .unwrap();
        assert_eq!(f.url, "https://x/dl/v0.2.0/FluxBrowserSetup-0.2.0.exe");
        assert_eq!((f.version.as_str(), f.sha256.len()), ("0.2.0", 64));
        assert_eq!(f.sha256, "ab".repeat(32));
        // Same, older, not finished, and copies we do not manage.
        for t in ["v0.1.0", "v0.0.9"] {
            assert!(get(&release(t, exe, d.clone()), Copy::Installed)
                .unwrap()
                .is_none());
        }
        let mut pre = release("v0.2.0", exe, d.clone());
        pre["prerelease"] = json!(true);
        assert!(get(&pre, Copy::Installed).unwrap().is_none());
        assert!(get(&release("v0.2.0", exe, d.clone()), Copy::Source)
            .unwrap()
            .is_none());
        // No file for this copy, no or a bad checksum, strange versions.
        assert!(get(&release("v0.2.0", exe, d.clone()), Copy::Portable).is_err());
        for bad in [json!(null), json!("md5:00"), json!("sha256:zz")] {
            assert!(get(&release("v0.2.0", exe, bad), Copy::Installed).is_err());
        }
        for t in ["0.2.0", "v1", "v0.2.0-beta", "v0.2/../../x", "v9..1", ""] {
            assert!(
                get(&release(t, exe, d.clone()), Copy::Installed).is_err(),
                "{t}"
            );
        }
    }

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("flux-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("ui/dist")).unwrap();
        std::fs::create_dir_all(d.join("data")).unwrap();
        for (f, t) in [
            ("flux.exe", "old"),
            ("ui/dist/index.html", "old"),
            ("ui/dist/gone.js", "old"),
            ("data/flux.db", "mine"),
            ("notes.txt", "mine"),
            ("portable.txt", "p"),
        ] {
            std::fs::write(d.join(f), t).unwrap();
        }
        d
    }

    #[test]
    fn a_portable_copy_exchanges_its_program_and_keeps_its_data() {
        let d = temp("swap");
        assert_eq!(copy_in(&d), Copy::Portable);
        let read = |f: &str| std::fs::read_to_string(d.join(f)).unwrap_or_default();
        // Not a complete package: nothing changes.
        let bad = crate::ext::crx::tests::zip_of(&[("Flux Browser/flux.exe", b"new")]);
        assert!(swap(&d, &bad).is_err());
        assert_eq!(read("flux.exe"), "old");
        // The program is running (open without the right to delete is the nearest a test gets).
        let zip = crate::ext::crx::tests::zip_of(&[
            ("Flux Browser/flux.exe", b"new"),
            ("Flux Browser/ui/dist/index.html", b"new"),
            ("Flux Browser/data/flux.db", b"theirs"),
            ("Flux Browser/notes.txt", b"theirs"),
        ]);
        swap(&d, &zip).unwrap();
        assert_eq!(
            (read("flux.exe"), read("ui/dist/index.html")),
            ("new".into(), "new".into())
        );
        assert!(!d.join("ui/dist/gone.js").exists());
        assert_eq!(
            (read("data/flux.db"), read("notes.txt")),
            ("mine".into(), "mine".into())
        );
        let left: Vec<_> = std::fs::read_dir(&d)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().ends_with(OLD))
            .collect();
        assert!(left.is_empty(), "{left:?}");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn an_interrupted_exchange_is_repaired_at_the_next_start() {
        let d = temp("cut");
        std::fs::rename(d.join("ui"), d.join(format!("ui.1{OLD}"))).unwrap();
        std::fs::write(d.join(format!("flux.exe.0{OLD}")), "older").unwrap();
        sweep(&d);
        assert!(d.join("ui/dist/gone.js").exists());
        assert_eq!(std::fs::read_to_string(d.join("flux.exe")).unwrap(), "old");
        assert!(!d.join(format!("flux.exe.0{OLD}")).exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_failed_exchange_puts_everything_back() {
        let d = temp("swapback");
        let new = d.join("n");
        std::fs::create_dir_all(new.join("ui/dist")).unwrap();
        std::fs::write(new.join("flux.exe"), "new").unwrap();
        // An open file keeps its folder from being renamed.
        let hold = std::fs::File::open(d.join("ui/dist/index.html")).unwrap();
        assert!(exchange(&d, &new).is_err());
        drop(hold);
        assert_eq!(std::fs::read_to_string(d.join("flux.exe")).unwrap(), "old");
        assert!(d.join("ui/dist/gone.js").exists());
        let _ = std::fs::remove_dir_all(&d);
    }
}
