//! Owns all wry WebViews: the chrome view and one page view per live tab (keyed by tab id).
//! Views are created lazily on activation and destroyed on suspend/close; `sync` reconciles them
//! against `Browser` state (tab.state.is_live()).
use crate::{
    assets,
    browser::{is_chrome_page, Browser},
    ipc::{self, Hole},
    model::valid_proxy,
    platform, Ev,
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

pub struct Views {
    ctx: WebContext,
    /// One WebContext (= own user data dir + own WebView2 environment) per distinct session proxy.
    pctx: HashMap<String, WebContext>,
    /// Global proxy of the default environment; fixed at startup (changing it needs a restart).
    global_proxy: Option<String>,
    /// A global proxy was configured but is invalid: unproxied sessions must not run (fail closed).
    global_bad: bool,
    map: HashMap<String, Entry>,
    proxy: EventLoopProxy<Ev>,
    pub layout: Layout,
    /// Legacy `overlay` command: hides the active page view.
    pub overlay: bool,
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

/// Opaque chrome background without glass (`--bg` in ui/src/app.css).
pub fn bg(dark: bool) -> (u8, u8, u8, u8) {
    if dark {
        (0x12, 0x13, 0x16, 0xFF)
    } else {
        (0xe9, 0xe9, 0xed, 0xFF)
    }
}

/// Pages may load http(s) and about:blank. The chrome host (flux.ui) is never a page.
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
                // The built-in new-tab page only (see newtab.rs); other data: URLs stay blocked.
                || crate::newtab::is_start_page(url)
        }
    }
}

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

/// Folder (under the data dir) holding the WebView2 user data of sessions that use `proxy`.
/// Stable FNV-1a hash: the same proxy string always maps to the same folder.
pub fn proxy_dir(proxy: &str) -> String {
    let h = proxy.bytes().fold(0xcbf29ce484222325u64, |h, b| {
        (h ^ b as u64).wrapping_mul(0x100000001b3)
    });
    format!("proxy-{h:016x}")
}

impl Views {
    pub fn new(
        data_dir: PathBuf,
        proxy: EventLoopProxy<Ev>,
        global_proxy: Option<String>,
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
            map: HashMap::new(),
            proxy,
            layout: Layout {
                top: 90.0,
                left: 0.0,
                right: 0.0,
                bottom: 0.0,
            },
            overlay: false,
            held: true,
            holes: vec![],
            page_full: false,
            scale: 1.0,
            size: (1280.0, 800.0),
            docks: vec![],
            dock_area: None,
            dock_tab: None,
            data_dir,
            cache_mb,
        }
    }

    /// Arguments of the environment that serves `sproxy`. A session with its own proxy never gets the port.
    fn page_args(&self, sproxy: Option<&str>) -> String {
        let port = self.debug_port.filter(|_| sproxy.is_none());
        browser_args(sproxy.or(self.global_proxy.as_deref()), self.cache_mb, port)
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

    /// `holes` in physical px relative to the page's top-left corner.
    fn page_holes(&self) -> Vec<[i32; 5]> {
        if self.page_full {
            return vec![];
        }
        px_holes(&self.holes, &self.layout, self.scale)
    }

    /// Apply new cutouts to the visible page.
    pub fn set_holes(&mut self, holes: Vec<Hole>) {
        self.holes = holes;
        let px = self.page_holes();
        for e in self.map.values_mut().filter(|e| e.visible && e.holes != px) {
            platform::cut_holes(&e.view, &px);
            e.holes.clone_from(&px);
        }
        self.place_docks(None);
    }

    /// Put the docked DevTools of the visible tab where the UI has room for them, and hide the others.
    /// `active` = the tab on screen, when it may have changed.
    pub fn place_docks(&mut self, active: Option<Option<&str>>) {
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
            let holes = r.map_or(vec![], |[x, y, ..]| {
                let l = Layout {
                    top: y,
                    left: x,
                    right: 0.0,
                    bottom: 0.0,
                };
                px_holes(&self.holes, &l, scale)
            });
            let r = r.map(|[x, y, w, h]| [px(x), px(y), px(x + w) - px(x), px(y + h) - px(y)]);
            d.place(r, holes, scale);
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
            .with_url("flux://ui/index.html")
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
        sproxy: Option<&str>,
        visible: bool,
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
        let (px_nav, t_nav) = (self.proxy.clone(), tab.to_string());
        // Sessions with a proxy get their own environment: separate data dir + browser args.
        let args = self.page_args(sproxy);
        let ctx = match sproxy {
            Some(p) => self
                .pctx
                .entry(p.to_string())
                .or_insert_with(|| WebContext::new(Some(self.data_dir.join(proxy_dir(p))))),
            None => &mut self.ctx,
        };
        // Always starts at about:blank: the app applies CDP setup first, then navigates (no first-request race).
        let start_b = WebViewBuilder::new_with_web_context(ctx)
            .with_additional_browser_args(args)
            .with_browser_extensions_enabled(true)
            .with_profile_name(profile.to_string());
        let start_b = match start {
            Some(html) => start_b.with_html(html),
            None => start_b.with_url(crate::browser::BLANK),
        };
        let view = start_b
            .with_bounds(rect)
            .with_visible(visible)
            .with_devtools(false) // enabled at runtime by `platform::set_devtools_view` (Developer Mode)
            // NO ipc handler on page views.
            .with_document_title_changed_handler(move |t| {
                let _ = p1.send_event(Ev::Title(t1.clone(), t));
            })
            .with_navigation_handler(move |u| {
                if allowed_nav(&u) {
                    // NavigationStarting is when the user expects the spinner. The end of the load comes from
                    // `platform::hook_page`, which knows whether it still is the current one.
                    let _ = px_nav.send_event(Ev::Load(t_nav.clone(), true, u));
                    return true;
                }
                let _ = p3.send_event(Ev::BlockedNav(u));
                false
            })
            .with_new_window_req_handler(move |u, _| {
                let _ = p4.send_event(Ev::NewWindow(t3.clone(), u));
                NewWindowResponse::Deny
            })
            .build_as_child(win)?;
        if let Err(e) = platform::hook_page(&view, t4, p5) {
            tracing::warn!("hook_page failed: {e}");
        }
        platform::set_devtools_view(&view, platform::devtools_allowed());
        Ok(view)
    }

    /// Extension popup: a small child view in the same environment + profile as the account's tabs, so it
    /// talks to that account's extension instance. It starts empty at `rect` (out of sight), without focus.
    /// Navigation is pinned to `origin` (`chrome-extension://<id>/`; empty = nothing but a blank page); no IPC.
    pub fn build_popup(
        &mut self,
        win: &Window,
        profile: &str,
        sproxy: Option<&str>,
        origin: std::rc::Rc<std::cell::RefCell<String>>,
        rect: Rect,
        n: u64,
    ) -> wry::Result<WebView> {
        // Fail closed, like the page views in `sync`.
        if sproxy.map_or(self.global_bad, |p| valid_proxy(p).is_err()) {
            return Err(wry::Error::Io(std::io::Error::other("invalid proxy")));
        }
        let args = self.page_args(sproxy);
        let ctx = match sproxy {
            Some(p) => self
                .pctx
                .entry(p.to_string())
                .or_insert_with(|| WebContext::new(Some(self.data_dir.join(proxy_dir(p))))),
            None => &mut self.ctx,
        };
        let (p1, p2) = (self.proxy.clone(), self.proxy.clone());
        WebViewBuilder::new_with_web_context(ctx)
            .with_additional_browser_args(args)
            .with_browser_extensions_enabled(true)
            .with_profile_name(profile.to_string())
            .with_url(crate::browser::BLANK)
            .with_bounds(rect)
            .with_focused(false)
            .with_initialization_script(crate::ext::POPUP_JS)
            .with_devtools(false)
            .with_background_color((255, 255, 255, 255))
            .with_navigation_handler(move |u| {
                let o = origin.borrow();
                if u == crate::browser::BLANK || (!o.is_empty() && u.starts_with(o.as_str())) {
                    return true;
                }
                // A link out of the popup opens as a tab of the same account.
                let _ = p1.send_event(Ev::Ext(crate::ext::ExtEv::OpenTab(u)));
                false
            })
            .with_new_window_req_handler(move |u, _| {
                let _ = p2.send_event(Ev::Ext(crate::ext::ExtEv::OpenTab(u)));
                NewWindowResponse::Deny
            })
            .with_on_page_load_handler({
                let p = self.proxy.clone();
                move |ev, url| {
                    if matches!(ev, wry::PageLoadEvent::Finished) && url != crate::browser::BLANK {
                        let _ = p.send_event(Ev::Ext(crate::ext::ExtEv::PopupLoaded(n)));
                    }
                }
            })
            .build_as_child(win)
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
                .is_some_and(|t| t.state.is_live() && t.url != crate::browser::SETTINGS)
        });
        for t in b.tabs.iter().filter(|t| t.state.is_live()) {
            // Settings and new-tab pages are drawn by the chrome: they never get a native webview.
            if self.map.contains_key(&t.id) || is_chrome_page(&t.url) {
                continue;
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
            // Per-session proxy is a Dev-edition feature; the general build only has the global proxy.
            let sproxy = sess
                .and_then(|s| s.proxy.clone())
                .filter(|_| b.settings.effective().isolated_accounts);
            // Fail closed: never fall back to a direct connection for a proxy that cannot be used.
            let refuse = match &sproxy {
                Some(p) if valid_proxy(p).is_err() => Some(format!(
                    "Invalid proxy for session {}",
                    sess.map_or("?", |s| &s.name)
                )),
                None if self.global_bad => {
                    Some("Invalid global proxy: tabs not loaded".to_string())
                }
                _ => None,
            };
            if let Some(msg) = refuse {
                tracing::error!("{msg}");
                let _ = self.proxy.send_event(Ev::Toast("error", msg));
                let _ = self.proxy.send_event(Ev::Crashed(t.id.clone()));
                continue;
            }
            let start =
                (url == crate::browser::BLANK).then(|| crate::newtab::page(&b.settings.theme));
            match self.build_page(win, &t.id, &profile, sproxy.as_deref(), false, start) {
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
        // A tab on the start page or Settings may own a view (Back leads to its page): it stays hidden.
        let active = b.active_tab_id.as_deref().filter(|id| b.shows_page(id));
        let rect = self.page_rect();
        let overlay = self.overlay || self.held;
        let key = Some((self.page_layout(), self.size));
        let holes = self.page_holes();
        for (id, e) in self.map.iter_mut() {
            let show = Some(id.as_str()) == active && !overlay;
            if show && (e.at != key || !e.visible) {
                let _ = e.view.set_bounds(rect);
                e.at = key;
            }
            // Before showing: a menu that is open during a tab switch must not be covered for a frame.
            if show && e.holes != holes {
                platform::cut_holes(&e.view, &holes);
                e.holes.clone_from(&holes);
            }
            if show != e.visible {
                let _ = e.view.set_visible(show);
                // Keys go to the focused window, also when it is closed to input.
                if show && !e.locked {
                    let _ = e.view.focus();
                }
                e.visible = show;
            }
        }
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
        let rect = self.page_rect();
        let key = Some((self.page_layout(), self.size));
        let holes = self.page_holes();
        for e in self.map.values_mut().filter(|e| e.visible) {
            if e.at != key {
                let _ = e.view.set_bounds(rect);
                e.at = key;
            }
            if e.holes != holes {
                platform::cut_holes(&e.view, &holes);
                e.holes.clone_from(&holes);
            }
        }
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

/// Environment folder name for a session proxy ("" = the default environment).
pub fn env_of(proxy: Option<&str>) -> String {
    proxy.map(proxy_dir).unwrap_or_default()
}

/// Pending-sweep entry limited to one environment: `<profile>@<env>` (plain `<profile>` = every environment).
pub fn env_entry(profile: &str, env: &str) -> String {
    format!("{profile}@{env}")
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
    }

    #[test]
    fn sweep_is_env_scoped() {
        let d = std::env::temp_dir().join(format!("dl-sweep-{}", std::process::id()));
        let id = "s-1234567890";
        for env in ["", "proxy-aa"] {
            std::fs::create_dir_all(d.join(env).join("EBWebView").join(id)).unwrap();
        }
        assert!(sweep_profiles(&d, &[env_entry(id, "proxy-aa")]).is_empty());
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
