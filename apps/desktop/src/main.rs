//! Flux core: window + event loop. All logic lives in the modules below.
// No console window in release builds (debug keeps it for logs).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod api;
mod app;
mod assets;
mod automation;
mod brand;
mod browser;
mod cachefree;
mod compare;
mod cookie;
mod crypt;
mod devdock;
mod dns;
mod downloads;
mod ext;
mod fetch;
mod habits;
mod ipc;
mod links;
mod logins;
mod model;
mod net;
mod newtab;
mod notify;
mod pagectl;
mod perf;
mod permissions;
mod platform;
mod procs;
mod shield;
mod signin;
mod single;
mod site;
mod split;
mod store;
mod ua;
mod update;
mod vault;
mod webviews;
mod zoom;

use std::{
    io::Write,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tao::{
    dpi::{PhysicalPosition, PhysicalSize},
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder},
    platform::windows::{WindowBuilderExtWindows, WindowExtWindows},
    window::WindowBuilder,
};

/// Items this browser adds to a page's right-click menu.
#[derive(Clone)]
pub enum PageMenu {
    Open(String),
    OpenPrivate(String),
    /// Beside the page.
    OpenSplit(String),
    /// From an isolated tab: in the main session.
    OpenMain(String),
    Search(String),
    Source,
    Copy(String),
}

const TITLE: &str = "Flux Browser";

static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();

/// Startup timeline: logs milliseconds since process start (RUST_LOG=info shows it in flux.log).
pub fn mark(what: &str) {
    let ms = START.get_or_init(Instant::now).elapsed().as_secs_f64() * 1e3;
    tracing::info!(target: "startup", "{what} at {ms:.1} ms");
    if what == "chrome UI ready" {
        tracing::info!("bench: startup_chrome_ready {ms:.0}");
    }
}

/// How long a busy or locked database is retried before giving up.
const DB_RETRY: Duration = Duration::from_secs(8);
/// How long the engine may take to close when Flux does. The window is hidden then.
const CLOSE: Duration = Duration::from_secs(15);

#[derive(Debug, PartialEq)]
enum DbFault {
    /// The file is damaged or not a database: the only case in which it is moved aside.
    Corrupt,
    /// Someone else holds it for now.
    Busy,
    /// Anything else (disk full, permissions, I/O): leave every file alone.
    Other,
}

fn db_fault(e: &rusqlite::Error) -> DbFault {
    use rusqlite::ErrorCode as C;
    match e.sqlite_error_code() {
        Some(C::DatabaseCorrupt | C::NotADatabase) => DbFault::Corrupt,
        Some(C::DatabaseBusy | C::DatabaseLocked) => DbFault::Busy,
        _ => DbFault::Other,
    }
}

/// Open and load the database. A corrupt one is moved aside (with WAL/SHM) and replaced by a fresh one
/// (third value true). Every other failure leaves the files untouched; the error is text for the user.
fn open_store(
    root: &std::path::Path,
) -> Result<(store::Store, Option<browser::Browser>, bool), String> {
    let db = flux_mcp::db_file(root);
    let name = db
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let try_open = || -> rusqlite::Result<(store::Store, Option<model::State>)> {
        let s = store::Store::open(&db, is_portable_data(root))?;
        let st = s.load()?;
        Ok((s, st))
    };
    let end = Instant::now() + DB_RETRY;
    let e = loop {
        match try_open() {
            Ok((s, st)) => return Ok((s, st.map(browser::Browser::from_state), false)),
            Err(e) if db_fault(&e) == DbFault::Busy && Instant::now() < end => {
                std::thread::sleep(Duration::from_millis(250))
            }
            Err(e) => break e,
        }
    };
    let failed = |what: String| {
        format!(
            "{what}\n\nNothing was deleted. The data is in:\n{}",
            root.display()
        )
    };
    if db_fault(&e) != DbFault::Corrupt {
        return Err(failed(format!(
            "Flux could not open its database and has to close: {e}.\n\nClose other programs that \
             may be using the file, check free disk space and permissions, then start Flux again."
        )));
    }
    let ts = model::now_ms();
    tracing::error!("database unreadable ({e}); moving aside as .corrupt-{ts}");
    let aside = |ext: &str| root.join(format!("{name}.corrupt-{ts}{ext}"));
    let stuck = |r: std::io::Error| {
        failed(format!(
            "Flux's database is damaged and could not be renamed: {r}.\n\nClose other programs \
             that may be using the file, then start Flux again."
        ))
    };
    std::fs::rename(&db, aside("")).map_err(stuck)?;
    for ext in ["-wal", "-shm"] {
        let from = root.join(format!("{name}{ext}"));
        if !from.exists() {
            continue;
        }
        if let Err(r) = std::fs::rename(&from, aside(ext)) {
            // A leftover WAL must not meet a new database. -shm is only an index.
            if ext == "-wal" {
                let _ = std::fs::rename(aside(""), &db);
                return Err(stuck(r));
            }
        }
    }
    let s = store::Store::open(&db, is_portable_data(root))
        .map_err(|e| failed(format!("Flux could not create a new database: {e}.")))?;
    Ok((s, None, true))
}

/// Native message box: release builds have no console and there is no window yet.
fn error_box(text: &str) {
    use windows::{core::HSTRING, Win32::UI::WindowsAndMessaging as wm};
    // SAFETY: both strings are NUL-terminated and outlive this blocking call; no owner window.
    unsafe {
        wm::MessageBoxW(
            None,
            &HSTRING::from(text),
            &HSTRING::from(TITLE),
            wm::MB_OK | wm::MB_ICONERROR | wm::MB_SETFOREGROUND,
        );
    }
}

/// A window that a page asked for instead of a tab (logical px, as the page gave them).
#[derive(Clone, Copy, Debug)]
pub struct Ask {
    pub width: Option<f64>,
    pub height: Option<f64>,
    /// On the screen.
    pub at: Option<(f64, f64)>,
    /// Not a new one: change the window that shows this page. True = and bring it to the front.
    pub change: Option<bool>,
    /// A new one that leaves the keyboard where it is (`focused: false`).
    pub quiet: bool,
    /// No window at all: the side panel of the extension.
    pub panel: Option<Panel>,
}

/// What an extension wants of its side panel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Panel {
    /// Beside the tab in front.
    Tab,
    /// Beside every tab of the account.
    All,
    /// Close the one of the tab in front, not one that belongs to all tabs.
    CloseTab,
    Close,
}

impl Ask {
    /// About a window that is there: nothing new opens, so it does not count against the limit.
    pub fn changes(a: &Option<Self>) -> bool {
        a.is_some_and(|a| {
            a.change.is_some() || matches!(a.panel, Some(Panel::Close | Panel::CloseTab))
        })
    }

    /// `None`: no size, so a tab will do.
    pub fn of(f: &wry::NewWindowFeatures) -> Option<Self> {
        let s = f.size?;
        Some(Self {
            width: Some(s.width),
            height: Some(s.height),
            at: f.position.map(|p| (p.x, p.y)),
            change: None,
            quiet: false,
            panel: None,
        })
    }
}

/// Events handed from webview callbacks (UI thread, but outside the loop) back into the loop.
pub enum Ev {
    /// What is due by the clock. Sent, not done where the clock is read: see the event loop below.
    Clock {
        tick: bool,
    },
    /// A page could not be made where it was asked for (`Views::may_build`): now it can.
    Build,
    /// A web address that another program wants opened (links.rs).
    OpenLink(String),
    Ipc(String),
    Title(String, String),
    Load(String, bool, String),
    /// DOMContentLoaded: the page is usable; the spinner stops here, not at the later full `load`.
    Ready(String),
    Url(String, String),
    Nav(String, bool, bool),
    Favicon(String, Option<String>),
    Crashed(String),
    /// Tab: its site may show notifications.
    Notifies(String, bool),
    /// Something new arrived in this tab.
    News(String),
    /// The page of this tab got the keyboard: in a split the user clicked another tile.
    PageFocus(String, platform::Press),
    /// The main document of a tab failed to load, or a new navigation cleared that.
    LoadError(String, Option<model::LoadError>),
    /// The network blocks the host of this address, which just failed to load in this tab.
    NetworkBlocked(String, String),
    /// A navigation began in this tab. What it shows stays until the new document arrives.
    LoadStart(String),
    /// `window.close()` in a page, or an extension closing the tab.
    CloseTab(String),
    /// Page notifications shown as Windows toasts (notify.rs), by toast number.
    NotificationClicked(u32),
    NotificationClosed(u32),
    /// A DevTools window appeared (true) or is gone (devdock.rs).
    Devtools(isize, bool),
    /// A window that was taken for DevTools before it had a name still has none: give it back.
    DevtoolsUnnamed(isize),
    /// The open permission questions changed (permissions.rs).
    PermissionAsks,
    /// Picture of a tab for its hover card.
    Shot(String, Option<Vec<u8>>),
    /// Site permissions read from the profiles; `None` = something changed, read them again.
    Permissions(Option<Vec<permissions::Item>>),
    /// Stored answers of a site that is being cleared.
    ForgetAnswers(Vec<permissions::Item>),
    /// Tab, address, and the size when it asked for a window of its own.
    NewWindow(String, String, Option<Ask>),
    /// A password was checked, or made into a hash (app/profilecmd.rs).
    Password(Box<app::profilecmd::Checked>),
    /// The folder of the secret profile is encrypted, or deleted.
    Vault(app::profilecmd::VaultDone),
    /// An extension opened one of its own pages (welcome, setup): tab it came from, address.
    ExtPage(String, String, Option<Ask>),
    /// Tab, address.
    BlockedNav(String, String),
    /// A tab with an agent at work was kept from going there.
    Kept(String, String),
    Shortcut(&'static str),
    Toast(&'static str, String),
    /// Picture of the page behind a menu or message.
    Behind(String, Option<Vec<u8>>),
    Auto(Box<automation::Req>),
    /// The chrome view's process died. `true` = the whole browser process: every view is gone.
    ChromeCrashed(bool),
    /// Tab audio changed: (tab, playing, muted).
    Audio(String, bool, bool),
    /// The page entered or left element fullscreen (a video).
    PageFull(String, bool),
    /// Find in page: (tab, active match index from WebView2, match count).
    Found(String, i32, i32),
    /// Our own items of the page context menu.
    /// The tab, and what the user chose in its right-click menu.
    PageMenu(String, PageMenu),
    /// The downloads list changed.
    Downloads,
    /// Profile ids the startup background sweep removed.
    Swept(Vec<String>),
    /// The present version of Firefox (`ua::fetch_firefox`).
    UaFirefox(u32),
    /// CDP event from a page view: (tab id, iframe session or "", method, params json).
    Cdp(String, String, String, String),
    /// Completion of an async CDP call (continuation id, result json or error).
    CdpDone(u64, Result<String, String>),
    /// The browser may send the next small picture of a recorded tab (app/momentcmd.rs): tab, session number.
    CastNext(String, i64),
    /// A message for the UI that was made on another thread.
    Say(serde_json::Value),
    /// A `delay` rule elapsed: continue the paused Fetch request (tab id, request id).
    FetchGo(String, String),
    /// A request an agent stopped has waited long enough (tab id, request id).
    HeldLate,
    /// Shields: blocked request, rewrite, list update (docs/PRIVACY.md).
    Shield(shield::ShieldEv),
    /// Cache dir scan finished: (size MB, size before a trim when this scan follows one).
    CacheSize(f64, Option<f64>),
    /// Memory saver (docs/MEMORY.md): snapshot script answered (tab, json), thumbnail captured (tab, data URL),
    /// download started/ended (tab, +1/-1), native process sample, WebView2 process -> tab map.
    Snap(String, String),
    /// The engine did not pause this tab.
    PauseRefused(String),
    /// The page of this tab records the screen (the user may still say no).
    Records(String),
    /// Another program fills the screen (app/aside.rs): time to look whether it still does.
    AsideLook,
    /// Asked before a pause (`App::ask_call`): no call runs in this tab.
    NoCall(String, bool),
    /// Picture (JPEG) of a tab about to sleep; None = there is none. Never on disk: the tab may be private.
    Thumb(String, Option<Vec<u8>>),
    Download(String, i32),
    /// Download finished: Ok(saved file name) or Err(reason). Shown as a toast.
    DownloadDone(Result<String, String>),
    /// A tab tried to download a Web Store .crx: install it ourselves (extension id).
    ExtStore(String),
    Sample(Box<procs::Sample>),
    ProcMap(Vec<procs::ProcInfo>),
    /// Flux's own update (update.rs).
    Update(update::Step),
    /// Chrome extensions: background installs, profile syncs, popup view (docs/EXTENSIONS.md).
    Ext(ext::ExtEv),
}

const MAX_LOG_BYTES: u64 = 5 * 1024 * 1024;

fn should_rotate(len: u64) -> bool {
    len > MAX_LOG_BYTES
}

/// flux.log, moved to flux.1.log whenever it would pass the limit (at startup and while running).
struct LogFile {
    dir: std::path::PathBuf,
    file: Option<std::fs::File>,
    len: u64,
}

impl LogFile {
    fn open(dir: std::path::PathBuf) -> Self {
        let mut l = Self {
            dir,
            file: None,
            len: 0,
        };
        l.reopen();
        if should_rotate(l.len) {
            l.rotate();
        }
        l
    }

    fn reopen(&mut self) {
        self.file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.dir.join("flux.log"))
            .ok();
        self.len = self
            .file
            .as_ref()
            .and_then(|f| f.metadata().ok())
            .map_or(0, |m| m.len());
    }

    fn rotate(&mut self) {
        self.file = None; // close before renaming
                          // rename overwrites an old flux.1.log on Windows.
        let _ = std::fs::rename(self.dir.join("flux.log"), self.dir.join("flux.1.log"));
        self.reopen();
        self.len = 0; // if the rename failed, try again only after another MAX_LOG_BYTES
    }

    fn write(&mut self, b: &[u8]) {
        if self.len > 0 && should_rotate(self.len + b.len() as u64) {
            self.rotate();
        }
        if let Some(f) = self.file.as_mut() {
            let _ = f.write_all(b);
            self.len += b.len() as u64;
        }
    }
}

struct Tee(Arc<Mutex<LogFile>>);
impl Write for Tee {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        let _ = std::io::stderr().write_all(b);
        // A panic while writing must not silence the log: the panic hook writes here too.
        self.0.lock().unwrap_or_else(|e| e.into_inner()).write(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn init_logging(root: &std::path::Path) {
    let dir = root.join("logs");
    let _ = std::fs::create_dir_all(&dir);
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let t = std::thread::current();
        let loc = info
            .location()
            .map(|l| format!("{}:{}", l.file(), l.line()))
            .unwrap_or_default();
        let msg = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_default();
        tracing::error!(
            "panic in thread '{}' at {loc}: {msg}",
            t.name().unwrap_or("?")
        );
        prev(info);
    }));
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| "info,wry=warn".into());
    let log = Arc::new(Mutex::new(LogFile::open(dir)));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_ansi(false)
        .with_writer(move || Tee(log.clone()))
        .init();
}

fn default_root() -> std::path::PathBuf {
    portable_root().unwrap_or_else(|| {
        flux_mcp::user_root(&dirs::data_local_dir().unwrap_or_else(std::env::temp_dir))
    })
}

/// The data folder beside a portable copy (docs/RELEASE.md).
pub(crate) fn portable_root() -> Option<std::path::PathBuf> {
    flux_mcp::portable_root(std::env::current_exe().ok()?.parent()?)
}

/// `FLUX_AUTOMATION=1` turns agent control on, but only in a profile of its own (tests, an agent's own
/// browser). In the user's normal profile nothing but the switch in Settings does.
pub(crate) fn agent_profile(root: &std::path::Path) -> bool {
    std::env::var("FLUX_AUTOMATION").as_deref() == Ok("1") && !is_default_root(root)
}

/// `FLUX_DEBUG_PORT=1` opens the debugging port in such a profile for one run. It is never saved (OD-022).
pub(crate) fn agent_debug_port(root: &std::path::Path) -> bool {
    agent_profile(root) && std::env::var("FLUX_DEBUG_PORT").as_deref() == Ok("1")
}

fn is_data_beside_portable(root: &std::path::Path) -> bool {
    root.file_name()
        .is_some_and(|n| n.eq_ignore_ascii_case("data"))
        && root
            .parent()
            .is_some_and(|p| flux_mcp::portable_root(p).is_some())
}

/// Data that may travel to another computer: its database is not tied to this Windows account.
fn is_portable_data(root: &std::path::Path) -> bool {
    portable_root().is_some() || is_data_beside_portable(root)
}

fn is_default_root(root: &std::path::Path) -> bool {
    let real = |p: &std::path::Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    // The data folder of any portable copy, not only of this one.
    if is_data_beside_portable(root) {
        return true;
    }
    // The folder of the installed copy is never a test profile.
    let local = dirs::data_local_dir().unwrap_or_else(std::env::temp_dir);
    std::iter::once(flux_mcp::user_root(&local))
        .chain(portable_root())
        .any(|p| real(root) == real(&p))
}

fn main() {
    // The MCP server for AI agents is this same program, talking over stdio (docs/MCP.md).
    if std::env::args_os().nth(1).is_some_and(|a| a == "--mcp") {
        return flux_mcp::run();
    }
    START.get_or_init(Instant::now);
    // FLUX_DATA_DIR relocates everything (WebView2 profiles, sqlite, logs, screenshots).
    let root = match std::env::var_os("FLUX_DATA_DIR") {
        Some(d) => d.into(),
        None => default_root(),
    };
    // Before anything writes to the data root (the log included).
    let quiet = headless_asked();
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    let link = links::asked(&args);
    let guarded = match single::acquire(&root, quiet, link.as_deref()) {
        single::Start::AlreadyRunning => return,
        single::Start::Run { guarded } => guarded,
    };
    init_logging(&root);
    update::wait_for_setup();
    if is_default_root(&root) {
        // WebView2 reads extra engine switches from here, and one of them opens an unprotected debugging port
        // on every page and session. Never in the user's own profile.
        // SAFETY: always sound on Windows, where the system guards the environment.
        unsafe { std::env::remove_var("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS") };
    }
    if guarded {
        procs::end_left(&root, Duration::from_secs(8));
    } else {
        tracing::warn!("another instance may still be using this data folder; starting anyway");
    }
    notify::set_app_id();
    assets::set_background_file(root.join("background"));
    if let Err(e) = run(root, link) {
        tracing::error!("fatal: {e}");
        std::process::exit(1);
    }
}

/// `flux.exe --headless`: no window on screen, for agents (docs/MCP.md).
fn headless_asked() -> bool {
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    if links::is_link_start(&args) {
        return false;
    }
    std::env::args_os().skip(1).any(|a| a == "--headless")
        || std::env::var("FLUX_HEADLESS").as_deref() == Ok("1")
}

/// Tabs of one website in one process for this run? It is decided here, as the engine takes it only at its start.
fn share_process(b: &browser::Browser) -> bool {
    let s = &b.settings.memory_saver;
    if s.share_process || !s.share_auto || s.timers().is_none() {
        return s.share_process;
    }
    let (total, free) = procs::memory();
    let yes = perf::worth_sharing(&b.tabs_in_use(), total, free);
    tracing::info!("tabs of one website share a process: {yes}");
    yes
}

fn run(root: std::path::PathBuf, link: Option<String>) -> Result<(), Box<dyn std::error::Error>> {
    let data_dir = root.join("WebView2");
    std::fs::create_dir_all(&data_dir)?;
    let (mut store, browser, recovered) = open_store(&root).inspect_err(|m| error_box(m))?;
    let key_lost = store.set_aside.take().is_some();
    mark("state loaded");
    let mut browser = browser.unwrap_or_default();
    browser.settings.migrate();
    // The files that were open the last time.
    for t in &browser.tabs {
        crate::links::open_file(&t.url);
    }
    if agent_profile(&root) {
        browser.settings.developer_mode = true;
        browser.settings.developer = model::DeveloperSettings::all();
        // The rules of the user, for tests: no agent can set them, and here nobody clicks in Settings.
        if let Ok(j) = std::env::var("FLUX_AGENT_RULES") {
            browser.settings.agent_rules = serde_json::from_str(&j)?;
        }
    }
    // Unpacked and coloured beside the rest: the window needs it a little later.
    let colour = browser.settings.colour().to_string();
    let icon = std::thread::spawn(move || brand::window(&colour));
    let rect: Option<store::WindowRect> = store
        .kv_get("window")
        .ok()
        .flatten()
        .and_then(|j| serde_json::from_str(&j).ok());

    // Browser arguments are environment-wide: set before the first WebView exists.
    shield::init_args(&browser.settings.privacy);
    webviews::SHARE_PROCESS.store(
        share_process(&browser),
        std::sync::atomic::Ordering::Relaxed,
    );
    webviews::MOTION.store(
        browser.settings.interface.motion == "always",
        std::sync::atomic::Ordering::Relaxed,
    );
    webviews::KEEP_PAGE.store(
        browser.settings.memory_saver.keep_page,
        std::sync::atomic::Ordering::Relaxed,
    );
    // Beside the building of the window; finished before the first WebView (below).
    let dns = {
        let (dir, server) = (data_dir.clone(), browser.settings.dns_server.clone());
        std::thread::spawn(move || {
            if !dns::apply(&dir, server.as_deref()) {
                dns::NOT_APPLIED.store(server.is_some(), std::sync::atomic::Ordering::Relaxed);
            }
        })
    };
    let el = EventLoopBuilder::<Ev>::with_user_event().build();
    let proxy = el.create_proxy();
    let mut wb = WindowBuilder::new()
        .with_title(TITLE)
        .with_decorations(false)
        .with_undecorated_shadow(true)
        .with_window_icon(icon.join().ok().flatten())
        .with_visible(false) // shown below, once it has its theme and glass
        .with_transparent(true)
        .with_inner_size(PhysicalSize::new(1280u32, 800u32));
    if let Some(r) = rect.filter(|r| r.w >= 400 && r.h >= 300) {
        wb = wb
            .with_inner_size(PhysicalSize::new(r.w, r.h))
            .with_maximized(r.maximized);
        // Only restore the position if it is still on a connected monitor.
        let on_screen = el.available_monitors().any(|m| {
            let (p, s) = (m.position(), m.size());
            r.x >= p.x - 8
                && r.y >= p.y - 8
                && r.x < p.x + s.width as i32 - 100
                && r.y < p.y + s.height as i32 - 100
        });
        if on_screen {
            wb = wb.with_position(PhysicalPosition::new(r.x, r.y));
        }
    }
    // Without a window on screen, for agents. Never unless agent control is on: nobody could close it.
    let headless = headless_asked() && browser.settings.effective().agent_control;
    if headless {
        use tao::platform::windows::WindowBuilderExtWindows;
        wb = wb
            .with_maximized(false)
            .with_skip_taskbar(true)
            .with_focused(false)
            // Showing it later would take the keyboard from the user.
            .with_visible(true);
    }
    let win = wb.build(&el)?;
    if headless {
        // Not through the builder: it ignores a place that is on no monitor.
        win.set_outer_position(PhysicalPosition::new(app::OFF_SCREEN, app::OFF_SCREEN));
    }
    let glass = app::window_look(&win, &browser.settings);
    if !headless {
        win.set_visible(true);
    }
    mark("window shown");
    let hwnd = win.hwnd();
    // Before it can be found.
    links::listen(hwnd, el.create_proxy());
    single::mark_window(&root, hwnd);
    platform::install_edge_resize(win.hwnd());
    if let Some(h) = rect.filter(|r| !r.maximized && !headless).map(|r| r.h) {
        // The edge above takes the frame's top pixel into the page area: without this the window grows with every start.
        let got = win.inner_size();
        if got.height > h && got.height < h + 8 {
            win.set_inner_size(PhysicalSize::new(got.width, h));
        }
    }
    if dns.join().is_err() {
        let chosen = browser.settings.dns_server.is_some();
        dns::NOT_APPLIED.store(chosen, std::sync::atomic::Ordering::Relaxed);
    }
    let mut app = app::App::new(win, glass, proxy, store, browser, data_dir)?;
    if key_lost {
        app.startup_toast = Some(
            "Your saved data belongs to another Windows user or computer and could not be decrypted, so Flux started fresh. The old database was kept beside the new one, with .locked in its name."
                .into(),
        );
    }
    if recovered {
        app.startup_toast = Some(
            "Your saved tabs could not be read, so Flux started fresh. The old database was kept beside the new one, with .corrupt in its name."
                .into(),
        );
    }
    if headless {
        app.go_headless();
    } else if headless_asked() {
        app.startup_toast = Some(
            "Flux runs without a window only for agents. Turn on Developer Mode and AI Agent Control first."
                .into(),
        );
    }
    app.sync_agents();
    app.brand_files(Duration::from_secs(8));
    mark("app ready, event loop starting");

    let tick = Duration::from_secs(5);
    let mut next = Instant::now() + tick;
    if let Some(u) = link {
        app.open_link(&u);
    }
    app.views_wait();
    let clock = el.create_proxy();
    let mut asked = false;
    let mut app = Some(app);
    el.run(move |event, target, flow| {
        let Some(a) = app.as_mut() else {
            *flow = ControlFlow::Exit;
            return;
        };
        *flow = ControlFlow::WaitUntil(a.flush_due().map_or(next, |d| d.min(next)));
        match event {
            // A small window of an extension: only closing it matters here.
            Event::WindowEvent {
                window_id, event, ..
            } if window_id != a.window().id() => {
                if matches!(event, WindowEvent::CloseRequested) {
                    a.ext_window_closed(window_id);
                }
            }
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => a.quit = true,
            Event::WindowEvent {
                event: WindowEvent::ThemeChanged(_),
                ..
            } => a.apply_look(),
            Event::WindowEvent {
                event: WindowEvent::Focused(f),
                ..
            } => {
                a.focus_changed(f);
                if f && single::asked_to_show(a.window()) {
                    a.user_opened();
                }
            }
            // No view may be built here: while WebView2 is waited for, a timer would call this handler from within itself, and
            // Tao ends the program. In the two events below that cannot happen.
            Event::MainEventsCleared => {
                if a.quit {
                    let t = Instant::now();
                    single::unmark_window(&root, hwnd);
                    // On a busy computer the engine answers late, or never. This thread waits for it at every step.
                    let limit = procs::limit_engine(CLOSE);
                    a.shutdown();
                    let closed = t.elapsed();
                    // Close every WebView and wait for the WebView2 browser process(es) to exit, so a quick
                    // relaunch does not attach to a half-dead browser holding the user-data-dir.
                    let pids = a.browser_pids();
                    let (update, relaunch) = (a.update.pending(), a.update.relaunch);
                    let seal = a.last_seal();
                    drop(app.take());
                    // A little longer than the limit: told to end, they need a moment. A new Flux waits longer (single.rs).
                    let rest = (CLOSE + Duration::from_secs(3)).saturating_sub(t.elapsed());
                    let left = platform::wait_exit(&pids, rest);
                    drop(limit);
                    tracing::info!(
                        "shutdown took {:?}, pages closed after {closed:?} ({left} browser process(es) still alive)",
                        t.elapsed()
                    );
                    if left > 0 {
                        procs::note_left(&root, &pids);
                    }
                    if let Some(s) = seal {
                        s.run();
                    }
                    if let Some(u) = update {
                        update::apply(&root, u);
                    } else if relaunch {
                        let start = std::env::current_exe()
                            .and_then(|p| std::process::Command::new(p).spawn());
                        if let Err(e) = start {
                            tracing::error!("could not start again: {e}");
                        }
                    }
                    *flow = ControlFlow::Exit;
                } else {
                    *flow = ControlFlow::WaitUntil(a.flush_due().map_or(next, |d| d.min(next)));
                }
            }
            Event::WindowEvent {
                event: WindowEvent::Resized(_),
                ..
            } => a.resized(),
            Event::WindowEvent {
                event: WindowEvent::Moved(_),
                ..
            } => a.moved(),
            Event::UserEvent(ev) => {
                asked &= !matches!(ev, Ev::Clock { .. });
                a.event_may_build(ev);
                a.ext_windows_open(target);
            }
            // This can come in the middle of a message that another thread sent to the window and waits for. When that is the
            // engine, a page made in here is never finished, and Flux waited for it forever. So only ask here.
            Event::NewEvents(_) => {
                let now = Instant::now();
                let tick_due = now >= next;
                if !asked && (tick_due || a.flush_due().is_some_and(|d| now >= d)) {
                    if tick_due {
                        next = now + tick;
                    }
                    asked = clock.send_event(Ev::Clock { tick: tick_due }).is_ok();
                }
            }
            _ => {}
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_of_a_portable_copy_is_never_an_agent_profile() {
        let d = std::env::temp_dir().join(format!("flux-pguard-{}", std::process::id()));
        std::fs::create_dir_all(d.join("data")).unwrap();
        assert!(!is_default_root(&d.join("data")));
        std::fs::write(d.join("portable.txt"), "").unwrap();
        assert!(is_default_root(&d.join("data")));
        assert!(is_default_root(&d.join("x/../DATA")));
        assert!(!is_default_root(&d));
        let _ = std::fs::remove_dir_all(&d);
    }

    fn temp_root(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("flux-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn corrupt_copies(root: &std::path::Path) -> usize {
        std::fs::read_dir(root)
            .unwrap()
            .filter(|e| {
                let n = e.as_ref().unwrap().file_name();
                n.to_string_lossy().contains(".corrupt-")
            })
            .count()
    }

    #[test]
    fn rotates_only_above_limit() {
        assert!(!should_rotate(MAX_LOG_BYTES));
        assert!(should_rotate(MAX_LOG_BYTES + 1));
    }

    #[test]
    fn log_rotates_while_running() {
        let dir = temp_root("log");
        let mut l = LogFile::open(dir.clone());
        let chunk = vec![b'a'; MAX_LOG_BYTES as usize];
        l.write(&chunk);
        assert!(!dir.join("flux.1.log").exists());
        l.write(b"next\n");
        let len = |n: &str| std::fs::metadata(dir.join(n)).unwrap().len();
        assert_eq!(len("flux.1.log"), MAX_LOG_BYTES);
        assert_eq!(len("flux.log"), 5);
        drop(l);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn only_corruption_and_locks_are_classified_as_such() {
        let fault = |code| {
            db_fault(&rusqlite::Error::SqliteFailure(
                rusqlite::ffi::Error::new(code),
                None,
            ))
        };
        use rusqlite::ffi::*;
        assert_eq!(fault(SQLITE_CORRUPT), DbFault::Corrupt);
        assert_eq!(fault(SQLITE_NOTADB), DbFault::Corrupt);
        assert_eq!(fault(SQLITE_BUSY), DbFault::Busy);
        assert_eq!(fault(SQLITE_LOCKED), DbFault::Busy);
        for code in [SQLITE_FULL, SQLITE_IOERR, SQLITE_CANTOPEN, SQLITE_READONLY] {
            assert_eq!(fault(code), DbFault::Other);
        }
        assert_eq!(db_fault(&rusqlite::Error::InvalidQuery), DbFault::Other);
    }

    #[test]
    fn corrupt_database_is_moved_aside() {
        let root = temp_root("corrupt");
        std::fs::write(root.join("flux.db"), vec![b'x'; 4096]).unwrap();
        let (s, b, recovered) = open_store(&root).unwrap();
        assert!(recovered && b.is_none());
        assert!(corrupt_copies(&root) >= 1);
        drop(s);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn unopenable_database_is_left_alone() {
        let root = temp_root("unopenable");
        std::fs::create_dir(root.join("flux.db")).unwrap();
        let msg = open_store(&root).err().unwrap();
        assert!(msg.contains("Nothing was deleted"), "{msg}");
        assert!(root.join("flux.db").is_dir());
        assert_eq!(corrupt_copies(&root), 0);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn locked_database_is_waited_for_not_replaced() {
        let root = temp_root("locked");
        let mut s = store::Store::open(&root.join("flux.db"), false).unwrap();
        s.save(&browser::Browser::default().state(model::Metrics::default()))
            .unwrap();
        drop(s);
        let lock = rusqlite::Connection::open(root.join("flux.db")).unwrap();
        lock.execute_batch("PRAGMA locking_mode=EXCLUSIVE; BEGIN EXCLUSIVE; COMMIT;")
            .unwrap();
        let holder = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(700));
            drop(lock);
        });
        let (s, b, recovered) = open_store(&root).unwrap();
        assert!(!recovered && b.is_some());
        assert_eq!(corrupt_copies(&root), 0);
        holder.join().unwrap();
        drop(s);
        let _ = std::fs::remove_dir_all(root);
    }
}
