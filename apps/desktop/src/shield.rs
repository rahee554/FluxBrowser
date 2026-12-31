//! Flux Shields (docs/PRIVACY.md): ad/tracker blocking with Brave's `adblock` engine, cosmetic
//! filtering, URL rewrites (HTTPS upgrade, tracking-parameter stripping) and the privacy settings.
//! This file is pure logic plus the list updater; the WebView2 hooks live in `shield/webview.rs`.
use crate::Ev;
use adblock::{
    cosmetic_filter_cache::UrlSpecificResources, lists::FilterSet, lists::ParseOptions,
    request::Request, Engine,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc, Arc, Mutex, RwLock,
    },
    time::{Duration, Instant},
};
use tao::event_loop::EventLoopProxy;

pub mod webview;

// ---------- filter lists ----------

pub struct ListDef {
    pub id: &'static str,
    pub name: &'static str,
    pub url: &'static str,
    pub default_on: bool,
}

/// Lists are downloaded on first run (nothing is bundled). Licenses and attribution: docs/PRIVACY.md.
pub const LISTS: &[ListDef] = &[
    ListDef {
        id: "easylist",
        name: "EasyList",
        url: "https://easylist.to/easylist/easylist.txt",
        default_on: true,
    },
    ListDef {
        id: "easyprivacy",
        name: "EasyPrivacy",
        url: "https://easylist.to/easylist/easyprivacy.txt",
        default_on: true,
    },
    ListDef {
        id: "ublock-filters",
        name: "uBlock Origin filters",
        url: "https://ublockorigin.github.io/uAssets/filters/filters.min.txt",
        default_on: true,
    },
    ListDef {
        id: "ublock-privacy",
        name: "uBlock Origin privacy",
        url: "https://ublockorigin.github.io/uAssets/filters/privacy.min.txt",
        default_on: true,
    },
    ListDef {
        id: "peter-lowe",
        name: "Peter Lowe's ad and tracking server list",
        url: "https://pgl.yoyo.org/adservers/serverlist.php?hostformat=adblockplus&showintro=1&mimetype=plaintext",
        default_on: true,
    },
    ListDef {
        id: "easylist-cookie",
        name: "EasyList Cookie (annoyances, cookie banners)",
        url: "https://secure.fanboy.co.nz/fanboy-cookiemonster.txt",
        default_on: false,
    },
];

const REFRESH: Duration = Duration::from_secs(24 * 3600);
const RETRY: Duration = Duration::from_secs(30 * 60);
const CUSTOM_ID: &str = "custom";

// ---------- settings (docs/IPC.md) ----------

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct ListCfg {
    pub id: String,
    pub enabled: bool,
    /// Filled when a snapshot is sent to the UI; not meaningful in a patch.
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub last_updated: Option<i64>,
    #[serde(default)]
    pub rules: u32,
    #[serde(default)]
    pub error: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ShieldSettings {
    pub enabled: bool,
    pub lists: Vec<ListCfg>,
    pub cosmetic: bool,
}

impl Default for ShieldSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            lists: LISTS
                .iter()
                .map(|l| ListCfg {
                    id: l.id.into(),
                    enabled: l.default_on,
                    name: l.name.into(),
                    ..Default::default()
                })
                .collect(),
            cosmetic: true,
        }
    }
}

impl ShieldSettings {
    /// Ids of the enabled lists (lists missing from the stored settings use their default).
    pub fn enabled_ids(&self) -> Vec<String> {
        LISTS
            .iter()
            .filter(|l| {
                self.lists
                    .iter()
                    .find(|c| c.id == l.id)
                    .map_or(l.default_on, |c| c.enabled)
            })
            .map(|l| l.id.to_string())
            .collect()
    }

    pub fn apply(&mut self, p: ShieldsPatch) -> Result<(), String> {
        if let Some(b) = p.enabled {
            self.enabled = b;
        }
        if let Some(b) = p.cosmetic {
            self.cosmetic = b;
        }
        for t in p.lists.unwrap_or_default() {
            if !LISTS.iter().any(|l| l.id == t.id) {
                return Err(format!("unknown filter list '{}'", t.id));
            }
            match self.lists.iter_mut().find(|c| c.id == t.id) {
                Some(c) => c.enabled = t.enabled,
                None => self.lists.push(ListCfg {
                    id: t.id,
                    enabled: t.enabled,
                    ..Default::default()
                }),
            }
        }
        Ok(())
    }
}

#[derive(Deserialize, Debug, Default, Clone)]
#[serde(deny_unknown_fields)]
pub struct ListToggle {
    pub id: String,
    pub enabled: bool,
}

#[derive(Deserialize, Debug, Default, Clone)]
#[serde(deny_unknown_fields)]
pub struct ShieldsPatch {
    pub enabled: Option<bool>,
    pub cosmetic: Option<bool>,
    pub lists: Option<Vec<ListToggle>>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct PrivacySettings {
    /// Read at startup (browser argument): needs a restart.
    pub block_3p_cookies: bool,
    pub tracking_strict: bool,
    pub https_upgrade: bool,
    pub strip_params: bool,
    /// Force relay-only ICE (page shim): no local or public address is exposed. Breaks peer-to-peer without TURN.
    pub webrtc_protect: bool,
    pub gpc: bool,
    /// The engine's autofill of addresses and cards. Its password saving is always off.
    pub password_save: bool,
    /// Flux saves and fills passwords (OD-031).
    #[serde(default = "on")]
    pub password_manager: bool,
}

fn on() -> bool {
    true
}

impl Default for PrivacySettings {
    fn default() -> Self {
        Self {
            block_3p_cookies: true,
            tracking_strict: true,
            https_upgrade: true,
            strip_params: true,
            webrtc_protect: true,
            gpc: true,
            password_save: false,
            password_manager: true,
        }
    }
}

#[derive(Deserialize, Debug, Default, Clone)]
#[serde(deny_unknown_fields)]
pub struct PrivacyPatch {
    pub block_3p_cookies: Option<bool>,
    pub tracking_strict: Option<bool>,
    pub https_upgrade: Option<bool>,
    pub strip_params: Option<bool>,
    pub webrtc_protect: Option<bool>,
    pub gpc: Option<bool>,
    pub password_save: Option<bool>,
    pub password_manager: Option<bool>,
}

impl PrivacySettings {
    pub fn apply(&mut self, p: PrivacyPatch) {
        let set = |dst: &mut bool, v: Option<bool>| {
            if let Some(v) = v {
                *dst = v;
            }
        };
        set(&mut self.block_3p_cookies, p.block_3p_cookies);
        set(&mut self.tracking_strict, p.tracking_strict);
        set(&mut self.https_upgrade, p.https_upgrade);
        set(&mut self.strip_params, p.strip_params);
        set(&mut self.webrtc_protect, p.webrtc_protect);
        set(&mut self.gpc, p.gpc);
        set(&mut self.password_save, p.password_save);
        set(&mut self.password_manager, p.password_manager);
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct ShieldStats {
    pub total_blocked: u64,
    pub per_tab: HashMap<String, u32>,
}

// ---------- browser arguments (environment-wide, fixed at startup) ----------

static EXTRA_ARGS: std::sync::OnceLock<String> = std::sync::OnceLock::new();

/// Arguments for the privacy settings that WebView2 only accepts at environment creation.
pub fn args_for(p: &PrivacySettings) -> String {
    // `--force-webrtc-ip-handling-policy` was tried and is ignored by the WebView2 runtime (the public
    // address still showed up as a srflx candidate), so WebRTC is handled by a page shim instead.
    if p.block_3p_cookies {
        // Chromium's third-party-cookie phase-out switch; verified by tests/e2e_shield.rs.
        "--test-third-party-cookie-phaseout".into()
    } else {
        String::new()
    }
}

/// Call once, before any WebView is created.
pub fn init_args(p: &PrivacySettings) {
    let _ = EXTRA_ARGS.set(args_for(p));
}

/// Extra browser arguments for every environment (empty before `init_args`).
pub fn extra_args() -> &'static str {
    EXTRA_ARGS.get().map_or("", String::as_str)
}

// ---------- runtime ----------

#[derive(Default)]
pub struct Cfg {
    pub enabled: bool,
    pub cosmetic: bool,
    pub gpc: bool,
    pub https_upgrade: bool,
    pub strip_params: bool,
    pub sites_off: HashSet<String>,
    /// Hosts that must stay on http (an HTTPS upgrade failed): lives until restart.
    pub http_ok: HashSet<String>,
    pub lists: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ListStatus {
    pub last_updated: Option<i64>,
    pub rules: u32,
    pub error: Option<String>,
}

/// Events from WebView2 callbacks and the updater thread to the event loop.
pub enum ShieldEv {
    /// A request was blocked (tab, url).
    Blocked(String, String),
    /// A new document started loading in this tab: its counter restarts.
    NewDoc(String),
    /// Load this URL instead (tab, url).
    Redirect(String, String),
    /// An upgraded navigation failed (tab, host).
    UpgradeFailed(String, String),
    /// List status or engine changed.
    Lists,
}

pub enum Job {
    /// Download everything now.
    Update,
    /// Enabled set changed: download only what is missing, rebuild.
    Rebuild,
}

/// The answer to one view's last question, so that the same one is not worked out again.
pub struct Last<K, V>(Option<(K, V)>);

impl<K, V> Default for Last<K, V> {
    fn default() -> Self {
        Self(None)
    }
}

impl<K: PartialEq, V> Last<K, V> {
    pub fn get(&mut self, key: K, make: impl FnOnce() -> V) -> &V {
        if self.0.as_ref().is_some_and(|(k, _)| *k != key) {
            self.0 = None;
        }
        &self.0.get_or_insert_with(|| (key, make())).1
    }
}

/// A view's last rule lookup, by (address, engine generation). The address, not only the host:
/// `$generichide` exceptions depend on it.
pub type PageRules = Last<(String, u64), UrlSpecificResources>;

pub struct Shield {
    dir: PathBuf,
    engine: RwLock<Option<Arc<Engine>>>,
    /// Bumped whenever the engine is swapped (cosmetic scripts are rebuilt).
    pub epoch: AtomicU64,
    pub cfg: RwLock<Cfg>,
    /// Per-session override of the global switch, by tab (Some(false) = off, Some(true) = on).
    pub tab_ov: RwLock<HashMap<String, bool>>,
    /// Top-level document URL per tab (source of its subresource requests).
    top: Mutex<HashMap<String, String>>,
    /// tab -> (http url, https url, when): a pending HTTPS upgrade.
    upgraded: Mutex<HashMap<String, (String, String, Instant)>>,
    pub status: Mutex<HashMap<String, ListStatus>>,
    jobs: Mutex<Option<mpsc::Sender<Job>>>,
    custom: Vec<PathBuf>,
    /// True while the worker is deserializing the cached engine at startup.
    warming: std::sync::atomic::AtomicBool,
    /// End of the one wait budget all requests share while warming.
    warm_end: std::sync::OnceLock<Instant>,
    /// False while nothing blocks or no list is enabled: no engine is held then.
    wanted: std::sync::atomic::AtomicBool,
    synced: std::sync::atomic::AtomicBool,
}

/// Clears `warming` when dropped, also if loading the cached engine panics.
struct Warming<'a>(&'a std::sync::atomic::AtomicBool);

impl Drop for Warming<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Relaxed);
    }
}

impl Shield {
    pub fn new(dir: PathBuf) -> Self {
        let custom = std::env::var("FLUX_SHIELD_LISTS")
            .map(|v| {
                v.split([';', ','])
                    .filter(|s| !s.trim().is_empty())
                    .map(|s| PathBuf::from(s.trim()))
                    .collect()
            })
            .unwrap_or_default();
        Self {
            dir,
            engine: RwLock::new(None),
            epoch: AtomicU64::new(0),
            cfg: RwLock::new(Cfg::default()),
            tab_ov: RwLock::new(HashMap::new()),
            top: Mutex::new(HashMap::new()),
            upgraded: Mutex::new(HashMap::new()),
            status: Mutex::new(HashMap::new()),
            jobs: Mutex::new(None),
            custom,
            warming: Default::default(),
            warm_end: Default::default(),
            wanted: true.into(),
            synced: Default::default(),
        }
    }

    /// Create the shared state and start the list worker (or build the local test lists synchronously).
    pub fn start(
        root: &Path,
        proxy: EventLoopProxy<Ev>,
        on: bool,
        lists: Vec<String>,
    ) -> Arc<Self> {
        let sh = Arc::new(Self::new(root.join("shield")));
        let wanted = on && !lists.is_empty();
        sh.cfg.write().unwrap().lists = lists;
        if !sh.custom.is_empty() {
            // Tests: local files only, no network. Built before any page loads.
            let r = sh.build_custom();
            sh.status.lock().unwrap().insert(
                CUSTOM_ID.into(),
                ListStatus {
                    last_updated: Some(crate::model::now_ms()),
                    rules: r.as_ref().copied().unwrap_or(0),
                    error: r.err(),
                },
            );
            return sh;
        }
        sh.wanted.store(wanted, Ordering::Relaxed);
        sh.warming.store(
            wanted && sh.dir.join("engine.bin").is_file(),
            Ordering::Relaxed,
        );
        let (tx, rx) = mpsc::channel();
        *sh.jobs.lock().unwrap() = Some(tx);
        let s2 = sh.clone();
        std::thread::spawn(move || s2.worker(rx, proxy));
        sh
    }

    pub fn job(&self, j: Job) {
        if let Some(tx) = self.jobs.lock().unwrap().as_ref() {
            let _ = tx.send(j);
        }
    }

    pub fn is_custom(&self) -> bool {
        !self.custom.is_empty()
    }

    fn build_custom(&self) -> Result<u32, String> {
        let mut texts = vec![];
        for p in &self.custom {
            texts.push(std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()))?);
        }
        let n = texts.iter().map(|t| count_rules(t)).sum();
        self.set_engine(build_engine(texts));
        Ok(n)
    }

    fn set_engine(&self, e: Engine) {
        let mut slot = self.engine.write().unwrap();
        // Asked under the lock: a build that ends after a switch-off must not bring the engine back.
        *slot = self.wanted.load(Ordering::Relaxed).then(|| Arc::new(e));
        self.epoch.fetch_add(1, Ordering::Relaxed);
    }

    /// `on`: blocking is on, globally or for some session. Switching off (or no list left) drops the engine
    /// at once; switching on loads it on the worker.
    pub fn want(&self, on: bool) {
        let first = !self.synced.swap(true, Ordering::Relaxed);
        if self.is_custom() {
            return;
        }
        let wanted = on && !self.cfg.read().unwrap().lists.is_empty();
        if self.wanted.swap(wanted, Ordering::Relaxed) == wanted {
            return;
        }
        if wanted {
            // Only at the start do requests wait for it; later they pass until it is there.
            if first && self.dir.join("engine.bin").is_file() {
                self.warming.store(true, Ordering::Relaxed);
            }
            self.job(Job::Rebuild);
        } else {
            *self.engine.write().unwrap() = None;
            self.epoch.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// First requests after launch wait (max 2 s in total, only while a cached engine is loading) so
    /// nothing slips through unfiltered. No cache (fresh install) or a failed load never waits.
    pub fn wait_engine(&self) -> bool {
        if self.warming.load(Ordering::Relaxed) && !self.has_engine() {
            let end = *self
                .warm_end
                .get_or_init(|| Instant::now() + Duration::from_secs(2));
            while self.warming.load(Ordering::Relaxed) && !self.has_engine() && Instant::now() < end
            {
                std::thread::sleep(Duration::from_millis(2));
            }
        }
        self.has_engine()
    }

    pub fn has_engine(&self) -> bool {
        self.engine.read().unwrap().is_some()
    }

    // ----- decisions -----

    fn site_off(cfg: &Cfg, host: &str) -> bool {
        cfg.sites_off.iter().any(|s| {
            host.strip_suffix(s.as_str())
                .is_some_and(|sub| sub.is_empty() || sub.ends_with('.'))
        })
    }

    /// Are blocking, cosmetic filtering and parameter stripping active for this tab on this page?
    pub fn active(&self, tab: &str, top_url: &str) -> bool {
        let cfg = self.cfg.read().unwrap();
        let ov = self.tab_ov.read().unwrap().get(tab).copied();
        ov != Some(false)
            && (cfg.enabled || ov == Some(true))
            && host_of(top_url).is_none_or(|h| !Self::site_off(&cfg, &h))
    }

    /// Top-level document URL of a tab (empty when unknown).
    pub fn top_of(&self, tab: &str) -> String {
        self.top
            .lock()
            .unwrap()
            .get(tab)
            .cloned()
            .unwrap_or_default()
    }

    pub fn gpc(&self) -> bool {
        self.cfg.read().unwrap().gpc
    }

    /// Should this request be blocked? `top` is `top_of(tab)`, `rtype` an adblock request type.
    pub fn should_block(&self, tab: &str, top: &str, url: &str, rtype: &str) -> bool {
        let Some(eng) = self.engine.read().unwrap().clone() else {
            return false;
        };
        if !self.active(tab, top) {
            return false;
        }
        let source = if top.is_empty() { url } else { top };
        Request::new(url, source, rtype, "GET")
            .is_ok_and(|r| eng.check_network_request(&r).should_block())
    }

    /// Is cosmetic filtering on for this tab on this page?
    pub fn cosmetic_on(&self, tab: &str, url: &str) -> bool {
        self.cfg.read().unwrap().cosmetic && self.active(tab, url)
    }

    /// The rules of a page URL; None when cosmetic filtering is off for it. `last` is only read
    /// while it is on, so switching off needs no reset.
    pub fn cosmetic_for<'a>(
        &self,
        tab: &str,
        url: &str,
        last: &'a mut PageRules,
    ) -> Option<&'a UrlSpecificResources> {
        if !self.cosmetic_on(tab, url) {
            return None;
        }
        // Read before the engine: a swap in between only means one lookup more next time.
        let epoch = self.epoch.load(Ordering::Relaxed);
        let eng = self.engine.read().unwrap().clone()?;
        Some(last.get((url.into(), epoch), || eng.url_cosmetic_resources(url)))
    }

    /// Generic class/id hide rules for the classes and ids present on a page.
    pub fn generic_css(
        &self,
        tab: &str,
        url: &str,
        classes: &[String],
        ids: &[String],
        last: &mut PageRules,
    ) -> String {
        let Some(r) = self.cosmetic_for(tab, url, last) else {
            return String::new();
        };
        let Some(eng) = self.engine.read().unwrap().clone() else {
            return String::new();
        };
        if r.generichide {
            return String::new();
        }
        hide_css(
            eng.hidden_class_id_selectors(classes, ids, &r.exceptions)
                .iter(),
        )
    }

    /// Called at every top-level NavigationStarting. Returns the URL to load instead (if a rewrite
    /// applies) and whether this starts a new document (counters restart).
    pub fn on_nav(&self, tab: &str, url: &str, redirected: bool) -> (Option<String>, bool) {
        let prev = self.top.lock().unwrap().insert(tab.into(), url.into());
        let new_doc = prev.is_none_or(|p| !same_doc_fragment(&p, url));
        let (strip, upgrade, http_ok_host) = {
            let cfg = self.cfg.read().unwrap();
            (
                cfg.strip_params && self.active(tab, url),
                cfg.https_upgrade,
                host_of(url).is_some_and(|h| cfg.http_ok.contains(&h)),
            )
        };
        let mut out = url.to_string();
        if strip && let Some(s) = strip_params(&out) {
            out = s;
        }
        if upgrade && !http_ok_host {
            // Bound first, so the read lock is gone before the write below.
            let https = https_upgrade(&out, &self.cfg.read().unwrap().http_ok);
            if let Some(u) = https {
                let mut up = self.upgraded.lock().unwrap();
                // A server that sends us straight back to http would loop: stay on http for this host.
                let looped = redirected
                    && up.get(tab).is_some_and(|(_, https, t)| {
                        t.elapsed() < Duration::from_secs(15) && host_of(https) == host_of(&out)
                    });
                if looped {
                    if let Some(h) = host_of(&out) {
                        self.cfg.write().unwrap().http_ok.insert(h);
                    }
                } else {
                    up.insert(tab.into(), (out.clone(), u.clone(), Instant::now()));
                    out = u;
                }
            }
        }
        ((out != url).then_some(out), new_doc)
    }

    /// A top-level navigation finished. Returns the host if it was an HTTPS upgrade that failed.
    pub fn nav_done(&self, tab: &str, ok: bool, cancelled: bool) -> Option<String> {
        if cancelled {
            return None;
        }
        let top = self.top_of(tab);
        let mut up = self.upgraded.lock().unwrap();
        let (_, https, _) = up.get(tab)?;
        if *https != top {
            return None;
        }
        let host = host_of(https);
        up.remove(tab);
        if ok {
            None
        } else {
            host
        }
    }

    pub fn forget_tab(&self, tab: &str) {
        self.top.lock().unwrap().remove(tab);
        self.upgraded.lock().unwrap().remove(tab);
    }

    // ----- worker -----

    fn path(&self, id: &str) -> PathBuf {
        self.dir.join("lists").join(format!("{id}.txt"))
    }

    fn enabled_lists(&self) -> Vec<&'static ListDef> {
        let ids = self.cfg.read().unwrap().lists.clone();
        LISTS
            .iter()
            .filter(|l| ids.iter().any(|i| i == l.id))
            .collect()
    }

    fn set_status(&self, id: &str, f: impl FnOnce(&mut ListStatus)) {
        f(self.status.lock().unwrap().entry(id.into()).or_default());
    }

    fn worker(&self, rx: mpsc::Receiver<Job>, proxy: EventLoopProxy<Ev>) {
        let _ = std::fs::create_dir_all(self.dir.join("lists"));
        let mut built = self.cached_meta();
        let mut failing = false;
        let mut wait = Duration::ZERO;
        loop {
            let (force, user) = match rx.recv_timeout(wait) {
                Ok(Job::Update) => (true, true),
                Ok(Job::Rebuild) => (false, true),
                Err(mpsc::RecvTimeoutError::Timeout) => (false, false),
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            };
            {
                let _warming = Warming(&self.warming);
                if self.wanted.load(Ordering::Relaxed) && !self.has_engine() && self.load_cached() {
                    let _ = proxy.send_event(Ev::Shield(ShieldEv::Lists));
                }
            }
            let Some(errs) = self.refresh(force, &mut built) else {
                // Nothing wants the lists: sleep until `want` sends a job.
                let _ = proxy.send_event(Ev::Shield(ShieldEv::Lists));
                wait = Duration::MAX;
                continue;
            };
            let _ = proxy.send_event(Ev::Shield(ShieldEv::Lists));
            if errs.is_empty() {
                failing = false;
                wait = REFRESH.min(Duration::from_secs(3600));
            } else {
                if user || !failing {
                    let _ = proxy.send_event(Ev::Toast(
                        "error",
                        format!(
                            "Shields: could not update {}. Will retry later.",
                            errs.join(", ")
                        ),
                    ));
                }
                failing = true;
                wait = RETRY;
            }
        }
    }

    /// Download the lists that are due and build the engine from them. `None`: nothing wants them, so nothing
    /// is downloaded or built. Else the names of the lists that could not be updated.
    fn refresh(&self, force: bool, built: &mut Vec<String>) -> Option<Vec<&'static str>> {
        if !self.wanted.load(Ordering::Relaxed) {
            return None;
        }
        let lists = self.enabled_lists();
        let ids: Vec<String> = lists.iter().map(|l| l.id.to_string()).collect();
        let mut changed = ids != *built;
        let mut errs = vec![];
        let due: Vec<_> = lists
            .iter()
            .filter(|l| {
                let age = std::fs::metadata(self.path(l.id))
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|t| t.elapsed().ok());
                force || age.is_none_or(|a| a > REFRESH)
            })
            .collect();
        // Downloads run in parallel: one slow server must not hold up the others.
        let results: Vec<_> = std::thread::scope(|sc| {
            let hs: Vec<_> = due
                .iter()
                .map(|l| sc.spawn(|| fetch(l.url).and_then(|t| write_atomic(&self.path(l.id), &t))))
                .collect();
            hs.into_iter()
                .map(|h| {
                    h.join()
                        .unwrap_or_else(|_| Err("download thread panicked".into()))
                })
                .collect()
        });
        for (l, r) in due.iter().zip(results) {
            match r {
                Ok(()) => {
                    changed = true;
                    self.set_status(l.id, |s| s.error = None);
                }
                Err(e) => {
                    tracing::warn!("shield list {} update failed: {e}", l.id);
                    errs.push(l.name);
                    self.set_status(l.id, |s| s.error = Some(e));
                }
            }
        }
        // Switched off during the downloads: no build, and the next round builds what came in.
        if !self.wanted.load(Ordering::Relaxed) {
            built.clear();
            return Some(errs);
        }
        let missing = !self.has_engine();
        if ids.is_empty() {
            built.clear();
        } else if changed || missing {
            if let Err(e) = self.rebuild(&ids) {
                tracing::warn!("shield engine build: {e}");
            } else {
                *built = ids;
            }
        }
        Some(errs)
    }

    /// Build from the cached list files, save the serialized engine, swap it in.
    fn rebuild(&self, ids: &[String]) -> Result<(), String> {
        let mut texts = vec![];
        let mut counts = HashMap::new();
        for id in ids {
            // Lists that are not downloaded yet are skipped (they show their error in the status).
            if let Ok(t) = std::fs::read_to_string(self.path(id)) {
                counts.insert(id.clone(), count_rules(&t));
                texts.push(t);
            }
        }
        if texts.is_empty() {
            return Err("no filter lists downloaded yet".into());
        }
        let eng = build_engine(texts);
        let bytes = eng.serialize();
        let _ = std::fs::write(self.dir.join("engine.bin"), bytes);
        let meta = serde_json::json!({"ids": ids, "counts": counts});
        let _ = std::fs::write(self.dir.join("engine.json"), meta.to_string());
        self.set_engine(eng);
        let now = crate::model::now_ms();
        for (id, n) in counts {
            self.set_status(&id, |s| {
                s.rules = n;
                s.last_updated = Some(now);
            });
        }
        Ok(())
    }

    /// Fast start: reuse the engine saved by the last build.
    fn load_cached(&self) -> bool {
        let Ok(bytes) = std::fs::read(self.dir.join("engine.bin")) else {
            return false;
        };
        let mut e = Engine::default();
        if e.deserialize(&bytes).is_err() {
            return false;
        }
        self.set_engine(e);
        true
    }

    /// Rule counts and dates of the last build, for Settings. Returns the list ids it was made from.
    fn cached_meta(&self) -> Vec<String> {
        let meta: serde_json::Value = std::fs::read_to_string(self.dir.join("engine.json"))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        let ids: Vec<String> = serde_json::from_value(meta["ids"].clone()).unwrap_or_default();
        for id in &ids {
            let mtime = std::fs::metadata(self.path(id))
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as i64);
            let n = meta["counts"][id].as_u64().unwrap_or(0) as u32;
            self.set_status(id, |s| {
                s.rules = n;
                s.last_updated = mtime;
            });
        }
        ids
    }
}

pub fn build_engine(texts: Vec<String>) -> Engine {
    let mut fs = FilterSet::new(false);
    for t in texts {
        fs.add_filter_list(t, ParseOptions::default());
    }
    Engine::new_with_filter_set(fs)
}

/// Network + cosmetic filter lines (not comments, headers or blanks).
pub fn count_rules(t: &str) -> u32 {
    t.lines()
        .filter(|l| {
            let l = l.trim();
            !l.is_empty() && !l.starts_with('!') && !l.starts_with('[')
        })
        .count() as u32
}

/// One rule per selector: a selector the browser cannot parse only drops itself.
pub fn hide_css<'a, S: AsRef<str> + 'a>(sels: impl Iterator<Item = S>) -> String {
    let mut v: Vec<String> = sels
        .map(|s| format!("{}{{display:none!important}}", s.as_ref()))
        .collect();
    v.sort();
    v.join("\n")
}

/// Downloaded text must look like a filter list (not an HTML error page).
pub fn looks_like_list(t: &str) -> bool {
    let head: String = t.chars().take(4096).collect();
    t.len() > 64
        && !head.trim_start().starts_with('<')
        && (head.contains("[Adblock") || head.lines().take(30).any(|l| l.starts_with('!')))
}

fn fetch(url: &str) -> Result<String, String> {
    let mut r = crate::fetch::agent(Duration::from_secs(90))?
        .get(url)
        .header("User-Agent", "Flux-Shields/1")
        .call()
        .map_err(|e| e.to_string())?;
    let t = r
        .body_mut()
        .with_config()
        .limit(48 * 1024 * 1024)
        .read_to_string()
        .map_err(|e| e.to_string())?;
    if looks_like_list(&t) {
        Ok(t)
    } else {
        Err("response is not a filter list".into())
    }
}

fn write_atomic(p: &Path, t: &str) -> Result<(), String> {
    let tmp = p.with_extension("tmp");
    std::fs::write(&tmp, t)
        .and_then(|_| std::fs::rename(&tmp, p))
        .map_err(|e| e.to_string())
}

// ---------- URL helpers ----------

struct Parts<'a> {
    scheme: &'a str,
    host: String,
    port: Option<&'a str>,
    /// Everything after the authority.
    rest: &'a str,
    /// Authority without the port (userinfo kept).
    auth_prefix: &'a str,
}

fn parts(url: &str) -> Option<Parts<'_>> {
    let (scheme, after) = url.split_once("://")?;
    let end = after.find(['/', '?', '#']).unwrap_or(after.len());
    let (auth, rest) = after.split_at(end);
    let (user, hostport) = match auth.rfind('@') {
        Some(i) => auth.split_at(i + 1),
        None => ("", auth),
    };
    let (host, port) = if let Some(v6) = hostport.strip_prefix('[') {
        let close = v6.find(']')?;
        (&hostport[..close + 2], v6[close + 1..].strip_prefix(':'))
    } else {
        match hostport.rsplit_once(':') {
            Some((h, p)) => (h, Some(p)),
            None => (hostport, None),
        }
    };
    if host.is_empty() {
        return None;
    }
    Some(Parts {
        scheme,
        host: host.trim_end_matches('.').to_ascii_lowercase(),
        port,
        rest,
        auth_prefix: user,
    })
}

/// Lowercase host without port or trailing dot (IPv6 keeps its brackets).
pub fn host_of(url: &str) -> Option<String> {
    parts(url).map(|p| p.host)
}

/// Same document, only the fragment differs (and the new URL has one): not a new page load.
fn same_doc_fragment(old: &str, new: &str) -> bool {
    new.contains('#') && old.split('#').next() == new.split('#').next()
}

const TRACKING_PARAMS: &[&str] = &[
    "fbclid",
    "gclid",
    "gclsrc",
    "dclid",
    "gbraid",
    "wbraid",
    "msclkid",
    "mc_eid",
    "mc_cid",
    "igshid",
    "yclid",
    "twclid",
    "ttclid",
    "li_fat_id",
    "_hsenc",
    "_hsmi",
    "mkt_tok",
    "oly_anon_id",
    "oly_enc_id",
    "vero_id",
    "wickedid",
    "rb_clickid",
    "s_cid",
    "srsltid",
    "_openstat",
    "ref_src",
];

fn is_tracking_param(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.starts_with("utm_") || TRACKING_PARAMS.contains(&n.as_str())
}

/// Remove known tracking query parameters from an http(s) URL. None when nothing changes.
pub fn strip_params(url: &str) -> Option<String> {
    let p = parts(url)?;
    if !p.scheme.eq_ignore_ascii_case("http") && !p.scheme.eq_ignore_ascii_case("https") {
        return None;
    }
    let (before_frag, frag) = match url.split_once('#') {
        Some((a, b)) => (a, Some(b)),
        None => (url, None),
    };
    let (base, query) = before_frag.split_once('?')?;
    let kept: Vec<&str> = query
        .split('&')
        .filter(|kv| !is_tracking_param(kv.split('=').next().unwrap_or("")))
        .collect();
    if kept.len() == query.split('&').count() {
        return None;
    }
    let mut out = base.to_string();
    let kept: Vec<&str> = kept.into_iter().filter(|s| !s.is_empty()).collect();
    if !kept.is_empty() {
        out.push('?');
        out.push_str(&kept.join("&"));
    }
    if let Some(f) = frag {
        out.push('#');
        out.push_str(f);
    }
    Some(out)
}

/// Hosts that never get upgraded: loopback, private/link-local networks, intranet names.
pub fn local_host(h: &str) -> bool {
    use std::net::IpAddr;
    let bare = h.trim_start_matches('[').trim_end_matches(']');
    if let Ok(ip) = bare.parse::<IpAddr>() {
        return match ip {
            IpAddr::V4(v) => {
                v.is_loopback() || v.is_private() || v.is_link_local() || v.is_unspecified()
            }
            IpAddr::V6(v) => {
                let s = v.segments();
                v.is_loopback()
                    || v.is_unspecified()
                    || s[0] & 0xfe00 == 0xfc00
                    || s[0] & 0xffc0 == 0xfe80
            }
        };
    }
    !h.contains('.')
        || h == "localhost"
        || [
            ".localhost",
            ".local",
            ".lan",
            ".home",
            ".internal",
            ".intranet",
            ".corp",
            ".home.arpa",
        ]
        .iter()
        .any(|s| h.ends_with(s))
}

/// http:// -> https:// for top-level navigations. None for local hosts, hosts in `http_ok`, and URLs
/// with a non-default port (dev servers). Port 80 is dropped.
pub fn https_upgrade(url: &str, http_ok: &HashSet<String>) -> Option<String> {
    let p = parts(url)?;
    if !p.scheme.eq_ignore_ascii_case("http") || local_host(&p.host) || http_ok.contains(&p.host) {
        return None;
    }
    if p.port.is_some_and(|port| port != "80") {
        return None;
    }
    let host = &url["http://".len() + p.auth_prefix.len()..][..p.host.len()];
    Some(format!("https://{}{}{}", p.auth_prefix, host, p.rest))
}

/// Adblock request type for a WebView2 resource context name.
pub fn request_type(ctx: &str, is_top: bool) -> &'static str {
    match ctx {
        "document" if is_top => "document",
        "document" => "subdocument",
        "stylesheet" => "stylesheet",
        "image" => "image",
        "media" | "texttrack" => "media",
        "font" => "font",
        "script" => "script",
        "xhr" | "fetch" => "xhr", // Brave/uBlock treat fetch() as XHR
        "websocket" => "websocket",
        "ping" => "ping",
        "csp" => "csp_report",
        _ => "other",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_question_is_looked_up_once() {
        let mut last: Last<(String, u64), u32> = Last::default();
        let mut n = 0;
        let mut ask = |url: &str, epoch| {
            *last.get((url.into(), epoch), || {
                n += 1;
                n
            })
        };
        assert_eq!(ask("https://a.test/", 1), 1);
        assert_eq!(ask("https://a.test/", 1), 1);
        assert_eq!(ask("https://a.test/", 2), 2); // new engine
        assert_eq!(ask("https://a.test/x", 2), 3); // new address
    }

    const LIST: &str = "[Adblock Plus 2.0]\n! Title: t\n||ads.example^\n/ads/*\n/track/*\n||tp.example^$third-party\n@@||ads.example/ok^\n##.ad-banner\nexample.org##.only-here\n";

    #[test]
    fn warm_up_wait_is_shared_and_cleared_on_panic() {
        let sh = Shield::new(std::env::temp_dir().join("dl-warm-unused"));
        sh.warming.store(true, Ordering::Relaxed);
        sh.warm_end.set(Instant::now()).unwrap(); // budget already used up
        let t = Instant::now();
        assert!(!sh.wait_engine());
        assert!(t.elapsed() < Duration::from_secs(1));
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _w = Warming(&sh.warming);
            panic!("load failed");
        }));
        assert!(r.is_err() && !sh.warming.load(Ordering::Relaxed));
    }

    fn eng() -> Engine {
        build_engine(vec![LIST.into()])
    }

    fn blocked(e: &Engine, url: &str, src: &str, t: &str) -> bool {
        e.check_network_request(&Request::new(url, src, t, "GET").unwrap())
            .should_block()
    }

    #[test]
    fn engine_from_inline_list() {
        let e = eng();
        assert!(blocked(
            &e,
            "http://x.test/ads/banner.js",
            "http://x.test/",
            "script"
        ));
        assert!(blocked(
            &e,
            "http://x.test/track/pixel.gif",
            "http://x.test/",
            "image"
        ));
        assert!(blocked(
            &e,
            "https://ads.example/a.js",
            "https://p.test/",
            "script"
        ));
        assert!(!blocked(
            &e,
            "https://ads.example/ok/a.js",
            "https://p.test/",
            "script"
        ));
        assert!(!blocked(
            &e,
            "http://x.test/app.js",
            "http://x.test/",
            "script"
        ));
        // $third-party: blocked from another site, allowed same-site.
        assert!(blocked(
            &e,
            "https://tp.example/x.js",
            "https://p.test/",
            "script"
        ));
        assert!(!blocked(
            &e,
            "https://tp.example/x.js",
            "https://tp.example/",
            "script"
        ));
        assert_eq!(count_rules(LIST), 7);
    }

    #[test]
    fn cosmetic_generic_and_host() {
        let e = eng();
        let r = e.url_cosmetic_resources("https://example.org/");
        assert!(r.hide_selectors.contains(".only-here"));
        let g =
            e.hidden_class_id_selectors(["ad-banner", "x"], Vec::<String>::new(), &r.exceptions);
        assert_eq!(g, vec![".ad-banner"]);
        assert_eq!(hide_css(g.iter()), ".ad-banner{display:none!important}");
        let other = e.url_cosmetic_resources("https://other.test/");
        assert!(!other.hide_selectors.contains(".only-here"));
    }

    #[test]
    fn shield_decisions_and_site_toggle() {
        let s = Shield::new(std::env::temp_dir().join("dl-shield-unit"));
        s.set_engine(eng());
        s.cfg.write().unwrap().enabled = true;
        s.on_nav("t1", "http://x.test/page", false);
        assert!(s.should_block("t1", &s.top_of("t1"), "http://x.test/ads/b.js", "script"));
        s.cfg.write().unwrap().sites_off.insert("x.test".into());
        assert!(!s.should_block("t1", &s.top_of("t1"), "http://x.test/ads/b.js", "script"));
        s.cfg.write().unwrap().sites_off.clear();
        s.tab_ov.write().unwrap().insert("t1".into(), false);
        assert!(!s.should_block("t1", &s.top_of("t1"), "http://x.test/ads/b.js", "script"));
        s.tab_ov.write().unwrap().clear();
        s.cfg.write().unwrap().enabled = false;
        assert!(!s.should_block("t1", &s.top_of("t1"), "http://x.test/ads/b.js", "script"));
        // A session can force shields on while the global switch is off.
        s.tab_ov.write().unwrap().insert("t1".into(), true);
        assert!(s.should_block("t1", &s.top_of("t1"), "http://x.test/ads/b.js", "script"));
    }

    #[test]
    fn no_list_or_switched_off_holds_no_engine() {
        let s = Shield::new(std::env::temp_dir().join("flux-shield-unit-want"));
        {
            let mut c = s.cfg.write().unwrap();
            c.enabled = true;
            c.lists = vec!["easylist".into()];
        }
        s.want(true);
        s.set_engine(eng());
        let hit = || s.should_block("t", "http://x.test/", "http://x.test/ads/b.js", "script");
        assert!(hit());
        s.cfg.write().unwrap().lists.clear();
        s.want(true);
        assert!(!s.has_engine() && !hit());
        s.set_engine(eng()); // a build that was still running
        assert!(!s.has_engine());
        s.cfg.write().unwrap().lists = vec!["easylist".into()];
        s.want(true);
        s.set_engine(eng());
        assert!(hit());
        s.want(false);
        assert!(!s.has_engine() && !s.wait_engine());
    }

    #[test]
    fn switched_off_downloads_and_builds_nothing() {
        let s = Shield::new(std::env::temp_dir().join("flux-shield-unit-idle"));
        s.cfg.write().unwrap().lists = vec!["easylist".into()];
        s.want(false);
        let mut built = vec![];
        assert!(s.refresh(true, &mut built).is_none());
        assert!(!s.has_engine() && built.is_empty() && !s.dir.exists());
    }

    #[test]
    fn param_stripping() {
        assert_eq!(
            strip_params("https://a.test/p?utm_source=x&id=7&fbclid=abc#top").as_deref(),
            Some("https://a.test/p?id=7#top")
        );
        assert_eq!(
            strip_params("https://a.test/p?gclid=1&UTM_Medium=2").as_deref(),
            Some("https://a.test/p")
        );
        assert_eq!(strip_params("https://a.test/p?id=7&q=utm_x"), None);
        assert_eq!(strip_params("https://a.test/p"), None);
        assert_eq!(strip_params("about:blank?utm_a=1"), None);
        assert_eq!(
            strip_params("http://a.test/?msclkid=z").as_deref(),
            Some("http://a.test/")
        );
    }

    #[test]
    fn https_rules() {
        let none = HashSet::new();
        let up = |u: &str| https_upgrade(u, &none);
        assert_eq!(
            up("http://example.com/a?b=1").as_deref(),
            Some("https://example.com/a?b=1")
        );
        assert_eq!(
            up("HTTP://Example.com").as_deref(),
            Some("https://Example.com")
        );
        assert_eq!(
            up("http://example.com:80/x").as_deref(),
            Some("https://example.com/x")
        );
        assert_eq!(
            up("http://u:p@example.com/x").as_deref(),
            Some("https://u:p@example.com/x")
        );
        for local in [
            "http://localhost/",
            "http://localhost:3000/",
            "http://127.0.0.1:8788/x",
            "http://[::1]/",
            "http://192.168.1.5/",
            "http://10.0.0.2/",
            "http://172.16.4.4/",
            "http://169.254.1.1/",
            "http://intranet/",
            "http://printer.local/",
            "http://app.localhost/",
            "http://nas.lan/",
            "http://[fe80::1]/",
            "http://[fd00::1]/",
        ] {
            assert_eq!(up(local), None, "{local}");
        }
        assert_eq!(
            up("http://example.com:8080/"),
            None,
            "custom port is a dev server"
        );
        assert_eq!(up("https://example.com/"), None);
        assert_eq!(up("ftp://example.com/"), None);
        let ok: HashSet<String> = ["example.com".to_string()].into();
        assert_eq!(https_upgrade("http://example.com/", &ok), None);
        // Public IP literal is still upgraded.
        assert!(up("http://8.8.8.8/").is_some());
    }

    #[test]
    fn nav_pipeline() {
        let s = Shield::new(std::env::temp_dir().join("dl-shield-unit2"));
        {
            let mut c = s.cfg.write().unwrap();
            c.enabled = true;
            c.strip_params = true;
            c.https_upgrade = true;
        }
        let (to, new_doc) = s.on_nav("t", "http://example.com/a?utm_x=1&k=2", false);
        assert_eq!(to.as_deref(), Some("https://example.com/a?k=2"));
        assert!(new_doc);
        // The upgraded load fails: report once, only for the exact upgraded URL.
        s.on_nav("t", "https://example.com/a?k=2", false);
        assert_eq!(
            s.nav_done("t", false, true),
            None,
            "cancelled navigations are ignored"
        );
        assert_eq!(
            s.nav_done("t", false, false).as_deref(),
            Some("example.com")
        );
        // Loop guard: https -> http redirect right after an upgrade pins the host to http.
        let (to, _) = s.on_nav("t2", "http://loop.test/", false);
        assert_eq!(to.as_deref(), Some("https://loop.test/"));
        let (to, _) = s.on_nav("t2", "http://loop.test/", true);
        assert_eq!(to, None);
        assert!(s.cfg.read().unwrap().http_ok.contains("loop.test"));
        // Localhost is left alone; a fragment-only change is not a new document.
        assert_eq!(s.on_nav("t3", "http://127.0.0.1:1/x", false).0, None);
        assert!(!s.on_nav("t3", "http://127.0.0.1:1/x#a", false).1);
        assert!(s.on_nav("t3", "http://127.0.0.1:1/x", false).1);
        // Shields off for the site: no param stripping (privacy toggles stay independent).
        s.cfg.write().unwrap().sites_off.insert("keep.test".into());
        assert_eq!(s.on_nav("t4", "https://keep.test/?utm_a=1", false).0, None);
    }

    #[test]
    fn list_validation_and_settings() {
        assert!(looks_like_list(&format!(
            "[Adblock Plus 2.0]\n! Title: x\n{}",
            "||a.test^\n".repeat(10)
        )));
        assert!(!looks_like_list(
            "<html><body>404 not found, this is an html error page</body></html>"
        ));
        assert!(!looks_like_list("short"));
        let mut s = ShieldSettings::default();
        assert_eq!(s.enabled_ids().len(), 5);
        s.apply(ShieldsPatch {
            lists: Some(vec![ListToggle {
                id: "easylist-cookie".into(),
                enabled: true,
            }]),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(s.enabled_ids().len(), 6);
        assert!(s
            .apply(ShieldsPatch {
                lists: Some(vec![ListToggle {
                    id: "nope".into(),
                    enabled: true
                }]),
                ..Default::default()
            })
            .is_err());
        assert!(args_for(&PrivacySettings::default()).contains("third-party-cookie"));
        assert_eq!(
            args_for(&PrivacySettings {
                block_3p_cookies: false,
                ..Default::default()
            }),
            ""
        );
    }

    #[test]
    fn request_types() {
        assert_eq!(request_type("document", true), "document");
        assert_eq!(request_type("document", false), "subdocument");
        assert_eq!(request_type("xhr", false), "xhr");
        assert_eq!(request_type("fetch", false), "xhr");
        assert_eq!(request_type("manifest", false), "other");
    }
}
