//! Glue: dispatches UI commands and webview events onto `Browser`, then reconciles views,
//! persists, and pushes a full state snapshot to the chrome view.
use crate::automation::{Kind, Req};
use crate::webviews::{self, Env};
use crate::{
    browser::Browser,
    ipc::{self, Cmd, Msg, WindowAction},
    model::*,
    platform::{self, Nav},
    store::{Store, WindowRect},
    webviews::{allowed_nav, sweep_profiles, Views},
    Ev, PageMenu,
};
use std::sync::atomic::Ordering;
use std::{
    cell::RefCell,
    collections::{HashMap, VecDeque},
    time::{Duration, Instant},
};
use tao::{
    event_loop::EventLoopProxy,
    window::{ResizeDirection, Window},
};
use wry::WebView;

mod agentcmd;
mod aside;
mod askcmd;
mod cdp;
mod extcmd;
mod extcopy;
mod extpanel;
mod extwin;
pub mod guard;
pub mod intercept;
pub mod logincmd;
mod momentcmd;
mod netcmd;
pub mod netexport;
mod pagecmd;
mod perfcmd;
mod pointcmd;
pub mod profilecmd;
pub mod scriptcmd;
pub mod sessionio;
mod shieldcmd;
mod sitecmd;
pub mod toolcmd;
use netcmd::NetState;
use shieldcmd::ShieldState;

/// Debounce for persist + state push on high-frequency webview events.
const FLUSH_EVERY: Duration = Duration::from_millis(150);
/// A headless run without any command for this long ends by itself.
const HEADLESS_FOR: Duration = Duration::from_secs(30 * 60);
/// Where the window of a headless run is (physical px): outside every screen.
pub const OFF_SCREEN: i32 = -20_000;

/// `FLUX_BENCH=1` turns on periodic benchmark samples (`bench: process_tree_mb`) in the log.
fn bench_enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("FLUX_BENCH").as_deref() == Ok("1"))
}

/// At most `max` events per `span`.
pub struct RateLimiter {
    max: usize,
    span: Duration,
    hits: VecDeque<Instant>,
}

impl RateLimiter {
    pub fn new(max: usize, span: Duration) -> Self {
        Self {
            max,
            span,
            hits: VecDeque::new(),
        }
    }
    pub fn allow(&mut self, now: Instant) -> bool {
        while self
            .hits
            .front()
            .is_some_and(|t| now.duration_since(*t) >= self.span)
        {
            self.hits.pop_front();
        }
        if self.hits.len() >= self.max {
            return false;
        }
        self.hits.push_back(now);
        true
    }
}

/// Pending mailto:/tel: launches awaiting the user's confirmation (valid 60s, single use).
#[derive(Default)]
pub struct ExtReqs(Vec<(String, String, Instant)>);

impl ExtReqs {
    pub fn issue(&mut self, url: &str, now: Instant) -> String {
        self.0
            .retain(|(_, _, t)| now.duration_since(*t) < Duration::from_secs(60));
        let id = new_id();
        if self.0.len() >= 8 {
            self.0.remove(0); // the oldest prompt expires, never the one just shown
        }
        self.0.push((id.clone(), url.to_string(), now));
        id
    }
    pub fn take(&mut self, id: &str, url: Option<&str>, now: Instant) -> Option<String> {
        let i = self.0.iter().position(|(i, u, t)| {
            i == id
                && url.is_none_or(|x| x == u)
                && now.duration_since(*t) < Duration::from_secs(60)
        })?;
        Some(self.0.remove(i).1)
    }
}

pub struct App {
    pub win: Window,
    pub b: Browser,
    store: Store,
    views: Views,
    chrome: WebView,
    proxy: EventLoopProxy<Ev>,
    /// Hash of the last state message, so an unchanged state is not sent again.
    sent_state: Option<u64>,
    /// `Browser::{history_rev, bookmarks_rev}` the UI already has.
    sent_revs: Option<(u64, u64)>,
    sent_metrics: Option<Metrics>,
    /// Running find: (tab, text). The same text again steps through the matches.
    find: Option<(String, String)>,
    /// Window state to go back to when a fullscreen video ends.
    full_before: bool,
    /// Tab whose page is in element fullscreen.
    full_tab: Option<String>,
    /// The chrome view must be rebuilt (the WebView2 browser process ended).
    chrome_dead: bool,
    /// Private profiles already on the "delete at next start" list.
    temp_saved: std::collections::BTreeSet<String>,
    /// Browser processes seen at shutdown, before the views were destroyed.
    exit_pids: Vec<u32>,
    pending_profiles: Vec<String>,
    app_mem: Option<f64>,
    /// When the two memory numbers were read last.
    mem_at: Option<Instant>,
    signins: crate::signin::SignIns,
    /// Descendant-process memory, refreshed off the UI thread every tick (f64 bits; NaN = unknown).
    /// `platform::browser_mem_mb`, measured off the UI thread.
    browser_mem: std::sync::Arc<[std::sync::atomic::AtomicU64; 2]>,
    window_dirty: bool,
    flush_due: Option<Instant>,
    popups: HashMap<String, RateLimiter>,
    ext: ExtReqs,
    ext_limit: RateLimiter,
    /// Last command/event error toast, so automation replies can report failure.
    err: RefCell<Option<String>>,
    /// Shown once the UI says Ready (e.g. database recovery notice).
    pub startup_toast: Option<String>,
    /// Set by window "close"/CloseRequested; the event loop then runs `shutdown` and exits.
    pub quit: bool,
    pub update: crate::update::Updater,
    default_browser: Option<&'static str>,
    /// The profile belongs to a test or an agent (`agent_profile`).
    for_agents: bool,
    focused: bool,
    last_max: bool,
    /// UI declared it applies `tab_patch` (Ready { patches: true }).
    patches: bool,
    /// Websites cleared since the start: session, website, when (`drop_cleared`).
    cleared: Vec<(String, crate::site::Site, i64)>,
    /// The chrome UI has sent Ready at least once; `unready` counts the checks while waiting for it.
    ui_ready: bool,
    /// Page zoom per tab (not persisted; a missing entry is 100%).
    zoom: std::collections::HashMap<String, f64>,
    unready: u8,
    /// Tabs changed by title/url/loading/favicon/nav events since the last push.
    patched: std::collections::BTreeSet<String>,
    /// A full snapshot is owed (something other than a tab-field event called `touch`).
    full_due: bool,
    net: NetState,
    cdp: cdp::CdpState,
    shield: ShieldState,
    xt: extcmd::ExtState,
    perf: crate::perf::Perf,
    aside: aside::Aside,
    background_rev: u64,
    glass_on: bool,
    /// The local automation API; `None` while agent control is off (docs/MCP.md).
    agents: Option<crate::automation::Server>,
    guard: guard::Guard,
    /// What the UI was last told: an agent is working.
    agent_active: bool,
    /// What the tab strip shows about agents, and which pages are closed to the user's input.
    agent_marks: agentcmd::Marks,
    /// Close when this process ends (`FLUX_OWNER`, agent profiles only).
    owner: Option<u32>,
    /// Started without a window on screen (`FLUX_HEADLESS=1`), and whether it still is.
    headless: Option<bool>,
    /// When the views were rebuilt after the browser process ended.
    rebuilt: Option<Instant>,
    /// Hidden views of profiles without an open page, while their permissions are read or changed.
    perm_views: Vec<(String, WebView)>,
    /// Tab the DevTools were just asked for.
    devtools_for: Option<(String, Instant)>,
    /// Its DevTools open as soon as its page is there.
    devtools_wait: Option<String>,
    /// Store page that has our install button: tab, address, state of the button.
    store_page: Option<(String, String, &'static str)>,
    /// Tab and world of the last page check (toolcmd.rs).
    tools_check: Option<(String, i64)>,
    /// Whether Flux started with a global proxy, and with a global DNS server.
    start_net: (bool, bool),
    /// The settings this run started with that count only at a start.
    started: crate::model::AtStart,
    ua_firefox: u32,
    asks: askcmd::Asks,
    moments: momentcmd::Moments,
    points: pointcmd::Points,
    scripts: scriptcmd::Hosts,
    lock: profilecmd::Lock,
    logins: logincmd::LoginState,
}

/// Theme and glass of the window. Set before it is shown, so that it never appears in the wrong colour.
pub fn window_look(win: &Window, s: &Settings) -> bool {
    use tao::platform::windows::WindowExtWindows;
    win.set_theme(match s.theme.as_str() {
        "light" => Some(tao::window::Theme::Light),
        "dark" => Some(tao::window::Theme::Dark),
        _ => None,
    });
    let on = platform::set_glass(win.hwnd(), s.glass);
    win.set_background_color(Some(backdrop(win, on, &s.dark_shade)));
    on
}

/// What shows where the interface has not drawn yet. Black is what the system draws its glass through.
fn backdrop(win: &Window, glass: bool, shade: &str) -> (u8, u8, u8, u8) {
    if glass {
        (0, 0, 0, 0)
    } else {
        crate::webviews::bg(win.theme() == tao::window::Theme::Dark, shade)
    }
}

/// Room that the UI keeps for a native view (x, y, w, h); `None` = there is none.
fn area(r: [f64; 4]) -> Option<[f64; 4]> {
    let ok = |v: &f64| v.is_finite() && (0.0..=20_000.0).contains(v);
    (r.iter().all(ok) && r[2] >= 1.0 && r[3] >= 1.0).then_some(r)
}

/// A link that another program, or the website chosen in Settings, opens.
fn is_app_link(url: &str) -> bool {
    let scheme = url.split(':').next().unwrap_or("");
    ["mailto", "tel"]
        .iter()
        .any(|s| scheme.eq_ignore_ascii_case(s))
}

impl App {
    pub fn new(
        win: Window,
        glass_on: bool,
        proxy: EventLoopProxy<Ev>,
        store: Store,
        mut b: Browser,
        data_dir: std::path::PathBuf,
    ) -> wry::Result<Self> {
        let mut pending: Vec<String> = store
            .kv_get("pending_profile_deletes")
            .ok()
            .flatten()
            .and_then(|j| serde_json::from_str(&j).ok())
            .unwrap_or_default();
        // Profiles from temporary sessions discarded at load + anything left over from last run.
        // No WebView exists yet so their folders are free to remove: sweep on a background thread.
        pending.append(&mut b.deleted_profiles);
        {
            let (dir, p, px) = (data_dir.clone(), pending.clone(), proxy.clone());
            std::thread::spawn(move || {
                let left = sweep_profiles(&dir, &p);
                let done = p.into_iter().filter(|x| !left.contains(x)).collect();
                let _ = px.send_event(Ev::Swept(done));
            });
        }

        crate::fetch::set_proxy(b.settings.proxy.clone());
        let shield = ShieldState::new(
            data_dir.parent().unwrap_or(&data_dir),
            proxy.clone(),
            &b,
            &store,
        );
        let ua_firefox = crate::ua::firefox(&store);
        b.renew_uas(ua_firefox);
        let xt = extcmd::ExtState::new(&store, data_dir.parent().unwrap_or(&data_dir));
        // It costs memory and lets other programs in, so it opens for one run, unless the user wants it at every start.
        let asked = b.settings.effective().debug_port;
        let started = crate::model::AtStart::of(&b.settings);
        if asked && !b.settings.developer.debug_port_keep {
            b.settings.developer.debug_port = false;
            b.dirty = true;
        }
        let port = asked || data_dir.parent().is_some_and(crate::agent_debug_port);
        let root_dir = data_dir.parent().map(std::path::Path::to_path_buf);
        let root = root_dir.as_deref().unwrap_or(&data_dir);
        let update = crate::update::Updater::new(root);
        let default_browser = crate::links::default_browser();
        let for_agents = crate::agent_profile(root);
        let start_net = (b.settings.proxy.is_some(), b.settings.dns_server.is_some());
        let mut views = Views::new(
            data_dir,
            proxy.clone(),
            (b.settings.proxy.clone(), b.settings.dns_server.clone()),
            b.settings.cache.max_mb,
            port,
        );
        let l: tao::dpi::LogicalSize<f64> = win.inner_size().to_logical(win.scale_factor());
        views.size = (l.width, l.height);
        let bg = backdrop(&win, glass_on, &b.settings.dark_shade);
        let chrome = views.build_chrome(&win, cfg!(debug_assertions), bg)?;
        crate::mark("chrome view created");
        let last_max = win.is_maximized();
        let mut net = NetState::default();
        {
            net.rules = store.rules_load().unwrap_or_default();
        }
        platform::set_devtools_allowed(b.settings.effective().devtools_shortcut);
        crate::ua::set_sites(&b.settings.site_user_agents);
        crate::permissions::set_never(&b.settings.never_ask);
        let perf = crate::perf::Perf::new(views.data_dir.parent().map(|p| p.to_path_buf()));
        let mut app = Self {
            win,
            b,
            store,
            views,
            chrome,
            proxy,
            sent_state: None,
            sent_revs: None,
            sent_metrics: None,
            find: None,
            full_before: false,
            full_tab: None,
            chrome_dead: false,
            temp_saved: Default::default(),
            exit_pids: vec![],
            pending_profiles: pending,
            app_mem: platform::app_mem_mb(),
            mem_at: None,
            signins: Default::default(),
            browser_mem: std::sync::Arc::new(
                [f64::NAN; 2].map(|v| std::sync::atomic::AtomicU64::new(v.to_bits())),
            ),
            window_dirty: false,
            flush_due: None,
            popups: HashMap::new(),
            ext: ExtReqs::default(),
            ext_limit: RateLimiter::new(1, Duration::from_secs(3)),
            err: RefCell::new(None),
            startup_toast: None,
            quit: false,
            update,
            default_browser,
            for_agents,
            focused: true,
            last_max,
            patches: false,
            ui_ready: false,
            zoom: Default::default(),
            unready: 0,
            cleared: vec![],
            patched: Default::default(),
            full_due: false,
            net,
            cdp: Default::default(),
            shield,
            xt,
            perf,
            aside: Default::default(),
            background_rev: crate::assets::background_rev(),
            glass_on,
            agents: None,
            guard: Default::default(),
            agent_active: false,
            agent_marks: Default::default(),
            headless: None,
            owner: root_dir
                .as_deref()
                .filter(|r| crate::agent_profile(r))
                .and_then(|_| std::env::var("FLUX_OWNER").ok()?.parse().ok()),
            rebuilt: None,
            perm_views: vec![],
            devtools_for: None,
            devtools_wait: None,
            store_page: None,
            tools_check: None,
            start_net,
            started,
            ua_firefox,
            asks: Default::default(),
            moments: Default::default(),
            points: Default::default(),
            scripts: Default::default(),
            lock: Default::default(),
            logins: Default::default(),
        };
        app.vault_start();
        app.save_pending();
        app.load_tab_sleep();
        app.load_notifies();
        app.load_habits();
        app.ext_init();
        crate::mark("extensions initialised");

        let now = now_ms();
        if app.b.settings.startup == "new_tab" && !app.b.tabs.is_empty() {
            app.b.start_fresh(now);
        }
        match app.b.active_tab_id.clone() {
            Some(id) if app.b.tab(&id).is_some() => {
                app.b.activate(&id, now);
            }
            _ if app.b.tabs.is_empty() => {
                let _ = app.b.new_tab(None, None, None, None, now);
            }
            _ => {}
        }
        app.finish();
        app.port_page(now);
        crate::mark("first tab view created");
        Ok(app)
    }

    /// The debugging port belongs to the pages' browser process, and the start page needs none. So with the port
    /// switched on there is one real blank page from the start, for a script to connect to (OD-022).
    fn port_page(&mut self, now: i64) {
        if self.views.debug_port.is_none() || self.views.count() > 0 {
            return;
        }
        let left = self.b.tabs.iter().find(|t| t.url == crate::browser::HELPER);
        let id = match left.map(|t| t.id.clone()) {
            Some(id) => id,
            None => {
                // Never a private session or one with its own proxy or DNS server (those have no port).
                let s = self.b.sessions.iter().find(|s| {
                    !s.temporary && s.space.is_none() && s.proxy.is_none() && s.dns_server.is_none()
                });
                let Some(sid) = s.map(|s| s.id.clone()) else {
                    return;
                };
                self.b.restore_tab(crate::browser::HELPER, &sid, now)
            }
        };
        // In front: a hidden page draws nothing, so a script could not take a screenshot of it.
        self.b.activate(&id, now);
        self.finish();
    }

    // ---------- outgoing ----------

    fn send(&self, msg: &Msg) {
        match serde_json::to_string(msg) {
            Ok(j) => self.eval(&j),
            Err(e) => tracing::error!("serialize msg: {e}"),
        }
    }

    pub fn toast(&self, level: &str, text: &str) {
        if level == "error" {
            *self.err.borrow_mut() = Some(text.to_string());
        }
        self.send(&Msg::Toast { level, text });
    }

    /// Send the state if it differs from what the UI has. History and bookmarks can be large and rarely
    /// change, and the memory numbers change all the time: each travels only when it has to.
    fn push_state(&mut self) {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mem = |i: usize| {
            Some(f64::from_bits(self.browser_mem[i].load(Ordering::Relaxed)))
                .filter(|v| !v.is_nan())
        };
        let m = Metrics {
            app_mem_mb: self.app_mem,
            browser_mem_mb: mem(0),
            total_mem_mb: mem(1),
            live_webviews: self.views.count(),
            cache_mb: self.perf.cache_mb,
            cache_freed_mb: Some(self.perf.freed_mb),
        };
        let mut st = self.b.state_lite(Metrics::default());
        // A helper lives for a moment, without a place in the tab strip (`sessionio::carrier`).
        let front = &self.b.active_tab_id;
        st.tabs.retain(|t| {
            t.workspace_id != crate::browser::AGENT_SPACE
                && (t.url != crate::browser::HELPER || front.as_ref() == Some(&t.id))
        });
        self.fill_state(&mut st, false);
        let revs = (self.b.history_rev, self.b.bookmarks_rev);
        let mut stale = vec!["metrics"];
        if self.sent_revs.is_some_and(|r| r.0 == revs.0) {
            stale.push("history");
        } else {
            st.history = self.b.history.clone();
        }
        if self.sent_revs.is_some_and(|r| r.1 == revs.1) {
            stale.push("bookmarks");
        } else {
            st.bookmarks = self.b.bookmarks.clone();
        }
        let msg = Msg::State {
            state: &st,
            stale: &stale,
        };
        match serde_json::to_string(&msg) {
            Ok(j) => {
                let mut h = DefaultHasher::new();
                j.hash(&mut h);
                let h = Some(h.finish());
                if self.sent_state != h {
                    self.sent_state = h;
                    self.sent_revs = Some(revs);
                    self.eval(&j);
                }
            }
            Err(e) => tracing::error!("serialize state: {e}"),
        }
        if self.sent_metrics.as_ref() != Some(&m) {
            self.send(&Msg::Metrics { metrics: &m });
            self.sent_metrics = Some(m);
        }
    }

    fn eval(&self, json: &str) {
        let _ = self
            .chrome
            .evaluate_script(&format!("window.__flux&&window.__flux.receive({json})"));
    }

    fn snapshot(&self, m: Metrics) -> State {
        let mut st = self.b.state(m);
        self.fill_state(&mut st, true);
        // Only agents get this one.
        self.b.without_secret(&mut st);
        if self
            .b
            .active_tab_id
            .as_deref()
            .is_some_and(|t| self.is_secret(t))
        {
            st.ext_panel = None;
        }
        self.guard_hide(&mut st);
        st
    }

    fn fill_state(&self, st: &mut State, agent: bool) {
        self.net_fill_state(st);
        self.shield_fill_state(st, agent);
        self.ext_fill_state(st);
        st.background_rev = self.background_rev;
        st.glass_on = self.glass_on;
        st.ua_firefox = self.ua_firefox;
        st.agent = self.agents.as_ref().map(|a| crate::model::AgentView {
            tabs: self.agent_marks.clone(),
            names: match agent || self.agent_marks.is_empty() {
                true => Default::default(),
                false => guard::lock(&a.board()).names(self.agent_marks.keys()),
            },
            ..a.view()
        });
        st.debug_port = self.views.debug_port;
        let shared = crate::webviews::SHARE_PROCESS.load(std::sync::atomic::Ordering::Relaxed);
        st.restart = self
            .started
            .stale(&self.b.settings, shared, self.views.debug_port.is_some());
        st.update = Some(self.update.view.clone());
        st.default_browser = self.default_browser;
        let own = self.b.settings.devtools_side == "window";
        st.devtools = self
            .views
            .docks
            .iter()
            .filter(|d| own || d.docked())
            .map(|d| d.tab.clone())
            .collect();
        for t in &mut st.tabs {
            t.error = self.b.errors.get(&t.id).copied();
        }
        st.window = WindowState {
            maximized: self.win.is_maximized(),
            focused: self.focused,
            fullscreen: self.win.fullscreen().is_some(),
        };
        self.b.mask(st);
    }

    /// Mark state changed; persist + push happen at most every `FLUSH_EVERY`.
    fn touch(&mut self) {
        self.full_due = true;
        self.touch_tab(None);
    }

    /// Like `touch` for events that only change one tab's fields: pushed as a `tab_patch` when the UI supports it.
    fn touch_tab(&mut self, id: Option<&str>) {
        if let Some(id) = id {
            self.patched.insert(id.to_string());
        }
        self.flush_due
            .get_or_insert_with(|| Instant::now() + FLUSH_EVERY);
    }

    pub fn flush_due(&self) -> Option<Instant> {
        let extra = [self.net.due, self.net.boot_due(), self.logins.due()];
        [self.flush_due, extra[0], extra[1], extra[2]]
            .into_iter()
            .flatten()
            .min()
    }

    fn flush_if_due(&mut self) {
        if self.logins.due().is_some_and(|d| Instant::now() >= d) {
            self.login_due();
        }
        {
            if self.net.boot_due().is_some_and(|d| Instant::now() >= d) {
                self.boot_expire();
            }
            if self.net.due.is_some_and(|d| Instant::now() >= d) {
                self.net_flush();
            }
        }
        if self.flush_due.is_some_and(|d| Instant::now() >= d) {
            if self.patches && !self.full_due {
                self.flush_patches();
            } else {
                self.finish();
            }
        }
    }

    /// Persist, then send only the changed fields of the touched tabs (no view reconcile, no snapshot).
    fn flush_patches(&mut self) {
        self.flush_due = None;
        // The UI is about to differ from the last full state, so that one may be needed again.
        self.sent_state = None;
        self.persist();
        for id in std::mem::take(&mut self.patched) {
            let shown = |t: &&crate::model::Tab| {
                t.workspace_id != crate::browser::AGENT_SPACE && !self.b.tab_locked(&id)
            };
            let Some(t) = self.b.tab(&id).filter(shown) else {
                continue; // what happens behind the lock or out of sight is not told
            };
            let Ok(serde_json::Value::Object(all)) = serde_json::to_value(t) else {
                continue;
            };
            let mut fields: serde_json::Map<_, _> = [
                "url",
                "title",
                "favicon",
                "state",
                "can_go_back",
                "can_go_forward",
                "shield_blocked",
                "audible",
                "muted",
            ]
            .into_iter()
            .filter_map(|k| Some((k.to_string(), all.get(k)?.clone())))
            .collect();
            // Not part of the saved tab (`net_fill_state`).
            fields.insert("zoom".into(), serde_json::json!(self.zoom.get(&id)));
            fields.insert(
                "net_held".into(),
                serde_json::json!(self.net.icpt.count(&id)),
            );
            self.send(&Msg::TabPatch { id: &id, fields });
        }
    }

    fn persist(&mut self) {
        if self.b.dirty {
            self.b.dirty = false;
            let st = self.saved_state();
            if let Err(e) = self.store.save(&st) {
                tracing::error!("persist failed: {e}");
            }
        }
    }

    /// Profiles to delete at the next start. Open private profiles are on the list from the moment they
    /// exist, so a crash or a killed process cannot leave private cookies on disk for good.
    pub(super) fn save_pending(&self) {
        let all: std::collections::BTreeSet<&String> = self
            .pending_profiles
            .iter()
            .chain(&self.temp_saved)
            .collect();
        if let Err(e) = self.store.kv_set(
            "pending_profile_deletes",
            &serde_json::to_string(&all).unwrap_or_default(),
        ) {
            tracing::error!("could not save the profile deletion list: {e}");
        }
    }

    /// After every mutation: queue profile deletions (needs live views), reconcile views, persist, notify UI.
    fn finish(&mut self) {
        self.finish_inner(true, None);
    }

    /// `persist = false`: the SQLite write is left to the next flush, off the latency-critical path.
    /// `shown`: start of a tab switch; logs `bench: tab_activate` once the native view is shown (before the
    /// state push to the chrome).
    fn finish_inner(&mut self, persist: bool, shown: Option<Instant>) {
        // Before their profile is let go of.
        self.ext_windows_check();
        self.ext_panels_check();
        let dead: Vec<String> = std::mem::take(&mut self.b.deleted_profiles);
        self.flush_due = None;
        self.full_due = false;
        self.patched.clear();
        let temp: std::collections::BTreeSet<String> = self
            .b
            .sessions
            .iter()
            .filter(|s| s.temporary)
            .map(|s| s.profile.clone())
            .collect();
        let had = !dead.is_empty() || temp != self.temp_saved;
        self.temp_saved = temp;
        for p in dead {
            let marked = self.views.delete_profile(&p);
            tracing::info!("profile {p} deletion queued (Profile.Delete via webview: {marked})");
            self.pending_profiles.push(p);
        }
        let b = &self.b;
        // Accounts are in it too, see `ExtEv::OpenTab`.
        let account = |p: &str| b.sessions.iter().any(|s| s.profile == p);
        self.popups.retain(|id, _| {
            let id = id.strip_prefix(extwin::CHANGE).unwrap_or(id);
            b.tab(id).is_some() || account(id)
        });
        if self.views.page_full && !self.full_tab_active() {
            self.leave_page_full();
        }
        self.b.drop_stale_errors();
        self.b.splits_tidy(now_ms());
        crate::notify::set_rules(&self.b.sessions);
        let created = self.views.sync(&self.win, &self.b);
        if !created.is_empty() {
            self.devtools_watch();
        }
        self.vault_tick();
        self.permissions_sweep();
        let live = self.views.ids();
        self.downloads_lost(|id| live.iter().any(|t| t == id));
        let private = self.b.sessions.iter().any(|s| s.discreet() && !s.locked());
        if !private && crate::downloads::forget_private() {
            self.send_downloads();
        }
        self.shield_views_created(&created);
        self.perf_views_created(&created);
        self.ext_views_created(&created);
        {
            self.net_views_created(created);
            self.net_prune();
        }
        if had {
            // Folders are locked while views live; they are swept at shutdown / next start.
            self.save_pending();
        }
        self.perf_restore_active();
        self.ext_works_draw();
        self.store_refresh();
        self.login_sync();
        if let Some(t0) = shown {
            tracing::info!(
                "bench: tab_activate {:.1}",
                t0.elapsed().as_secs_f64() * 1e3
            );
        }
        self.push_state();
        if persist {
            self.persist();
        } else if self.b.dirty {
            self.flush_due = Some(Instant::now() + FLUSH_EVERY);
        }
    }

    // ---------- window ----------

    pub fn resized(&mut self) {
        let l: tao::dpi::LogicalSize<f64> =
            self.win.inner_size().to_logical(self.win.scale_factor());
        if self.win.is_minimized() || l.width < 1.0 {
            return;
        }
        self.views.size = (l.width, l.height);
        self.views.scale = self.win.scale_factor();
        let _ = self.chrome.set_bounds(self.views.full_rect());
        self.views.relayout();
        self.agents_resized();
        self.ext_works_draw();
        self.ext_close_popup();
        self.window_dirty = true;
        let maxed = self.win.is_maximized();
        if maxed != self.last_max {
            self.last_max = maxed;
            self.push_state();
        }
    }

    /// The keyboard to who had it: the chrome, or the page in front.
    fn keys_back(&self) {
        match self.b.active_tab_id.as_deref() {
            Some(a) if self.shows_page(a) && !platform::CHROME_KEYS.get() => {
                self.views.focus_page(Some(a))
            }
            _ => {
                let _ = self.chrome.focus();
            }
        }
    }

    pub fn focus_changed(&mut self, focused: bool) {
        if self.focused != focused {
            self.focused = focused;
            crate::procs::set_focused(focused);
            if focused {
                // The user may come back from the settings of Windows.
                self.default_browser = crate::links::default_browser();
                self.aside_check();
            }
            self.seen();
            self.push_state();
        }
    }

    pub fn moved(&mut self) {
        self.window_dirty = true;
    }

    /// `tab` is the tab the picture was taken of. The user may be on another one by now, which must not show it.
    fn behind(&mut self, tab: &str, jpeg: Option<Vec<u8>>) {
        let now = self.b.active_tab_id.as_deref() == Some(tab) && self.shows_page(tab);
        let rev = match jpeg {
            Some(j) if now && !self.views.holes.is_empty() => crate::assets::set_behind(j),
            _ => {
                crate::assets::set_behind(vec![]);
                0
            }
        };
        self.send_json(&serde_json::json!({"type": "behind", "rev": rev}));
    }

    /// Theme and glass of the window itself, as the settings say.
    pub fn apply_look(&mut self) {
        self.glass_on = window_look(&self.win, &self.b.settings);
        let _ = self.chrome.set_background_color(backdrop(
            &self.win,
            self.glass_on,
            &self.b.settings.dark_shade,
        ));
    }

    pub fn window(&self) -> &Window {
        &self.win
    }

    /// Put the window far outside every screen: pages keep drawing, nobody sees them, and there is no taskbar button.
    pub fn go_headless(&mut self) {
        use tao::platform::windows::WindowExtWindows;
        self.headless = Some(true);
        let _ = self.win.set_skip_taskbar(true);
        self.win
            .set_outer_position(tao::dpi::PhysicalPosition::new(OFF_SCREEN, OFF_SCREEN));
    }

    /// The user started Flux while it ran without a window: from now on the window is theirs, no agent can hide it.
    pub fn user_opened(&mut self) {
        self.go_on_screen();
        self.headless = None;
    }

    /// A link or file of another program: always a normal tab of Main, whatever is in front (OD-051, OD-052).
    pub fn open_link(&mut self, url: &str) {
        let Some(url) = crate::links::web(url).or_else(|| crate::links::open_file(url)) else {
            return;
        };
        self.user_opened();
        let main = Some(SessionMode::Main);
        let r = self.b.new_tab(Some(&url), main, None, None, now_ms());
        self.report(r);
        self.finish();
    }

    /// The end of a headless run, for as long as the agent likes.
    pub fn go_on_screen(&mut self) {
        use tao::platform::windows::WindowExtWindows;
        if self.headless != Some(true) {
            return;
        }
        self.headless = Some(false);
        let _ = self.win.set_skip_taskbar(false);
        self.win
            .set_outer_position(tao::dpi::PhysicalPosition::new(80, 60));
        self.win.set_focus();
        self.window_dirty = true;
    }

    fn save_window(&mut self) {
        if !self.window_dirty || self.win.is_minimized() || self.headless == Some(true) {
            return;
        }
        self.window_dirty = false;
        let maximized = self.win.is_maximized();
        let (Ok(pos), size) = (self.win.outer_position(), self.win.inner_size()) else {
            return;
        };
        // Keep the last normal rect when maximized.
        let prev: Option<WindowRect> = self
            .store
            .kv_get("window")
            .ok()
            .flatten()
            .and_then(|j| serde_json::from_str(&j).ok());
        let r = if maximized {
            WindowRect {
                maximized,
                ..prev.unwrap_or(WindowRect {
                    x: pos.x,
                    y: pos.y,
                    w: size.width,
                    h: size.height,
                    maximized,
                })
            }
        } else {
            WindowRect {
                x: pos.x,
                y: pos.y,
                w: size.width,
                h: size.height,
                maximized,
            }
        };
        let _ = self
            .store
            .kv_set("window", &serde_json::to_string(&r).unwrap_or_default());
    }

    /// Periodic (~5s): suspension policy, metrics, window rect flush.
    fn tick(&mut self) {
        if !self.ui_ready {
            self.unready = self.unready.saturating_add(1);
            // The chrome's one-shot Ready can be lost. Not `reload`: before the first page is there that loads
            // about:blank again and ends the way to the interface.
            if RETRY_UI.contains(&self.unready) {
                tracing::warn!(
                    "chrome UI not ready after {} checks; loading it again",
                    self.unready
                );
                let _ = self.chrome.load_url(webviews::CHROME_AGAIN);
            }
            // The interface does not start. The pages must not stay hidden with it.
            if self.unready > SHOW_PAGES && std::mem::take(&mut self.views.held) {
                self.finish();
            }
        }
        let playing = self.views.playing();
        self.sleep_and_freeze(&playing);
        let old = |t: Instant| t.elapsed() >= crate::perf::QUIET_EVERY;
        if !self.quiet() || self.mem_at.is_none_or(old) {
            self.mem_at = Some(Instant::now());
            self.app_mem = platform::app_mem_mb();
            let slot = self.browser_mem.clone();
            let app_mb = self.app_mem;
            std::thread::spawn(move || {
                let (v, all) = platform::browser_mem_mb().unwrap_or((f64::NAN, f64::NAN));
                slot[0].store(v.to_bits(), Ordering::Relaxed);
                slot[1].store(all.to_bits(), Ordering::Relaxed);
                // Benchmarks (FLUX_BENCH=1): process tree working set = this process + every descendant.
                if bench_enabled()
                    && let Some(a) = app_mb.filter(|_| v.is_finite())
                {
                    tracing::info!("bench: process_tree_mb {:.0}", a + v);
                }
            });
        }
        if self.signins.sweep(&self.b) {
            self.send_sign_ins();
        }
        self.agents_rest();
        self.guard_tick();
        self.moments_sweep();
        self.script_hosts_tick();
        self.secret_tick();
        self.vault_tick();
        // The program that started this browser for itself is gone, and nobody else can close it.
        if self.owner.is_some_and(|p| !platform::process_alive(p)) {
            self.quit = true;
        }
        if crate::single::asked_to_show(&self.win) {
            self.user_opened();
        }
        // Nobody sees a browser without a window, so nobody would close it either.
        let forgotten = self.agents.as_ref().is_none_or(|a| {
            a.idle() > HEADLESS_FOR
                && crate::START
                    .get()
                    .is_some_and(|t| t.elapsed() > HEADLESS_FOR)
        });
        if self.headless == Some(true) && forgotten && !crate::downloads::running() {
            tracing::info!("headless and unused: closing");
            self.quit = true;
        }
        // The "Agent" mark in the tab strip goes out again.
        let active = self.agents.as_ref().is_some_and(|a| a.view().active);
        if std::mem::replace(&mut self.agent_active, active) != active {
            self.b.dirty = true;
        }
        self.aside_tick(&playing);
        self.b.habits_tick(self.in_front(), now_ms());
        self.save_habits();
        self.perf_tick(&playing);
        self.ext_tick();
        // Not in the profile of a test or an agent: those come and go.
        if self.b.settings.auto_update && self.update.due() && !self.for_agents {
            self.update.check(self.proxy.clone());
            self.b.dirty = true;
            if self.b.settings.developer_mode && crate::ua::fetch_due(&self.store) {
                crate::ua::fetch_firefox(self.proxy.clone());
            }
        }
        self.save_window();
        if self.chrome_dead {
            self.rebuild_chrome();
        }
        self.finish();
    }

    /// The WebView2 browser process ended and took every view with it: build them again. The state lives
    /// in Rust, so tabs, groups and settings are all still there.
    fn rebuild_chrome(&mut self) {
        self.views.destroy_all();
        self.downloads_lost(|_| false);
        self.ext_views_lost();
        self.perm_views.clear();
        self.rebuilt = Some(Instant::now());
        let bg = backdrop(&self.win, self.glass_on, &self.b.settings.dark_shade);
        match self
            .views
            .build_chrome(&self.win, cfg!(debug_assertions), bg)
        {
            Ok(v) => {
                tracing::warn!("browser process ended; views rebuilt");
                self.chrome = v;
                self.chrome_dead = false;
                self.apply_look();
                (self.ui_ready, self.unready) = (false, 0);
            }
            Err(e) => tracing::error!("could not rebuild the window: {e}"), // the next tick tries again
        }
    }

    /// The tab whose video fills the screen is still the visible one.
    fn full_tab_active(&self) -> bool {
        self.b
            .active_tab_id
            .as_deref()
            .filter(|id| self.shows_page(id))
            .is_some_and(|id| self.full_tab.as_deref() == Some(id) && self.views.get(id).is_some())
    }

    fn leave_page_full(&mut self) {
        // Left by switching tabs: the page would go on drawing its fullscreen layout.
        if let Some(v) = self.full_tab.take().and_then(|t| self.views.get(&t)) {
            let _ = v.evaluate_script("document.fullscreenElement&&document.exitFullscreen()");
        }
        self.views.page_full = false;
        if !self.full_before {
            self.win.set_fullscreen(None);
        }
        self.views.relayout();
    }

    fn set_fullscreen(&mut self, on: bool) {
        self.win
            .set_fullscreen(on.then_some(tao::window::Fullscreen::Borderless(None)));
    }

    /// Views were destroyed: their downloads ended with them.
    fn downloads_lost(&mut self, alive: impl Fn(&str) -> bool) {
        let ended = crate::downloads::view_closed(alive);
        if ended.is_empty() {
            return;
        }
        for t in ended {
            self.download_event(t, -1);
        }
        self.send_downloads();
    }

    fn send_downloads(&self) {
        self.send(&Msg::Downloads {
            items: &crate::downloads::list(|t, _| self.b.tab_locked(t)),
        });
    }

    /// Open a link of `tab` next to it, in the same session. Background = the current tab stays in front.
    /// Chromium's own source view of a page, in a tab of the same session.
    fn view_source(&mut self, tab: &str) {
        let Some((sid, url)) = self
            .b
            .tab(tab)
            .map(|t| (t.session_id.clone(), t.url.clone()))
        else {
            return;
        };
        if !url.starts_with("http://") && !url.starts_with("https://") {
            return;
        }
        let r = self.b.new_tab(
            None,
            Some(SessionMode::Existing),
            Some(&sid),
            None,
            now_ms(),
        );
        if let Ok(new) = &r {
            // Not via normalize_url: nobody can type or link to this scheme.
            self.b.set_url(new, &format!("view-source:{url}"));
        }
        self.report(r);
    }

    /// The user sends this tab somewhere: no list of sites for agents stands in the way.
    pub(crate) fn user_goes(&mut self, tab: &str) {
        if guard::user_goes(tab) {
            self.nav(tab, "stop"); // what an agent sent goes to the page that is there, not to the next
        }
    }

    /// Nobody sees the numbers of the memory: the window is minimised, and the user set no limit.
    fn quiet(&self) -> bool {
        (self.win.is_minimized() || !self.win.is_visible())
            && !self.perf.tm_on
            && !bench_enabled()
            && self.b.settings.memory_saver.ram_cap_mb.is_none()
    }

    /// The page view shows `url` now.
    fn arrive(&mut self, tab: &str, url: &str) {
        let drawn = |b: &Browser| {
            b.tab(tab)
                .is_some_and(|t| crate::browser::is_chrome_page(&t.url))
        };
        let was = drawn(&self.b);
        self.b.arrived(tab, url);
        if was != drawn(&self.b) {
            // From the start page to a website by itself, or back: its page has to be shown or hidden.
            self.full_due = true;
        }
        // Without isolated tabs nothing can be chosen, and an agent at work is not asked.
        let ask = self.b.settings.effective().isolated_accounts && !self.net.agent.recent(tab);
        if ask && self.signins.arrived(&self.b, tab, url) {
            self.send_sign_ins();
        }
    }

    fn send_sign_ins(&self) {
        self.send(&Msg::SignInAsks {
            items: &self.signins.asks,
        });
    }

    fn sign_in_with(&mut self, tab: String, session: Option<String>) {
        let r = self.signins.answer(&tab, session.as_deref());
        self.send_sign_ins();
        let go = match r {
            Ok(Some(go)) => go,
            Ok(None) => return,
            Err(e) => return self.toast("error", &e),
        };
        match self.b.sign_in_there(&go, now_ms()) {
            Ok(new) => {
                self.signins.chosen(&new, &tab);
                // The half-done sign-in ends: a window made for it closes, a tab goes back to its website
                // (not by its history: sign-in pages add entries of their own).
                self.cmd(match go.back {
                    Some(url) => Cmd::Navigate { id: tab, url },
                    None => Cmd::CloseTabs { ids: vec![tab] },
                });
            }
            Err(e) => self.toast("error", &e),
        }
        self.finish();
    }

    /// A link of `tab`. `alone`: a window the page opened for itself, which joins no group.
    fn open_from(&mut self, tab: &str, url: &str, background: bool, alone: bool) {
        if self.b.tab(tab).is_some() {
            let r = self.b.open_linked(tab, url, background, now_ms());
            if let (Ok(new), false) = (&r, alone) {
                self.b.group_linked(tab, new);
            }
            self.report(r);
        }
    }

    /// Browser process ids behind the chrome and page views (call before the views are dropped).
    pub fn browser_pids(&self) -> Vec<u32> {
        let mut v = self.views.browser_pids();
        v.extend(&self.exit_pids);
        v.extend(platform::browser_pid(&self.chrome));
        v.sort_unstable();
        v.dedup();
        v
    }

    /// Exit path: temporary sessions are removed, their profiles marked for deletion, state saved.
    pub fn shutdown(&mut self) {
        // Nobody should look at a window that no longer answers.
        self.window_dirty = true;
        self.save_window();
        platform::vanish(tao::platform::windows::WindowExtWindows::hwnd(&self.win));
        self.ext_windows_hide();
        self.win.set_visible(false);
        self.b.drop_temporary();
        let gone = std::mem::take(&mut self.b.deleted_profiles);
        self.pending_profiles.extend(gone.iter().cloned());
        self.temp_saved.clear(); // queued above
        let st = self.saved_state();
        if let Err(e) = self.store.save(&st) {
            tracing::error!("the last save failed: {e}");
        }
        self.save_pending();
        self.save_habits();
        // All is saved. From here on the engine is asked, which may take its time.
        self.exit_pids = self.browser_pids(); // the views are gone below
        crate::notify::clear_all();
        self.login_exit();
        self.agents = None;
        for p in &gone {
            self.views.delete_profile(p);
        }
        self.views.destroy_all();
        self.pending_profiles = sweep_profiles(&self.views.data_dir, &self.pending_profiles);
        self.save_pending();
    }

    // ---------- events ----------

    /// From here on pages are made only while an event of our own is handled: those are posted, never sent.
    pub fn views_wait(&mut self) {
        self.views.may_build = false;
    }

    pub fn event_may_build(&mut self, ev: Ev) {
        self.views.may_build = true;
        self.event(ev);
        self.views.may_build = false;
    }

    fn event(&mut self, ev: Ev) {
        match ev {
            Ev::Clock { tick } => {
                self.flush_if_due();
                if tick {
                    self.tick();
                }
            }
            Ev::Build => self.finish(),
            Ev::OpenLink(u) => self.open_link(&u),
            Ev::Ipc(body) => match ipc::parse(&body) {
                Ok(cmd) => {
                    if let Cmd::Navigate { id, .. }
                    | Cmd::Back { id }
                    | Cmd::Forward { id }
                    | Cmd::Reload { id, .. } = &cmd
                    {
                        self.user_goes(id);
                        self.signins.typed(id);
                    }
                    self.cmd(cmd)
                }
                // The body may carry secrets (passphrases, URLs): log only its size and command name.
                // Neither serde's message (it can quote a value).
                Err(e) => tracing::warn!(
                    "rejected ipc message ({:?}, column {}): {}",
                    e.classify(),
                    e.column(),
                    ipc_summary(&body)
                ),
            },
            Ev::Title(t, title) => {
                if !self.booting(&t) {
                    self.b.set_title(&t, &title);
                    self.title_news(&t, &title);
                }
                self.touch_tab(Some(&t));
            }
            Ev::Load(t, started, url) => {
                // The built-in start page reports as a data: URL: keep the tab's address as about:blank.
                let url = if crate::newtab::is_start_page(&url) {
                    crate::browser::BLANK.to_string()
                } else {
                    url
                };
                if !started {
                    static FIRST: std::sync::Once = std::sync::Once::new();
                    FIRST.call_once(|| crate::mark("first view load finished"));
                }
                // The initial about:blank of a booting view must not replace the tab's real URL.
                if allowed_nav(&url) && !self.booting(&t) {
                    self.arrive(&t, &url);
                    self.ext_sites();
                    if !started {
                        self.permissions_moved(&t, &url);
                        self.signins.page(&t, &url);
                    }
                }
                if started {
                    self.store_page.take_if(|p| p.0 == t);
                } else {
                    self.store_refresh();
                    // Stopped or turned into a download on an error page: the address still did not open.
                    if !self.b.errors.contains_key(&t) {
                        self.b.record_visit(&t, now_ms());
                    }
                    self.apply_site_zoom(&t, &url);
                    self.drop_cleared(&t, &url);
                    self.ext_page_loaded(&t, &url);
                    self.ext_need(&t);
                    self.ask_notifies(&t);
                }
                if started || !self.booting(&t) {
                    self.b.set_loading(&t, started);
                }
                self.perf_loaded(&t, started, &url);
                self.login_loaded(&t, !started);
                self.moment_load(&t, started, &url);
                self.point_loading(&t, started);
                if !started {
                    self.guard_loaded(&t);
                }
                self.touch_tab(Some(&t));
            }
            Ev::Ready(t) => {
                if !self.booting(&t) {
                    self.b.set_loading(&t, false);
                    self.touch_tab(Some(&t));
                    if let Some(tab) = self.b.tab(&t) {
                        self.signins.page(&t, &tab.url);
                    }
                }
                self.login_arrived(&t);
                self.login_arm(&t);
                self.moment_arm(&t);
                self.point_loading(&t, false);
                self.json_page(&t);
                if self.devtools_wait.take_if(|w| *w == t).is_some() {
                    self.devtools(&t);
                }
            }
            Ev::Url(t, url) => {
                self.guard_moved(&t, &url);
                if allowed_nav(&url) && !self.booting(&t) {
                    // The zoom of the last site must not stay on this one until it has loaded.
                    self.apply_site_zoom(&t, &url);
                    self.arrive(&t, &url);
                    self.permissions_moved(&t, &url);
                    self.store_refresh();
                    self.login_navigated(&t);
                    self.touch_tab(Some(&t));
                }
            }
            Ev::Nav(t, back, fwd) => {
                self.b.set_nav(&t, back, fwd);
                self.touch_tab(Some(&t));
            }
            Ev::Favicon(t, icon) => {
                self.b.set_favicon(&t, icon);
                self.touch_tab(Some(&t));
            }
            Ev::LoadStart(t) => {
                if let Some(a) = self.net.asked.get_mut(&t) {
                    a.1 = true;
                }
                self.intercept_release(&t); // requests of the page that is left
                self.ua_live_end(&t);
            }
            Ev::LoadError(t, e) => {
                // Our own 403 (shield/webview.rs), not one of the site.
                let top = self.shield.sh.top_of(&t);
                let e = match e {
                    Some(LoadError::Http(403))
                        if self.shield.sh.should_block(&t, &top, &top, "document") =>
                    {
                        Some(LoadError::Blocked)
                    }
                    e => e,
                };
                if e == Some(LoadError::NotFound) {
                    self.ask_network(&t, top);
                }
                match e {
                    Some(_) => self.b.forget_visit(&t, now_ms()),
                    // The name of a session is in the full state only, not in what is sent for one tab.
                    None if self.b.landed(&t) => self.touch(),
                    None => {}
                }
                if self.b.set_error(&t, e) {
                    self.finish(); // the page view hides or comes back
                }
            }
            Ev::NetworkBlocked(t, url) => {
                let same = self.shield.sh.top_of(&t) == url && self.b.errors.contains_key(&t);
                if same && self.b.set_error(&t, Some(LoadError::NetworkBlocked)) {
                    self.finish();
                }
            }
            Ev::CloseTab(t) => {
                if self.b.tab(&t).is_some() {
                    self.cmd(Cmd::CloseTabs { ids: vec![t] });
                }
            }
            Ev::NotificationClicked(n) => self.notification_clicked(n),
            Ev::NotificationClosed(n) => crate::notify::close(n),
            Ev::Permissions(Some(items)) => {
                self.perm_views.clear();
                self.send(&Msg::Permissions { items: &items });
            }
            Ev::Notifies(t, yes) => self.notifies(t, yes),
            Ev::News(t) => self.news(&t),
            Ev::PageFocus(t, _) if self.b.active_tab_id.as_deref() == Some(&t) => {
                platform::CHROME_KEYS.set(false);
            }
            Ev::PageFocus(t, press) => {
                if self.b.is_on_screen(&t) {
                    use tao::platform::windows::WindowExtWindows;
                    let at = || platform::pointer(self.win.hwnd());
                    let asked = match press {
                        platform::Press::Mouse => self.views.is_over(&t, at()),
                        platform::Press::Touch => true,
                        platform::Press::None => false,
                    };
                    if !asked {
                        // Nobody clicked there, a script or the engine took the keyboard: it goes back.
                        return self.keys_back();
                    }
                    platform::CHROME_KEYS.set(false);
                    self.views.has_keys(&t);
                    self.b.activate(&t, now_ms());
                    self.finish_inner(false, None);
                }
            }
            Ev::Permissions(None) => {
                self.permissions_list();
                self.perf.ask_again = 2;
            }
            Ev::ForgetAnswers(items) => self.forget_answers(items),
            Ev::PermissionAsks => self.send_permission_asks(),
            Ev::Devtools(win, open) => self.devtools_event(win, open),
            Ev::DevtoolsUnnamed(win) => crate::devdock::give_back(win),
            Ev::Shot(t, jpeg) => self.shot_event(&t, jpeg),
            // Reports about the old views, after the browser process ended and they were built again.
            Ev::Crashed(_)
                if self
                    .rebuilt
                    .is_some_and(|t| t.elapsed() < Duration::from_secs(1)) => {}
            Ev::Crashed(t) => {
                self.b.set_crashed(&t);
                self.views.drop_tab(&t); // the dead view would stay on screen, blank
                self.downloads_lost(|id| id != t); // now: the tab may get a new view below
                if self.views.debug_port.is_some() {
                    // The pages have a browser process of their own, so the chrome does not notice its end.
                    self.ext_views_lost();
                    self.perm_views.clear();
                }
                // Behind the lock nobody is told that something ran there.
                if !self.b.recover_crashed(&t, now_ms()) && !self.b.tab_locked(&t) {
                    self.toast(
                        "error",
                        "A page process crashed. Reload the tab to restore it.",
                    );
                }
                self.finish();
            }
            Ev::ExtPage(t, url, size) => {
                let (url, ask) = crate::ext::worker::split_ask(&url);
                let size = ask.or(size);
                if !self.b.tab_locked(&t) && self.may_ask(&t, &size) {
                    self.ext_open_page(&t, url, size);
                    self.finish();
                }
            }
            // Without a key only a page of that extension may open it, see `hook_ext_pages`. Said in the log
            // only, so that a site cannot raise messages.
            Ev::NewWindow(_, url, _)
                if url.starts_with("chrome-extension://")
                    && !crate::ext::worker::from_worker(&url).1 =>
            {
                tracing::debug!("extension page asked for without a key");
            }
            Ev::NewWindow(t, url, size) => {
                let (url, ask) = crate::ext::worker::split_ask(&url);
                let size = ask.or(size);
                let (clean, worker) = crate::ext::worker::from_worker(url);
                let (clean, key) = crate::ext::worker::split_web_key(clean);
                let key = key.map(String::from);
                let (clean, behind) = crate::ext::worker::split_behind(clean);
                let url = clean.to_string();
                if self.b.tab(&t).is_none() || self.b.tab_locked(&t) {
                    return;
                }
                if worker && self.b.profile_of(&t).is_some_and(|p| self.ext_quiet(&p)) {
                    tracing::info!(
                        "a page opened by an extension that was just added again: not shown"
                    );
                    return;
                }
                if url.starts_with("chrome-extension://") {
                    // Only with the key of that extension; anything else may come from a website.
                    let key = |id: &str| self.xt.page_key(id);
                    match crate::ext::worker::own_page(&url, key) {
                        None => tracing::info!("extension page not opened: wrong key"),
                        Some(_) if !self.may_ask_ext(&t) => {
                            tracing::warn!("extension page not opened: more than 10 in 5 seconds");
                        }
                        Some((_, page)) => self.ext_open_page(&t, &page, size),
                    }
                } else if let Some(page) = crate::ext::chrome_page(&url) {
                    // Chrome's own pages. Only an extension asks for them: a website is not let to, as in Chrome.
                    let from = self.b.tab(&t).map(|t| t.url.as_str());
                    if worker || from.is_some_and(|u| u.starts_with("chrome-extension://")) {
                        self.send(&Msg::Shortcut { action: page });
                    }
                } else if is_app_link(&url) {
                    self.blocked(&t, &url); // a link with target=_blank
                } else if !self.may_ask(&t, &size) {
                    self.toast("error", "Blocked popup: too many from this tab");
                } else if url.to_ascii_lowercase().starts_with("blob:") {
                    self.toast("error", "Blocked popup with blob: address");
                } else if !guard::popup_ok(&t, &url) {
                    self.guard_kept(&t, &url, true);
                } else if allowed_nav(&url) {
                    // Popups open as a new tab in the SAME session. We can't know whether a user gesture
                    // caused it, so only a popup from the active tab takes focus; others stay in background.
                    // Only the key says that an extension asks: a website could write the other marks.
                    let agent = key.is_some_and(|k| self.ext_agent(&k, &t));
                    let background =
                        (behind && agent) || self.b.active_tab_id.as_deref() != Some(&t);
                    let had: std::collections::HashSet<String> =
                        self.b.tabs.iter().map(|t| t.id.clone()).collect();
                    self.open_from(&t, &url, background, size.is_some());
                    let new = self.b.tabs.iter().find(|t| !had.contains(&t.id));
                    if let Some(new) = new.map(|t| t.id.clone()) {
                        if worker && url == crate::browser::BLANK {
                            self.views.real.insert(new.clone());
                        }
                        if agent {
                            self.ext_made(&new);
                        }
                        self.guard_popup(&t, &new);
                        // The page with an e-mail link is not where a sign-in at the mail website began.
                        let mail = self.b.settings.mail_links.split("{url}").next();
                        if !mail.is_some_and(|m| m.starts_with("https:") && url.starts_with(m)) {
                            self.signins.opened(&self.b, &t, &new);
                        }
                    }
                } else {
                    self.toast("error", "Blocked popup with unsupported address");
                }
                self.finish();
            }
            Ev::ChromeCrashed(all) => {
                tracing::warn!("chrome process failed (whole browser: {all})");
                self.ui_ready = false;
                crate::assets::set_behind(vec![]);
                self.views.set_holes(vec![]);
                if all {
                    self.chrome_dead = true;
                    self.rebuild_chrome();
                    self.finish();
                } else {
                    self.unready = 0;
                    let _ = self.chrome.load_url(webviews::CHROME_AGAIN);
                }
            }
            Ev::Audio(t, on, muted) => {
                self.b.set_audio(&t, on, muted);
                self.touch_tab(Some(&t));
            }
            Ev::PageFull(t, on) => {
                if on && !self.views.page_full && self.b.active_tab_id.as_deref() == Some(&t) {
                    self.full_before = self.win.fullscreen().is_some();
                    self.full_tab = Some(t);
                    self.views.page_full = true;
                    self.set_fullscreen(true);
                    self.views.relayout();
                } else if !on && self.full_tab.as_deref() == Some(&t) {
                    self.leave_page_full();
                }
                self.push_state();
            }
            Ev::Found(id, i, n) => {
                if self.find.as_ref().is_some_and(|f| f.0 == id) {
                    // WebView2 counts from 0 and uses -1 for "no active match".
                    let index = if n > 0 { i.max(0) + 1 } else { 0 };
                    self.send(&Msg::FindResult {
                        id: &id,
                        index: index.min(n),
                        count: n,
                    });
                }
            }
            Ev::PageMenu(t, act) => {
                match act {
                    PageMenu::Open(url) => self.open_from(&t, &url, true, false),
                    PageMenu::OpenMain(url) => {
                        let r = self.b.open_in_main(&t, &url, now_ms());
                        self.report(r);
                    }
                    PageMenu::OpenPrivate(url) => {
                        let r = self.b.open_private(&t, &url, now_ms());
                        self.report(r);
                    }
                    PageMenu::OpenSplit(url) => {
                        let (now, side) = (now_ms(), crate::split::Side::Right);
                        let r = self.b.open_linked(&t, &url, true, now);
                        let r = r.and_then(|new| self.b.split_add(&new, &t, side, now));
                        self.report(r);
                    }
                    PageMenu::Search(q) => {
                        // `search` always builds a search, even when the text looks like an address.
                        let url = crate::browser::search(&q, &self.b.settings.search_url);
                        self.open_from(&t, &url, false, false);
                    }
                    PageMenu::Source => self.view_source(&t),
                    PageMenu::Copy(text) => {
                        if !platform::copy_text(&text) {
                            self.toast("error", "The address could not be copied");
                        }
                    }
                }
                self.finish();
            }
            Ev::Password(c) => self.password_checked(*c),
            Ev::Vault(d) => self.vault_done(d),
            Ev::Downloads => self.send_downloads(),
            Ev::UaFirefox(v) => {
                crate::ua::save_firefox(&self.store, v);
                self.ua_firefox = crate::ua::firefox(&self.store);
                self.b.renew_uas(self.ua_firefox);
                crate::ua::set_sites(&self.b.settings.site_user_agents);
                self.finish();
            }
            Ev::Swept(done) => {
                self.pending_profiles.retain(|p| !done.contains(p));
                self.save_pending();
                self.ext_copies_swept();
            }
            // A page behind the lock says nothing, not even an address to call.
            Ev::BlockedNav(tab, _) if self.b.tab_locked(&tab) => {}
            Ev::BlockedNav(tab, url) => self.blocked(&tab, &url),
            Ev::Kept(tab, url) => self.guard_kept(&tab, &url, false),
            Ev::Toast(level, text) => self.toast(level, &text),
            Ev::Behind(tab, jpeg) => self.behind(&tab, jpeg),
            Ev::Auto(r) => {
                self.auto(*r);
                self.agents_mark();
            }
            Ev::Cdp(t, s, m, j) => self.cdp_event(t, s, m, j),
            Ev::CdpDone(id, r) => self.cdp_done(id, r),
            Ev::FetchGo(t, r) => self.fetch_go(&t, &r),
            Ev::Update(s) => {
                self.update.step(s);
                self.touch();
            }
            Ev::HeldLate => self.intercept_late(),
            Ev::CacheSize(mb, before) => self.cache_size_event(mb, before),
            Ev::Snap(t, raw) => self.snap_event(t, raw),
            Ev::PauseRefused(t) => self.pause_refused(&t),
            Ev::Records(t) => {
                self.perf.records.insert(t);
            }
            Ev::AsideLook => self.aside_look(),
            Ev::NoCall(t, no_call) => self.pause_answer(&t, no_call),
            Ev::Thumb(t, jpeg) => self.thumb_jpeg_event(t, jpeg),
            Ev::Download(t, d) => self.download_event(t, d),
            // The UI shows a finished download itself, with buttons to open it.
            Ev::DownloadDone(Ok(_)) => {}
            Ev::DownloadDone(Err(_)) if self.b.secret_locked() => {
                self.toast("error", "A download failed")
            }
            Ev::DownloadDone(Err(e)) => self.toast("error", &format!("Download failed: {e}")),
            Ev::ExtStore(id) => self.ext_cmd(&Cmd::ExtInstallStore { input: id }),
            Ev::Sample(s) => self.sample_event(*s),
            Ev::ProcMap(m) => self.procmap_event(m),
            Ev::Shield(e) => self.shield_ev(e),
            Ev::Ext(e) => {
                self.ext_event(e);
                self.store_refresh();
                self.touch();
            }
            Ev::CastNext(t, n) => self.moment_next(&t, n),
            Ev::Say(v) if v["type"] == "api_answer" => self.api_answer(v),
            Ev::Say(v) => self.send_json(&v),
            Ev::Shortcut(logincmd::WAKE) => self.login_woken(),
            Ev::Shortcut(a) => self.shortcut(a),
        }
    }

    /// Dev edition: a view still applying its CDP setup (never in the general edition).
    fn booting(&self, tab: &str) -> bool {
        self.net.booting(tab)
    }

    /// When a page appears, and again when it has loaded: the site's saved zoom (100% when none) for its view.
    fn apply_site_zoom(&mut self, id: &str, url: &str) {
        let Some(host) = crate::browser::host_of(url) else {
            return;
        };
        if !self.b.zoom_persists(id) {
            return;
        }
        // Always applied: a view that was slept or recreated comes back at 100% whatever the cache says.
        let level = self.b.site_zoom.get(&host).copied().unwrap_or(1.0);
        if let Some(v) = self.views.get(id)
            && v.zoom(level).is_ok()
        {
            self.zoom.insert(id.to_string(), level);
        }
    }

    /// At most 3 new tabs in 5 seconds may be opened from one tab.
    fn may_open(&mut self, tab: &str) -> bool {
        self.popups
            .entry(tab.to_string())
            .or_insert_with(|| RateLimiter::new(3, Duration::from_secs(5)))
            .allow(Instant::now())
    }

    fn blocked(&mut self, tab: &str, url: &str) {
        let scheme = url.split(':').next().unwrap_or("").to_ascii_lowercase();
        if is_app_link(url) {
            let set = &self.b.settings;
            let (to, name) = match scheme.as_str() {
                "tel" => (&set.phone_links, "Phone"),
                _ => (&set.mail_links, "E-mail"),
            };
            if to == "off" {
                if self.ext_limit.allow(Instant::now()) {
                    self.toast("info", &format!("{name} links are off in Settings"));
                }
                return;
            }
            if to != "ask" {
                // A page can ask for this without a click: only the one in front, and not again and again.
                let front = self.b.active_tab_id.as_deref() == Some(tab);
                if !front || !self.ext_limit.allow(Instant::now()) {
                    return;
                }
                // The user's own choice. As with any link that opens a tab: same session, same limits.
                let to = to.replace("{url}", &crate::browser::percent_encode(url));
                let _ = self
                    .proxy
                    .send_event(Ev::NewWindow(tab.to_string(), to, None));
                return;
            }
            // Never launch on a page's say-so: ask the UI, which answers with open_external.
            if self.ext_limit.allow(Instant::now()) {
                let id = self.ext.issue(url, Instant::now());
                self.send(&Msg::ConfirmExternal { id: &id, url });
            }
        } else {
            // Never the address: a sign-in can come back through `app://callback?code=...`.
            let shown: String = scheme.chars().take(24).collect();
            tracing::warn!("blocked navigation to {shown}: ({} bytes)", url.len());
            self.toast("error", &format!("Blocked navigation to {scheme}: address"));
        }
    }

    fn report<T>(&self, r: Result<T, String>) {
        if let Err(e) = r {
            self.toast("error", &e);
        }
    }

    fn shortcut(&mut self, action: &'static str) {
        let now = now_ms();
        let active = self.b.active_tab_id.clone();
        let strip = self.b.strip();
        let pos = active
            .as_ref()
            .and_then(|a| strip.iter().position(|x| x == a));
        let action = match action {
            "flip_next" if self.b.settings.interface.tab_switch == "off" => "next_tab",
            "flip_prev" if self.b.settings.interface.tab_switch == "off" => "prev_tab",
            // Nothing waits for it then; it must not take the keyboard from the page.
            "flip_done" => return self.send(&Msg::Shortcut { action }),
            a => a,
        };
        match action {
            "new_tab" => {
                let r = self.b.new_tab(None, None, None, None, now);
                self.report(r);
                self.finish();
                let _ = self.chrome.focus();
                self.send(&Msg::Shortcut {
                    action: "focus_address",
                });
                return;
            }
            "close_tab" => {
                if let Some(a) = active {
                    self.b.close_tabs(&[a], now);
                }
            }
            "reopen_closed" => {
                let r = self.b.reopen_closed(now);
                self.report(r);
            }
            "next_tab" | "prev_tab" if !strip.is_empty() => {
                let n = strip.len();
                let i = match (action, pos) {
                    ("next_tab", Some(p)) => (p + 1) % n,
                    ("prev_tab", Some(p)) => (p + n - 1) % n,
                    _ => 0,
                };
                // Same fast path (and `bench: tab_activate` timing) as a click on the tab.
                let id = strip[i].clone();
                return self.cmd(Cmd::ActivateTab { id });
            }
            "reload" | "hard_reload" | "back" | "forward" => {
                if let Some(a) = active {
                    self.user_goes(&a);
                    self.nav(&a, action);
                }
            }
            // Page actions: the page keeps the keyboard focus.
            "zoom_in" | "zoom_out" | "zoom_reset" | "print" | "save_page" | "view_source"
            | "bookmark" | "duplicate" | "mute" | "home" | "pin" | "devtools" => {
                let Some(id) = active else { return };
                if action == "home" {
                    self.user_goes(&id);
                }
                let ids = vec![id.clone()];
                let (pinned, muted) = self
                    .b
                    .tab(&id)
                    .map_or((false, false), |t| (t.pinned, t.muted));
                return self.cmd(match action {
                    "zoom_in" => Cmd::PageZoom { id, step: 1 },
                    "zoom_out" => Cmd::PageZoom { id, step: -1 },
                    "zoom_reset" => Cmd::PageZoom { id, step: 0 },
                    "print" => Cmd::PrintPage { id },
                    "view_source" => Cmd::ViewSource { id },
                    "save_page" => Cmd::SavePage { id },
                    "bookmark" => Cmd::ToggleBookmark { id },
                    "duplicate" => Cmd::DuplicateTabs { ids },
                    "mute" => Cmd::MuteTabs { ids, muted: !muted },
                    "pin" => Cmd::PinTabs {
                        ids,
                        pinned: !pinned,
                    },
                    "devtools" => Cmd::Devtools { id },
                    _ => Cmd::Navigate {
                        id,
                        url: crate::browser::BLANK.into(),
                    },
                });
            }
            // The same key asks for the PIN while it is locked.
            "lock_profile" if self.b.secret().is_some_and(Session::locked) => {
                // The keyboard leaves the page, so that the PIN can be typed at once.
                let _ = self.chrome.focus();
                return self.send(&Msg::Shortcut {
                    action: "unlock_profile",
                });
            }
            "lock_profile" => return self.cmd(Cmd::ProfileLock {}),
            "fullscreen" => return self.cmd(Cmd::ToggleFullscreen {}),
            "close_window" => {
                self.quit = true;
                return;
            }
            "toggle_bookmarks_bar" => {
                self.b.settings.show_bookmarks_bar = !self.b.settings.show_bookmarks_bar;
                self.b.dirty = true;
            }
            a if a.starts_with("tab_") => {
                let n: usize = a[4..].parse().unwrap_or(0);
                let target = if n == 9 {
                    strip.last()
                } else {
                    strip.get(n.wrapping_sub(1))
                };
                if let Some(t) = target.cloned() {
                    self.b.activate(&t, now);
                }
            }
            "next_tab" | "prev_tab" => {}
            // Everything else (focus_*, toggles, new_temp, pin, ...) is UI-side logic.
            _ => {
                let _ = self.chrome.focus();
                self.send(&Msg::Shortcut { action });
                return;
            }
        }
        self.finish();
    }

    fn nav(&mut self, id: &str, op: &str) {
        if self.b.tab_locked(id) {
            return;
        }
        let now = now_ms();
        match (self.views.get(id), op) {
            (Some(v), "back") => {
                let _ = platform::navigate(v, Nav::Back);
            }
            (Some(v), "forward") => {
                let _ = platform::navigate(v, Nav::Forward);
            }
            (Some(v), "stop") => {
                let _ = platform::navigate(v, Nav::Stop);
            }
            (Some(v), "reload") => {
                let _ = v.reload();
            }
            (Some(v), "hard_reload") => {
                crate::cachefree::hard(id);
                let r = platform::cdp_call(v, "", "Page.reload", r#"{"ignoreCache":true}"#, |_| {});
                if r.is_err() {
                    let _ = v.reload();
                }
            }
            (None, "reload" | "hard_reload") if self.b.activate_or_wake(id, now) => {
                // A page of Flux loads nothing: the next website would count as the reloaded one.
                if op == "hard_reload" && self.b.tab(id).is_some_and(|t| t.url.starts_with("http"))
                {
                    crate::cachefree::hard(id);
                }
                // Suspended / crashed / unloaded: waking creates the view with the stored URL.
                tracing::info!("reload woke tab {id}");
            }
            _ => {}
        }
    }

    // ---------- screenshots + automation ----------

    /// Capture a live tab's view to `<root>/screenshots/<tab>-<ms>.png`; `done` gets the path.
    fn screenshot(
        &self,
        id: &str,
        done: impl FnOnce(Result<std::path::PathBuf, String>) + 'static,
    ) -> Result<(), String> {
        let view = self.views.get(id).ok_or("tab is not loaded")?;
        let dir = self.views.data_dir.with_file_name("screenshots");
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let path = dir.join(format!("{}-{}.png", &id[..8.min(id.len())], now_ms()));
        let p2 = path.clone();
        platform::capture(view, &path, move |r| done(r.map(|_| p2)))
    }

    /// Serve one automation request (already authenticated + parsed). Always replies exactly once.
    /// Start or stop the local automation API so that it matches the agent control switch.
    pub fn sync_agents(&mut self) {
        let want = self.b.settings.effective().agent_control;
        if !want {
            self.script_hosts_end();
            // Dropping it stops the listener and deletes the token file.
            let had = self.agents.take().is_some();
            self.guard_end();
            if !had {
                // One that a crash left behind.
                let root = self.views.data_dir.parent().unwrap_or(&self.views.data_dir);
                let _ = std::fs::remove_file(root.join("automation.json"));
            }
        } else if self.agents.is_none() {
            let root = self.views.data_dir.parent().unwrap_or(&self.views.data_dir);
            match crate::automation::start(root, self.proxy.clone()) {
                Ok(s) => {
                    self.agents = Some(s);
                    self.guard_rules()
                }
                Err(e) => {
                    tracing::error!("automation API failed to start: {e}");
                    self.toast("error", "AI Agent Control could not start");
                }
            }
        }
    }

    fn auto(&mut self, mut r: Req) {
        use serde_json::json;
        r.kind.by_agent();
        if r.who.is_user() {
            return self.user_step(r);
        }
        // The switch was turned off while a request (or a step of a longer action) was on its way.
        if self.agents.is_none() {
            let off = json!({"ok": false, "error": crate::automation::OFF});
            let _ = r.tx.send(off.to_string());
            return;
        }
        if r.paused.load(std::sync::atomic::Ordering::Relaxed) {
            let off = json!({"ok": false, "error": guard::PAUSED});
            let _ = r.tx.send(off.to_string());
            return;
        }
        if self.secret_barred(&r) {
            let no = json!({"ok": false, "error": "unknown tab, session or workspace"});
            let _ = r.tx.send(no.to_string());
            return;
        }
        if self.agent_barred(&r) {
            let taken = json!({"ok": false, "error": agentcmd::TAKEN});
            let _ = r.tx.send(taken.to_string());
            return;
        }
        if let Some(why) = self.guard_barred(&r) {
            let _ = r.tx.send(json!({"ok": false, "error": why}).to_string());
            return;
        }
        if self.guard_moved_on(&r) {
            let e = "the tab shows another site than the one the user said yes for, so the step was not done. Look at the page and try again";
            let _ = r.tx.send(json!({"ok": false, "error": e}).to_string());
            return;
        }
        self.guard_enter(&r);
        let looks = matches!(&r.kind, Kind::Still | Kind::State)
            || matches!(&r.kind, Kind::Net(n) if matches!(&**n, crate::automation::Net::Info { .. }));
        if !looks {
            for t in &r.tabs {
                self.net.asked_began(t); // a click or a script can start the next one
            }
        }
        let page_tool = match &r.kind {
            Kind::Tool(_) => true,
            Kind::Net(n) => matches!(&**n, crate::automation::Net::Look { .. }),
            _ => false,
        };
        if page_tool && !self.b.settings.effective().page_tools {
            let off = json!({"ok": false, "error": "the user switched the page tools off (Flux: Settings > Developer > Page tools)"});
            let _ = r.tx.send(off.to_string());
            return;
        }
        // A page with a saved password in it is the user's until its next document (OD-031).
        let reads = matches!(
            r.kind,
            Kind::Eval { .. }
                | Kind::Net(_)
                | Kind::Screenshot { .. }
                | Kind::Tool(crate::automation::Tool::Moment { .. })
        );
        if reads && r.tabs.iter().any(|t| self.login_shields(t)) {
            let filled = json!({"ok": false, "error": agentcmd::FILLED});
            let _ = r.tx.send(filled.to_string());
            return;
        }
        let runs = match &r.kind {
            Kind::Eval { id, .. } => Some(id.clone()),
            Kind::Net(n) => match &**n {
                crate::automation::Net::Cdp { id, .. } => Some(id.clone()),
                _ => None,
            },
            _ => None,
        };
        if let Some(id) = runs {
            self.login_agent_in(&id);
        }
        // A tab still applying its CDP setup is at about:blank: park evals so callers that wait for
        // readyState/content don't read the placeholder document.
        if let Kind::Eval { id, .. } = &r.kind
            && self.net.booting(id)
        {
            self.net.park(id.clone(), r);
            return;
        }
        let (tx, who) = (r.tx, r.who);
        let send = |tx: &std::sync::mpsc::Sender<String>, v: serde_json::Value| {
            let _ = tx.send(v.to_string());
        };
        match r.kind {
            Kind::State => {
                let mem = platform::browser_mem_mb(); // fresh, for benchmarks
                let st = self.snapshot(Metrics {
                    app_mem_mb: platform::app_mem_mb(),
                    browser_mem_mb: mem.map(|m| m.0),
                    total_mem_mb: mem.map(|m| m.1),
                    live_webviews: self.views.count(),
                    cache_mb: platform::cache_now(self.perf.root.as_deref()),
                    cache_freed_mb: Some(self.perf.freed_mb),
                });
                let mut st = json!(st);
                // They may hold keys to services (api.rs).
                if let Some(s) = st["settings"].as_object_mut() {
                    s.remove("api_requests");
                    s.remove("api_vars");
                }
                send(&tx, json!({"ok": true, "state": st}));
            }
            Kind::Procs => send(&tx, self.procs_json()),
            // Installing an extension is the user's decision. Only a test profile of its own may answer.
            Kind::Cmd(Cmd::ExtConfirm { .. })
                if !self
                    .views
                    .data_dir
                    .parent()
                    .is_some_and(crate::agent_profile) =>
            {
                send(
                    &tx,
                    json!({"ok": false, "error": "only the user can approve an extension, in the Flux window"}),
                )
            }
            // It would sign the user out of the secret profile, and an agent cannot leave that one out.
            Kind::Cmd(Cmd::ClearBrowsingData { .. })
                if self.b.secret().is_some_and(|s| !s.locked()) =>
            {
                let e = "the user has a profile open that agents may not touch; ask the user to clear the data";
                send(&tx, json!({"ok": false, "error": e}))
            }
            Kind::Cmd(mut cmd) => {
                use crate::model::SessionMode as M;
                *self.err.borrow_mut() = None;
                // Is a session this makes the agent's own? The first one of the user is not.
                let mut own = true;
                if let Cmd::NewTab {
                    mode,
                    hidden,
                    session_id,
                    ..
                } = &mut cmd
                {
                    let apart = self.agent_apart();
                    own = match mode {
                        Some(M::Isolated | M::Temporary) => true,
                        None => apart,
                        _ => false,
                    };
                    // "A new tab is a main one" is for the user. An agent that names nothing stays apart from their sign-ins,
                    // and "shared" is the tab in front.
                    match (*mode, &*session_id) {
                        (None, None) if apart => *mode = Some(M::Isolated),
                        (Some(M::Shared), None) if !*hidden => *session_id = self.b.front_session(),
                        _ => {}
                    }
                    // Every tab in front of a profile is that profile's: "isolated" would be signed in as the user.
                    let ws = &self.b.active_workspace_id;
                    if *mode == Some(M::Isolated) && self.b.space_owner(ws).is_some() {
                        *hidden = true;
                    }
                }
                self.agent_asks(&cmd);
                let opens = matches!(cmd, Cmd::NewTab { .. });
                let had: std::collections::HashSet<String> = match opens {
                    true => self.b.tabs.iter().map(|t| t.id.clone()).collect(),
                    false => Default::default(),
                };
                let known: Vec<String> = self.b.sessions.iter().map(|s| s.id.clone()).collect();
                self.cmd(cmd);
                let failed = self.err.borrow_mut().take();
                let new = self.b.tabs.iter().find(|t| opens && !had.contains(&t.id));
                send(
                    &tx,
                    match failed {
                        Some(e) => json!({"ok": false, "error": e}),
                        None => {
                            let front = self.b.active_tab_id.as_ref();
                            let front = front.filter(|t| !self.is_secret(t));
                            // Only a session this very command made: who opened it may delete it again. Without
                            // Isolated sessions a new one is the user's first shared one.
                            let apart = self.b.settings.effective().isolated_accounts;
                            // The main session is the user's, also when this command had to make it.
                            let main = self.b.main_session().map(|s| s.id.clone());
                            let theirs = |s: &String| known.contains(s) || main.as_ref() == Some(s);
                            let made = new
                                .map(|t| &t.session_id)
                                .filter(|s| own && apart && !theirs(s));
                            let v = json!({"ok": true, "active_tab_id": front, "tab_id": new.map(|t| &t.id), "new_session": made});
                            // For the rules a private tab's session is the agent's own too.
                            let mut fresh = self.b.sessions.iter().filter(|_| own);
                            let fresh = fresh.find(|s| !theirs(&s.id));
                            let fresh = fresh.map(|s| s.id.clone());
                            let new = new.map(|t| t.id.clone());
                            self.guard_made(new.as_deref(), fresh.as_deref());
                            if let Some(t) = &new {
                                self.net.agent.mark_made(t);
                            }
                            v
                        }
                    },
                );
            }
            Kind::Eval { id, script } => {
                if !self.ensure_live(&id) {
                    return send(&tx, json!({"ok": false, "error": "unknown tab"}));
                }
                self.agent_prepare(&id);
                if let Some(why) = self.net.agent.block(&id, &tx) {
                    return send(&tx, json!({"ok": false, "error": why}));
                }
                self.eval_script(id, &script, tx);
            }
            Kind::ScriptHost(h) => self.script_host(h, tx),
            Kind::Still => send(&tx, json!({"ok": true})),
            Kind::Tool(t) => {
                use crate::automation::Tool;
                match t {
                    Tool::UserRequests { action, ask, reply } => {
                        self.ask_tool(&who, &action, ask, reply, tx)
                    }
                    Tool::Moment {
                        id,
                        seconds,
                        pictures,
                    } => self.moment_tool(&id, seconds, pictures, tx),
                    Tool::MomentRecord { id, on } => {
                        if on {
                            self.ensure_live(&id);
                        }
                        let v = match self.moment_record(&id, on, Some(who.id.clone())) {
                            Ok(()) => json!({"ok": true}),
                            Err(e) => json!({"ok": false, "error": e}),
                        };
                        send(&tx, v)
                    }
                    Tool::SavePoint {
                        action,
                        id,
                        name,
                        point,
                    } => self.point_tool(&who, &action, id, name, point, tx),
                }
            }
            Kind::Net(n) => self.auto_net(*n, tx),
            Kind::Downloads => send(
                &tx,
                json!({"ok": true, "items": crate::downloads::list(|t, p| self.not_for_agents(t, p))}),
            ),
            Kind::CacheTrim { keep_minutes } => {
                let n = self.cache_trim(keep_minutes);
                send(&tx, json!({"ok": true, "profiles": n}));
            }
            Kind::Io(cmd) => self.io_cmd(
                cmd,
                Box::new(move |_, r| {
                    let v = match r {
                        Ok(mut v) => {
                            v["ok"] = json!(true);
                            v
                        }
                        Err(e) => json!({"ok": false, "error": e}),
                    };
                    let _ = tx.send(v.to_string());
                }),
            ),
            Kind::Ask { kind, what, tab } => self.guard_ask((*who).clone(), tab, kind, what, tx),
            Kind::Flow(_) => send(&tx, json!({"ok": false, "error": "flow runs off-loop"})),
            Kind::Screenshot { id } => {
                if !self.ensure_live(&id) {
                    return send(&tx, json!({"ok": false, "error": "unknown tab"}));
                }
                let hidden = self
                    .b
                    .tab(&id)
                    .is_some_and(|t| t.workspace_id == crate::browser::AGENT_SPACE);
                if !hidden && self.b.active_tab_id.as_deref() != Some(&id) {
                    self.b.activate(&id, now_ms());
                    self.finish();
                }
                // Nothing of a private tab is written to disk.
                if self.is_private_tab(&id) {
                    let p = json!({"format": "png"});
                    return self.cdp(&id, "Page.captureScreenshot", p, move |_, r| {
                        send(
                            &tx,
                            match r {
                                Ok(v) => json!({"ok": true, "data": v["data"]}),
                                Err(e) => json!({"ok": false, "error": e}),
                            },
                        )
                    });
                }
                let tx2 = tx.clone();
                let r = self.screenshot(&id, move |r| match r {
                    Ok(p) => send(&tx2, json!({"ok": true, "path": p})),
                    Err(e) => send(&tx2, json!({"ok": false, "error": e})),
                });
                if let Err(e) = r {
                    send(&tx, json!({"ok": false, "error": e}));
                }
            }
        }
    }

    /// Make sure the tab has a WebView (waking it if suspended). False if the tab doesn't exist.
    fn ensure_live(&mut self, id: &str) -> bool {
        if self.b.tab(id).is_none() {
            return false;
        }
        if self.views.get(id).is_none() {
            self.b.activate_or_wake(id, now_ms());
            self.finish();
        }
        self.views.get(id).is_some()
    }

    // ---------- commands ----------

    fn cmd(&mut self, cmd: Cmd) {
        let now = now_ms();
        // The one Developer Mode gate: a developer command whose toggle is off is dropped here, before it
        // reaches net_cmd / ext_cmd / io_ui. Only the command name is logged.
        if let Err(name) = cmd.dev_gate(&self.b.settings.effective()) {
            tracing::warn!("developer command refused (switched off): {name}");
            self.toast(
                "error",
                "This tool is switched off. Turn it on in Settings > Developer",
            );
            return;
        }
        if self.lock_gate(&cmd) {
            return self.toast("error", crate::browser::LOCKED);
        }
        match cmd {
            Cmd::Ready { patches } => {
                crate::ext::keys::ASKING.store(false, Ordering::Relaxed);
                crate::mark("chrome UI ready");
                self.ui_ready = true;
                if crate::dns::NOT_APPLIED.swap(false, std::sync::atomic::Ordering::Relaxed) {
                    self.toast("error", "Your DNS server is not in use: its setting could not be written. Restart Flux to try again.");
                }
                self.patches = patches;
                // Fresh UI (first load or reload after a crash): nothing is open, push everything.
                self.views.overlay = false;
                self.views.set_holes(vec![]);
                (self.sent_state, self.sent_revs, self.sent_metrics) = (None, None, None);
                self.send_downloads();
                self.send_permission_asks();
                self.send_sign_ins();
                if let Some(t) = self.startup_toast.take() {
                    self.toast("info", &t);
                }
            }
            Cmd::Window { action } => {
                match action {
                    WindowAction::Minimize => self.win.set_minimized(true),
                    WindowAction::ToggleMaximize => {
                        self.win.set_maximized(!self.win.is_maximized())
                    }
                    WindowAction::Close => self.quit = true,
                    WindowAction::Show => {
                        self.go_on_screen();
                        self.win.set_minimized(false);
                        self.win.set_focus();
                    }
                    // Only a run that began without a window goes back to that: the user never opened it.
                    WindowAction::Hide if self.headless.is_some() => self.go_headless(),
                    WindowAction::Hide => {
                        return self
                            .toast("error", "The user opened this window; it stays on screen")
                    }
                    WindowAction::Drag => {
                        let _ = self.win.drag_window();
                    }
                    WindowAction::DragResizeN => {
                        let _ = self.win.drag_resize_window(ResizeDirection::North);
                    }
                    WindowAction::DragResizeNw => {
                        let _ = self.win.drag_resize_window(ResizeDirection::NorthWest);
                    }
                    WindowAction::DragResizeNe => {
                        let _ = self.win.drag_resize_window(ResizeDirection::NorthEast);
                    }
                }
                return;
            }
            Cmd::AgentPause { id, paused } => self.agent_pause(&id, paused),
            Cmd::AgentAnswer { ask, ok, always } => return self.guard_answer(ask, ok, always),
            Cmd::AgentsList {} => return self.agents_list(),
            Cmd::AgentStop { agent, paused } => self.agent_stop(&agent, paused),
            Cmd::AgentShow { id } => self.agent_show(&id),
            Cmd::WindowSize { width, height } => {
                if !(400..=7680).contains(&width) || !(300..=4320).contains(&height) {
                    return self
                        .toast("error", "The window can be 400-7680 wide and 300-4320 high");
                }
                self.win.set_maximized(false);
                self.win
                    .set_inner_size(tao::dpi::LogicalSize::new(width, height));
            }
            Cmd::UpdateCheck {} => {
                self.update.check(self.proxy.clone());
                self.touch();
            }
            Cmd::DefaultBrowser {} => crate::links::open_settings(),
            Cmd::UpdateInstall {} if self.update.view.state == "ready" => {
                (self.update.relaunch, self.quit) = (true, true);
            }
            Cmd::UpdateInstall {} => self.toast("error", "No update is ready"),
            Cmd::Restart {} => (self.update.relaunch, self.quit) = (true, true),
            Cmd::OpenExternal { id, url } => {
                match self.ext.take(&id, url.as_deref(), Instant::now()) {
                    Some(u) => {
                        tracing::info!("opening external link via OS");
                        let _ = std::process::Command::new("rundll32")
                            .args(["url.dll,FileProtocolHandler", &u])
                            .spawn();
                    }
                    None => self.toast("error", "That link request expired"),
                }
                return;
            }
            Cmd::Layout {
                top,
                left,
                right,
                bottom,
            } => {
                let f = |v: f64| if v.is_finite() { v.max(0.0) } else { 0.0 };
                self.views.layout = crate::webviews::Layout {
                    top: f(top),
                    left: f(left),
                    right: f(right),
                    bottom: f(bottom),
                };
                self.views.relayout();
                // Hidden because nobody can see it (aside.rs), which says itself when that is over.
                let front = self.b.active_tab_id.as_deref().unwrap_or_default();
                if self.aside.rests(front) {
                    return;
                }
                // The first one: the interface is there, and `finish` below shows the page together with it.
                if !std::mem::take(&mut self.views.held) {
                    return;
                }
            }
            Cmd::Behind {} => {
                let id = self.b.active_tab_id.clone().unwrap_or_default();
                let view = self.shows_page(&id).then(|| self.views.get(&id)).flatten();
                let (px, tab) = (self.proxy.clone(), id.clone());
                let sent = view.map(|v| {
                    platform::picture(v, move |jpeg| {
                        let _ = px.send_event(Ev::Behind(tab, jpeg));
                    })
                });
                if !matches!(sent, Some(Ok(()))) {
                    self.behind(&id, None);
                }
                return;
            }
            Cmd::Cutout { rects } => {
                if rects.is_empty() {
                    crate::assets::set_behind(vec![]);
                }
                self.views.set_holes(ipc::valid_holes(rects));
                return;
            }
            Cmd::FocusPage {} => {
                let id = self.b.active_tab_id.as_deref();
                if let Some(v) = id
                    .filter(|i| self.shows_page(i) && !self.views.locked(i))
                    .and_then(|i| self.views.get(i))
                {
                    let _ = v.focus();
                }
                return;
            }
            Cmd::Overlay { open } => self.views.overlay = open,
            Cmd::OverlayCommit {} => return,
            Cmd::SavePage { id } => {
                if let Some(Err(e)) = self.views.get(&id).map(platform::save_as) {
                    self.toast(
                        "error",
                        &format!("Could not save the page: {}", e.message()),
                    );
                }
                return;
            }
            Cmd::MuteTabs { ids, muted } => {
                for v in ids.iter().filter_map(|id| self.views.get(id)) {
                    let _ = platform::set_muted(v, muted); // `Ev::Audio` reports the new state
                }
                return;
            }
            Cmd::ClearBrowsingData {
                range,
                history,
                downloads,
                cookies,
                cache,
            } => self.clear_browsing_data(range, history, downloads, cookies, cache),
            Cmd::DownloadAction { id, action } => {
                let r = crate::downloads::act(id, action);
                self.report(r);
                self.send_downloads();
                return;
            }
            Cmd::DownloadsClear {} => {
                crate::downloads::clear();
                self.send_downloads();
                return;
            }
            Cmd::NewTab {
                url,
                mode,
                session_id,
                group_id,
                background,
                hidden,
            } => {
                if hidden {
                    let r = self
                        .b
                        .open_hidden(url.as_deref(), mode, session_id.as_deref(), now);
                    self.report(r);
                    return self.finish();
                }
                let open = if background {
                    Browser::open_behind
                } else {
                    Browser::new_tab
                };
                let r = open(
                    &mut self.b,
                    url.as_deref(),
                    mode,
                    session_id.as_deref(),
                    group_id.as_deref(),
                    now,
                );
                self.report(r);
            }
            Cmd::CloseTabs { ids } => {
                self.b.close_tabs(&ids, now);
            }
            Cmd::ReopenClosed {} => {
                let r = self.b.reopen_closed(now);
                self.report(r);
            }
            Cmd::ActivateTab { id } => {
                let t0 = Instant::now();
                self.b.activate(&id, now);
                // Reconcile views now so the timing covers the native show; persist on the next flush.
                self.finish_inner(false, Some(t0));
                tracing::info!(
                    "bench: tab_activate_with_state {:.1}",
                    t0.elapsed().as_secs_f64() * 1e3
                );
                return; // already finished
            }
            Cmd::Navigate { id, url } => match self.b.navigate(&id, &url, now) {
                Ok(u) => {
                    // A view still applying its CDP setup loads this once ready.
                    let retargeted = self.net.retarget(&id, &u);
                    // Settings and the like are drawn by the chrome: `sync` closes the page view instead.
                    if !retargeted
                        && crate::browser::own_page(&u).is_none()
                        && let Some(v) = self.views.get(&id)
                    {
                        // With the new address, so the error page does not say that this one failed.
                        if v.load_url(&u).is_ok() && self.b.errors.contains_key(&id) {
                            self.b.set_loading(&id, true);
                        }
                    }
                }
                Err(e) => self.toast("error", &e),
            },
            Cmd::Back { id } => return self.nav(&id, "back"),
            Cmd::Forward { id } => return self.nav(&id, "forward"),
            Cmd::Stop { id } => return self.nav(&id, "stop"),
            Cmd::Reload { id, hard } => {
                self.nav(&id, if hard { "hard_reload" } else { "reload" });
            }
            Cmd::PageZoom { id, step } => {
                if let Some(v) = self.views.get(&id) {
                    let cur = self.zoom.get(&id).copied().unwrap_or(1.0);
                    let next = crate::zoom::next_level(cur, step);
                    if v.zoom(next).is_ok() {
                        let host = self
                            .b
                            .tab(&id)
                            .and_then(|t| crate::browser::host_of(&t.url));
                        // Temporary-session pages never write their host to disk (SEC-03).
                        if let Some(h) = host.filter(|_| self.b.zoom_persists(&id)) {
                            // 100% is the default: a reset forgets the site's zoom.
                            let saved = (next != 1.0).then_some(next);
                            self.b.set_site_zoom(&h, saved);
                        }
                        self.touch_tab(Some(&id));
                        self.zoom.insert(id, next);
                    }
                }
            }
            Cmd::ToggleBookmark { id } => {
                let now = now_ms();
                let r = self.b.toggle_bookmark(&id, now).map(|on| {
                    if on {
                        "Bookmarked"
                    } else {
                        "Bookmark removed"
                    }
                });
                match r {
                    Ok(msg) => self.toast("info", msg),
                    Err(e) => self.toast("error", &e),
                }
            }
            Cmd::RemoveBookmark { id } => {
                let r = self.b.remove_bookmark(&id);
                self.report(r);
            }
            Cmd::SplitMake { ids, layout } => {
                let r = self.b.split_make(&ids, layout, now);
                self.report(r);
            }
            Cmd::SplitAdd { tab, at, side } => {
                let r = self.b.split_add(&tab, &at, side, now);
                self.report(r);
            }
            Cmd::SplitSwap { tab, at } => {
                let r = self.b.split_swap(&tab, &at, now);
                self.report(r);
            }
            Cmd::SplitPick { layout, count } => {
                let r = self.b.split_pick(layout, count, now);
                self.report(r);
            }
            Cmd::SplitTakeOut { tab } => self.b.split_take_out(&tab),
            Cmd::SplitEnd { id } => self.b.split_end(&id),
            Cmd::SplitShare { id, path, at, by } => {
                self.b.split_drag(&id, &path, at, by);
                // Once per picture while an edge is dragged: saved later.
                return self.finish_inner(false, None);
            }
            Cmd::SplitLayout { id, layout } => self.b.split_layout(&id, layout),
            Cmd::SiteClear {
                id,
                history,
                data,
                answers,
            } => self.site_clear(id, history, data, answers),
            Cmd::HistoryRemove { id } => self.b.remove_visit(&id),
            Cmd::HistoryRemoveSite { url } => match crate::site::Site::of(&url) {
                Some(s) => self.b.clear_site_history(&s),
                None => self.toast("error", "That is not a website"),
            },
            Cmd::ClearHistory { range } => {
                self.b.clear_history(range, now_ms());
            }
            Cmd::ViewSource { id } => self.view_source(&id),
            Cmd::PrintPage { id } => {
                if let Some(v) = self.views.get(&id)
                    && let Err(e) = v.print()
                {
                    self.toast("error", &format!("Print failed: {e}"));
                }
            }
            Cmd::ToggleFullscreen {} => {
                if self.views.page_full {
                    self.full_before = false; // F11 during a video leaves both
                    self.leave_page_full();
                } else {
                    self.set_fullscreen(self.win.fullscreen().is_none());
                }
            }
            Cmd::MoveTab {
                id,
                index,
                group_id,
            } => {
                let r = self.b.move_tab(&id, index, group_id);
                self.report(r);
            }
            Cmd::DuplicateTabs { ids } => {
                self.b.duplicate_tabs(&ids, now);
            }
            // Legacy alias: sleeping with a snapshot replaces plain discard.
            Cmd::SuspendTabs { ids } => self.tab_lifecycle(&ids, ipc::LifeAction::Idle),
            Cmd::TabLifecycle { ids, action } => self.tab_lifecycle(&ids, action),
            Cmd::KeepAwake { id, on } => self.tab_sleep(&[id], on.then_some(0)),
            Cmd::TabSleep { ids, minutes } => self.tab_sleep(&ids, minutes.map(|m| m.min(1440))),
            Cmd::FreeMemoryNow {} => self.free_memory_now(),
            Cmd::EndProcess { pid } => {
                self.end_process(pid);
                return;
            }
            Cmd::TaskManager { on } => {
                self.task_manager(on);
                return;
            }
            Cmd::ClearCacheKeepLogins {} => {
                self.cache_clear_keep_logins();
                return;
            }
            Cmd::WakeTabs { ids } => {
                self.b.wake(&ids);
            }
            Cmd::ReloadTabs { ids } => {
                for id in ids {
                    self.nav(&id, "reload");
                }
            }
            Cmd::PinTabs { ids, pinned } => self.b.pin_tabs(&ids, pinned),
            Cmd::IconTabs { ids, icon_only } => self.b.icon_tabs(&ids, icon_only),
            Cmd::TabIconBackground { ids, color } => {
                let r = self.b.icon_background(&ids, color.as_deref());
                self.report(r);
            }
            Cmd::TabConvert {
                ids,
                mode,
                session_id,
            } => {
                for id in ids {
                    match self.b.convert_tab(&id, mode, session_id.as_deref(), now) {
                        Ok(new) => self.net.agent.renamed(&id, &new),
                        Err(e) => {
                            self.toast("error", &e);
                            break;
                        }
                    }
                }
            }
            Cmd::TabPicture { ids, show } => self.b.set_picture(&ids, show),
            Cmd::RenameTab { id, title } => self.b.rename_tab(&id, title),
            Cmd::AssignGroup { ids, group_id } => {
                let r = self.b.assign_group(&ids, group_id.as_deref());
                self.report(r);
            }
            Cmd::CreateGroup {
                name,
                color,
                tab_ids,
            } => {
                self.b
                    .create_group(&name, &color, &tab_ids.unwrap_or_default());
            }
            Cmd::UpdateGroup {
                id,
                name,
                color,
                collapsed,
                index,
            } => {
                let r = self.b.update_group(&id, name, color, collapsed, index);
                self.report(r);
            }
            Cmd::DeleteGroup { id, close_tabs } => {
                let r = self.b.delete_group(&id, close_tabs, now);
                self.report(r);
            }
            Cmd::CreateSession {
                name,
                color,
                temporary,
            } => {
                let r = self
                    .b
                    .create_session(&name, color, temporary.unwrap_or(false), now);
                self.report(r);
            }
            Cmd::UpdateSession {
                id,
                name,
                color,
                user_agent,
                proxy,
            } => {
                let old = self.with_dns_sessions(&id);
                let r = self.b.update_session(&id, name, color, user_agent, proxy);
                if r.is_ok() {
                    self.sessions_net_changed(old);
                }
                self.report(r);
            }
            Cmd::SetTabDns { ids, server } => {
                let server = server.filter(|s| !s.trim().is_empty());
                for id in ids {
                    let was = self.b.tab(&id).map(|t| t.session_id.clone());
                    match self
                        .b
                        .set_tab_dns(&id, server.as_deref().map(str::trim), now)
                    {
                        Ok(Some((sid, old))) => self.session_net_changed(&sid, Some(old)),
                        // The tab moved to another session: its page is built again there.
                        Ok(None) if self.b.tab(&id).map(|t| t.session_id.clone()) != was => {
                            self.views.drop_tab(&id);
                            // Requests seen in the old session stay out of the new one.
                            self.net_forget_tab(&id);
                        }
                        Ok(None) => {}
                        Err(e) => {
                            self.toast("error", &e);
                            break;
                        }
                    }
                }
            }
            Cmd::DeleteSession { id } => {
                let secret = self.b.secret().is_some_and(|s| s.id == id);
                let profile = self.b.session(&id).is_some_and(|s| s.space.is_some());
                let r = self.b.delete_session(&id, now);
                self.report(r);
                if profile && self.b.session(&id).is_none() {
                    self.login_profile_gone(&id);
                }
                if secret && self.b.secret().is_none() {
                    self.views.sync(&self.win, &self.b); // its pages close first
                    self.secret_gone(&id);
                }
            }
            c @ (Cmd::ProfileCreate { .. }
            | Cmd::ProfileUpdate { .. }
            | Cmd::ProfileIcon { .. }
            | Cmd::ProfileSwitch { .. }
            | Cmd::TabsToMain { .. }
            | Cmd::ProfileLock {}
            | Cmd::ProfileUnlock { .. }
            | Cmd::ProfileDisable { .. }
            | Cmd::ProfilePassword { .. }) => self.profile_cmd(c),
            c @ (Cmd::LoginsList {}
            | Cmd::LoginFill { .. }
            | Cmd::LoginSave { .. }
            | Cmd::LoginPut { .. }
            | Cmd::LoginDelete { .. }
            | Cmd::LoginReveal { .. }
            | Cmd::LoginCopy { .. }
            | Cmd::LoginsImport { .. }
            | Cmd::LoginsExport { .. }) => {
                self.login_cmd(c);
                return;
            }
            Cmd::ClearSessionData { id } => {
                self.ext_copy_stop(&id);
                let profile = self.b.session(&id).map(|s| s.profile.clone());
                // Leftovers of this profile in other (non-current) proxy environments go too.
                if let Some(s) = self.b.session(&id) {
                    let cur = Env::of(s, &self.b.settings.effective()).dir();
                    let stale: Vec<String> = self
                        .views
                        .env_names()
                        .into_iter()
                        .filter(|e| *e != cur)
                        .map(|e| crate::webviews::env_entry(&s.profile, &e))
                        .collect();
                    let left = sweep_profiles(&self.views.data_dir, &stale);
                    self.pending_profiles.extend(left);
                    self.save_pending();
                    self.ext_copies_swept();
                }
                match profile.as_deref().and_then(|p| self.views.for_profile(p)) {
                    Some(v) => match v.clear_all_browsing_data() {
                        Ok(()) => self.toast("info", "Cleared browsing data for this session"),
                        Err(e) => self.toast("error", &format!("Could not clear session data: {e}")),
                    },
                    None if profile.is_some() => self.toast("info", "Open a tab in this session first (its browser profile is not loaded), then clear again"),
                    None => self.toast("error", "Unknown session"),
                }
                return;
            }
            Cmd::CreateWorkspace { name } => {
                let r = self.b.create_workspace(&name);
                self.report(r);
            }
            Cmd::UpdateWorkspace { id, name } => {
                let r = self.b.update_workspace(&id, &name);
                self.report(r);
            }
            Cmd::DeleteWorkspace { id } => {
                let r = self.b.delete_workspace(&id, now);
                self.report(r);
            }
            Cmd::SwitchWorkspace { id } => {
                let r = self.b.switch_workspace(&id, now);
                self.report(r);
            }
            Cmd::SetSettings { settings } => {
                let old_proxy = self.b.settings.proxy.clone();
                let old_shield = (
                    self.b.settings.shields.clone(),
                    self.b.settings.privacy.clone(),
                );
                let look = |s: &Settings| (s.theme.clone(), s.dark_shade.clone(), s.glass);
                let old_look = look(&self.b.settings);
                let old_colour = self.b.settings.colour().to_string();
                let old_ua = self.b.settings.user_agent.clone();
                let old_rules = self.b.settings.agent_rules.clone();
                let old_dev = self.b.settings.effective();
                let (old_cache, old_saver) = (
                    self.b.settings.cache.clone(),
                    self.b.settings.memory_saver.clone(),
                );
                match self.b.change_pictures(|b| b.settings.apply(*settings)) {
                    Ok(()) => {
                        if self.b.settings.agent_rules != old_rules {
                            self.guard_rules();
                        }
                        if look(&self.b.settings) != old_look {
                            self.apply_look();
                        }
                        if self.b.settings.colour() != old_colour {
                            self.win
                                .set_window_icon(crate::brand::window(self.b.settings.colour()));
                            self.brand_files(Duration::from_secs(2));
                        }
                        crate::ua::set_sites(&self.b.settings.site_user_agents);
                        crate::permissions::set_never(&self.b.settings.never_ask);
                        if self.b.settings.user_agent != old_ua
                            || self.b.settings.effective() != old_dev
                        {
                            self.dev_settings_changed(&old_dev);
                            self.sync_agents();
                        }
                        let port = self.b.settings.effective().debug_port;
                        if port != old_dev.debug_port && port != self.views.debug_port.is_some() {
                            self.toast(
                                "info",
                                if port {
                                    "Restart Flux to open the debugging port."
                                } else {
                                    "The debugging port stays open until you restart Flux."
                                },
                            );
                        }
                        if self.b.settings.cache.max_mb != old_cache.max_mb {
                            self.toast("info", "Cache size limit saved. Restart Flux to apply it.");
                        }
                        if self.b.settings.memory_saver != old_saver {
                            self.perf_apply_all();
                        }
                        if self.b.settings.proxy != old_proxy {
                            self.toast("info", "Global proxy saved. Restart Flux to apply it.");
                        }
                        self.devtools_watch();
                        self.devtools_side();
                        self.shield_settings_changed(old_shield);
                        self.b.dirty = true;
                        let playing = self.views.playing();
                        self.sleep_and_freeze(&playing);
                    }
                    Err(e) => self.toast("error", &e),
                }
            }
            c
            @ (Cmd::ShieldSite { .. } | Cmd::ShieldUpdateLists {} | Cmd::ShieldSession { .. }) => {
                self.shield_cmd(&c);
            }
            c @ (Cmd::ExtInstallStore { .. }
            | Cmd::ExtInstallFile { .. }
            | Cmd::ExtConfirm { .. }
            | Cmd::ExtSetEnabled { .. }
            | Cmd::ExtSetSession { .. }
            | Cmd::ExtSetIsolated { .. }
            | Cmd::ExtSetSites { .. }
            | Cmd::ExtSetKey { .. }
            | Cmd::ExtAskKey { .. }
            | Cmd::ExtCopyData { .. }
            | Cmd::ExtRevokeData { .. }
            | Cmd::ExtReload { .. }
            | Cmd::ExtPin { .. }
            | Cmd::ExtRemove { .. }
            | Cmd::ExtUpdate {}
            | Cmd::ExtPopupWarm {}
            | Cmd::ExtPopup { .. }
            | Cmd::ExtClosePopup {}
            | Cmd::ExtPanelClose {}
            | Cmd::ExtOptions { .. }) => self.ext_cmd(&c),
            c @ Cmd::ExtLoadUnpacked { .. } => self.ext_cmd(&c),
            c @ (Cmd::NetCapture { .. }
            | Cmd::NetClear { .. }
            | Cmd::NetGet { .. }
            | Cmd::NetExportHar { .. }
            | Cmd::NetReplay { .. }
            | Cmd::NetExport { .. }
            | Cmd::NetConditions { .. }
            | Cmd::NetRuleUpsert { .. }
            | Cmd::NetRuleDelete { .. }
            | Cmd::NetRuleMove { .. }
            | Cmd::NetIntercept { .. }
            | Cmd::CookiesList { .. }
            | Cmd::CookieSet { .. }
            | Cmd::CookieDelete { .. }
            | Cmd::SetEmulation { .. }
            | Cmd::SetUserAgent { .. }) => {
                self.net_cmd(c);
                self.touch();
                return;
            }
            c @ (Cmd::SessionExport { .. } | Cmd::SessionImport { .. }) => {
                self.io_ui(c);
                return;
            }
            c @ (Cmd::CookiesExport { .. } | Cmd::CookiesImport { .. }) => {
                self.io_ui(c);
                return;
            }
            Cmd::PickFile { purpose, filters } => {
                self.pick_file(purpose, filters);
                return;
            }
            Cmd::PickBackground {} => {
                self.pick_background();
                self.background_rev = crate::assets::background_rev();
            }
            Cmd::PermissionsList {} => {
                self.permissions_list();
                return;
            }
            Cmd::PermissionSet {
                origin,
                kind,
                state,
            } => {
                self.permission_set(&origin, kind, state);
                return;
            }
            Cmd::Devtools { id } => {
                self.devtools(&id);
                return;
            }
            Cmd::DevtoolsClose { id } => {
                self.devtools_close(&id);
                return;
            }
            Cmd::DevtoolsArea { x, y, w, h } => {
                self.views.dock_area = area([x, y, w, h]);
                self.views.place_docks(None);
                return;
            }
            Cmd::ExtPanelArea { x, y, w, h } => {
                self.views.panel_area = area([x, y, w, h]);
                self.views.place_panels();
                return;
            }
            Cmd::PermissionAnswer { id, answer } => {
                let asked = crate::permissions::asks().into_iter().find(|a| a.id == id);
                crate::permissions::answer(id, answer);
                if asked
                    .is_some_and(|a| a.kind == crate::permissions::PermissionKind::Notifications)
                {
                    self.perf.ask_again = 2;
                }
                self.send_permission_asks();
                return;
            }
            Cmd::SignInWith { tab, session } => return self.sign_in_with(tab, session),
            Cmd::TabShot {} => {
                self.tab_shot();
                return;
            }
            Cmd::TabMem { id } => {
                self.tab_mem(id);
                return;
            }
            Cmd::SnippetRun { id, code } => return self.snippet_run(id, code),
            Cmd::PageCheck { id } => return self.page_check(id),
            Cmd::PageCheckShow { id, at } => return self.page_check_show(id, at),
            Cmd::SiteReset { id } => return self.site_reset(id),
            Cmd::LocalServers {} => return self.local_servers(),
            Cmd::ApiSend { id, tab, request } => return self.api_send(id, tab, request),
            Cmd::AskPick { id } => return self.ask_pick(id),
            Cmd::AskPickEnd {} => return self.ask_pick_end(),
            Cmd::AskSend { note } => return self.ask_send(note),
            Cmd::AskDelete { ask } => return self.ask_delete(ask),
            Cmd::AsksList {} => return self.asks_send(),
            Cmd::MomentRec { id, on } => {
                if let Err(e) = self.moment_record(&id, on, None) {
                    self.toast("error", &format!("Not recorded: {e}"));
                }
                return self.moment_send(&id, 0);
            }
            Cmd::MomentGet { id, since } => return self.moment_send(&id, since.unwrap_or(0)),
            Cmd::PageCompare { id, action, reload } => {
                let f = crate::automation::Flow::Compare {
                    id: id.clone(),
                    action,
                    reload,
                };
                return self.page_flow(id, f);
            }
            Cmd::PageSpeed { id, reload } => {
                let f = crate::automation::Flow::Speed {
                    id: id.clone(),
                    reload,
                };
                return self.page_flow(id, f);
            }
            Cmd::PointSave { id, name } => return self.user_point_save(&id, name),
            Cmd::PointRestore { id, point } => return self.user_point_restore(&id, point),
            Cmd::PointDelete { point } => {
                self.point_delete(&guard::Who::user().id, point);
                return self.points_send();
            }
            Cmd::PointsList {} => return self.points_send(),
            Cmd::Screenshot { ids } => {
                for id in ids {
                    let p = self.proxy.clone();
                    let r = self.screenshot(&id, move |r| {
                        let (level, text) = match r {
                            Ok(path) => ("info", format!("Screenshot saved: {}", path.display())),
                            Err(e) => ("error", format!("Screenshot failed: {e}")),
                        };
                        let _ = p.send_event(Ev::Toast(level, text));
                    });
                    if let Err(e) = r {
                        self.toast("error", &format!("Screenshot failed: {e}"));
                    }
                }
                return;
            }
            Cmd::Find { id, text, forward } => {
                let Some(v) = self.views.get(&id) else { return };
                let same = self.find.as_ref().is_some_and(|f| f.0 == id && f.1 == text);
                let r = if text.is_empty() {
                    platform::find_stop(v);
                    self.find = None;
                    Ok(())
                } else if same {
                    platform::find_step(v, forward)
                } else {
                    let r = platform::find_start(v, &text);
                    self.find = Some((id, text));
                    r
                };
                if let Err(e) = r {
                    self.toast("error", &format!("Find is not available: {}", e.message()));
                }
                return;
            }
            Cmd::FindStop { id } => {
                if let Some(v) = self.views.get(&id) {
                    platform::find_stop(v);
                }
                self.find = None;
                return;
            }
        }
        self.finish();
    }

    /// The tab shows a native page (not the start page or Settings, which the chrome draws).
    fn shows_page(&self, id: &str) -> bool {
        self.b.shows_page(id)
    }

    /// The site's tab comes to the front and its `onclick` runs; a closed tab is opened again at the site.
    fn notification_clicked(&mut self, n: u32) {
        let Some((tab, sid, origin)) = crate::notify::target(n) else {
            return;
        };
        let site = |u: &str| {
            let end = u.find("://")? + 3;
            let end = u[end..].find(['/', '?', '#']).map_or(u.len(), |i| end + i);
            crate::permissions::valid_origin(&u[..end])
        };
        let same = self
            .b
            .tab(&tab)
            .is_some_and(|t| site(&t.url).is_some() && site(&t.url) == site(&origin));
        if self.win.is_minimized() {
            self.win.set_minimized(false);
        }
        self.win.set_focus();
        if self.b.session(&sid).is_some_and(Session::locked) {
            // Only that there was something; what it was waits behind the lock.
            crate::notify::close(n);
            let _ = self.chrome.focus();
            return self.send(&Msg::Shortcut {
                action: "unlock_profile",
            });
        }
        let cmd = if same {
            Cmd::ActivateTab { id: tab }
        } else {
            let Some(url) = crate::permissions::valid_origin(&origin) else {
                return crate::notify::close(n);
            };
            // The same account, or none: the site must not see another identity.
            if self.b.session(&sid).is_none() {
                return crate::notify::close(n);
            }
            Cmd::NewTab {
                url: Some(url),
                mode: Some(SessionMode::Existing),
                session_id: Some(sid),
                group_id: None,
                background: false,
                hidden: false,
            }
        };
        self.cmd(cmd);
        crate::notify::deliver_click(n);
    }

    /// Views whose profiles hold site permissions: one per normal profile with an open page, and always the
    /// main profile (through a hidden view when none of its pages is open). `all` = every normal profile, so a
    /// site blocked here is not still allowed in an account that happens to be closed.
    fn permission_views(&mut self, all: bool) -> Vec<&WebView> {
        let eff = self.b.settings.effective();
        let mut profiles: Vec<(String, Env)> = vec![];
        // Not of the locked profile: the list would name its sites.
        let open = |s: &&Session| !s.temporary && !s.locked();
        for s in self.b.sessions.iter().filter(open) {
            if !profiles.iter().any(|p| p.0 == s.profile) {
                profiles.push((s.profile.clone(), Env::of(s, &eff)));
            }
        }
        let tabs: Vec<String> = profiles
            .iter()
            .filter_map(|p| self.views.tab_of_profile(&p.0))
            .collect();
        let wanted = if all { profiles.len() } else { 1 };
        for (p, env) in profiles.into_iter().take(wanted) {
            if self.views.tab_of_profile(&p).is_none()
                && !self.perm_views.iter().any(|v| v.0 == p)
                && let Some(v) = self.profile_view(&p, &env)
            {
                self.perm_views.push((p, v));
            }
        }
        let mut views: Vec<&WebView> = tabs.iter().filter_map(|t| self.views.get(t)).collect();
        views.extend(self.perm_views.iter().map(|v| &v.1));
        views
    }

    fn permissions_list(&mut self) {
        let px = self.proxy.clone();
        let views = self.permission_views(false);
        let got = std::rc::Rc::new(RefCell::new((views.len(), vec![])));
        for v in &views {
            let (got, px) = (got.clone(), px.clone());
            crate::permissions::list(v, move |items| {
                let mut g = got.borrow_mut();
                g.0 -= 1;
                g.1.extend(items);
                if g.0 == 0 {
                    let all = crate::permissions::merge(std::mem::take(&mut g.1));
                    let _ = px.send_event(Ev::Permissions(Some(all)));
                }
            });
        }
        if views.is_empty() {
            let _ = px.send_event(Ev::Permissions(Some(vec![])));
        }
    }

    fn permission_set(
        &mut self,
        origin: &str,
        kind: crate::permissions::PermissionKind,
        state: crate::permissions::PermissionChange,
    ) {
        let Some(origin) = crate::permissions::valid_origin(origin) else {
            return self.toast("error", "That is not a website address");
        };
        crate::permissions::forget(&origin, kind);
        let px = self.proxy.clone();
        let views = self.permission_views(true);
        let left = std::cell::Cell::new((views.len(), true));
        let done: std::rc::Rc<dyn Fn(bool)> = std::rc::Rc::new(move |ok| {
            let (n, all) = left.get();
            left.set((n - 1, all && ok));
            if n == 1 {
                if !(all && ok) {
                    let text = "The permission could not be changed".to_string();
                    let _ = px.send_event(Ev::Toast("error", text));
                }
                let _ = px.send_event(Ev::Permissions(None));
            }
        });
        for v in views {
            crate::permissions::set(v, &origin, kind, state, done.clone());
        }
    }

    fn clear_browsing_data(
        &mut self,
        range: HistoryRange,
        history: bool,
        downloads: bool,
        cookies: bool,
        cache: bool,
    ) {
        let now = now_ms();
        if history {
            self.b.clear_history(range, now);
            self.b.recently_closed.clear();
        }
        if downloads {
            crate::downloads::clear();
            self.send_downloads();
        }
        if !(cookies || cache) {
            return self.toast("info", "Browsing data cleared");
        }
        let start = match range {
            HistoryRange::LastHour => (now - 3_600_000) as f64 / 1e3,
            HistoryRange::LastDay => (now - 86_400_000) as f64 / 1e3,
            HistoryRange::All => 0.0,
        };
        // A profile's data can only be cleared through a live view of it. Say so when one is left out:
        // claiming success for data that is still there would be worse than an extra step.
        let mut done: std::collections::HashSet<String> = Default::default();
        let mut failed = false;
        for (_, profile, v) in self.views.live() {
            if done.contains(profile) {
                continue;
            }
            done.insert(profile.to_string());
            let px = self.proxy.clone();
            let r = platform::clear_data(v, cookies, cache, start, move |ok| {
                if !ok {
                    let _ = px.send_event(Ev::Toast(
                        "error",
                        "Some browsing data could not be cleared".into(),
                    ));
                }
            });
            failed |= r.is_err();
        }
        // What a profile left in an environment that is not in use now has no view: its folder goes.
        if cookies && start == 0.0 {
            let eff = self.b.settings.effective();
            let names = self.views.env_names();
            let stale: Vec<String> = self
                .b
                .sessions
                .iter()
                .filter(|s| done.contains(&s.profile))
                .flat_map(|s| {
                    let cur = Env::of(s, &eff).dir();
                    let other = names.iter().filter(move |e| **e != cur);
                    other.map(|e| crate::webviews::env_entry(&s.profile, e))
                })
                .collect();
            let queued = sweep_profiles(&self.views.data_dir, &stale);
            self.pending_profiles.extend(queued);
            self.save_pending();
            self.ext_copies_swept();
        }
        let left = self
            .b
            .sessions
            .iter()
            .filter(|s| !done.contains(&s.profile))
            .count();
        if failed {
            self.toast("error", "Some browsing data could not be cleared");
        } else if left == 0 {
            self.toast("info", "Browsing data cleared");
        } else if done.is_empty() {
            self.toast(
                "error",
                "Open any website first, then clear again: cookies and cache can only be cleared while a page is loaded",
            );
        } else {
            self.toast(
                "info",
                &format!("Cleared for open accounts. {left} account(s) without an open page still have their data"),
            );
        }
    }
}

/// Log-safe description of a rejected IPC body: byte length and command name only.
fn ipc_summary(body: &str) -> String {
    let cmd = serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .and_then(|v| v.get("cmd")?.as_str().map(str::to_owned))
        .filter(|c| c.len() <= 40 && c.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '_'));
    format!(
        "{} bytes, cmd={}",
        body.len(),
        cmd.as_deref().unwrap_or("unparseable")
    )
}

/// Checks (`tick`, about 5 s apart) without a Ready after which the chrome is loaded again. The first one gives a slow
/// disk time: loading again throws away what is there.
const RETRY_UI: [u8; 3] = [3, 6, 10];
/// Checks after which the pages are shown without the chrome.
const SHOW_PAGES: u8 = 4;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ipc_summary_hides_body() {
        let s = ipc_summary(r#"{"cmd":"session_export","passphrase":"hunter2hunter2"}"#);
        assert!(s.contains("cmd=session_export") && !s.contains("hunter2"));
        assert_eq!(ipc_summary("not json secret"), "15 bytes, cmd=unparseable");
        assert!(ipc_summary(r#"{"cmd":"a b\n"}"#).ends_with("unparseable"));
    }

    #[test]
    fn rate_limit() {
        let t0 = Instant::now();
        let mut r = RateLimiter::new(3, Duration::from_secs(5));
        assert!(r.allow(t0) && r.allow(t0) && r.allow(t0));
        assert!(!r.allow(t0 + Duration::from_secs(4)));
        assert!(r.allow(t0 + Duration::from_secs(6)));
    }

    #[test]
    fn external_requests() {
        let t0 = Instant::now();
        let mut e = ExtReqs::default();
        let id = e.issue("mailto:a@b.c", t0);
        assert_eq!(e.take("nope", None, t0), None);
        assert_eq!(e.take(&id, Some("mailto:x@y.z"), t0), None);
        assert_eq!(e.take(&id, None, t0).as_deref(), Some("mailto:a@b.c"));
        assert_eq!(e.take(&id, None, t0), None, "single use");
        let id = e.issue("tel:1", t0);
        assert_eq!(
            e.take(&id, None, t0 + Duration::from_secs(61)),
            None,
            "expired"
        );
    }
}
