//! Owns all wry WebViews: the chrome view and one page view per live tab (keyed by tab id).
//! Views are created lazily on activation and destroyed on suspend/close; `sync` reconciles them
//! against `Browser` state (tab.state.is_live()).
use crate::{
    assets,
    browser::{is_chrome_page, Browser},
    ipc::{self, Hole},
    model::{valid_proxy, DeveloperSettings, Session},
    platform, split, Ev,
};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};
use tao::{event_loop::EventLoopProxy, window::Window};
use wry::{
    dpi::{LogicalPosition, LogicalSize},
    NewWindowResponse, Rect, WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    pub top: f64,
    pub left: f64,
    pub right: f64,
    pub bottom: f64,
}

impl Layout {
    /// Page area inside a window of logical size (w, h).
    pub fn page_rect(&self, w: f64, h: f64) -> Rect {
        Rect {
            position: LogicalPosition::new(self.left, self.top).into(),
            size: LogicalSize::new(
                (w - self.left - self.right).max(1.0),
                (h - self.top - self.bottom).max(1.0),
            )
            .into(),
        }
    }
}

/// Window-relative logical rectangles -> page-relative physical ones. Outward rounding would show a line of
/// chrome background around a popup, so edges round to the nearest pixel like the page itself does.
fn px_holes(holes: &[Hole], l: &Layout, scale: f64) -> Vec<[i32; 5]> {
    let px = |v: f64| (v * scale).round() as i32;
    let (left, top) = (px(l.left), px(l.top));
    holes
        .iter()
        .map(|h| {
            let (x, y) = (px(h.x), px(h.y));
            [
                x - left,
                y - top,
                px(h.x + h.w) - x,
                px(h.y + h.h) - y,
                px(h.r),
            ]
        })
        .collect()
}

/// `holes` for a view at `at` (x, y, w, h).
fn holes_at(holes: &[Hole], at: [f64; 4], scale: f64) -> Vec<[i32; 5]> {
    let l = Layout {
        top: at[1],
        left: at[0],
        right: 0.0,
        bottom: 0.0,
    };
    px_holes(holes, &l, scale)
}

struct Entry {
    view: WebView,
    profile: String,
    visible: bool,
    /// Layout the view was last sized to; identical bounds are not re-applied (each put_Bounds repaints the page).
    at: Option<(Layout, (f64, f64))>,
    /// Holes currently cut into the view's window (physical px, page-relative).
    holes: Vec<[i32; 5]>,
    /// An agent works in it: takes no input from the user.
    locked: bool,
    /// CDP event receivers (must live as long as the view).
    _cdp: Vec<
        webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2DevToolsProtocolEventReceiver,
    >,
}

/// Corner radius of a side panel (logical px).
const PANEL_ROUND: f64 = 6.0;

/// The side panel of an extension (`app/extpanel.rs`).
pub struct ExtPanel {
    pub n: u64,
    pub ext_id: String,
    pub session: String,
    pub profile: String,
    pub env: Env,
    /// `None`: beside every tab of the account.
    pub tab: Option<String>,
    pub url: String,
    /// It gets the keyboard as soon as it is on screen, but not later than this.
    pub focus: Option<std::time::Instant>,
    /// It has the keyboard now.
    pub has_keys: std::rc::Rc<std::cell::Cell<bool>>,
    pub view: WebView,
    /// Where it is on screen, and what is cut out of it.
    pub at: Option<([f64; 4], Vec<[i32; 5]>)>,
}

pub struct Views {
    ctx: WebContext,
    /// One WebContext (= own user data dir + own WebView2 environment) per distinct `Env`.
    pctx: HashMap<Env, WebContext>,
    /// Global proxy of the default environment; fixed at startup (changing it needs a restart).
    global_proxy: Option<String>,
    /// The DNS server of all pages, as read at startup.
    global_dns: Option<String>,
    /// A global proxy was configured but is invalid: unproxied sessions must not run (fail closed).
    global_bad: bool,
    map: HashMap<String, Entry>,
    proxy: EventLoopProxy<Ev>,
    pub layout: Layout,
    /// Off while a message of Windows is handled: the engine may have sent it and wait for it, and
    /// then a page made inside it is never finished (main.rs).
    pub may_build: bool,
    /// Empty tabs that an extension opened: it can only work in a tab that has a page (the chrome draws the others).
    pub real: std::collections::HashSet<String>,
    /// Legacy `overlay` command: hides the active page view.
    pub overlay: bool,
    /// The tab in front, the split it is in, and which of the visible tabs are drawn by the chrome.
    front: Option<String>,
    split: Option<split::Split>,
    no_page: Vec<String>,
    /// The tab whose page was given the keyboard last.
    keys: Option<String>,
    /// The folder of the secret profile is being decrypted: no page of it is made before it is there.
    pub opening: bool,
    /// Pages stay hidden until the interface has said where they go: no bare page in an empty window at the start.
    pub held: bool,
    /// Where the chrome draws over the page (menus, panels, toasts): cut out of the page window, so the page
    /// stays visible and running around them.
    pub holes: Vec<Hole>,
    /// The active page shows a fullscreen element (video): it covers the whole window.
    pub page_full: bool,
    /// Physical px per logical px of the window.
    pub scale: f64,
    pub size: (f64, f64),
    /// DevTools of the tabs, and where the UI has room for them (x, y, w, h in logical px).
    pub docks: Vec<crate::devdock::DevWin>,
    pub dock_area: Option<[f64; 4]>,
    dock_tab: Option<String>,
    /// Side panels of extensions, the one that belongs beside the tab in front, and where the UI has room for it.
    pub panels: Vec<ExtPanel>,
    pub panel_on: Option<u64>,
    pub panel_area: Option<[f64; 4]>,
    pub data_dir: PathBuf,
    /// `--disk-cache-size` in MB (fixed at startup).
    cache_mb: u32,
    /// Debugging port of the default environment in this run (OD-022); fixed at startup.
    pub debug_port: Option<u16>,
    /// While the port is open the chrome lives in an environment of its own: a program on the port must never
    /// reach the one view that has IPC.
    chrome_ctx: Option<WebContext>,
}

/// The first free port from 9222 (what Playwright and Puppeteer examples use) on this computer.
fn free_debug_port() -> Option<u16> {
    (9222..=9231).find(|p| std::net::TcpListener::bind(("127.0.0.1", *p)).is_ok())
}

/// Opaque chrome background without glass (`--bg` in ui/src/app.css). `shade`: Settings.dark_shade.
pub fn bg(dark: bool, shade: &str) -> (u8, u8, u8, u8) {
    match shade {
        _ if !dark => (0xe9, 0xe9, 0xed, 0xFF),
        "grey" => (0x1a, 0x1b, 0x1f, 0xFF),
        "black" => (0, 0, 0, 0xFF),
        _ => (0x0b, 0x0c, 0x0e, 0xFF),
    }
}

/// Pages may load http(s), about:blank and a file the user opened with Flux. The chrome host (flux.ui) is never a page.
pub fn allowed_nav(url: &str) -> bool {
    let u = url.to_ascii_lowercase();
    if let Some(page) = u.strip_prefix("view-source:") {
        // Set by `App::view_source` only; Chromium refuses it from pages.
        return page.starts_with("http") && allowed_nav(page);
    }
    let web = u
        .strip_prefix("http://")
        .or_else(|| u.strip_prefix("https://"));
    if let Some(id) = u.strip_prefix("chrome-extension://") {
        // Extension pages (options) open as tabs; Chromium itself refuses web-initiated navigations.
        return id.split('/').next().is_some_and(crate::ext::crx::valid_id)
            && !u.contains(['\\', '@']);
    }
    match web {
        Some(rest) => {
            let auth = rest.split(['/', '?', '#']).next().unwrap_or("");
            let host = auth.rsplit('@').next().unwrap_or("");
            let host = host.rsplit_once(':').map_or(host, |(h, _)| h);
            host.trim_end_matches('.') != "flux.ui"
        }
        None => {
            u == "about:blank"
                || u.starts_with("blob:")
                || u.starts_with("file:") && crate::links::is_open_file(url)
                // The built-in new-tab page only (see newtab.rs); other data: URLs stay blocked.
                || crate::newtab::is_start_page(url)
        }
    }
}

/// `MemorySaverSettings::share_process`, set once before any view exists. Tabs of different sessions never share a
/// process: each session is a profile of its own.
pub static SHARE_PROCESS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// `motion` "always" in Settings: websites are told that animations are welcome, whatever Windows says. Read at the start.
pub static MOTION: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// `MemorySaverSettings::keep_page`, likewise.
pub static KEEP_PAGE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// WebView2 browser args. Same string for every view of one environment (WebView2 requires it).
/// `<-loopback>` makes 127.0.0.1/localhost go through the proxy too (Chromium bypasses it by default).
/// `port`: only ever given for page views of the default environment (`page_args`).
fn browser_args(proxy: Option<&str>, cache_mb: u32, port: Option<u16>) -> String {
    // Chromium background services a browser does not need (sync, translate, default-app install,
    // usage metrics, optimization-hint and cast discovery). Component updates are deliberately left on.
    // SmartScreen is off, as in Wry's own arguments: task SEC-01 decides on it.
    let mut a = String::from(
        "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,Translate,OptimizationHints,MediaRouter \
         --disable-sync --disable-translate --disable-default-apps --metrics-recording-only",
    );
    // Chromium evicts old entries (LRU) once the cache folder reaches this size.
    a.push_str(&format!(
        " --disk-cache-size={}",
        cache_mb as u64 * 1024 * 1024
    ));
    // Privacy switches that only exist as browser arguments (docs/PRIVACY.md); fixed at startup.
    let extra = crate::shield::extra_args();
    if !extra.is_empty() {
        a.push(' ');
        a.push_str(extra);
    }
    if SHARE_PROCESS.load(std::sync::atomic::Ordering::Relaxed) {
        a.push_str(" --process-per-site");
    }
    if MOTION.load(std::sync::atomic::Ordering::Relaxed) {
        a.push_str(" --force-prefers-no-reduced-motion");
    }
    // WebView2 leaves this cache off. One page per tab: the engine's six cost 300 MB in a tab that is used much
    // (measured, docs/PERFORMANCE.md). Another `--enable-features` anywhere would replace this one.
    if KEEP_PAGE.load(std::sync::atomic::Ordering::Relaxed) {
        a.push_str(" --enable-features=BackForwardCache,BackForwardCacheSize:cache_size/1");
    }
    // Callers validate first (fail closed); an invalid value is never turned into args.
    if let Some(p) = proxy.filter(|p| valid_proxy(p).is_ok()) {
        a.push_str(&format!(
            " --proxy-server={p} --proxy-bypass-list=<-loopback>"
        ));
    }
    // Never add --remote-allow-origins: without it Chromium refuses connections made by web pages.
    if let Some(p) = port {
        a.push_str(&format!(
            " --remote-debugging-port={p} --remote-debugging-address=127.0.0.1"
        ));
    }
    a
}

/// What makes a session need a WebView2 environment (browser process and data folder) of its own.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Env {
    pub proxy: Option<String>,
    pub dns: Option<String>,
    /// Session id of the secret profile: its pages share no browser process with any other, the debugging port
    /// never reaches them, and locking it gives its memory back.
    pub own: Option<String>,
}

impl Env {
    /// As saved with the session.
    pub fn saved(s: &Session) -> Self {
        Self {
            proxy: s.proxy.clone(),
            dns: s.dns_server.clone(),
            own: s.secret().map(|_| s.id.clone()),
        }
    }

    /// As used now: each part counts while its Developer Mode switch is on.
    pub fn of(s: &Session, d: &DeveloperSettings) -> Self {
        Self {
            proxy: s.proxy.clone().filter(|_| d.isolated_accounts),
            dns: s.dns_server.clone().filter(|_| d.per_tab_dns),
            own: s.secret().map(|_| s.id.clone()),
        }
    }

    /// Folder of its data under the data dir; empty = the default environment.
    pub fn dir(&self) -> String {
        if let Some(id) = &self.own {
            // Everything of it lies in one folder, which is encrypted as a whole (vault.rs).
            let shared = Self {
                own: None,
                ..self.clone()
            };
            let inner = Some(shared.dir()).filter(|d| !d.is_empty());
            let inner = inner.unwrap_or_else(|| "main".into());
            return format!("{}/{inner}", own_dir(id));
        }
        match (&self.proxy, &self.dns) {
            (None, None) => String::new(),
            (Some(p), None) => proxy_dir(p),
            (p, Some(d)) => proxy_dir(&format!("{}\n{d}", p.as_deref().unwrap_or(""))),
        }
    }

    fn valid(&self) -> bool {
        self.proxy.as_ref().is_none_or(|p| valid_proxy(p).is_ok())
            && self
                .dns
                .as_ref()
                .is_none_or(|d| crate::dns::valid_server(d))
    }
}

/// Folder (under the data dir) of everything the secret profile stores.
pub fn own_dir(session: &str) -> String {
    format!("secret-{:016x}", fnv(session))
}

/// Folder (under the data dir) holding the WebView2 user data of sessions that use `proxy`.
/// Stable FNV-1a hash: the same proxy string always maps to the same folder.
fn proxy_dir(proxy: &str) -> String {
    format!("proxy-{:016x}", fnv(proxy))
}

fn fnv(s: &str) -> u64 {
    s.bytes().fold(0xcbf29ce484222325u64, |h, b| {
        (h ^ b as u64).wrapping_mul(0x100000001b3)
    })
}

/// The interface.
const CHROME_URL: &str = "flux://ui/index.html";
/// A website may ask to get all e-mail links. WebView2 answers with a box of its own that Flux can neither move nor draw,
/// and the choice is in Settings (`Settings::mail_links`). It tells Flux nothing.
const NO_LINK_CLAIM: &str = "(()=>{const N=self.Navigator&&Navigator.prototype;if(N&&N.registerProtocolHandler)try{Object.defineProperty(N,'registerProtocolHandler',{value:function registerProtocolHandler(){},configurable:true,writable:true})}catch{}})();";

/// The same for `load_url`: wry turns a protocol of its own into this address only when it builds a view.
pub const CHROME_AGAIN: &str = "http://flux.ui/index.html";

impl Views {
    pub fn new(
        data_dir: PathBuf,
        proxy: EventLoopProxy<Ev>,
        (global_proxy, global_dns): (Option<String>, Option<String>),
        cache_mb: u32,
        debug_port: bool,
    ) -> Self {
        let debug_port = debug_port.then(free_debug_port).flatten();
        // The interface's own data folder exists only for runs with the port.
        let ui_dir = data_dir.join("chrome-ui");
        if debug_port.is_none() && ui_dir.exists() {
            let d = ui_dir.clone();
            std::thread::spawn(move || std::fs::remove_dir_all(d));
        }
        if let Some(p) = debug_port {
            tracing::warn!(
                "debugging port {p} is open: any program on this computer can control pages"
            );
        }
        Self {
            debug_port,
            chrome_ctx: debug_port.map(|_| WebContext::new(Some(ui_dir))),
            ctx: WebContext::new(Some(data_dir.clone())),
            pctx: HashMap::new(),
            global_bad: global_proxy
                .as_ref()
                .is_some_and(|p| valid_proxy(p).is_err()),
            global_proxy: global_proxy.filter(|p| valid_proxy(p).is_ok()),
            global_dns,
            map: HashMap::new(),
            proxy,
            layout: Layout {
                top: 90.0,
                left: 0.0,
                right: 0.0,
                bottom: 0.0,
            },
            overlay: false,
            front: None,
            split: None,
            no_page: vec![],
            keys: None,
            opening: false,
            held: true,
            holes: vec![],
            page_full: false,
            scale: 1.0,
            size: (1280.0, 800.0),
            docks: vec![],
            dock_area: None,
            panels: vec![],
            may_build: true,
            real: Default::default(),
            panel_on: None,
            panel_area: None,
            dock_tab: None,
            data_dir,
            cache_mb,
        }
    }

    /// Arguments of an environment. A session with one of its own never gets the port.
    fn page_args(&self, env: &Env) -> String {
        let port = self.debug_port.filter(|_| *env == Env::default());
        let proxy = env.proxy.as_deref().or(self.global_proxy.as_deref());
        browser_args(proxy, self.cache_mb, port)
    }

    /// Fail closed: no view goes out directly, or asks another DNS server, when its own setting cannot be used.
    fn env_ready(&mut self, env: &Env) -> Result<(), &'static str> {
        if !env.valid() {
            return Err("the proxy or DNS server of this session is not valid");
        }
        if env.proxy.is_none() && self.global_bad {
            return Err("the global proxy is not valid");
        }
        if *env == Env::default() || self.pctx.contains_key(env) {
            return Ok(());
        }
        if env.own.is_some() && self.opening {
            return Err("the secret profile is being opened");
        }
        if let Some(id) = &env.own
            && crate::vault::closed(&self.data_dir.join(own_dir(id)))
        {
            return Err("the secret profile is locked");
        }
        let dir = self.data_dir.join(env.dir());
        // Read by the browser process of this folder when it starts, which the first view makes it do.
        // The folder of the secret profile gets the server of all pages: other folders of their own have one, or a
        // proxy that looks names up.
        let dns = env.dns.as_ref().or(self.global_dns.as_ref());
        let own = env.dns.is_some() || env.own.is_some();
        if own && !crate::dns::apply(&dir, dns.map(String::as_str)) {
            return Err("the DNS server of this session could not be set");
        }
        self.pctx.insert(env.clone(), WebContext::new(Some(dir)));
        Ok(())
    }

    pub fn full_rect(&self) -> Rect {
        Rect {
            position: LogicalPosition::new(0.0, 0.0).into(),
            size: LogicalSize::new(self.size.0.max(1.0), self.size.1.max(1.0)).into(),
        }
    }

    fn page_layout(&self) -> Layout {
        if self.page_full {
            Layout {
                top: 0.0,
                left: 0.0,
                right: 0.0,
                bottom: 0.0,
            }
        } else {
            self.layout
        }
    }

    fn page_rect(&self) -> Rect {
        self.page_layout().page_rect(self.size.0, self.size.1)
    }

    /// Where each visible page is. Side by side each has the place of its tile, below the bar.
    fn places(&self) -> Vec<(String, Layout)> {
        let l = self.page_layout();
        let Some(front) = &self.front else {
            return vec![];
        };
        let Some(split) = self.split.as_ref().filter(|_| !self.page_full) else {
            return vec![(front.clone(), l)];
        };
        let (w, h) = self.size;
        let area = split::Rect {
            x: l.left,
            y: l.top,
            w: (w - l.left - l.right).max(1.0),
            h: (h - l.top - l.bottom).max(1.0),
        };
        let tiles = split.places(area).into_iter().map(|t| {
            let r = t.rect;
            let l = Layout {
                top: r.y + split::BAR,
                left: r.x,
                right: w - r.x - r.w,
                bottom: h - r.y - r.h,
            };
            (t.tab, l)
        });
        tiles.collect()
    }

    /// Shows, hides and places pages. What is right already is left alone: each new size paints a page again.
    fn place(&mut self) {
        let places: HashMap<String, Layout> = self.places().into_iter().collect();
        let away = self.overlay || self.held;
        for (id, e) in &mut self.map {
            let at = places
                .get(id)
                .filter(|_| !away && !self.no_page.contains(id));
            let Some(l) = at else {
                if e.visible {
                    let _ = e.view.set_visible(false);
                    e.visible = false;
                }
                continue;
            };
            let key = Some((*l, self.size));
            if e.at != key || !e.visible {
                let _ = e.view.set_bounds(l.page_rect(self.size.0, self.size.1));
                e.at = key;
            }
            // Before showing: a menu that is open during a tab switch must not be covered for a frame.
            let holes = match self.page_full {
                true => vec![],
                false => px_holes(&self.holes, l, self.scale),
            };
            if e.holes != holes {
                platform::cut_holes(&e.view, &holes);
                e.holes = holes;
            }
            let new = !e.visible;
            if new {
                let _ = e.view.set_visible(true);
                e.visible = true;
            }
            // Keys go to the focused window, also when it is closed to input.
            let front = self.front.as_ref() == Some(id);
            if front && (new || self.keys.as_ref() != Some(id)) && !e.locked {
                let _ = e.view.focus();
            }
        }
        self.keys.clone_from(&self.front);
    }

    /// Whether this point of the window (physical px) is on the page of this tab.
    pub fn is_over(&self, tab: &str, at: Option<(f64, f64)>) -> bool {
        let at = at.map(|(x, y)| (x / self.scale, y / self.scale));
        self.map.get(tab).filter(|e| e.visible).is_some_and(|e| {
            matches!((at, e.at), (Some((x, y)), Some((l, (w, h))))
                if x >= l.left && x < w - l.right && y >= l.top && y < h - l.bottom)
        })
    }

    /// The page of this tab has the keyboard already.
    pub fn has_keys(&mut self, tab: &str) {
        self.keys = Some(tab.into());
    }

    /// Apply new cutouts to the visible pages.
    pub fn set_holes(&mut self, holes: Vec<Hole>) {
        self.holes = holes;
        self.place();
        self.place_docks(None);
    }

    /// Put the docked DevTools of the visible tab where the UI has room for them, and hide the others.
    /// `active` = the tab on screen, when it may have changed.
    pub fn place_docks(&mut self, active: Option<Option<&str>>) {
        self.place_panels();
        if self.docks.is_empty() {
            return;
        }
        if let Some(a) = active {
            self.dock_tab = a.map(String::from);
        }
        let area = self.dock_area.filter(|_| !self.page_full && !self.held);
        let scale = self.scale;
        let px = |v: f64| (v * scale).round() as i32;
        for d in &mut self.docks {
            let r = area.filter(|_| Some(d.tab.as_str()) == self.dock_tab.as_deref());
            let holes = r.map_or(vec![], |r| holes_at(&self.holes, r, scale));
            let r = r.map(|[x, y, w, h]| [px(x), px(y), px(x + w) - px(x), px(y + h) - px(y)]);
            d.place(r, holes, scale);
        }
    }

    /// The same for the side panel of an extension.
    pub fn place_panels(&mut self) {
        let hide = self.page_full || self.held || self.overlay;
        let area = self.panel_area.filter(|_| !hide);
        for p in &mut self.panels {
            let r = area.filter(|_| self.panel_on == Some(p.n));
            let want = r.map(|r| (r, holes_at(&self.holes, r, self.scale)));
            if p.at != want {
                match &want {
                    Some((r, holes)) => {
                        if p.at.as_ref().is_none_or(|a| a.0 != *r) {
                            let _ = p.view.set_bounds(Rect {
                                position: LogicalPosition::new(r[0], r[1]).into(),
                                size: LogicalSize::new(r[2], r[3]).into(),
                            });
                        }
                        let px = |v: f64| (v * self.scale).round() as i32;
                        let size = [px(r[0] + r[2]) - px(r[0]), px(r[1] + r[3]) - px(r[1])];
                        platform::cut_card(&p.view, size, px(PANEL_ROUND), holes);
                        if p.at.is_none() {
                            let _ = p.view.set_visible(true);
                        }
                    }
                    None => {
                        let _ = p.view.set_visible(false);
                    }
                }
                p.at = want;
            }
            if p.at.is_some()
                && let Some(until) = p.focus.take()
                && std::time::Instant::now() < until
            {
                let _ = p.view.focus();
            }
        }
    }

    /// The keyboard goes back to the page of `tab`.
    pub fn focus_page(&self, tab: Option<&str>) {
        let e = tab.and_then(|t| self.map.get(t));
        if let Some(e) = e.filter(|e| e.visible && !e.locked) {
            let _ = e.view.focus();
        }
    }

    /// Forget one view (its process died); `sync` builds a new one if the tab is still live.
    pub fn drop_tab(&mut self, id: &str) {
        self.map.remove(id);
    }

    pub fn build_chrome(
        &mut self,
        win: &Window,
        devtools: bool,
        bg: (u8, u8, u8, u8),
    ) -> wry::Result<WebView> {
        let p = self.proxy.clone();
        let full = self.full_rect();
        let args = browser_args(self.global_proxy.as_deref(), self.cache_mb, None);
        let ctx = self.chrome_ctx.as_mut().unwrap_or(&mut self.ctx);
        let view = WebViewBuilder::new_with_web_context(ctx)
            .with_additional_browser_args(args)
            // Environment option shared by every view of a data dir (extensions live in page profiles).
            .with_browser_extensions_enabled(true)
            .with_background_color(bg)
            .with_devtools(devtools)
            // "Paste and go" in the address bar reads the clipboard. Only this trusted view may.
            .with_clipboard(true)
            .with_custom_protocol("flux".into(), |_id, req| assets::serve(req.uri().path()))
            .with_url(CHROME_URL)
            .with_bounds(full)
            // Only the chrome view has IPC, and only for its own origin.
            .with_ipc_handler(move |req| {
                let src = req.uri().to_string();
                if ipc::is_chrome_origin(&src) {
                    let _ = p.send_event(Ev::Ipc(req.body().clone()));
                } else {
                    tracing::warn!("rejected ipc from origin {}", origin_for_log(&src));
                }
            })
            .with_navigation_handler(|url| ipc::is_chrome_origin(&url) || url.starts_with("about:"))
            .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
            .build_as_child(win)?;
        if let Err(e) = platform::hook_chrome(&view, self.proxy.clone()) {
            tracing::warn!("hook_chrome failed: {e}");
        }
        Ok(view)
    }

    /// `start`: HTML for a blank tab (the built-in start page). WebView2 gives `url` priority over
    /// `html`, so a real URL is passed with `with_url` only and a blank tab with `with_html` only.
    fn build_page(
        &mut self,
        win: &Window,
        tab: &str,
        profile: &str,
        env: &Env,
        (private, isolated): (bool, bool),
        start: Option<String>,
    ) -> wry::Result<WebView> {
        let (p1, p3, p4, p5) = (
            self.proxy.clone(),
            self.proxy.clone(),
            self.proxy.clone(),
            self.proxy.clone(),
        );
        let (t1, t3, t4) = (tab.to_string(), tab.to_string(), tab.to_string());
        let rect = self.page_rect();
        let t5 = tab.to_string();
        // Sessions with a proxy or DNS server get their own environment: separate data dir + browser args.
        let args = self.page_args(env);
        let ctx = self.pctx.get_mut(env).unwrap_or(&mut self.ctx);
        // Always starts at about:blank: the app applies CDP setup first, then navigates (no first-request race).
        let start_b = WebViewBuilder::new_with_web_context(ctx)
            .with_additional_browser_args(args)
            .with_browser_extensions_enabled(true)
            // A private tab is WebView2's own InPrivate: cookies and storage stay in memory.
            .with_incognito(private)
            .with_profile_name(profile.to_string());
        let start_b = match start {
            Some(html) => start_b.with_html(html),
            None => start_b.with_url(crate::browser::BLANK),
        };
        let view = start_b
            .with_bounds(rect)
            .with_visible(false)
            // Does nothing on a website. An extension's page in a tab must not move itself out of sight.
            .with_initialization_script(crate::ext::base::FRAME_JS)
            .with_initialization_script(crate::ext::base::KEYS_JS)
            .with_initialization_script(NO_LINK_CLAIM)
            .with_devtools(false) // enabled at runtime by `platform::set_devtools_view` (Developer Mode)
            // NO ipc handler on page views.
            .with_document_title_changed_handler(move |t| {
                let _ = p1.send_event(Ev::Title(t1.clone(), t));
            })
            .with_navigation_handler(move |u| {
                if allowed_nav(&u) {
                    // `platform::hook_page` tells the rest.
                    return true;
                }
                let _ = p3.send_event(Ev::BlockedNav(t5.clone(), u));
                false
            })
            .with_new_window_req_handler(move |u, f| {
                let size = crate::Ask::of(&f);
                let u = crate::ext::worker::new_tab(u);
                let _ = p4.send_event(Ev::NewWindow(t3.clone(), u, size));
                NewWindowResponse::Deny
            })
            .build_as_child(win)?;
        // Without these the tab would keep to no rule and its spinner would never end.
        platform::hook_page(&view, t4, isolated, p5)
            .map_err(|e| wry::Error::Io(std::io::Error::other(e.to_string())))?;
        platform::set_devtools_view(&view, platform::devtools_allowed());
        platform::no_messages(&view);
        Ok(view)
    }

    /// Hidden helper for a script of an agent (scriptcmd.rs): InPrivate, out of sight, and it can go nowhere.
    pub fn build_script_host(&mut self, win: &Window, page: &str) -> wry::Result<WebView> {
        let env = Env::default();
        self.env_ready(&env)
            .map_err(|e| wry::Error::Io(std::io::Error::other(e)))?;
        let args = self.page_args(&env);
        WebViewBuilder::new_with_web_context(&mut self.ctx)
            .with_additional_browser_args(args)
            .with_browser_extensions_enabled(true)
            .with_incognito(true)
            .with_profile_name("flux-script".to_string())
            .with_html(page)
            .with_bounds(Rect {
                position: LogicalPosition::new(-20_000.0, -20_000.0).into(),
                size: LogicalSize::new(8.0, 8.0).into(),
            })
            .with_visible(false)
            .with_focused(false)
            .with_devtools(false)
            // Its own page is handed over as text, which counts as a navigation to a `data:` address. A page itself
            // cannot go to one.
            .with_navigation_handler(|u| u.starts_with("data:text/html") || u == "about:blank")
            .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
            .with_download_started_handler(|_, _| false)
            .build_as_child(win)
    }

    /// What every view of an extension outside the tabs has in common: the environment + profile of the account's tabs,
    /// so it talks to that account's extension instance; navigation pinned to `origin` (`chrome-extension://<id>/`;
    /// empty = nothing but a blank page); no IPC.
    fn ext_view(
        &mut self,
        profile: &str,
        (env, private): (&Env, bool),
        origin: std::rc::Rc<std::cell::RefCell<String>>,
        n: u64,
    ) -> wry::Result<WebViewBuilder<'_>> {
        use crate::ext::ExtEv::OpenTab;
        self.env_ready(env)
            .map_err(|e| wry::Error::Io(std::io::Error::other(e)))?;
        let args = self.page_args(env);
        let (p1, p2) = (self.proxy.clone(), self.proxy.clone());
        let ctx = self.pctx.get_mut(env).unwrap_or(&mut self.ctx);
        Ok(WebViewBuilder::new_with_web_context(ctx)
            .with_additional_browser_args(args)
            .with_browser_extensions_enabled(true)
            .with_incognito(private)
            .with_profile_name(profile.to_string())
            .with_devtools(false)
            // The caller gives it the keyboard, if it is to have it.
            .with_focused(false)
            .with_background_color((255, 255, 255, 255))
            .with_initialization_script(crate::ext::base::page_js())
            .with_initialization_script(crate::ext::WINDOWS_JS)
            .with_navigation_handler(move |u| {
                let o = origin.borrow();
                if u == crate::browser::BLANK || (!o.is_empty() && u.starts_with(o.as_str())) {
                    return true;
                }
                // A link out of it opens as a tab of the same account.
                let _ = p1.send_event(Ev::Ext(OpenTab(n, u, None)));
                false
            })
            .with_new_window_req_handler(move |u, f| {
                let size = crate::Ask::of(&f);
                let u = crate::ext::worker::new_tab(u);
                let _ = p2.send_event(Ev::Ext(OpenTab(n, u, size)));
                NewWindowResponse::Deny
            }))
    }

    /// Extension popup: a small child view. It starts empty at `rect` (out of sight), without focus.
    pub fn build_popup(
        &mut self,
        win: &Window,
        profile: &str,
        env: (&Env, bool),
        origin: std::rc::Rc<std::cell::RefCell<String>>,
        rect: Rect,
        n: u64,
    ) -> wry::Result<WebView> {
        let p = self.proxy.clone();
        self.ext_view(profile, env, origin, n)?
            .with_url(crate::browser::BLANK)
            .with_bounds(rect)
            .with_initialization_script(crate::ext::POPUP_JS)
            .with_on_page_load_handler(move |ev, url| {
                if matches!(ev, wry::PageLoadEvent::Finished) && url != crate::browser::BLANK {
                    let _ = p.send_event(Ev::Ext(crate::ext::ExtEv::PopupLoaded(n)));
                }
            })
            .build_as_child(win)
    }

    /// For an extension that asked for a window of its own; it fills `win`. Empty at first: a page that is loaded while the
    /// view is built can start before the view has its size.
    pub fn build_ext_window(
        &mut self,
        win: &Window,
        profile: &str,
        env: &Env,
        origin: String,
        n: u64,
    ) -> wry::Result<WebView> {
        let origin = std::rc::Rc::new(std::cell::RefCell::new(origin));
        let view = self
            .ext_view(profile, (env, false), origin, n)?
            .with_url(crate::browser::BLANK)
            .build(win)?;
        platform::no_messages(&view);
        Ok(view)
    }

    /// The side panel of extension `id`: hidden and empty until it has its place.
    pub fn build_panel(
        &mut self,
        win: &Window,
        profile: &str,
        env: &Env,
        id: &str,
        n: u64,
    ) -> wry::Result<WebView> {
        let origin = format!("chrome-extension://{id}/");
        let origin = std::rc::Rc::new(std::cell::RefCell::new(origin));
        let [_, _, w, h] = self.panel_area.unwrap_or([0.0, 0.0, 380.0, 700.0]);
        let view = self
            .ext_view(profile, (env, false), origin, n)?
            .with_url(crate::browser::BLANK)
            .with_bounds(Rect {
                position: LogicalPosition::new(-4000.0, 0.0).into(),
                size: LogicalSize::new(w, h).into(),
            })
            .with_visible(false)
            .with_initialization_script(crate::ext::base::PANEL_JS)
            .with_initialization_script(crate::ext::base::KEYS_JS)
            .with_initialization_script(crate::ext::POPUP_JS)
            .build_as_child(win)?;
        platform::no_messages(&view);
        Ok(view)
    }

    /// Nothing of the secret profile `session` runs any more: let go of its folder, so that it can be encrypted.
    /// False = a page of it is still there.
    pub fn close_own(&mut self, session: &str, profile: &str) -> bool {
        if self.map.values().any(|e| e.profile == profile) {
            return false;
        }
        self.pctx.retain(|e, _| e.own.as_deref() != Some(session));
        true
    }

    /// Names of all environment folders ("" = default, then `proxy-<hash>`).
    pub fn env_names(&self) -> Vec<String> {
        let mut v = vec![String::new()];
        if let Ok(rd) = std::fs::read_dir(&self.data_dir) {
            v.extend(
                rd.flatten()
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .filter(|n| n.starts_with("proxy-")),
            );
        }
        v
    }

    /// Destroy every view of this profile (e.g. its proxy changed); `sync` recreates them from tab metadata.
    pub fn drop_profile(&mut self, profile: &str) {
        self.map.retain(|_, e| e.profile != profile);
    }

    /// Apply the runtime DevTools switch to every live page view.
    pub fn set_devtools_all(&self, on: bool) {
        for e in self.map.values() {
            platform::set_devtools_view(&e.view, on);
        }
    }

    /// Reconcile views with browser state. Returns (tab id, url to load) for views just created.
    pub fn sync(&mut self, win: &Window, b: &Browser) -> Vec<(String, String)> {
        let mut created = vec![];
        self.scale = win.scale_factor();
        self.map.retain(|id, _| {
            b.tab(id)
                .is_some_and(|t| t.state.is_live() && crate::browser::own_page(&t.url).is_none())
        });
        self.real
            .retain(|id| b.tab(id).is_some_and(|t| is_chrome_page(&t.url)));
        for t in b.tabs.iter().filter(|t| t.state.is_live()) {
            // Settings, Downloads, Sessions and new-tab pages are drawn by the chrome: they never get a native webview.
            let drawn = is_chrome_page(&t.url) && !self.real.contains(&t.id);
            if self.map.contains_key(&t.id) || drawn {
                continue;
            }
            // The last word on the lock: whatever a tab's state says, no page is made behind it.
            if b.tab_locked(&t.id) {
                continue;
            }
            if !self.may_build {
                let _ = self.proxy.send_event(Ev::Build);
                break;
            }
            let Some(profile) = b.profile_of(&t.id) else {
                continue;
            };
            let url = if t.url.is_empty() || t.url == crate::browser::HELPER {
                crate::browser::BLANK.to_string()
            } else {
                t.url.clone()
            };
            let sess = b.session(&t.session_id);
            let private = sess.is_some_and(|s| s.temporary);
            let env = sess.map_or_else(Env::default, |s| Env::of(s, &b.settings.effective()));
            // Made as soon as its folder is there, see `VaultDone::Opened`.
            if env.own.is_some() && self.opening {
                continue;
            }
            if let Err(why) = self.env_ready(&env) {
                let msg = format!("Tab not loaded: {why}");
                tracing::error!("{msg}");
                let _ = self.proxy.send_event(Ev::Toast("error", msg));
                let _ = self.proxy.send_event(Ev::Crashed(t.id.clone()));
                continue;
            }
            let start =
                (url == crate::browser::BLANK).then(|| crate::newtab::page(&b.settings.theme));
            let isolated = b.isolated(&t.session_id).is_some();
            match self.build_page(win, &t.id, &profile, &env, (private, isolated), start) {
                Ok(view) => {
                    tracing::info!("webview created tab={} profile={profile}", t.id);
                    let _cdp =
                        platform::cdp_subscribe(&view, &t.id, crate::net::CDP_EVENTS, &self.proxy);
                    created.push((t.id.clone(), url));
                    self.map.insert(
                        t.id.clone(),
                        Entry {
                            view,
                            profile,
                            visible: false,
                            at: None,
                            holes: vec![],
                            locked: false,
                            _cdp,
                        },
                    );
                }
                Err(e) => {
                    tracing::error!("webview create failed: {e}");
                    let _ = self.proxy.send_event(Ev::Crashed(t.id.clone()));
                }
            }
        }
        self.front.clone_from(&b.active_tab_id);
        let on = b.on_screen();
        self.split = b
            .active_tab_id
            .as_deref()
            .and_then(|t| b.split_of(t))
            .filter(|_| on.len() > 1)
            .cloned();
        // A tab on the start page or Settings may own a view (Back leads to its page): it stays hidden.
        self.no_page = on
            .into_iter()
            .filter(|t| !b.shows_page(t))
            .map(String::from)
            .collect();
        self.place();
        self.place_docks(Some(b.active_tab_id.as_deref()));
        created
    }

    /// Any live tab of this profile.
    pub fn tab_of_profile(&self, profile: &str) -> Option<String> {
        self.map
            .iter()
            .find(|(_, e)| e.profile == profile)
            .map(|(id, _)| id.clone())
    }

    pub fn lock(&mut self, tab: &str, on: bool) {
        if let Some(e) = self.map.get_mut(tab).filter(|e| e.locked != on) {
            e.locked = on;
            platform::lock_input(&e.view, on);
        }
    }

    pub fn locked(&self, tab: &str) -> bool {
        self.map.get(tab).is_some_and(|e| e.locked)
    }

    pub fn relayout(&mut self) {
        self.place();
        self.place_docks(None);
    }

    pub fn get(&self, tab: &str) -> Option<&WebView> {
        self.map.get(tab).map(|e| &e.view)
    }

    pub fn for_profile(&self, profile: &str) -> Option<&WebView> {
        self.map
            .values()
            .find(|e| e.profile == profile)
            .map(|e| &e.view)
    }

    /// Tabs whose page is currently playing audio.
    pub fn playing(&self) -> Vec<String> {
        self.map
            .iter()
            .filter(|(_, e)| platform::playing_audio(&e.view))
            .map(|(id, _)| id.clone())
            .collect()
    }

    /// One live view per profile (a profile's cache is shared by all its tabs).
    pub fn one_view_per_profile(&self) -> Vec<&WebView> {
        let mut seen = std::collections::HashSet::new();
        self.map
            .values()
            .filter(|e| seen.insert(e.profile.as_str()))
            .map(|e| &e.view)
            .collect()
    }

    /// (tab id, profile, view) of every live page view.
    pub fn live(&self) -> impl Iterator<Item = (&str, &str, &WebView)> {
        self.map
            .iter()
            .map(|(id, e)| (id.as_str(), e.profile.as_str(), &e.view))
    }

    pub fn ids(&self) -> Vec<String> {
        self.map.keys().cloned().collect()
    }

    pub fn count(&self) -> u32 {
        self.map.len() as u32
    }

    /// Mark the profile for deletion via any live view of it (must run before those views are destroyed).
    pub fn delete_profile(&self, profile: &str) -> bool {
        match self.for_profile(profile) {
            Some(v) => platform::delete_profile(v)
                .map_err(|e| tracing::warn!("Profile.Delete failed: {e}"))
                .is_ok(),
            None => false,
        }
    }

    /// Browser process ids of the page views' WebView2 environments (one per environment).
    pub fn browser_pids(&self) -> Vec<u32> {
        self.map
            .values()
            .filter_map(|e| platform::browser_pid(&e.view))
            .collect()
    }

    pub fn destroy_all(&mut self) {
        self.map.clear();
    }
}

/// Only ids we generate ("s-<uuid>") may drive a folder sweep.
pub fn valid_profile(p: &str) -> bool {
    p.starts_with("s-") && p.len() >= 10
}

/// WebView2 names profile folders `Profile <id>` (or just `<id>`): match the exact id, never a substring.
fn folder_is(name: &str, id: &str) -> bool {
    name == id
        || name
            .strip_suffix(id)
            .is_some_and(|pre| pre.ends_with([' ', '_', '-']) && pre.len() <= 16)
}

/// Pending-sweep entry limited to one environment: `<profile>@<env>` (plain `<profile>` = every environment).
pub fn env_entry(profile: &str, env: &str) -> String {
    format!("{profile}@{env}")
}

/// Whether this account still has a folder in environment `env`. What lies behind the lock cannot be seen: it counts
/// as there.
pub fn profile_there(data_dir: &Path, profile: &str, env: &str) -> bool {
    if !env.is_empty() && !env.starts_with("proxy-") {
        return true;
    }
    let Ok(rd) = std::fs::read_dir(data_dir.join(env).join("EBWebView")) else {
        return false;
    };
    rd.flatten()
        .any(|e| folder_is(&e.file_name().to_string_lossy(), profile))
}

/// Remove on-disk profile folders (under <udf>/EBWebView) named for a pending profile id.
/// Entries are `<id>` (all environments) or `<id>@<env>` (see `env_entry`).
/// Returns the entries that could not be removed yet (locked) so they are retried next start.
/// Folders that don't exist count as done.
pub fn sweep_profiles(data_dir: &Path, pending: &[String]) -> Vec<String> {
    // The default environment plus one per proxy (`proxy-<hash>/EBWebView`).
    let mut all = vec![data_dir.join("EBWebView")];
    if let Ok(rd) = std::fs::read_dir(data_dir) {
        all.extend(
            rd.flatten()
                .filter(|e| e.file_name().to_string_lossy().starts_with("proxy-"))
                .map(|e| e.path().join("EBWebView")),
        );
    }
    pending
        .iter()
        .filter(|entry| {
            let (p, env) = match entry.split_once('@') {
                Some((p, e)) => (p, Some(e)),
                None => (entry.as_str(), None),
            };
            if !valid_profile(p) || env.is_some_and(|e| !e.is_empty() && !e.starts_with("proxy-")) {
                return false;
            }
            let roots = match env {
                None => all.clone(),
                Some("") => vec![data_dir.join("EBWebView")],
                Some(e) => vec![data_dir.join(e).join("EBWebView")],
            };
            let hits: Vec<_> = roots
                .iter()
                .filter_map(|r| std::fs::read_dir(r).ok())
                .flat_map(|rd| rd.flatten().map(|e| e.path()))
                .filter(|d| {
                    d.file_name()
                        .is_some_and(|n| folder_is(&n.to_string_lossy(), p))
                })
                .collect();
            let failed = hits.iter().any(|d| std::fs::remove_dir_all(d).is_err());
            if !hits.is_empty() {
                tracing::info!("profile folder sweep {entry}: failed={failed}");
            }
            failed
        })
        .cloned()
        .collect()
}

/// Scheme and host only: paths and queries can carry private data.
fn origin_for_log(uri: &str) -> String {
    let (scheme, rest) = uri.split_once("://").unwrap_or(("?", uri));
    let host = rest
        .split(['/', '?', '#'])
        .next()
        .unwrap_or("")
        .rsplit('@')
        .next()
        .unwrap_or("");
    format!("{}://{host}", scheme.chars().take(16).collect::<String>())
}

#[cfg(test)]
mod tests {
    #[test]
    fn holes_are_page_relative_and_scaled() {
        let l = Layout {
            top: 80.0,
            left: 10.0,
            right: 0.0,
            bottom: 0.0,
        };
        let h = Hole {
            x: 110.0,
            y: 90.0,
            w: 100.5,
            h: 20.0,
            r: 8.0,
        };
        assert_eq!(px_holes(&[h], &l, 1.0), vec![[100, 10, 101, 20, 8]]);
        assert_eq!(px_holes(&[h], &l, 1.5), vec![[150, 15, 151, 30, 12]]);
    }

    #[test]
    fn origin_log_drops_path_query_userinfo() {
        assert_eq!(
            super::origin_for_log("https://u:p@evil.com:8080/a/b?token=1#x"),
            "https://evil.com:8080"
        );
        assert_eq!(super::origin_for_log("flux://ui/index.html"), "flux://ui");
        assert_eq!(super::origin_for_log("garbage?secret=1"), "?://garbage");
    }

    use super::*;

    #[test]
    fn nav_rules() {
        assert!(allowed_nav("https://example.com/x"));
        assert!(allowed_nav("about:blank"));
        assert!(!allowed_nav("http://flux.ui/index.html"));
        assert!(!allowed_nav("https://FLUX.ui:80/"));
        assert!(!allowed_nav("http://user@flux.ui./"));
        assert!(allowed_nav("https://flux.ui.evil.com/"));
        assert!(allowed_nav("blob:https://a.com/1")); // in-page blob navigations; popups drop them separately
        assert!(allowed_nav("view-source:https://a.com/x"));
        assert!(!allowed_nav("view-source:http://flux.ui/index.html"));
        assert!(!allowed_nav("view-source:view-source:https://a.com/"));
        assert!(!allowed_nav("view-source:file:///c:/x"));
        assert!(!allowed_nav("flux://ui/"));
        assert!(allowed_nav(
            "chrome-extension://abcdefghijklmnopabcdefghijklmnop/options.html"
        ));
        assert!(!allowed_nav("chrome-extension://short/x"));
        assert!(!allowed_nav("data:text/html,x"));
    }

    #[test]
    fn proxy_args_and_dirs() {
        assert!(!browser_args(None, 512, None).contains("proxy"));
        assert!(browser_args(None, 512, None).contains("--disk-cache-size=536870912"));
        // Lightweight flags are present; no security feature is turned off by them.
        let a = browser_args(None, 512, None);
        assert!(a.contains("--disable-sync") && a.contains("--metrics-recording-only"));
        assert!(!a.contains("SafeBrowsing") && !a.contains("--disable-component-update"));
        let a = browser_args(Some("http://127.0.0.1:9"), 512, None);
        assert!(a.contains("--proxy-server=http://127.0.0.1:9") && a.contains("<-loopback>"));
        assert!(!browser_args(Some("http://h:1 --evil"), 512, None).contains("evil"));
        // No port unless asked for, never open to other computers or to web pages (OD-022).
        assert!(!a.contains("remote-debugging"));
        let a = browser_args(None, 512, Some(9222));
        assert!(a.contains("--remote-debugging-port=9222"));
        assert!(a.contains("--remote-debugging-address=127.0.0.1"));
        assert!(!a.contains("allow-origins"));
        assert_eq!(proxy_dir("http://a:1"), proxy_dir("http://a:1"));
        assert_ne!(proxy_dir("http://a:1"), proxy_dir("http://a:2"));
        assert!(proxy_dir("http://a:1").starts_with("proxy-"));
        // One environment for each pair of proxy and DNS server; the folders of plain proxies keep their names.
        let env = |p: Option<&str>, d: Option<&str>| Env {
            proxy: p.map(String::from),
            dns: d.map(String::from),
            own: None,
        };
        let (p, d) = (Some("http://a:1"), Some("https://dns.google/dns-query"));
        assert_eq!(env(None, None).dir(), "");
        assert_eq!(env(p, None).dir(), proxy_dir("http://a:1"));
        let all = [env(p, None).dir(), env(None, d).dir(), env(p, d).dir()];
        assert!(all.iter().all(|x| x.starts_with("proxy-")));
        assert!(all[0] != all[1] && all[1] != all[2] && all[0] != all[2]);
        assert!(env(p, d).valid() && !env(p, Some("1.1.1.1")).valid());
        assert!(!env(Some("ftp://x"), d).valid());
        // The secret profile has a browser process and a folder of its own, whatever its proxy and DNS server are.
        let own = |p, d, id: &str| Env {
            own: Some(id.into()),
            ..env(p, d)
        };
        let s = own(None, None, "s-1").dir();
        assert_eq!(s, format!("{}/main", own_dir("s-1")));
        assert!(own_dir("s-1").starts_with("secret-") && !all.contains(&s));
        // All of it is in the one folder that is encrypted.
        assert!(own(p, d, "s-1").dir().starts_with(&own_dir("s-1")));
        assert_ne!(s, own(None, None, "s-2").dir());
        assert_ne!(s, own(p, None, "s-1").dir());
        assert!(!all.contains(&own(p, d, "s-1").dir()));
    }

    #[test]
    fn sweep_is_env_scoped() {
        let d = std::env::temp_dir().join(format!("dl-sweep-{}", std::process::id()));
        let id = "s-1234567890";
        for env in ["", "proxy-aa"] {
            std::fs::create_dir_all(d.join(env).join("EBWebView").join(id)).unwrap();
        }
        assert!(profile_there(&d, id, "") && profile_there(&d, id, "proxy-aa"));
        assert!(!profile_there(&d, id, "proxy-bb") && !profile_there(&d, "s-0987654321", ""));
        assert!(profile_there(&d, id, "secret-1/main"), "cannot be seen");
        assert!(sweep_profiles(&d, &[env_entry(id, "proxy-aa")]).is_empty());
        assert!(!profile_there(&d, id, "proxy-aa"));
        assert!(d.join("EBWebView").join(id).exists());
        assert!(!d.join("proxy-aa").join("EBWebView").join(id).exists());
        assert!(sweep_profiles(&d, &[id.to_string()]).is_empty());
        assert!(!d.join("EBWebView").join(id).exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn sweep_only_our_ids() {
        assert!(valid_profile("s-1234567890"));
        assert!(
            folder_is("Profile s-1234567890", "s-1234567890")
                && folder_is("s-1234567890", "s-1234567890")
        );
        assert!(
            !folder_is("Profile s-12345678901", "s-1234567890")
                && !folder_is("xs-1234567890", "s-1234567890")
        );
        assert!(!valid_profile("s-12") && !valid_profile("Default") && !valid_profile(""));
    }
}
