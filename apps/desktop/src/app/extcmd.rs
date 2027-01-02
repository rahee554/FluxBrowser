//! Extensions wiring (docs/EXTENSIONS.md): IPC commands, per-profile sync, popup view, daily update check.
use super::*;
use crate::ext::{self, wv, Ext, ExtEv, ExtPrompt, ExtView, Prepared};
use std::{cell::RefCell, collections::HashSet, rc::Rc};

const KEY: &str = "extensions";
const DAY_MS: i64 = 24 * 3600 * 1000;
/// Popup size limits (Chrome: 800x600 max).
const POP_MAX: (f64, f64) = (800.0, 600.0);
const POP_MIN: (f64, f64) = (100.0, 60.0);
/// Size of the hidden view while a popup loads that was not open before. As high as a popup may be: some read the
/// height of the window at the start and choose a smaller layout for good.
const POP_LOAD: (f64, f64) = (330.0, 600.0);

/// Shown with the best size known if the content has not reported one by then.
const POP_WAIT: Duration = Duration::from_millis(700);
/// How long an unused spare view is kept.
const SPARE_KEEP: Duration = Duration::from_secs(10);
/// A blur caused by pressing the popup's own button closes it; the press itself must not open it again.
const POP_REOPEN: Duration = Duration::from_millis(400);
/// How long an extension has to open its panel before Flux says that it needs a page.
const PANEL_WAIT: Duration = Duration::from_millis(1500);
/// The engine says that an extension is in before its scripts reach the pages. One that loads at once comes up without them.
const SCRIPTS_IN: Duration = Duration::from_millis(500);
/// A popup with a text field ready takes the keyboard this long after it reported its size.
const POP_TYPING: Duration = Duration::from_millis(250);

/// An empty popup view, built while the pointer rests on an extension button. Runs no extension code.
struct Spare {
    /// What its timer goes by.
    n: u64,
    /// What the view itself reports with.
    view_n: u64,
    view: WebView,
    origin: Rc<RefCell<String>>,
    profile: String,
    env: Env,
}

struct Popup {
    n: u64,
    view: WebView,
    /// False while it loads out of sight.
    shown: bool,
    /// A size request is waiting inside the page.
    watching: bool,
    /// Content size: the one it had last time until the page reports its own; 0,0 = not known yet.
    size: (f64, f64),
    ext_id: String,
    profile: String,
    session_id: String,
    /// Right edge / top of the toolbar button (logical px).
    anchor: (f64, f64),
    /// Take the keyboard as soon as it is shown.
    focus: bool,
    opened: std::time::Instant,
    _page: Option<wv::FocusWatch>,
}

/// How long an extension may take after it was added to open its welcome page.
const GREETING: Duration = Duration::from_secs(15);

/// Of extensions that are about to be added to an account: (greeted before) for each. Quiet when none is new.
fn known_only(mut added: impl Iterator<Item = bool>) -> bool {
    match added.next() {
        Some(first) => first && added.all(|g| g),
        None => false,
    }
}

struct Later {
    profile: String,
    id: String,
    right: f64,
    top: f64,
    focus: bool,
}

/// How far a reload of an extension is in one account.
#[derive(Clone, Copy, PartialEq)]
enum Again {
    Asked,
    /// Being turned off.
    Off,
    /// Being turned on again.
    On,
}

pub struct ExtState {
    pub(super) list: Vec<Ext>,
    pending: Option<Prepared>,
    /// Packages being downloaded, so a second click does not start another.
    fetching: HashSet<String>,
    pub(super) synced: HashSet<String>,
    /// Ids the user was told about: the engine refused their limited copy.
    told: HashSet<String>,
    pub(super) busy: HashSet<String>,
    /// Account and extension: installed again while the account was being synced, so what that sync reports is old.
    redo: HashSet<(String, String)>,
    dirty: HashSet<String>,
    /// Account and extension: on its way through a reload.
    again: HashMap<(String, String), Again>,
    /// Tabs whose page may have loaded before a newly added extension: safe to load again.
    fresh: HashSet<String>,
    /// To be started because a page needs them: account, tab and ids. The page loads again when they are there.
    woke: Vec<(String, String, Vec<String>)>,
    /// What the syncs of an account have started since such pages were last told.
    started: HashMap<String, HashSet<String>>,
    popup: Option<Popup>,
    /// Windows of their own, and those that the event loop still has to build.
    pub(super) windows: Vec<super::extwin::ExtWin>,
    pub(super) wanted: Vec<super::extwin::Wanted>,
    spare: Option<Spare>,
    /// Hidden page that delivers a click on a button without a popup.
    click: Option<Spare>,
    /// Data of an extension on its way from Main to another session.
    pub(super) copy: Option<super::extcopy::Copy>,
    /// Counter for popup and spare views, so late events of a closed one are ignored.
    pub(super) pop_n: u64,
    /// A button pressed in an account that has no extensions yet: it opens as soon as they are there.
    later: Option<Later>,
    /// Accounts that just got extensions which the user has had before, and until when their welcome pages stay shut.
    quiet: HashMap<String, std::time::Instant>,
    /// Popup just closed by losing focus.
    blurred: Option<(String, std::time::Instant)>,
    /// Last content size per extension.
    sizes: HashMap<String, (f64, f64)>,
    icons: HashMap<String, Option<String>>,
    /// Extension whose button or shortcut was used last, and those whose side panel the user closed.
    pub(super) pressed: Option<(String, std::time::Instant)>,
    pub(super) panel_shut: HashMap<String, std::time::Instant>,
    next_check: i64,
    /// Tabs opened by an extension that works in pages through the debugger, and when they were last used.
    /// The second time is when the tab was made or looked at.
    works: HashMap<String, (std::time::Instant, std::time::Instant)>,
}

/// So long after its last page, or after the user looked at it, such a tab is drawn although nobody sees it.
const WORKS_FOR: std::time::Duration = std::time::Duration::from_secs(30 * 60);
/// A page that loads itself again and again does not stay longer than this without a look.
const WORKS_MOST: std::time::Duration = std::time::Duration::from_secs(4 * 3600);

/// The page of `tab` loads again when these are there: once, however many it waits for.
fn wait_for(
    woke: &mut Vec<(String, String, Vec<String>)>,
    profile: &str,
    tab: &str,
    ids: Vec<String>,
) {
    match woke.iter_mut().find(|w| w.0 == profile && w.1 == tab) {
        Some(w) => {
            for id in ids {
                if !w.2.contains(&id) {
                    w.2.push(id);
                }
            }
        }
        None => woke.push((profile.into(), tab.into(), ids)),
    }
}

impl ExtState {
    /// The key an installed extension opens its own pages with (`ext::worker::own_page`).
    pub fn page_key(&self, id: &str) -> Option<String> {
        self.list
            .iter()
            .find(|e| e.id == id)
            .map(|e| e.page_key.clone())
    }

    pub fn new(store: &Store, root: &std::path::Path) -> Self {
        let mut list: Vec<Ext> = stored_json(store, KEY);
        let changed = list
            .iter_mut()
            .filter_map(|e| ext::settle(root, e).then_some(()));
        if changed.count() > 0 {
            let j = serde_json::to_string(&list).unwrap_or_default();
            if let Err(e) = store.kv_set(KEY, &j) {
                tracing::warn!("saving extensions failed: {e}");
            }
        }
        Self {
            list,
            pending: None,
            fetching: HashSet::new(),
            synced: HashSet::new(),
            busy: HashSet::new(),
            redo: HashSet::new(),
            dirty: HashSet::new(),
            again: HashMap::new(),
            fresh: HashSet::new(),
            woke: Vec::new(),
            told: HashSet::new(),
            started: HashMap::new(),
            popup: None,
            windows: Vec::new(),
            works: HashMap::new(),
            wanted: Vec::new(),
            spare: None,
            click: None,
            copy: None,
            pop_n: 0,
            later: None,
            quiet: HashMap::new(),
            blurred: None,
            sizes: HashMap::new(),
            icons: HashMap::new(),
            pressed: None,
            panel_shut: HashMap::new(),
            next_check: 0,
        }
    }
}

/// A JSON kv value, or the default. An unreadable value is kept under `<key>_backup` before the
/// default can overwrite it. Neither the value nor serde's message (it can quote it) is logged.
pub(super) fn stored_json<T: serde::de::DeserializeOwned + Default>(store: &Store, key: &str) -> T {
    let Ok(Some(raw)) = store.kv_get(key) else {
        return T::default();
    };
    serde_json::from_str(&raw).unwrap_or_else(|e| {
        tracing::warn!(
            "stored {key} is unreadable ({:?} at line {} column {}); backed up, using defaults",
            e.classify(),
            e.line(),
            e.column()
        );
        if let Err(e) = store.kv_set(&format!("{key}_backup"), &raw) {
            tracing::warn!("backup of {key} failed: {e}");
        }
        T::default()
    })
}

/// Which `tabs` (id, url) of a profile that just gained an extension should load again.
fn reload_targets(tabs: Vec<(String, String)>, fresh: &HashSet<String>) -> Vec<(String, String)> {
    tabs.into_iter()
        .filter(|(id, url)| url.starts_with("http") && fresh.contains(id))
        .collect()
}

fn drop_staging(p: &Prepared) {
    if let Some(s) = &p.staging {
        let _ = std::fs::remove_dir_all(s);
    }
}

impl App {
    /// The data root (parent of the WebView2 folder).
    fn ext_root(&self) -> std::path::PathBuf {
        self.views
            .data_dir
            .parent()
            .unwrap_or(&self.views.data_dir)
            .to_path_buf()
    }

    pub(super) fn ext_save(&self) {
        for e in self.xt.list.iter().filter(|e| !e.removed) {
            ext::keys::tell(e);
        }
        let j = serde_json::to_string(&self.xt.list).unwrap_or_default();
        if let Err(e) = self.store.kv_set(KEY, &j) {
            tracing::warn!("saving extensions failed: {e}");
        }
    }

    pub(super) fn ext_fill_state(&self, st: &mut State) {
        // The registry is shown as-is; icons are read lazily (cached in `ext_icons`).
        st.extensions = self
            .xt
            .list
            .iter()
            .filter(|e| !e.removed)
            .map(|e| ExtView {
                id: e.id.clone(),
                name: e.name.clone(),
                version: e.version.clone(),
                description: e.description.clone(),
                mv: e.mv,
                source: e.source.clone(),
                icon: self.xt.icons.get(&e.id).cloned().flatten(),
                has_popup: e.popup.is_some(),
                has_click: e.click,
                has_options: e.options.is_some(),
                enabled: e.enabled,
                pinned: e.pinned,
                off_sessions: e.off_sessions.clone(),
                copied: {
                    // Under another proxy or DNS server the account has other data, which came from nobody.
                    let here = |c: &&(String, String)| {
                        self.ext_copy_place(&c.0).is_some_and(|now| now.1 == c.1)
                    };
                    e.copied.iter().filter(here).map(|c| c.0.clone()).collect()
                },
                isolated: e.isolated,
                wakes: e.wakes(),
                waiting: {
                    let of = |s: &&Session| e.waits_in(self.b.apart(&self.b.account(&s.id)));
                    let it = self.b.sessions.iter().filter(of);
                    it.map(|s| s.id.clone()).collect()
                },
                sites: e.sites.clone(),
                shortcuts: ext::keys::list(e),
                compat: e.compat,
                reasons: e.reasons.clone(),
                native_messaging: e.native_messaging,
            })
            .collect();
        st.ext_panel = self.ext_panel_shown();
        st.ext_prompt = self.xt.pending.as_ref().map(|p| ExtPrompt {
            key: p.token.clone(),
            name: p.ext.name.clone(),
            version: p.ext.version.clone(),
            source: p.ext.source.clone(),
            update: p.update,
            icon: ext::icon_uri_at(&p.ext, p.staging.as_deref()),
            permissions: p.ext.permissions.clone(),
            hosts: p.ext.hosts.clone(),
            compat: p.ext.compat,
            reasons: p.ext.reasons.clone(),
            native_messaging: p.ext.native_messaging,
        });
    }

    /// Fill the icon cache for the registry (file reads: only for ids not cached yet).
    fn ext_load_icons(&mut self) {
        for e in &self.xt.list {
            self.xt
                .icons
                .entry(e.id.clone())
                .or_insert_with(|| ext::icon_uri(e));
        }
        self.xt
            .icons
            .retain(|id, _| self.xt.list.iter().any(|e| &e.id == id));
    }

    // ---------- profile sync ----------

    fn ext_session_of(&self, profile: &str) -> Option<&Session> {
        self.b.sessions.iter().find(|s| s.profile == profile)
    }

    /// Its extensions were added a moment ago, and none of them for the first time.
    pub(super) fn ext_quiet(&mut self, profile: &str) -> bool {
        let now = std::time::Instant::now();
        self.xt.quiet.retain(|_, until| *until > now);
        self.xt.quiet.contains_key(profile)
    }

    pub(super) fn ext_sync_profile(&mut self, profile: &str) {
        if self.xt.busy.contains(profile) {
            self.xt.dirty.insert(profile.to_string());
            return;
        }
        // Without a page of this account, the popup that is about to open there does as well.
        let spare = self.xt.spare.as_ref().filter(|s| s.profile == profile);
        let view = self.views.for_profile(profile);
        let copy = self.xt.copy.as_ref().and_then(|c| c.view_of(profile));
        let Some(view) = view.or(spare.map(|s| &s.view)).or(copy) else {
            // Its last page closed in the middle of a reload: the next one turns the extension on again.
            let n = self.xt.again.len();
            self.xt.again.retain(|(p, _), _| p != profile);
            if n != self.xt.again.len() {
                self.xt.synced.remove(profile);
            }
            return;
        };
        // The engine runs no extension in a private profile, so none is put there.
        if self.ext_session_of(profile).is_some_and(|s| s.temporary) {
            return self.ext_synced(profile.to_string(), Default::default());
        }
        let sid = self.ext_session_of(profile).map(|s| s.id.clone());
        let sid = self.b.account(&sid.unwrap_or_default());
        let isolated = self.b.apart(&sid);
        // A reload is two rounds: off in the first, on in the second.
        let off = |e: &Ext| {
            let key = (profile.to_string(), e.id.clone());
            matches!(self.xt.again.get(&key), Some(Again::Asked | Again::Off))
        };
        let copy = self.xt.copy.as_ref();
        let runs = |e: &Ext| {
            e.runs_in(&sid, isolated) && !off(e) || copy.is_some_and(|c| c.starts(&e.id, profile))
        };
        let missing = self
            .xt
            .list
            .iter()
            .filter(|e| !e.removed && e.applied.get(profile) != Some(&e.version))
            .filter(|e| runs(e) || e.applied.contains_key(profile));
        if known_only(missing.map(|e| e.greeted || !e.applied.is_empty())) {
            let until = std::time::Instant::now() + GREETING;
            self.xt.quiet.insert(profile.to_string(), until);
        }
        let wants = self
            .xt
            .list
            .iter()
            .filter(|e| !e.removed)
            // A theme installed before themes were rejected would crash WebView2 on every start.
            .filter(|e| crate::ext::manifest::read(std::path::Path::new(&e.dir)).is_ok())
            // One that is off needs no copy there. A copy that is there already keeps its data.
            .filter(|e| runs(e) || e.applied.contains_key(profile))
            .map(|e| wv::Want {
                id: e.id.clone(),
                dir: e.dir.clone().into(),
                version: e.version.clone(),
                enabled: runs(e),
                limited: !e.sites.is_empty(),
            })
            .collect();
        let applied = self
            .xt
            .list
            .iter()
            .filter_map(|e| Some((e.id.clone(), e.applied.get(profile)?.clone())))
            .collect();
        let (px, p) = (self.proxy.clone(), profile.to_string());
        let r = wv::sync_profile(view, wants, applied, move |s| {
            let _ = px.send_event(Ev::Ext(match s {
                Some(s) => ExtEv::Synced(p, s),
                None => ExtEv::SyncFailed(p),
            }));
        });
        match r {
            Ok(()) => {
                self.xt.busy.insert(profile.to_string());
                self.xt.redo.retain(|(p, _)| p != profile);
                for ((p, _), a) in &mut self.xt.again {
                    if p == profile && *a == Again::Asked {
                        *a = Again::Off;
                    }
                }
            }
            Err(e) => {
                tracing::warn!("extension sync for {profile} failed: {e}");
                self.ext_reload_failed(profile);
                self.ext_later_failed(profile);
            }
        }
    }

    /// Re-apply the registry to every live profile; others sync when their first view appears.
    pub(super) fn ext_resync(&mut self) {
        self.xt.synced.clear();
        self.ext_load_icons();
        let mut profiles: Vec<String> = self
            .b
            .tabs
            .iter()
            .filter(|t| self.views.get(&t.id).is_some())
            .filter_map(|t| self.b.profile_of(&t.id))
            .collect();
        profiles.sort();
        profiles.dedup();
        // The account in front gets them at once, also while it shows the new tab page only.
        if let Some((p, env, _)) = self
            .ext_popup_home()
            .filter(|(p, ..)| !profiles.contains(p))
            && self.xt.list.iter().any(|e| e.enabled && !e.removed)
            && self.xt.spare.is_none()
        {
            match self.ext_build_spare(p.clone(), env) {
                Ok(s) => {
                    self.ext_after(GREETING, ExtEv::SpareDrop(s.n));
                    self.xt.spare = Some(s);
                    profiles.push(p);
                }
                Err(e) => tracing::warn!("popup view failed: {e}"),
            }
        }
        for p in profiles {
            self.ext_sync_profile(&p);
        }
    }

    /// New page views: make sure their profile has the extensions; close a popup of another account.
    pub(super) fn ext_views_created(&mut self, created: &[(String, String)]) {
        self.ext_sites();
        let mut seen = HashSet::new();
        for (id, _) in created {
            if let Some(p) = self.b.profile_of(id)
                && !self.xt.synced.contains(&p)
            {
                self.xt.fresh.insert(id.clone());
                if seen.insert(p.clone()) {
                    self.ext_sync_profile(&p);
                }
            }
        }
        let active = self
            .b
            .active_tab_id
            .as_deref()
            .and_then(|t| self.b.profile_of(t));
        if self
            .xt
            .popup
            .as_ref()
            .is_some_and(|p| Some(&p.profile) != active.as_ref())
        {
            self.xt.popup = None;
        }
        if self
            .xt
            .spare
            .as_ref()
            .is_some_and(|s| Some(&s.profile) != active.as_ref())
        {
            self.xt.spare = None;
        }
        // What a clicked extension opens later must not bring its account back to the front.
        self.xt
            .click
            .take_if(|s| Some(&s.profile) != active.as_ref());
    }

    fn ext_synced(&mut self, profile: String, now: wv::Synced) {
        let wv::Synced {
            installed,
            added,
            started,
            refused,
        } = now;
        let fine = |id: &String| installed.iter().any(|(i, v)| i == id && !v.is_empty());
        self.xt.told.retain(|id| !fine(id));
        let limited = |e: &&Ext| !e.sites.is_empty() && refused.contains(&e.id);
        for e in self.xt.list.iter().filter(limited) {
            if !self.xt.told.insert(e.id.clone()) {
                continue;
            }
            let say = format!(
                "{} could not be kept to its websites, so it is off here",
                e.name
            );
            self.toast("error", &say);
        }
        let all = self.xt.started.entry(profile.clone()).or_default();
        all.extend(started);
        tracing::info!("ext synced {profile}: {installed:?} added={added}");
        self.xt.busy.remove(&profile);
        self.xt.synced.insert(profile.clone());
        self.ext_reload_next(&profile);
        for e in &mut self.xt.list {
            if self.xt.redo.remove(&(profile.clone(), e.id.clone())) {
                continue;
            }
            match installed.iter().find(|(id, _)| *id == e.id) {
                Some((_, v)) => {
                    e.greeted = true;
                    e.applied.insert(profile.clone(), v.clone())
                }
                None => e.applied.remove(&profile),
            };
        }
        let live: HashSet<&str> = self.b.sessions.iter().map(|s| s.profile.as_str()).collect();
        for e in &mut self.xt.list {
            e.applied.retain(|p, _| live.contains(p.as_str()));
            e.on_sessions.retain(|s| self.b.session(s).is_some());
            e.off_sessions.retain(|s| self.b.session(s).is_some());
            e.copied.retain(|c| self.b.session(&c.0).is_some());
        }
        self.xt
            .list
            .retain(|e| !(e.removed && e.applied.is_empty()));
        self.ext_save();
        let root = self.ext_root();
        for e in &self.xt.list {
            ext::prune_versions(&root, e);
        }
        let tabs: Vec<(String, String)> = self
            .b
            .tabs
            .iter()
            .filter(|t| self.b.profile_of(&t.id).as_deref() == Some(&profile))
            .map(|t| (t.id.clone(), t.url.clone()))
            .collect();
        // With another sync queued, keep the candidates for it unless they are used now.
        let used = added || !self.xt.dirty.contains(&profile);
        let mut again: HashSet<String> = HashSet::new();
        if added {
            // load_url, not reload: a navigation still in flight (or not started yet) must not be cancelled.
            // Other tabs are left alone: loading them again would lose typed input and page state.
            for (t, url) in reload_targets(tabs.clone(), &self.xt.fresh) {
                if let Some(v) = self.views.get(&t) {
                    let _ = v.load_url(&url);
                }
                again.insert(t);
            }
            // Also when another round follows: these have it now.
            (self.xt.woke).retain(|w| w.0 != profile || !again.contains(&w.1));
        }
        if used {
            for (t, _) in &tabs {
                self.xt.fresh.remove(t);
            }
        }
        if self.xt.dirty.remove(&profile) {
            self.ext_sync_profile(&profile);
        }
        // With another round under way, it is that one that brings what these pages wait for.
        let ready = !self.xt.busy.contains(&profile);
        let started = match ready {
            true => self.xt.started.remove(&profile).unwrap_or_default(),
            false => HashSet::new(),
        };
        for i in (0..self.xt.woke.len()).rev() {
            if ready && self.xt.woke[i].0 == profile {
                let (_, tab, ids) = self.xt.woke.remove(i);
                let list = self.xt.list.iter();
                // What was there all along has seen the page come up.
                let new = list.filter(|e| ids.contains(&e.id) && started.contains(&e.id));
                let names: Vec<String> = new.map(|e| e.name.clone()).collect();
                if names.is_empty() {
                    continue;
                }
                let px = self.proxy.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(SCRIPTS_IN);
                    let _ = px.send_event(Ev::Ext(ExtEv::Started(tab, names)));
                });
            }
        }
        // Only if the user is still in that account.
        let here = self.ext_popup_home().is_some_and(|(p, ..)| p == profile);
        if let Some(l) = self.xt.later.take_if(|l| l.profile == profile)
            && here
        {
            self.ext_open_popup(&l.id, l.right, l.top, l.focus);
        }
    }

    /// Extensions for certain websites: start them in an account where one of these is open now, and rest them where none
    /// has been for a while (`ext::sites`).
    pub(super) fn ext_sites(&mut self) {
        let limited = |e: &&mut Ext| !e.sites.is_empty() && e.enabled && !e.removed;
        if !self.xt.list.iter_mut().any(|e| limited(&e)) {
            return;
        }
        let now = std::time::Instant::now();
        let open: Vec<(String, String, String, String)> = self
            .b
            .tabs
            .iter()
            .filter(|t| self.views.get(&t.id).is_some())
            .filter_map(|t| {
                let s = self.b.session(&t.session_id).filter(|s| !s.temporary)?;
                let sid = self.b.account(&s.id);
                Some((sid, s.profile.clone(), t.id.clone(), t.url.clone()))
            })
            .collect();
        // Its popup, its windows and its side panels are in use as well.
        let popup = self.xt.popup.iter().map(|p| (&p.ext_id, &p.session_id));
        let windows = self.xt.windows.iter().map(|w| (&w.ext_id, &w.session));
        let panels = self.views.panels.iter().map(|p| (&p.ext_id, &p.session));
        let used = popup.chain(windows).chain(panels);
        let used: Vec<(String, String)> =
            used.map(|(e, s)| (e.clone(), self.b.account(s))).collect();
        // One account can have more than one profile: tabs with a DNS server of their own.
        let mut changed: HashSet<String> = HashSet::new();
        for e in self.xt.list.iter_mut().filter(limited) {
            let mut started: HashSet<&str> = HashSet::new();
            for (sid, profile, tab, url) in &open {
                if !e.meant_for(url) || e.off_sessions.contains(sid) {
                    continue;
                }
                if e.here.insert(sid.clone(), now).is_none() {
                    started.insert(sid);
                }
                if started.contains(sid.as_str()) && e.runs_in(sid, self.b.apart(sid)) {
                    // Its page came up without it.
                    wait_for(&mut self.xt.woke, profile, tab, vec![e.id.clone()]);
                }
            }
            for (_, sid) in used.iter().filter(|(id, _)| *id == e.id) {
                if let Some(at) = e.here.get_mut(sid) {
                    *at = now;
                }
            }
            let mut other: HashSet<String> = started.into_iter().map(String::from).collect();
            e.here.retain(|sid, at| {
                let stays = now.duration_since(*at) <= ext::sites::LINGER;
                if !stays {
                    other.insert(sid.clone());
                }
                stays
            });
            let own = self.b.sessions.iter();
            let own = own.filter(|s| other.contains(&self.b.account(&s.id)));
            changed.extend(own.map(|s| s.profile.clone()));
        }
        for p in changed {
            tracing::info!("extensions for certain websites: started or rested in {p}");
            self.xt.synced.remove(&p);
            self.ext_sync_profile(&p);
        }
    }

    fn ext_set_key(&mut self, id: &str, name: &str, k: &str) -> Result<(), String> {
        let known = |e: &&mut Ext| e.id == id && e.commands.iter().any(|c| c.0 == name);
        if !k.is_empty() {
            let want = ext::keys::parse(k)
                .ok_or("Use Ctrl or Alt with another key. The keys for editing text stay free.")?;
            if !crate::platform::free_for_ext(want) {
                return Err(format!("Flux uses {k} itself"));
            }
            for e in self.xt.list.iter().filter(|e| !e.removed) {
                for s in ext::keys::list(e) {
                    if (e.id.as_str(), s.name.as_str()) != (id, name)
                        && ext::keys::parse(&s.key) == Some(want)
                    {
                        return Err(format!("{} has {k} for “{}”", e.name, s.title));
                    }
                }
            }
        }
        let e = self.xt.list.iter_mut().find(known);
        let e = e.ok_or("Unknown shortcut")?;
        e.keys.insert(name.into(), k.into());
        Ok(())
    }

    fn ext_set_sites(&mut self, id: &str, typed: &[String]) {
        // Pages that have it already are not loaded again for it: the accounts it runs in now.
        let runs = |s: &&Session| {
            let sid = self.b.account(&s.id);
            let e = self.xt.list.iter().find(|e| e.id == id);
            !s.temporary && e.is_some_and(|e| e.runs_in(&sid, self.b.apart(&s.id)))
        };
        let ran = self.b.sessions.iter().filter(runs);
        let ran: Vec<String> = ran.map(|s| self.b.account(&s.id)).collect();
        let open = |sid: &String, e: &Ext| {
            self.b.tabs.iter().any(|t| {
                self.b.account(&t.session_id) == *sid
                    && self.views.get(&t.id).is_some()
                    && e.meant_for(&t.url)
            })
        };
        let r = ext::sites::list(typed).and_then(|sites| {
            let e = self.xt.list.iter_mut().find(|e| e.id == id && !e.removed);
            let e = e.ok_or("Unknown extension")?;
            let was = std::mem::replace(&mut e.sites, sites);
            match ext::sites::apply(e) {
                Ok(true) => {
                    for p in &self.xt.busy {
                        // The former one may be going in there right now.
                        e.applied.entry(p.clone()).or_default();
                        self.xt.redo.insert((p.clone(), e.id.clone()));
                    }
                    e.again();
                }
                Ok(false) => {}
                Err(err) => {
                    e.sites = was;
                    return Err(format!("Could not change {}: {err}", e.name));
                }
            }
            let now = std::time::Instant::now();
            e.here = ran
                .into_iter()
                .filter(|sid| open(sid, e))
                .map(|sid| (sid, now))
                .collect();
            Ok(())
        });
        if let Err(e) = r {
            return self.toast("error", &e);
        }
        self.ext_save();
        self.ext_sites();
        self.ext_resync();
    }

    /// Extensions that wait in the isolated session or profile of this tab (`ext::need`).
    fn ext_waiting(&self, tab: &str) -> Vec<&Ext> {
        let sid = self.b.tab(tab).map(|t| self.b.account(&t.session_id));
        let Some(s) = sid.and_then(|s| self.b.apart(&s)) else {
            return vec![];
        };
        let l = self.xt.list.iter();
        l.filter(|e| e.waits_in(Some(s))).collect()
    }

    /// In a profile "needed" holds until the profile closes: at the next start, or behind the lock, they wait again.
    /// `None` = every profile.
    pub(super) fn ext_rest(&mut self, profile: Option<&str>) {
        let b = &self.b;
        let goes = |s: &String| {
            profile.is_none_or(|p| p == s) && b.session(s).is_some_and(|s| s.space.is_some())
        };
        let mut changed = false;
        for e in &mut self.xt.list {
            let n = e.on_sessions.len();
            e.on_sessions.retain(|s| !goes(s));
            changed |= n != e.on_sessions.len();
        }
        // The engine still has it switched on there: the next page of the account switches it off.
        for s in self.b.sessions.iter().filter(|s| goes(&s.id)) {
            self.xt.synced.remove(&s.profile);
        }
        if changed {
            self.ext_save();
        }
    }

    /// Ask the page whether somebody signs in there, or whether it can load again without losing what was typed.
    fn ext_ask_page(&self, tab: &str, started: Option<Vec<String>>) {
        let Some(v) = self.views.get(tab) else { return };
        let (px, t) = (self.proxy.clone(), tab.to_string());
        let _ = v.evaluate_script_with_callback(ext::need::PAGE_JS, move |r| {
            let _ = px.send_event(Ev::Ext(ExtEv::Page(t.clone(), started.clone(), r)));
        });
    }

    /// The page of a tab in an isolated session or a profile is there: start what it calls for.
    pub(super) fn ext_need(&mut self, tab: &str) {
        let Some(page) = self.b.tab(tab).and_then(|t| url::Url::parse(&t.url).ok()) else {
            return;
        };
        if !matches!(page.scheme(), "http" | "https") {
            return;
        }
        let waiting = self.ext_waiting(tab);
        let logins = |e: &&Ext| {
            e.isolated == ext::need::Isolated::Needed && e.wakes() == ext::need::Wakes::Logins
        };
        if waiting.iter().any(logins) {
            self.ext_ask_page(tab, None);
        }
        let made = waiting.iter().filter(|e| e.made_for(&page));
        let made = made.map(|e| e.id.clone()).collect();
        self.ext_wake(tab, made);
    }

    /// Start these in the isolated session of this tab, for good, or in its profile, until that closes (`ext_rest`). The page gets them by loading again.
    fn ext_wake(&mut self, tab: &str, ids: Vec<String>) {
        let sid = self.b.tab(tab).map(|t| self.b.account(&t.session_id));
        let (Some(sid), Some(profile)) = (sid, self.b.profile_of(tab)) else {
            return;
        };
        let mut woken = vec![];
        for e in self.xt.list.iter_mut().filter(|e| ids.contains(&e.id)) {
            e.on_sessions.push(sid.clone());
            woken.push(e.id.clone());
        }
        if woken.is_empty() {
            return;
        }
        tracing::info!("{} extension(s) started where they are needed", woken.len());
        self.ext_save();
        self.xt.synced.remove(&profile);
        wait_for(&mut self.xt.woke, &profile, tab, woken);
        self.ext_sync_profile(&profile);
        self.touch();
    }

    fn ext_page_said(&mut self, tab: &str, started: Option<Vec<String>>, said: &str) {
        let Some(names) = started else {
            if said.contains("login") {
                let l = self.ext_waiting(tab).into_iter();
                let l = l.filter(|e| {
                    e.isolated == ext::need::Isolated::Needed
                        && e.wakes() == ext::need::Wakes::Logins
                });
                let l = l.map(|e| e.id.clone()).collect();
                self.ext_wake(tab, l);
            }
            return;
        };
        if !self.b.shows_page(tab) {
            return;
        }
        let (who, typed) = (
            names.join(" and "),
            said.contains("typed")
                || platform::by_form(tab)
                || (self.b.tab(tab)).is_some_and(|t| ext::sites::once(&t.url)),
        );
        let is = if names.len() > 1 { "are" } else { "is" };
        if typed {
            let it = if names.len() > 1 { "them" } else { "it" };
            let say = format!("{who} {is} on here now. Reload the page to use {it}.");
            return self.toast("info", &say);
        }
        tracing::debug!("page loaded again for an extension");
        self.nav(tab, "reload");
        // It comes and goes with its websites: no news.
        let limited = |e: &Ext| names.contains(&e.name) && !e.sites.is_empty();
        if self.xt.list.iter().any(limited) {
            return;
        }
        self.toast("info", &format!("{who} {is} on here now."));
    }

    /// The extensions could not be put into this account: the button that waits for them says so.
    /// Off and on again in every account where it runs now. Its saved data stays.
    fn ext_reload(&mut self, id: &str) {
        let Some(e) = self.xt.list.iter().find(|e| e.id == id && !e.removed) else {
            return;
        };
        let name = e.name.clone();
        let mut at: Vec<String> = vec![];
        for t in self
            .b
            .tabs
            .iter()
            .filter(|t| self.views.get(&t.id).is_some())
        {
            let Some(p) = self.b.profile_of(&t.id) else {
                continue;
            };
            let sid = self.b.account(&t.session_id);
            let runs = e.applied.contains_key(&p) && e.runs_in(&sid, self.b.apart(&sid));
            if runs && !at.contains(&p) {
                at.push(p);
            }
        }
        if at.is_empty() {
            let say = format!("{name} does not run now. It starts with the next website you open.");
            return self.toast("info", &say);
        }
        // Their pages end with it.
        self.ext_close_popup();
        self.views.panels.retain(|p| p.ext_id != id);
        self.xt.windows.retain(|w| w.ext_id != id);
        for p in at {
            self.xt
                .again
                .entry((p.clone(), id.to_string()))
                .or_insert(Again::Asked);
            self.ext_sync_profile(&p);
        }
    }

    /// A round for this account is over.
    fn ext_reload_next(&mut self, profile: &str) {
        let mut done: Vec<String> = vec![];
        for ((p, id), a) in &mut self.xt.again {
            if p != profile {
                continue;
            }
            match a {
                Again::Asked => {} // that round began before; the next one is queued
                Again::Off => {
                    *a = Again::On;
                    self.xt.dirty.insert(profile.to_string());
                }
                Again::On => done.push(id.clone()),
            }
        }
        for id in done {
            self.xt.again.remove(&(profile.to_string(), id.clone()));
            // One message, also for several accounts.
            if self.xt.again.keys().any(|(_, i)| *i == id) {
                continue;
            }
            let runs = |e: &&Ext| e.id == id && e.enabled && !e.removed;
            let on = self.xt.list.iter().find(runs);
            if let Some(name) = on.map(|e| &e.name) {
                tracing::info!("extension {id} started again");
                let say = format!("{name} started again. Reload open pages where it should work.");
                self.toast("info", &say);
            }
        }
    }

    fn ext_reload_failed(&mut self, profile: &str) {
        let n = self.xt.again.len();
        self.xt.again.retain(|(p, _), _| p != profile);
        if n != self.xt.again.len() {
            // It may be off by now.
            self.xt.synced.remove(profile);
            self.toast("error", "The extension could not be reloaded. Try again.");
        }
    }

    fn ext_later_failed(&mut self, profile: &str) {
        if self.xt.later.take_if(|l| l.profile == profile).is_some() {
            self.toast("error", "The extension could not be started. Try again.");
        }
    }

    pub(super) fn ext_close_popup(&mut self) {
        self.xt.later = None;
        self.xt.popup = None;
        self.xt.spare = None;
    }

    /// None of these views may go on: the browser process ended, or the secret profile was locked.
    pub(super) fn ext_views_lost(&mut self) {
        self.ext_close_popup();
        self.xt.click = None;
        self.xt.copy = None;
        self.xt.windows.clear();
        self.xt.wanted.clear();
        self.views.panels.clear();
    }

    pub(super) fn ext_init(&mut self) {
        ext::clean_staging(&self.ext_root());
        self.ext_rest(None);
        self.ext_load_icons();
    }

    // ---------- install ----------

    fn ext_prepared(&mut self, r: Result<Box<Prepared>, String>) {
        let mut p = match r {
            Ok(p) => *p,
            Err(e) => {
                self.toast("error", &format!("Extension: {e}"));
                return;
            }
        };
        // One the user removed is not installed: it needs a new review, whatever is left of it in idle profiles.
        let old = self.xt.list.iter().find(|e| e.id == p.ext.id);
        if let Some(old) = old.filter(|e| !e.removed) {
            p.update = true;
            let same = old.version == p.ext.version;
            if same && p.ext.source != "unpacked" {
                self.toast("info", &format!("{} is already installed", old.name));
                drop_staging(&p);
                return;
            }
            if silent_update(old, &p.ext) {
                self.ext_install(p, false);
                return;
            }
        }
        if let Some(old) = self.xt.pending.replace(p) {
            drop_staging(&old);
        }
    }

    /// `user`: the install was confirmed by the user (not a silent update).
    fn ext_install(&mut self, p: Prepared, user: bool) {
        let new = user && !self.xt.list.iter().any(|x| x.id == p.ext.id);
        if new {
            let loading = self.b.tabs.iter().filter(|t| t.state == TabState::Loading);
            self.xt.fresh.extend(loading.map(|t| t.id.clone()));
        }
        let mut e = p.ext;
        if let Some(st) = &p.staging {
            let moved = (|| {
                if let Some(parent) = std::path::Path::new(&e.dir).parent() {
                    std::fs::create_dir_all(parent)?;
                }
                ext::sites::forget(std::path::Path::new(&e.dir))?;
                let _ = std::fs::remove_dir_all(&e.dir);
                std::fs::rename(st, &e.dir)
            })();
            if let Err(err) = moved {
                self.toast("error", &format!("Could not install {}: {err}", e.name));
                let _ = std::fs::remove_dir_all(st);
                return;
            }
        }
        let mut failed = None;
        match self.xt.list.iter_mut().find(|x| x.id == e.id) {
            Some(old) => {
                e.keep_choices(old);
                if let Err(err) = ext::sites::apply(&e) {
                    tracing::warn!("extension not limited to its websites: {err}");
                    e.enabled = false;
                    failed = Some(e.name.clone());
                }
                // Same version (re-install over the same folder): force profiles to reload it.
                let keeps = !old.removed && ext::keeps_data(old, &e);
                e.applied = old
                    .applied
                    .iter()
                    .map(|(p, v)| {
                        let v = if !keeps || v == wv::AFRESH {
                            wv::AFRESH
                        } else if old.version == e.version {
                            "reinstall"
                        } else {
                            v
                        };
                        (p.clone(), v.to_string())
                    })
                    .collect();
                for p in &self.xt.busy {
                    // The old one may be going in there right now.
                    let v = if keeps { "reinstall" } else { wv::AFRESH };
                    e.applied.entry(p.clone()).or_insert(v.to_string());
                    self.xt.redo.insert((p.clone(), e.id.clone()));
                }
                *old = e.clone();
            }
            None => self.xt.list.push(e.clone()),
        }
        let done = if user { "Added" } else { "Updated" };
        match failed {
            Some(n) => self.toast(
                "error",
                &format!("{n} could not be kept to its websites, so it is switched off"),
            ),
            None => self.toast("info", &format!("{done} {}", e.name)),
        }
        self.ext_save();
        self.ext_resync();
    }

    fn ext_remove(&mut self, id: &str) {
        let Some(i) = self.xt.list.iter().position(|e| e.id == id) else {
            return;
        };
        // Tombstone until every profile that has it has dropped it (see `wv::sync_profile`).
        self.xt.list[i].removed = true;
        let e = self.xt.list[i].clone();
        if e.applied.is_empty() {
            self.xt.list.remove(i);
        }
        self.ext_save();
        self.ext_resync(); // live profiles drop it (not in `wants`); idle ones on first use
        if e.source != "unpacked" {
            let _ = std::fs::remove_dir_all(ext::root(&self.ext_root()).join(&e.id));
        }
        self.toast("info", &format!("Removed {}", e.name));
    }

    /// Download + verify off the UI thread, shown in the downloads list as `name`; the result returns as
    /// `ExtEv::Prepared`.
    fn ext_spawn_store(&mut self, id: String, name: &str) {
        if !self.xt.fetching.insert(id.clone()) {
            return;
        }
        let (n, stop) = crate::downloads::ext_begin(name);
        self.send_downloads();
        let (px, root) = (self.proxy.clone(), self.ext_root());
        let major = wv::runtime_major().unwrap_or(130);
        std::thread::spawn(move || {
            let mut sent = std::time::Instant::now();
            let mut on = |got: u64, total: Option<u64>| {
                if sent.elapsed() >= Duration::from_millis(120) {
                    sent = std::time::Instant::now();
                    let ev = ExtEv::Progress(n, got as i64, total.map(|t| t as i64));
                    let _ = px.send_event(Ev::Ext(ev));
                }
                !stop.load(Ordering::Relaxed)
            };
            let r = ext::download_crx(&id, major, &mut on)
                .and_then(|b| ext::prepare_package(&root, &b, Some(&id), "store"))
                .map(Box::new);
            let _ = px.send_event(Ev::Ext(ExtEv::Fetched(n, id)));
            // Cancelled while it was being fetched or unpacked: nobody is waiting for it.
            if stop.load(Ordering::Relaxed) {
                if let Ok(p) = r {
                    drop_staging(&p);
                }
                return;
            }
            let _ = px.send_event(Ev::Ext(ExtEv::Prepared(r)));
        });
    }

    /// Keep the Web Store's own install button from hanging (see `ext::STORE_JS`).
    /// `key` is that of an extension that runs in the account of `tab`.
    pub(super) fn ext_agent(&self, key: &str, tab: &str) -> bool {
        let sid = self.b.tab(tab).map(|t| t.session_id.as_str());
        let of = |e: &&ext::Ext| !key.is_empty() && e.page_key == key;
        let ext = self.xt.list.iter().find(of);
        ext.zip(sid)
            .is_some_and(|(e, sid)| self.ext_may_run(&e.id, sid))
    }

    /// A tab that an extension opened. Claude clicks and takes pictures in tabs behind the one in front, and the engine does
    /// neither in a page that is not drawn.
    pub(super) fn ext_made(&mut self, tab: &str) {
        let Some(sid) = self.b.tab(tab).map(|t| t.session_id.clone()) else {
            return;
        };
        let of = |e: &&ext::Ext| e.permissions.iter().any(|p| p == "debugger");
        let ids: Vec<&str> = self
            .xt
            .list
            .iter()
            .filter(of)
            .map(|e| e.id.as_str())
            .collect();
        if ids.iter().any(|id| self.ext_may_run(id, &sid)) {
            let now = std::time::Instant::now();
            self.xt.works.insert(tab.into(), (now, now));
        }
    }

    pub(super) fn ext_works(&self, tab: &str) -> bool {
        let at = self.xt.works.get(tab);
        at.is_some_and(|(used, seen)| used.elapsed() < WORKS_FOR && seen.elapsed() < WORKS_MOST)
            && !self.b.tab_locked(tab)
    }

    /// Draws those out of sight, and lets go of the ones nobody has used for a while.
    pub(super) fn ext_works_draw(&mut self) {
        if self.xt.works.is_empty() {
            return;
        }
        for id in self.xt.works.keys().cloned().collect::<Vec<_>>() {
            if self.b.tab(&id).is_none() {
                self.xt.works.remove(&id);
            } else if self.b.is_on_screen(&id) {
                let now = std::time::Instant::now();
                self.xt.works.insert(id, (now, now));
            } else if self.ext_works(&id) {
                self.show_offscreen(&id);
            } else {
                self.xt.works.remove(&id);
                self.hide_offscreen(&id);
            }
        }
    }

    pub(super) fn ext_page_loaded(&mut self, tab: &str, url: &str) {
        if let Some(t) = self.xt.works.get_mut(tab) {
            t.0 = std::time::Instant::now();
        }
        if ext::is_store_page(url)
            && let Some(v) = self.views.get(tab)
        {
            let _ = v.evaluate_script(ext::STORE_JS);
        }
    }

    /// What our button on the store page of this extension says.
    pub(super) fn ext_store_mode(&self, id: &str) -> &'static str {
        if self.xt.list.iter().any(|e| e.id == id && !e.removed) {
            "added"
        } else if self.xt.fetching.contains(id) {
            "busy"
        } else {
            ""
        }
    }

    /// Name of the extension whose store page is open in the active tab, for the downloads list.
    fn ext_store_name(&self, id: &str) -> String {
        self.b
            .active_tab_id
            .as_deref()
            .and_then(|t| self.b.tab(t))
            .filter(|t| ext::is_store_page(&t.url) && t.url.contains(id))
            .and_then(|t| t.title.split(" - Chrome Web Store").next())
            .map(|n| n.trim().chars().take(80).collect::<String>())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| "Extension".into())
    }

    fn ext_spawn_file(&self, path: std::path::PathBuf) {
        let (px, root) = (self.proxy.clone(), self.ext_root());
        std::thread::spawn(move || {
            let r = (|| {
                let len = std::fs::metadata(&path).map_err(|e| e.to_string())?.len();
                if len > 150 << 20 {
                    return Err("File is too large".to_string());
                }
                let b = std::fs::read(&path).map_err(|e| e.to_string())?;
                ext::prepare_package(&root, &b, None, "file")
            })()
            .map(Box::new);
            let _ = px.send_event(Ev::Ext(ExtEv::Prepared(r)));
        });
    }

    /// Daily Web Store update check for store-installed extensions (from `tick`).
    pub(super) fn ext_tick(&mut self) {
        self.ext_works_draw();
        self.ext_sites();
        let now = now_ms();
        if self.xt.next_check == 0 {
            // First tick after start: check what is overdue, then again in a day.
            self.xt.next_check = now;
        }
        if now < self.xt.next_check {
            return;
        }
        self.xt.next_check = now + DAY_MS;
        let due: Vec<(String, String)> = self
            .xt
            .list
            .iter()
            .filter(|e| !e.removed && e.source == "store" && now - e.checked_at >= DAY_MS)
            .map(|e| (e.id.clone(), e.version.clone()))
            .collect();
        for e in &mut self.xt.list {
            if e.source == "store" {
                e.checked_at = now;
            }
        }
        if due.is_empty() {
            return;
        }
        self.ext_save();
        let (px, root) = (self.proxy.clone(), self.ext_root());
        let major = wv::runtime_major().unwrap_or(130);
        std::thread::spawn(move || {
            for (id, have) in due {
                // ponytail: one request per extension; batch ids into one `x=` list if users have many.
                match ext::check_update(&id, &have, major) {
                    Ok(Some((_, url))) => {
                        let r = ext::download_url(&url)
                            .and_then(|b| ext::prepare_package(&root, &b, Some(&id), "store"))
                            .map(Box::new);
                        let _ = px.send_event(Ev::Ext(ExtEv::Prepared(r)));
                    }
                    Ok(None) => {}
                    Err(e) => tracing::info!("extension update check for {id}: {e}"),
                }
            }
        });
    }

    // ---------- popup ----------

    /// Profile, environment and session of the tab in front: a popup belongs to that account's extension instance.
    /// The tab needs no page: a popup opens over the new tab page, Settings and sleeping tabs too.
    fn ext_popup_home(&self) -> Option<(String, Env, String)> {
        let tab = self
            .b
            .active_tab_id
            .as_deref()
            .filter(|t| !self.b.tab_locked(t))?;
        let sid = self.b.tab(tab)?.session_id.clone();
        let session = self.b.session(&sid).filter(|s| !s.temporary)?;
        let env = Env::of(session, &self.b.settings.effective());
        Some((self.b.profile_of(tab)?, env, sid))
    }

    pub(super) fn ext_after(&self, wait: Duration, ev: ExtEv) {
        let px = self.proxy.clone();
        std::thread::spawn(move || {
            std::thread::sleep(wait);
            let _ = px.send_event(Ev::Ext(ev));
        });
    }

    /// A hidden, empty view of a profile that has no open page, for reading what WebView2 stores there.
    pub(super) fn profile_view(&mut self, profile: &str, env: &Env) -> Option<WebView> {
        let origin = Rc::new(RefCell::new(String::new()));
        let rect = hidden_rect((100.0, 100.0));
        self.views
            .build_popup(&self.win, profile, (env, false), origin, rect, 0)
            .map_err(|e| tracing::warn!("profile view failed: {e}"))
            .ok()
    }

    fn ext_build_spare(&mut self, profile: String, env: Env) -> wry::Result<Spare> {
        self.xt.pop_n += 1;
        let n = self.xt.pop_n;
        let origin = Rc::new(RefCell::new(String::new()));
        let private = |s: &crate::model::Session| s.temporary && s.profile == profile;
        let private = self.b.sessions.iter().any(private);
        let view = self.views.build_popup(
            &self.win,
            &profile,
            (&env, private),
            origin.clone(),
            hidden_rect(POP_LOAD),
            n,
        )?;
        if let Err(e) = wv::hook_popup(&view, n, self.proxy.clone()) {
            tracing::warn!("hook_popup failed: {e}");
        }
        Ok(Spare {
            n,
            view_n: n,
            view,
            origin,
            profile,
            env,
        })
    }

    /// The pointer rests on an extension button. Building the native view is the slow part of opening a popup.
    fn ext_warm_popup(&mut self) {
        let Some((profile, env, _)) = self.ext_popup_home() else {
            return;
        };
        let any = |e: &Ext| e.enabled && !e.removed && (e.popup.is_some() || e.click);
        if self.xt.popup.is_some() || self.xt.spare.is_some() || !self.xt.list.iter().any(any) {
            return;
        }
        match self.ext_build_spare(profile, env) {
            Ok(s) => {
                self.ext_after(SPARE_KEEP, ExtEv::SpareDrop(s.n));
                self.xt.spare = Some(s);
            }
            Err(e) => tracing::warn!("popup view failed: {e}"),
        }
    }

    fn ext_open_popup(&mut self, id: &str, right: f64, top: f64, focus: bool) {
        // Clicking the icon of an open popup closes it (its blur may have arrived first).
        let blurred = self.xt.blurred.take();
        if self.xt.popup.take().is_some_and(|p| p.ext_id == id)
            || blurred.is_some_and(|(e, at)| e == id && at.elapsed() < POP_REOPEN)
        {
            return;
        }
        let Some(e) = self.xt.list.iter().find(|e| e.id == id) else {
            return;
        };
        let page = e.popup.clone();
        let click = page.is_none() && e.click;
        if click && self.ext_panel_toggle(id) {
            return;
        }
        let page = page.or_else(|| click.then(|| ext::worker::CLICK_PAGE.to_string()));
        if let Some(page) = page {
            self.ext_load_popup(id, &page, click, (right, top), focus);
        }
    }

    /// Its button was pressed in an isolated tab where it waits.
    fn ext_wake_front(&mut self, id: &str) {
        let Some(tab) = self.b.active_tab_id.clone() else {
            return;
        };
        if self.ext_waiting(&tab).iter().any(|e| e.id == id) {
            self.ext_wake(&tab, vec![id.into()]);
        }
    }

    /// `popup`: the page to show, or with `click` the one that only tells the worker something.
    fn ext_load_popup(
        &mut self,
        id: &str,
        popup: &str,
        click: bool,
        (right, top): (f64, f64),
        focus: bool,
    ) {
        // A click on a page it is not meant for starts nothing, and is answered below.
        let front = self.b.active_tab_id.as_deref().and_then(|t| self.b.tab(t));
        let list = &self.xt.list;
        if front.is_some_and(|t| list.iter().any(|e| e.id == id && e.meant_for(&t.url))) {
            self.ext_wake_front(id);
        }
        let on = |e: &&Ext| e.id == id && e.enabled && !e.removed;
        let Some(e) = self.xt.list.iter().find(on) else {
            return;
        };
        let Some((profile, env, sid)) = self.ext_popup_home() else {
            let tab = self.b.active_tab_id.as_deref();
            let locked = tab.is_some_and(|t| self.b.tab_locked(t));
            self.toast(
                "info",
                if locked {
                    "Unlock this tab first"
                } else {
                    "Extensions do not run in private tabs"
                },
            );
            return;
        };
        let front = self.b.active_tab_id.as_deref().and_then(|t| self.b.tab(t));
        if !front.is_some_and(|t| e.meant_for(&t.url)) && !e.sites.is_empty() {
            let say = format!("{} is set to work only on {}", e.name, e.sites.join(", "));
            self.toast("info", &say);
            return;
        }
        if e.off_sessions.contains(&self.b.account(&sid)) {
            self.toast("info", "This extension is switched off for this account");
            return;
        }
        // A panel is made for a page; most say nothing when there is none.
        let front = self.b.active_tab_id.as_deref();
        let bare = click && !front.is_some_and(|t| self.b.shows_page(t));
        if bare && e.permissions.iter().any(|p| p == "sidePanel") {
            self.ext_after(PANEL_WAIT, ExtEv::PanelLate(id.to_string()));
        }
        self.xt.pressed = Some((id.to_string(), std::time::Instant::now()));
        // To this extension the tab on screen is where the user is, not the panel of another one.
        if self.ext_panel_shown().is_some_and(|p| p != id) {
            self.views.focus_page(self.b.active_tab_id.as_deref());
        }
        let ready = self
            .xt
            .spare
            .take()
            .filter(|s| s.profile == profile && s.env == env);
        let spare = match ready.map_or_else(|| self.ext_build_spare(profile, env), Ok) {
            Ok(s) => s,
            Err(e) => {
                self.toast("error", &format!("Could not open the extension popup: {e}"));
                return;
            }
        };
        if !self.xt.synced.contains(&spare.profile) {
            let profile = spare.profile.clone();
            self.xt.spare = Some(spare);
            // A shortcut is not kept for later.
            self.xt.later = (!popup.contains("#flux-command=")).then(|| Later {
                profile: profile.clone(),
                id: id.to_string(),
                right,
                top,
                focus,
            });
            return self.ext_sync_profile(&profile);
        }
        let origin = format!("chrome-extension://{id}/");
        // On a new tab, in Settings and on a sleeping tab the extension is not told of the page that was in front before.
        let none = match (bare, popup.contains('#')) {
            (false, _) => "",
            (true, true) => "&none",
            (true, false) => "#&none",
        };
        let url = format!("{origin}{popup}{none}");
        *spare.origin.borrow_mut() = origin;
        let known = self.xt.sizes.get(id).copied();
        let _ = spare
            .view
            .set_bounds(hidden_rect(known.unwrap_or(POP_LOAD)));
        if let Err(e) = spare.view.load_url(&url) {
            self.toast("error", &format!("Could not open the extension popup: {e}"));
            return;
        }
        if click {
            // What its worker opens now is the answer to this click.
            self.xt.quiet.remove(&spare.profile);
            // The page only tells the worker; its view stays out of sight until the worker had time to start.
            // A new number, so the timer of the warm-up does not end it early.
            self.xt.pop_n += 1;
            let spare = Spare {
                n: self.xt.pop_n,
                ..spare
            };
            self.ext_after(SPARE_KEEP, ExtEv::SpareDrop(spare.n));
            self.xt.click = Some(spare);
            return;
        }
        self.ext_after(POP_WAIT, ExtEv::PopupShow(spare.n));
        let page = self.b.active_tab_id.as_deref();
        let page = page
            .and_then(|t| self.views.get(t))
            .and_then(|v| wv::FocusWatch::new(v, spare.n, self.proxy.clone()));
        self.xt.popup = Some(Popup {
            n: spare.n,
            view: spare.view,
            shown: false,
            watching: false,
            size: known.unwrap_or_default(),
            ext_id: id.to_string(),
            profile: spare.profile,
            session_id: sid,
            anchor: (right, top),
            focus,
            opened: std::time::Instant::now(),
            _page: page,
        });
    }

    /// Move the loaded popup into place, once, at the size it needs.
    fn ext_show_popup(&mut self) {
        let win = self.views.size;
        let Some(p) = &mut self.xt.popup else { return };
        let size = if p.size.0 > 0.0 {
            p.size
        } else {
            (330.0, 220.0)
        };
        p.shown = true;
        let _ = p.view.set_bounds(popup_rect(p.anchor, size, win));
        // Not focused otherwise: extensions would take the popup itself for the tab the user is on.
        if p.focus {
            let _ = p.view.focus();
        }
    }

    /// Ask the popup page for its next size change (one pending request, no polling).
    fn ext_watch_popup(&mut self) {
        let px = self.proxy.clone();
        let Some(p) = self.xt.popup.as_mut().filter(|p| !p.watching) else {
            return;
        };
        p.watching = true;
        let n = p.n;
        wv::measure_popup(&p.view, POP_MAX, p.size, move |s| {
            let _ = px.send_event(Ev::Ext(ExtEv::PopupSize(n, s)));
        });
    }

    /// A keyboard shortcut of an extension. Where it does not run, the key does what it does in Flux.
    fn ext_command(&mut self, id: &str, name: &str, own: Option<&'static str>) {
        let runs = self
            .ext_popup_home()
            .is_some_and(|(_, _, sid)| self.ext_may_run(id, &sid));
        if !runs {
            if let Some(a) = own {
                let _ = self.proxy.send_event(Ev::Shortcut(a));
            }
            return;
        }
        let at = (self.views.size.0 - 12.0, self.views.layout.top + 2.0);
        if name.starts_with("_execute_") {
            return self.ext_open_popup(id, at.0, at.1, true);
        }
        let name: String = url::form_urlencoded::byte_serialize(name.as_bytes()).collect();
        let page = format!(
            "{}#flux-command={}",
            ext::worker::CLICK_PAGE,
            name.replace('+', "%20")
        );
        self.ext_load_popup(id, &page, true, at, false);
    }

    fn ext_open_options(&mut self, id: &str) {
        self.ext_wake_front(id);
        let Some(e) = self.xt.list.iter().find(|e| e.id == id) else {
            return;
        };
        let Some(opt) = e.options.clone() else {
            self.toast("info", "This extension has no options page");
            return;
        };
        let sid = self
            .b
            .active_tab_id
            .as_deref()
            .and_then(|t| self.b.tab(t))
            .map(|t| t.session_id.clone());
        let r = self.b.new_tab(
            None,
            Some(SessionMode::Existing),
            sid.as_deref(),
            None,
            now_ms(),
        );
        if let Ok(tab) = &r {
            // Not via normalize_url (http(s) only): extension pages are allowed through `allowed_nav` only.
            self.b
                .set_url(tab, &format!("chrome-extension://{id}/{opt}"));
        }
        self.report(r);
    }

    /// Open a page of an installed, enabled extension beside `tab`. The caller has checked who asks.
    pub(super) fn ext_open_page(&mut self, tab: &str, url: &str, size: Option<crate::Ask>) {
        let Some(sid) = self.b.tab(tab).map(|t| t.session_id.clone()) else {
            return;
        };
        if self.ext_may_run(super::extwin::ext_of(url), &sid) {
            self.ext_open_for(&sid, url, true, size);
        }
    }

    pub(super) fn ext_event(&mut self, ev: ExtEv) {
        match ev {
            ExtEv::Prepared(r) => self.ext_prepared(r),
            ExtEv::Progress(n, got, total) => {
                crate::downloads::ext_progress(n, got, total);
                self.send_downloads();
            }
            ExtEv::Fetched(n, id) => {
                self.xt.fetching.remove(&id);
                crate::downloads::ext_end(n);
                self.send_downloads();
            }
            ExtEv::Synced(p, s) => self.ext_synced(p, s),
            ExtEv::SyncFailed(p) => {
                self.xt.busy.remove(&p);
                self.ext_reload_failed(&p);
                // Retry only if a change was queued meanwhile; else the next new view syncs it.
                if self.xt.dirty.remove(&p) {
                    self.ext_sync_profile(&p);
                } else {
                    self.ext_later_failed(&p);
                    self.xt.woke.retain(|w| w.0 != p);
                    self.xt.started.remove(&p);
                    // Their pages have been used without it by the time a later sync works.
                    let b = &self.b;
                    self.xt
                        .fresh
                        .retain(|t| b.profile_of(t).is_some_and(|x| x != p));
                }
            }
            ExtEv::PopupClose(n) => {
                self.xt.popup.take_if(|p| p.n == n);
            }
            ExtEv::PopupBlur(n) => {
                // Another window came to the front: a file window the popup itself opened, a password prompt, another
                // program. The popup waits; going on in Flux closes it.
                use tao::platform::windows::WindowExtWindows;
                let win = self.win.hwnd();
                if crate::platform::has_dialog(win) || !crate::platform::in_front(win) {
                    return;
                }
                // Focus still moves for a moment after the press (a closing menu gives it back to the page).
                if let Some(p) = self
                    .xt
                    .popup
                    .take_if(|p| p.n == n && p.shown && p.opened.elapsed() > POP_REOPEN)
                {
                    self.xt.blurred = Some((p.ext_id, std::time::Instant::now()));
                }
            }
            ExtEv::PopupLoaded(n) => {
                if self.xt.popup.as_ref().is_none_or(|p| p.n != n) {
                    return;
                }
                // Opened before: show it at the size it had, at once. Else its first size is worth the short wait.
                if self
                    .xt
                    .popup
                    .as_ref()
                    .is_some_and(|p| !p.shown && p.size.0 > 0.0)
                {
                    self.ext_show_popup();
                }
                self.ext_watch_popup();
            }
            ExtEv::PopupSize(n, size) => {
                let win = self.views.size;
                let Some(p) = self.xt.popup.as_mut().filter(|p| p.n == n) else {
                    return;
                };
                p.watching = false;
                // No size: the page navigated; its next load starts a new watch.
                let Some((w, h, typing)) = size else { return };
                p.size = (w, h);
                self.xt.sizes.insert(p.ext_id.clone(), p.size);
                if typing && !p.focus {
                    // A search or password field is ready. By then the extension has looked up the page.
                    p.focus = true;
                    let px = self.proxy.clone();
                    std::thread::spawn(move || {
                        std::thread::sleep(POP_TYPING);
                        let _ = px.send_event(Ev::Ext(ExtEv::PopupFocus(n)));
                    });
                }
                if p.shown {
                    let _ = p.view.set_bounds(popup_rect(p.anchor, p.size, win));
                } else {
                    self.ext_show_popup();
                }
                self.ext_watch_popup();
            }
            ExtEv::PopupFocus(n) => {
                if let Some(p) = self.xt.popup.as_ref().filter(|p| p.n == n && p.shown) {
                    let _ = p.view.focus();
                }
            }
            ExtEv::PopupShow(n) => {
                if self.xt.popup.as_ref().is_some_and(|p| p.n == n && !p.shown) {
                    self.ext_show_popup();
                }
            }
            ExtEv::SpareDrop(n) => {
                self.xt.spare.take_if(|s| s.n == n);
                self.xt.click.take_if(|s| s.n == n);
            }
            ExtEv::CopyTick(n) => self.ext_copy_tick(n),
            ExtEv::CopySaid(n, said) => self.ext_copy_said(n, said),
            ExtEv::WindowClose(n) => self.ext_window_close(n),
            ExtEv::Command(id, name, own) => self.ext_command(&id, &name, own),
            ExtEv::Started(tab, names) => {
                let url = self.b.tab(&tab).map(|t| t.url.clone());
                let own = url.filter(|u| u.starts_with("chrome-extension:"));
                match own.zip(self.views.get(&tab)) {
                    // Its own page: the engine showed an error, as if there were no such extension.
                    Some((url, v)) => drop(v.load_url(&url)),
                    None => self.ext_ask_page(&tab, Some(names)),
                }
            }
            ExtEv::Page(tab, started, said) => self.ext_page_said(&tab, started, &said),
            ExtEv::PanelLate(id) => {
                let front = self.b.active_tab_id.as_deref();
                let page = front.is_some_and(|t| self.b.shows_page(t));
                let name = self.xt.list.iter().find(|e| e.id == id).map(|e| &e.name);
                if let (false, None, Some(name)) = (page, self.views.panel_on, name) {
                    let say = format!("{name} opens beside a web page. Go to one first.");
                    self.toast("info", &say);
                }
            }
            ExtEv::OwnPage(n, url, size) => {
                let (page, ask) = ext::worker::split_ask(&url);
                let from = self.xt.popup.as_ref().filter(|p| p.n == n);
                if let Some(p) = from {
                    // Of a popup only this counts here; what it opens otherwise comes as `OpenTab`.
                    let own = super::extwin::ext_of(page) == p.ext_id;
                    let (id, sid) = (p.ext_id.clone(), p.session_id.clone());
                    if own && ask.is_some_and(|a| a.panel.is_some()) && self.may_ask(&sid, &ask) {
                        self.xt.pressed = Some((id, std::time::Instant::now()));
                        self.ext_open_for(&sid, page, true, ask);
                    }
                    return;
                }
                self.ext_window_asks(n, page, ask.or(size), true);
            }
            ExtEv::OpenTab(n, url, size) => {
                let (page, ask) = ext::worker::split_ask(&url);
                let (url, size) = (page.to_string(), ask.or(size));
                if self.ext_window_asks(n, &url, size, false).is_some() {
                    return;
                }
                let (clean, worker) = ext::worker::from_worker(&url);
                let url = clean.to_string();
                if let Some(action) = ext::chrome_page(&url) {
                    return self.send(&Msg::Shortcut { action });
                }
                // The worker of an account without a page, through the empty view it was added with or clicked in.
                let is = |s: &&Spare| s.view_n == n;
                let (spare, click) = (self.xt.spare.as_ref(), self.xt.click.as_ref());
                let profile = spare.filter(is).or(click.filter(is));
                let profile = profile.map(|s| s.profile.clone());
                if let Some(profile) = profile {
                    let sid = self.ext_session_of(&profile).map(|s| s.id.clone());
                    let sid = sid.map(|s| self.b.account(&s));
                    let isolated = sid.as_ref().and_then(|s| self.b.apart(s));
                    let key = |id: &str| self.xt.page_key(id);
                    let on = |id: &str| {
                        let e = self.xt.list.iter().find(|e| e.id == id);
                        e.is_some_and(|e| e.runs_in(sid.as_deref().unwrap_or(""), isolated))
                    };
                    let own = ext::worker::own_page(&url, key);
                    let own = own.filter(|(id, _)| on(id)).map(|(_, page)| page);
                    let bare = ext::worker::split_web_key(&url).0;
                    let blank = ext::worker::split_behind(bare).0 == crate::browser::BLANK;
                    let web = blank || url.starts_with("http") && allowed_nav(&url);
                    if self.ext_quiet(&profile)
                        || !(web || own.is_some())
                        || !self.may_open(&profile)
                    {
                        return;
                    }
                    if let Some(sid) = sid {
                        let page = own.as_deref().unwrap_or(&url);
                        self.ext_open_for(&sid, page, own.is_some(), size);
                    }
                    return;
                }
                let from = self.xt.popup.as_ref().filter(|p| p.n == n);
                let Some(profile) = from.map(|p| p.profile.clone()) else {
                    return;
                };
                if worker && self.ext_quiet(&profile) {
                    return;
                }
                if size.is_some_and(|a| a.panel.is_some()) {
                    // From its worker, known by the key. From the popup itself: `OwnPage`, which a frame in it cannot send.
                    let of = self.xt.popup.as_ref().map(|p| p.session_id.clone());
                    let own = ext::worker::own_page(&url, |id| self.xt.page_key(id));
                    if let (Some(sid), Some((_, page))) = (of, own)
                        && self.may_ask(&sid, &size)
                    {
                        self.ext_open_for(&sid, &page, true, size);
                    }
                    return;
                }
                let Some(p) = self.xt.popup.take() else {
                    return;
                };
                // Its worker's key never belongs in an address.
                let url = ext::worker::split_key(&url).map_or(url.as_str(), |u| u.0);
                // Of the extension pages, only the popup's own ones (its settings, its dashboard).
                let own = url.starts_with(&format!("chrome-extension://{}/", p.ext_id));
                self.ext_open_for(&p.session_id, url, own, size);
            }
        }
    }

    pub(super) fn ext_cmd(&mut self, c: &Cmd) {
        match c {
            Cmd::ExtInstallStore { input } => match ext::parse_store_input(input) {
                Some(id) => {
                    let name = self.ext_store_name(&id);
                    self.ext_spawn_store(id, &name);
                }
                None => self.toast(
                    "error",
                    "Enter a Chrome Web Store link or a 32-letter extension id",
                ),
            },
            Cmd::ExtInstallFile { path } => {
                let p = path.clone().map(std::path::PathBuf::from).or_else(|| {
                    rfd::FileDialog::new()
                        .set_parent(&self.win)
                        .add_filter("Extension package", &["crx", "zip"])
                        .pick_file()
                });
                if let Some(p) = p {
                    self.ext_spawn_file(p);
                }
            }
            Cmd::ExtLoadUnpacked { path } => {
                let p = path
                    .clone()
                    .map(std::path::PathBuf::from)
                    .or_else(|| rfd::FileDialog::new().set_parent(&self.win).pick_folder());
                if let Some(p) = p {
                    match ext::prepare_unpacked(&p) {
                        Ok(p) => {
                            if let Some(old) = self.xt.pending.replace(p) {
                                drop_staging(&old);
                            }
                        }
                        Err(e) => self.toast("error", &format!("Extension: {e}")),
                    }
                }
            }
            Cmd::ExtConfirm { key, accept } => {
                if self.xt.pending.as_ref().is_some_and(|p| p.token == *key) {
                    let p = self.xt.pending.take().unwrap();
                    if *accept {
                        self.ext_install(p, true);
                    } else {
                        drop_staging(&p);
                    }
                }
            }
            Cmd::ExtSetEnabled { id, enabled } => {
                if let Some(e) = self.xt.list.iter_mut().find(|e| e.id == *id) {
                    // It may be off because this failed once.
                    let kept = match enabled {
                        true => ext::sites::apply(e),
                        false => Ok(false),
                    };
                    if let Ok(true) = kept {
                        e.again();
                    }
                    e.enabled = *enabled && kept.is_ok();
                    let failed = kept.err().map(|err| (e.name.clone(), err));
                    if let Some((name, err)) = failed {
                        let say = format!("{name} could not be kept to its websites: {err}");
                        self.toast("error", &say);
                    }
                    self.ext_save();
                    self.ext_sites();
                    self.ext_resync();
                }
            }
            Cmd::ExtSetSession {
                id,
                session_id,
                enabled,
            } => {
                let session_id = &self.b.account(session_id);
                if let Some(e) = self.xt.list.iter_mut().find(|e| e.id == *id) {
                    e.off_sessions.retain(|s| s != session_id);
                    e.on_sessions.retain(|s| s != session_id);
                    match *enabled {
                        true if self.b.isolated(session_id).is_some() => {
                            e.on_sessions.push(session_id.clone())
                        }
                        true => {}
                        false => e.off_sessions.push(session_id.clone()),
                    }
                    self.ext_save();
                    self.ext_resync();
                }
            }
            Cmd::ExtSetIsolated { id, mode } => {
                if let Some(e) = self.xt.list.iter_mut().find(|e| e.id == *id) {
                    e.isolated = *mode;
                    // Where it runs only because it was needed once, it waits again.
                    e.on_sessions.clear();
                    self.ext_save();
                    self.ext_resync();
                }
            }
            Cmd::ExtSetSites { id, sites } => self.ext_set_sites(id, sites),
            Cmd::ExtSetKey { id, name, key } => match self.ext_set_key(id, name, key) {
                Ok(()) => self.ext_save(),
                Err(e) => self.toast("error", &e),
            },
            Cmd::ExtAskKey { on } => ext::keys::ASKING.store(*on, Ordering::Relaxed),
            Cmd::ExtCopyData { id, session_id } => self.ext_copy(id, session_id),
            Cmd::ExtRevokeData { id, session_id } => self.ext_revoke(id, session_id),
            Cmd::ExtReload { id } => self.ext_reload(id),
            Cmd::ExtPin { id, pinned } => {
                if let Some(e) = self.xt.list.iter_mut().find(|e| e.id == *id) {
                    e.pinned = *pinned;
                    self.ext_save();
                }
            }
            Cmd::ExtRemove { id } => self.ext_remove(id),
            Cmd::ExtUpdate {} => {
                for e in &mut self.xt.list {
                    e.checked_at = 0;
                }
                self.xt.next_check = now_ms();
                self.toast("info", "Checking for extension updates...");
                self.ext_tick();
            }
            Cmd::ExtPopupWarm {} => self.ext_warm_popup(),
            Cmd::ExtPopup { id, x, y, focus } => self.ext_open_popup(id, *x, *y, *focus),
            Cmd::ExtClosePopup {} => self.xt.popup = None,
            Cmd::ExtPanelClose {} => self.ext_panel_close(),
            Cmd::ExtOptions { id } => self.ext_open_options(id),
            _ => {}
        }
    }
}

/// Popup rectangle: right edge at `anchor.0`, top at `anchor.1`, kept inside the window.
/// An update goes in without asking only from the store, to a newer version, with nothing new to approve.
fn silent_update(old: &Ext, new: &Ext) -> bool {
    let known = |x: &String| old.permissions.contains(x) || old.hosts.contains(x);
    old.source == "store"
        && new.source == "store"
        && ext::version_gt(&new.version, &old.version)
        && new.permissions.iter().chain(&new.hosts).all(known)
}

fn popup_rect(anchor: (f64, f64), size: (f64, f64), win: (f64, f64)) -> wry::Rect {
    let w = size.0.clamp(POP_MIN.0, POP_MAX.0);
    let h = size.1.clamp(POP_MIN.1, POP_MAX.1);
    let x = (anchor.0 - w).clamp(0.0, (win.0 - w).max(0.0));
    let h = h.min((win.1 - anchor.1).max(POP_MIN.1));
    wry::Rect {
        position: wry::dpi::LogicalPosition::new(x, anchor.1).into(),
        size: wry::dpi::LogicalSize::new(w, h).into(),
    }
}

/// Outside the window: WebView2 still lays out and paints the page, which a hidden view would not do.
pub(super) fn hidden_rect(size: (f64, f64)) -> wry::Rect {
    wry::Rect {
        position: wry::dpi::LogicalPosition::new(-4000.0, 0.0).into(),
        size: wry::dpi::LogicalSize::new(size.0, size.1).into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_waits_once_for_all_its_extensions() {
        let mut woke = vec![];
        for (p, t, id) in [
            ("p", "t", "a"),
            ("p", "t", "b"),
            ("p", "t", "a"),
            ("p", "u", "a"),
            ("q", "t", "a"),
        ] {
            wait_for(&mut woke, p, t, vec![id.to_string()]);
        }
        let ids: Vec<_> = woke.iter().map(|w| w.2.join(",")).collect();
        assert_eq!(ids, ["a,b", "a", "a"]);
    }

    #[test]
    fn only_newer_store_versions_update_silently() {
        let e = |source: &str, version: &str, perms: &[&str]| -> Ext {
            serde_json::from_value(serde_json::json!({
                "id": "a", "name": "A", "version": version, "mv": 3, "source": source, "dir": "",
                "icon": null, "popup": null, "options": null, "enabled": true, "compat": "full",
                "reasons": [], "permissions": perms
            }))
            .unwrap()
        };
        let old = e("store", "1.2", &["tabs"]);
        assert!(silent_update(&old, &e("store", "1.10", &["tabs"])));
        assert!(!silent_update(&old, &e("store", "1.1", &["tabs"])), "older");
        assert!(!silent_update(
            &old,
            &e("store", "1.3", &["tabs", "cookies"])
        ));
        assert!(!silent_update(&old, &e("file", "1.3", &["tabs"])));
        let file = e("file", "1", &[]);
        assert!(
            !silent_update(&file, &e("file", "2", &[])),
            "a zip can copy a signed key"
        );
    }

    #[test]
    fn only_fresh_web_tabs_reload() {
        let t = |a: &str, u: &str| (a.to_string(), u.to_string());
        let fresh = HashSet::from(["new".to_string(), "blank".to_string()]);
        let tabs = vec![
            t("old", "https://a.test"),
            t("new", "https://b.test"),
            t("blank", "about:blank"),
        ];
        assert_eq!(reload_targets(tabs, &fresh), [t("new", "https://b.test")]);
    }

    #[test]
    fn welcome_pages_come_once() {
        assert!(!super::known_only([].into_iter())); // nothing is added
        assert!(!super::known_only([false].into_iter())); // the first time
        assert!(!super::known_only([true, false].into_iter()));
        assert!(super::known_only([true, true].into_iter()));
    }

    #[test]
    fn unreadable_state_is_backed_up() {
        let store = Store::memory().unwrap();
        store.kv_set("k", "not json").unwrap();
        assert!(stored_json::<Vec<String>>(&store, "k").is_empty());
        assert_eq!(
            store.kv_get("k_backup").unwrap().as_deref(),
            Some("not json")
        );
    }
}
