//! Pure browser state logic. No wry/WebView types: webviews.rs reconciles views from `tabs[].state`.
//!
//! Lifecycle: unloaded -> loading -> active <-> background -> suspended (view destroyed, metadata
//! kept) -> loading (restore). A view exists iff `TabState::is_live()`.
use crate::model::*;

const MAX_CLOSED: usize = 25;
pub const BLANK: &str = "about:blank";
/// The space of tabs agents keep out of sight (OD-033). No workspace has this id, so nothing that picks or lists the
/// tabs of a workspace finds them; they are not saved.
pub const AGENT_SPACE: &str = "agents";
/// An empty tab with a view of its own, opened for a moment to reach a session that has no page (sessionio.rs).
pub const HELPER: &str = "about:blank#helper";
/// The Settings page: a tab whose content the chrome draws. It has no native webview (webviews.rs `sync`).
pub const SETTINGS: &str = "about:settings";
pub const DOWNLOADS: &str = "about:downloads";
pub const SESSIONS: &str = "about:sessions";

/// The title of a page of Flux itself, like Settings. None for the start page and every website.
pub fn own_page(url: &str) -> Option<&'static str> {
    match url {
        SETTINGS => Some("Settings"),
        DOWNLOADS => Some("Downloads"),
        SESSIONS => Some("Sessions"),
        _ => None,
    }
}

/// Pages the chrome UI draws itself: their tabs never show a native view.
pub fn is_chrome_page(url: &str) -> bool {
    url.is_empty() || url == BLANK || own_page(url).is_some()
}

pub struct Browser {
    pub workspaces: Vec<Workspace>,
    pub active_workspace_id: String,
    pub groups: Vec<Group>,
    pub tabs: Vec<Tab>,
    pub sessions: Vec<Session>,
    pub active_tab_id: Option<String>,
    pub splits: Vec<crate::split::Split>,
    pub recently_closed: Vec<Closed>,
    pub settings: Settings,
    pub dirty: bool,
    /// Profiles whose data must be deleted (drained by the app after views are handled).
    pub deleted_profiles: Vec<String>,
    /// Tab id -> time of its last automatic crash reload (loop guard, not persisted).
    crash_retry: std::collections::HashMap<String, i64>,
    /// The tab whose links were opened last, and the newest of them. Going to another tab ends it.
    linked: Option<(String, String)>,
    pub habits: crate::habits::Habits,
    pub bookmarks: Vec<Bookmark>,
    /// Newest first.
    pub history: Vec<HistoryEntry>,
    /// Bumped on every change, so unchanged lists are not cloned and sent to the UI again.
    pub history_rev: u64,
    pub bookmarks_rev: u64,
    pub site_zoom: std::collections::BTreeMap<String, f64>,
    /// Tabs whose main document did not load (Tab.error). Runtime only: restored tabs start clean.
    pub errors: std::collections::BTreeMap<String, LoadError>,
}

/// Answer to everything that needs the secret profile while it is locked.
pub const LOCKED: &str = "The secret profile is locked. Unlock it first";

/// History is capped; the oldest entries drop off.
pub const HISTORY_MAX: usize = 2000;

type R<T> = Result<T, String>;

impl Default for Browser {
    fn default() -> Self {
        let ws = Workspace {
            id: new_id(),
            name: "Main".into(),
        };
        Self {
            active_workspace_id: ws.id.clone(),
            workspaces: vec![ws],
            groups: vec![],
            tabs: vec![],
            sessions: vec![],
            active_tab_id: None,
            splits: vec![],
            recently_closed: vec![],
            settings: Settings::default(),
            dirty: true,
            deleted_profiles: vec![],
            crash_retry: Default::default(),
            linked: None,
            habits: Default::default(),
            bookmarks: vec![],
            history: vec![],
            history_rev: 0,
            bookmarks_rev: 0,
            site_zoom: Default::default(),
            errors: Default::default(),
        }
    }
}

/// The palette of the UI (`PALETTE` in ui/src/lib/store.svelte.ts).
const SESSION_COLOURS: [&str; 7] = [
    "#5b8def", "#8b6cf0", "#e0699a", "#e5654f", "#e8a23a", "#5bb26a", "#2fa8a0",
];

/// The session of every normal tab, and what an isolated one is called until it opens a website.
const MAIN: &str = "Main";
pub const ISOLATED: &str = "Isolated tab";

/// Still the name Flux gave it: "Isolated tab", "Isolated tab 2", and "Session 4" of older versions.
fn auto_named(name: &str) -> bool {
    let number = |n: &str| !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit());
    name == ISOLATED
        || [ISOLATED, "Session"]
            .iter()
            .filter_map(|b| name.strip_prefix(b)?.strip_prefix(' '))
            .any(number)
}

impl Browser {
    /// Rebuild from persisted state: no views exist at startup, temporary sessions are discarded.
    pub fn from_state(s: State) -> Self {
        let mut b = Browser {
            workspaces: s.workspaces,
            active_workspace_id: s.active_workspace_id,
            groups: s.groups,
            tabs: s.tabs,
            sessions: s.sessions,
            active_tab_id: s.active_tab_id,
            splits: s.splits,
            recently_closed: s.recently_closed,
            settings: s.settings,
            dirty: false,
            deleted_profiles: vec![],
            crash_retry: Default::default(),
            linked: None,
            habits: Default::default(),
            bookmarks: vec![],
            history: vec![],
            history_rev: 0,
            bookmarks_rev: 0,
            site_zoom: Default::default(),
            errors: Default::default(),
        };
        b.bookmarks = s.bookmarks;
        b.history = s.history;
        b.site_zoom = s.site_zoom;
        b.settings.migrate();
        // Every start begins locked, whatever was written down.
        if let Some(s) = b.secret_mut() {
            s.locked = true;
        }
        for t in &mut b.tabs {
            t.state = TabState::Unloaded;
            t.can_go_back = false;
            t.can_go_forward = false;
        }
        let temp: Vec<String> = b
            .sessions
            .iter()
            .filter(|s| s.temporary)
            .map(|s| s.id.clone())
            .collect();
        for id in &temp {
            b.remove_session(id);
        }
        // A tab in a temporary session must not survive a restart (it would point at a deleted session).
        b.tabs.retain(|t| !temp.contains(&t.session_id));
        b.name_old_sessions();
        if b.workspaces.is_empty() {
            let ws = Workspace {
                id: new_id(),
                name: "Main".into(),
            };
            b.active_workspace_id = ws.id.clone();
            b.workspaces.push(ws);
        }
        if !b.workspaces.iter().any(|w| w.id == b.active_workspace_id) {
            b.active_workspace_id = b.workspaces[0].id.clone();
        }
        b.repair_spaces();
        b.check_splits();
        if !b.active_tab_id.as_ref().is_some_and(|id| {
            b.tab(id)
                .is_some_and(|t| t.workspace_id == b.active_workspace_id)
        }) {
            b.active_tab_id = b.best_tab_in(&b.active_workspace_id.clone());
        }
        b.dirty = true;
        b
    }

    // ---------- bookmarks, history, site zoom ----------

    /// True when a tab's site zoom may be saved: its session exists and is not temporary (SEC-03).
    pub fn zoom_persists(&self, tab_id: &str) -> bool {
        self.tab(tab_id)
            .and_then(|t| self.session(&t.session_id))
            .is_some_and(|s| !s.discreet())
    }

    /// Only web pages are bookmarked or recorded in history (no internal, file or data pages).
    pub fn is_web_url(url: &str) -> bool {
        let l = url.to_ascii_lowercase();
        l.starts_with("https://") || l.starts_with("http://")
    }

    /// Bookmark the tab's page, or remove it if already bookmarked. Returns true when now bookmarked.
    pub fn toggle_bookmark(&mut self, tab_id: &str, now: i64) -> R<bool> {
        let t = self.tab(tab_id).ok_or("Unknown tab")?;
        if !Self::is_web_url(&t.url) {
            return Err("Only web pages can be bookmarked".into());
        }
        // Private (temporary-session) pages never reach disk, bookmarks included (SEC-03).
        if !self.session(&t.session_id).is_some_and(|s| !s.discreet()) {
            return Err("Private and secret pages can't be bookmarked".into());
        }
        let url = stored_url(&t.url);
        // Only small inline images: a bookmark must not carry a large or remote-looking icon.
        let favicon = bookmark_icon(t.favicon.as_ref());
        let title = trunc(
            if t.title.trim().is_empty() {
                &url
            } else {
                &t.title
            },
            300,
        );
        self.dirty = true;
        if let Some(i) = self.bookmarks.iter().position(|b| b.url == url) {
            self.bookmarks.remove(i);
            self.bookmarks_rev += 1;
            return Ok(false);
        }
        self.bookmarks_rev += 1;
        self.bookmarks.push(Bookmark {
            id: new_id(),
            url,
            title,
            created_at: now,
            favicon,
        });
        Ok(true)
    }

    pub fn remove_bookmark(&mut self, id: &str) -> R<()> {
        let before = self.bookmarks.len();
        self.bookmarks.retain(|b| b.id != id);
        self.bookmarks_rev += 1;
        if self.bookmarks.len() == before {
            return Err("Bookmark not found".into());
        }
        self.dirty = true;
        Ok(())
    }

    /// Record a finished page load. Never recorded for temporary sessions (SEC-03), for tabs whose
    /// session is unknown, or for non-web URLs. A reload within a minute of the last entry is not a new visit.
    pub fn record_visit(&mut self, tab_id: &str, now: i64) {
        let Some(t) = self.tab(tab_id) else { return };
        if !Self::is_web_url(&t.url) {
            return;
        }
        let recordable = self.session(&t.session_id).is_some_and(|s| !s.discreet());
        if !recordable {
            return;
        }
        let url = stored_url(&t.url);
        if let Some(last) = self.history.first()
            && last.url == url
            && now - last.at < 60_000
        {
            return;
        }
        let title = trunc(&t.title, 300);
        self.history.insert(
            0,
            HistoryEntry {
                id: new_id(),
                url,
                title,
                at: now,
            },
        );
        self.history.truncate(HISTORY_MAX);
        self.history_rev += 1;
        self.dirty = true;
    }

    /// The visit just recorded for this tab was a page that did not load.
    pub fn forget_visit(&mut self, tab_id: &str, now: i64) {
        let url = self.tab(tab_id).map(|t| stored_url(&t.url));
        if self
            .history
            .first()
            .is_some_and(|h| Some(&h.url) == url.as_ref() && now - h.at < 5_000)
        {
            self.history.remove(0);
            self.history_rev += 1;
            self.dirty = true;
        }
    }

    /// Clear history from the last hour, the last day, or everything.
    pub fn clear_history(&mut self, range: HistoryRange, now: i64) {
        match range {
            HistoryRange::All => self.history.clear(),
            HistoryRange::LastHour => self.history.retain(|h| now - h.at > 3_600_000),
            HistoryRange::LastDay => self.history.retain(|h| now - h.at > 86_400_000),
        }
        // They know days, not hours.
        self.forget_habits(None);
        self.history_rev += 1;
        self.dirty = true;
    }

    /// Per-site zoom: `Some(level)` stores it (100% is stored as no entry), `None` forgets it.
    pub fn set_site_zoom(&mut self, host: &str, level: Option<f64>) {
        match level {
            Some(l) if (l - 1.0).abs() > 1e-9 => {
                self.site_zoom.insert(host.to_string(), l);
            }
            _ => {
                self.site_zoom.remove(host);
            }
        }
        self.dirty = true;
    }

    pub fn state(&self, metrics: Metrics) -> State {
        State {
            bookmarks: self.bookmarks.clone(),
            history: self.history.clone(),
            ..self.state_lite(metrics)
        }
    }

    /// `state` without the two lists that can be large (history, bookmarks).
    pub fn state_lite(&self, metrics: Metrics) -> State {
        State {
            workspaces: self.workspaces.clone(),
            active_workspace_id: self.active_workspace_id.clone(),
            groups: self.groups.clone(),
            tabs: self.tabs.clone(),
            sessions: self.sessions.clone(),
            active_tab_id: self.active_tab_id.clone(),
            splits: self.splits.clone(),
            recently_closed: self.recently_closed.clone(),
            bookmarks: vec![],
            history: vec![],
            site_zoom: self.site_zoom.clone(),
            settings: self.settings.clone(),
            metrics,
            window: WindowState::default(),
            net_rules: vec![],
            shield_stats: Default::default(),
            shield_sites_disabled: vec![],
            extensions: vec![],
            ext_prompt: None,
            ext_panel: None,
            background_rev: 0,
            glass_on: false,
            agent: None,
            debug_port: None,
            restart: false,
            update: None,
            default_browser: None,
            devtools: vec![],
            ua_firefox: 0,
        }
    }

    /// Chosen user agents that name an older browser of ours get its present version (`ua::renew`). One the user saved
    /// under a name of their own stays as it is.
    pub fn renew_uas(&mut self, firefox: u32) {
        let own: Vec<String> = self
            .settings
            .user_agents
            .iter()
            .map(|x| x.ua.clone())
            .collect();
        let set = &mut self.settings;
        let all = (set.user_agent.iter_mut())
            .chain(set.site_user_agents.iter_mut().map(|x| &mut x.ua))
            .chain(
                self.sessions
                    .iter_mut()
                    .filter_map(|x| x.user_agent.as_mut()),
            )
            .chain(self.tabs.iter_mut().filter_map(|x| x.user_agent.as_mut()));
        for ua in all.filter(|x| !own.contains(x)) {
            if let Some(new) = crate::ua::renew(ua, firefox) {
                *ua = new;
                self.dirty = true;
            }
        }
    }

    pub fn tab(&self, id: &str) -> Option<&Tab> {
        self.tabs.iter().find(|t| t.id == id)
    }
    fn tab_mut(&mut self, id: &str) -> Option<&mut Tab> {
        self.tabs.iter_mut().find(|t| t.id == id)
    }
    pub fn session(&self, id: &str) -> Option<&Session> {
        self.sessions.iter().find(|s| s.id == id)
    }
    pub fn profile_of(&self, tab_id: &str) -> Option<String> {
        let t = self.tab(tab_id)?;
        self.session(&t.session_id).map(|s| s.profile.clone())
    }
    pub fn live_count(&self) -> u32 {
        self.tabs.iter().filter(|t| t.state.is_live()).count() as u32
    }
    fn best_tab_in(&self, ws: &str) -> Option<String> {
        self.tabs
            .iter()
            .filter(|t| t.workspace_id == ws)
            .max_by_key(|t| t.last_active_at)
            .map(|t| t.id.clone())
    }

    // ---------- sessions ----------

    fn add_session(
        &mut self,
        name: String,
        color: Option<String>,
        temporary: bool,
        now: i64,
    ) -> String {
        let id = new_id();
        self.sessions.push(Session {
            profile: format!("s-{id}"),
            id: id.clone(),
            name,
            color,
            temporary,
            created_at: now,
            last_used_at: now,
            user_agent: None,
            proxy: None,
            shields: None,
            dns_server: None,
            home: None,
            space: None,
            site: None,
        });
        self.dirty = true;
        id
    }

    /// An isolated tab belongs to one website and is called after it: the first one it opens. "x.com 2" is a second account
    /// there. What the user named keeps its name.
    fn note_site(&mut self, sid: &str, url: &str) -> bool {
        // A search is on the way to the website, not the website.
        let search = self.settings.search_url.split(['?', '%', '{']).next();
        if search.is_some_and(|s| !s.is_empty() && url.starts_with(s)) {
            return false;
        }
        if host_of(url).is_none() {
            return false;
        }
        // With its port: two servers on localhost are two websites.
        let host = url.split("://").nth(1).unwrap_or("").split(['/', '?', '#']);
        let host = host
            .take(1)
            .filter_map(|h| h.rsplit('@').next())
            .collect::<String>();
        let host = host.to_ascii_lowercase();
        let site = host.strip_prefix("www.").unwrap_or(&host).to_string();
        let isolated = self
            .session(sid)
            .is_some_and(|s| s.site.is_none() && s.may_be_main())
            && self.main_session().is_some_and(|m| m.id != sid);
        if !isolated {
            return false;
        }
        let name = self.free_name(&site);
        if let Some(s) = self.sessions.iter_mut().find(|s| s.id == sid) {
            if auto_named(&s.name) {
                s.name = name;
            }
            s.site = Some(site);
            self.dirty = true;
        }
        true
    }

    /// `base`, or `base 2` and so on: no two sessions look the same.
    fn free_name(&self, base: &str) -> String {
        (1..)
            .map(|n| match n {
                1 => base.to_string(),
                n => format!("{base} {n}"),
            })
            .find(|n| !self.sessions.iter().any(|s| s.name == *n))
            .unwrap_or_default()
    }

    /// Older versions numbered every session, the main one too. One whose website is not known keeps its number: it may
    /// hold sign-ins.
    fn name_old_sessions(&mut self) {
        let main = self.main_session().map(|s| s.id.clone());
        if let Some(s) = self
            .sessions
            .iter_mut()
            .find(|s| Some(&s.id) == main.as_ref())
            && auto_named(&s.name)
        {
            s.name = MAIN.into();
            self.dirty = true;
        }
        let tabs = self.tabs.iter().map(|t| (&t.session_id, &t.url));
        let closed = self.recently_closed.iter().map(|c| (&c.session_id, &c.url));
        let seen: Vec<(String, String)> = tabs
            .chain(closed)
            .map(|(s, u)| (s.clone(), u.clone()))
            .collect();
        for (sid, url) in seen {
            self.note_site(&sid, &url);
        }
    }

    /// Isolated tabs that were opened and closed again without any website leave nothing behind.
    /// `closed`: the sessions of the tabs that were closed just now. Any other one is the user's to delete.
    fn drop_unused(&mut self, closed: &[String]) {
        let main = self.main_session().map(|s| s.id.clone());
        let unused = |s: &&Session| {
            closed.contains(&s.id)
                && s.may_be_main()
                && Some(&s.id) != main.as_ref()
                && s.site.is_none()
                && s.name.starts_with(ISOLATED)
                && auto_named(&s.name)
                && (&s.proxy, &s.user_agent) == (&None, &None)
                && !self.tabs.iter().any(|t| t.session_id == s.id)
                && !self.recently_closed.iter().any(|c| c.session_id == s.id)
                && !self
                    .sessions
                    .iter()
                    .any(|x| x.home.as_deref() == Some(&s.id))
        };
        let ids: Vec<String> = self
            .sessions
            .iter()
            .filter(unused)
            .map(|s| s.id.clone())
            .collect();
        for id in ids {
            self.remove_session(&id);
        }
    }

    pub fn create_session(
        &mut self,
        name: &str,
        color: Option<String>,
        temporary: bool,
        now: i64,
    ) -> R<String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("Session name is empty".into());
        }
        // The first one would be the main session, where every normal tab opens.
        if !temporary && self.main_session().is_none() {
            self.add_main(now);
        }
        Ok(self.add_session(name.to_string(), color, temporary, now))
    }

    pub fn update_session(
        &mut self,
        id: &str,
        name: Option<String>,
        color: Option<String>,
        user_agent: Option<Option<String>>,
        proxy: Option<Option<String>>,
    ) -> R<()> {
        // Validate everything first so a bad value changes nothing.
        let ua = user_agent
            .map(|u| {
                u.filter(|u| !u.trim().is_empty())
                    .map(|u| valid_ua(&u))
                    .transpose()
            })
            .transpose()?;
        let px = proxy
            .map(|p| {
                p.filter(|p| !p.trim().is_empty())
                    .map(|p| valid_proxy(&p))
                    .transpose()
            })
            .transpose()?;
        let fixed = self.owner_profile(id).is_some_and(Session::ua_fixed);
        let s = self
            .sessions
            .iter_mut()
            .find(|s| s.id == id)
            .ok_or("Unknown session")?;
        if ua.is_some() && fixed {
            return Err("The user agent of this profile was fixed when it was made".into());
        }
        if let Some(n) = name {
            if n.trim().is_empty() {
                return Err("Session name is empty".into());
            }
            s.name = n.trim().to_string();
        }
        if color.is_some() {
            s.color = color;
        }
        // Sessions made from this one for a DNS server follow it: a tab must not lose its proxy there.
        for s in self
            .sessions
            .iter_mut()
            .filter(|s| s.id == id || s.home.as_deref() == Some(id))
        {
            if let Some(u) = &ua {
                s.user_agent = u.clone();
            }
            if let Some(p) = &px {
                s.proxy = p.clone();
            }
        }
        self.dirty = true;
        Ok(())
    }

    /// The main session is the first one, so it goes before any other.
    fn add_main(&mut self, now: i64) -> String {
        let id = self.add_session(MAIN.into(), None, false, now);
        if let Some(s) = self.sessions.pop() {
            self.sessions.insert(0, s);
        }
        id
    }

    fn remove_session(&mut self, id: &str) {
        if let Some(i) = self.sessions.iter().position(|s| s.id == id) {
            let main = self.main_session().is_some_and(|m| m.id == id);
            let s = self.sessions.remove(i);
            self.deleted_profiles.push(s.profile);
            // An isolated session never becomes the one that new tabs open in.
            if main && self.main_session().is_some() {
                self.add_main(s.last_used_at);
            }
            self.recently_closed.retain(|c| c.session_id != id);
            self.dirty = true;
        }
    }

    /// Closes dependent tabs (not added to recently closed), removes the session, queues profile deletion.
    pub fn delete_session(&mut self, id: &str, now: i64) -> R<()> {
        let space = self
            .session(id)
            .ok_or("Unknown session")?
            .space
            .as_ref()
            .map(|p| p.workspace_id.clone());
        let ids: Vec<String> = self
            .tabs
            .iter()
            .filter(|t| t.session_id == id)
            .map(|t| t.id.clone())
            .collect();
        self.close_inner(&ids, false, now);
        self.remove_session(id);
        // What was made from it for a DNS server goes with a profile: it holds the same sign-ins.
        let made = |s: &&Session| space.is_some() && s.home.as_deref() == Some(id);
        let made: Vec<_> = self
            .sessions
            .iter()
            .filter(made)
            .map(|s| s.id.clone())
            .collect();
        for x in made {
            self.delete_session(&x, now)?;
        }
        if let Some(ws) = space {
            self.drop_workspace(&ws, now)?;
        }
        Ok(())
    }

    fn resolve_session(
        &mut self,
        mode: Option<SessionMode>,
        session_id: Option<&str>,
        now: i64,
    ) -> R<String> {
        if mode == Some(SessionMode::Main) {
            return Ok(match self.main_session() {
                Some(s) => s.id.clone(),
                None => self.add_main(now),
            });
        }
        // Where a profile lives, every new tab is that profile's: no other session gets in by accident.
        if let Some(p) = self.space_owner(&self.active_workspace_id) {
            match mode {
                Some(SessionMode::Temporary) if p.secret().is_some() => {
                    return Err("The secret profile already keeps no history".into());
                }
                Some(SessionMode::Temporary | SessionMode::Existing) => {}
                _ => return Ok(p.id.clone()),
            }
        }
        // Product rule: every new tab is a main one (OD-001, OD-039). A tab is isolated only when the user asks for it, and
        // only with the switch for it (OD-035). An isolated or a private tab in front changes nothing.
        let accounts = self.settings.effective().isolated_accounts;
        let mode = mode.filter(|m| accounts || *m != SessionMode::Isolated);
        let mode = match (mode, session_id) {
            (None | Some(SessionMode::Shared), Some(_)) => SessionMode::Existing,
            (m, _) => m.unwrap_or(SessionMode::Shared),
        };
        match mode {
            SessionMode::Existing => {
                let id = session_id.ok_or("session_id required for existing mode")?;
                self.session(id)
                    .map(|s| s.id.clone())
                    .ok_or_else(|| "Unknown session".to_string())
            }
            SessionMode::Main | SessionMode::Shared => match self.main_session() {
                Some(s) => Ok(s.id.clone()),
                None => Ok(self.add_main(now)),
            },
            SessionMode::Isolated => {
                if self.main_session().is_none() {
                    self.add_main(now);
                }
                Ok(self.add_isolated_session(now))
            }
            SessionMode::Temporary => {
                let n = self.sessions.iter().filter(|s| s.temporary).count() + 1;
                Ok(self.add_session(format!("Temporary {n}"), None, true, now))
            }
        }
    }

    /// The first session of the main tabs: the one a Flux without Developer Mode has.
    pub fn main_session(&self) -> Option<&Session> {
        self.sessions.iter().find(|s| s.may_be_main())
    }

    /// The session of the tab in front, for an agent that asks for it by "shared".
    pub fn front_session(&self) -> Option<String> {
        let id = self.tab(self.active_tab_id.as_deref()?)?.session_id.clone();
        // Another DNS server is for the tabs it was chosen for, not for the next new one.
        let id = self.home_of(&id).unwrap_or(id);
        // Nor is the profile of a tab that was brought here.
        let accounts = self.settings.effective().isolated_accounts;
        self.session(&id)
            .is_some_and(|s| s.space.is_none() && (accounts || !s.temporary))
            .then_some(id)
    }

    /// One isolated tab, in the first colour that no other session has. Its website gives it its name (`note_site`).
    fn add_isolated_session(&mut self, now: i64) -> String {
        let taken = |c: &str| self.sessions.iter().any(|s| s.color.as_deref() == Some(c));
        let color = SESSION_COLOURS
            .into_iter()
            .find(|c| !taken(c))
            .unwrap_or(SESSION_COLOURS[self.sessions.len() % SESSION_COLOURS.len()]);
        self.add_session(self.free_name(ISOLATED), Some(color.into()), false, now)
    }

    /// The session the tabs of `id` came from, when `id` was made for a DNS server of their own.
    fn home_of(&self, id: &str) -> Option<String> {
        let home = self.session(id)?.home.clone()?;
        self.session(&home)
            .or_else(|| {
                self.sessions
                    .iter()
                    .find(|s| !s.temporary && s.home.is_none() && s.space.is_none())
            })
            .map(|s| s.id.clone())
    }

    /// The session as the user knows it: one made for a DNS server counts as the one it came from.
    pub fn account(&self, id: &str) -> String {
        self.home_of(id).unwrap_or_else(|| id.to_string())
    }

    /// Give a tab a DNS server of its own, or None for the normal one. A server belongs to a whole browser
    /// environment, so the tab moves to a session made for it and its cookies start empty; tabs with the same
    /// server and the same origin share that session. A private tab keeps its session, which is its own anyway.
    /// Returns the environment change of a session that kept its tabs: (session, what it was).
    pub fn set_tab_dns(
        &mut self,
        id: &str,
        server: Option<&str>,
        now: i64,
    ) -> R<Option<(String, Session)>> {
        if server.is_some_and(|s| !crate::dns::valid_server(s)) {
            return Err("the DNS server must be an https:// address (DNS over HTTPS)".into());
        }
        let sid = self.tab(id).ok_or("unknown tab")?.session_id.clone();
        let cur = self.session(&sid).ok_or("Unknown session")?.clone();
        if cur.dns_server.as_deref() == server {
            return Ok(None);
        }
        // It would move the tab to a session without the lock.
        if cur.secret().is_some() {
            return Err("Tabs of the secret profile use the DNS server of all tabs".into());
        }
        self.dirty = true;
        if cur.temporary {
            if let Some(s) = self.sessions.iter_mut().find(|s| s.id == sid) {
                s.dns_server = server.map(String::from);
            }
            return Ok(Some((sid, cur)));
        }
        let home = self.home_of(&sid).unwrap_or(sid);
        let proxy = self.session(&home).and_then(|s| s.proxy.clone());
        let to = match server {
            None => home,
            Some(srv) => {
                let has = self
                    .sessions
                    .iter()
                    .find(|s| {
                        s.home.as_ref() == Some(&home)
                            && s.dns_server.as_deref() == Some(srv)
                            && s.proxy == proxy
                    })
                    .map(|s| s.id.clone());
                match has {
                    Some(s) => s,
                    None => {
                        let host = srv.trim_start_matches("https://");
                        let host = host.split(['/', '?', '{']).next().unwrap_or(host);
                        let color = self
                            .session(&home)
                            .and_then(|s| s.color.clone())
                            .or_else(|| Some(SESSION_COLOURS[5 % SESSION_COLOURS.len()].into()));
                        let new = self.add_session(format!("DNS: {host}"), color, false, now);
                        let from = self.session(&home).cloned();
                        if let (Some(s), Some(h)) =
                            (self.sessions.iter_mut().find(|s| s.id == new), from)
                        {
                            (s.proxy, s.user_agent, s.shields) = (h.proxy, h.user_agent, h.shields);
                            s.dns_server = Some(srv.into());
                            s.home = Some(home);
                        }
                        new
                    }
                }
            }
        };
        if let Some(t) = self.tabs.iter_mut().find(|t| t.id == id) {
            t.session_id = to;
            t.thumb = None;
        }
        Ok(None)
    }

    /// Temporary sessions with no tabs left are deleted (profile queued for deletion).
    fn gc_temporary(&mut self) {
        let dead: Vec<String> = self
            .sessions
            .iter()
            .filter(|s| s.temporary && !self.tabs.iter().any(|t| t.session_id == s.id))
            .map(|s| s.id.clone())
            .collect();
        for id in dead {
            self.remove_session(&id);
        }
    }

    // ---------- tabs ----------

    /// A link from `from` in a private tab. It keeps that session's proxy, user agent and shields, so a page
    /// cannot get a request sent around the proxy.
    pub fn open_private(&mut self, from: &str, url: &str, now: i64) -> R<String> {
        if self.tab(from).is_some_and(|t| self.is_secret_tab(t)) {
            return Err("The secret profile already keeps no history".into());
        }
        let src = self
            .tab(from)
            .and_then(|t| self.session(&t.session_id))
            .map(|s| {
                (
                    s.proxy.clone(),
                    s.user_agent.clone(),
                    s.shields,
                    s.dns_server.clone(),
                )
            })
            .ok_or("no such tab")?;
        let id = self.new_tab(Some(url), Some(SessionMode::Temporary), None, None, now)?;
        let sid = self.tab(&id).map(|t| t.session_id.clone());
        if let Some(s) = self
            .sessions
            .iter_mut()
            .find(|s| Some(&s.id) == sid.as_ref())
        {
            (s.proxy, s.user_agent, s.shields, s.dns_server) = src;
        }
        Ok(id)
    }

    pub fn new_tab(
        &mut self,
        url: Option<&str>,
        mode: Option<SessionMode>,
        session_id: Option<&str>,
        group_id: Option<&str>,
        now: i64,
    ) -> R<String> {
        let id = self.add_tab(url, mode, session_id, group_id, now)?;
        self.activate(&id, now);
        Ok(id)
    }

    /// A link or popup of `from`: beside it, in its session and its workspace. A tab the user cannot see now
    /// (in another profile) never pulls them there: what it opens waits behind it.
    pub fn open_linked(&mut self, from: &str, url: &str, background: bool, now: i64) -> R<String> {
        let t = self.tab(from).ok_or("Unknown tab")?;
        let (sid, ws, group) = (
            t.session_id.clone(),
            t.workspace_id.clone(),
            t.group_id.clone(),
        );
        if self.tab_locked(from) {
            return Err(LOCKED.into());
        }
        let id = self.add_tab(
            Some(url),
            Some(SessionMode::Existing),
            Some(&sid),
            group.as_deref(),
            now,
        )?;
        let here = ws == self.active_workspace_id;
        if let Some(t) = self.tab_mut(&id) {
            t.workspace_id = ws;
            t.group_id = group;
        }
        self.put_beside(from, &id);
        if background || !here {
            self.wake(std::slice::from_ref(&id));
        } else {
            self.activate(&id, now);
        }
        Ok(id)
    }

    /// The new tab `id` stands right after `from`, or after those that `from` opened just before: three links opened behind
    /// a page stand in the order they were clicked. Never inside a split, among pinned tabs or in a group it is not in.
    fn put_beside(&mut self, from: &str, id: &str) {
        let Some(i) = self.tabs.iter().position(|t| t.id == id) else {
            return;
        };
        let new = self.tabs.remove(i);
        let near = |t: &Tab| t.workspace_id == new.workspace_id && t.pinned == new.pinned;
        let last = self.linked.take().filter(|(f, l)| {
            let same = |t: &Tab| near(t) && t.group_id == new.group_id;
            f == from && self.tab(l).is_some_and(same)
        });
        let anchor = last.map_or(from.to_string(), |(_, l)| l);
        let at = match self.tab(&anchor) {
            // After a pinned tab comes the first place that is not pinned.
            Some(a) if a.pinned => {
                let own = |t: &Tab| near(t) && new.group_id.is_some() && t.group_id == new.group_id;
                let first = self.tabs.iter().position(own);
                first.or_else(|| self.tabs.iter().position(near))
            }
            Some(a) => {
                let group = a
                    .group_id
                    .clone()
                    .filter(|g| new.group_id.as_ref() != Some(g));
                let split = self.with_split(std::slice::from_ref(&anchor));
                let beside =
                    |t: &Tab| split.contains(&t.id) || (group.is_some() && t.group_id == group);
                self.tabs.iter().rposition(beside).map(|i| i + 1)
            }
            None => None,
        };
        self.tabs.insert(at.unwrap_or(self.tabs.len()), new);
        self.linked = Some((from.to_string(), id.to_string()));
    }

    /// The session, if it is an isolated one.
    pub fn isolated(&self, session: &str) -> Option<&Session> {
        let main = self.main_session()?.id.as_str();
        self.session(session)
            .filter(|s| s.may_be_main() && s.id != main)
    }

    /// The session, if extensions start there only when they are needed: an isolated one, or a profile.
    pub fn apart(&self, session: &str) -> Option<&Session> {
        let main = self.main_session()?.id.as_str();
        self.session(session)
            .filter(|s| !s.temporary && s.home.is_none() && s.id != main)
    }

    /// A link of an isolated tab in the main session, behind it. Only its address goes there.
    pub fn open_in_main(&mut self, from: &str, url: &str, now: i64) -> R<String> {
        let t = self.tab(from).ok_or("Unknown tab")?;
        if self.isolated(&t.session_id).is_none() {
            return Err("This is not an isolated tab".into());
        }
        let id = self.open_behind(Some(url), Some(SessionMode::Main), None, None, now)?;
        if self.tab(from).map(|t| &t.workspace_id) == self.tab(&id).map(|t| &t.workspace_id) {
            self.put_beside(from, &id);
        }
        Ok(id)
    }

    /// `new` was opened by a link of the isolated tab `from`: both stand in a group with the name of their session.
    /// Tabs of it that the user already arranged in another way stay as they are.
    pub fn group_linked(&mut self, from: &str, new: &str) {
        let here = self.active_workspace_id.clone();
        let Some(f) = self
            .tab(from)
            .filter(|t| t.group_id.is_none() && !t.pinned && t.workspace_id == here)
        else {
            return;
        };
        let Some(s) = self.isolated(&f.session_id).filter(|s| s.site.is_some()) else {
            return;
        };
        let (name, color) = (s.name.clone(), s.color.clone());
        let both = [from.to_string(), new.to_string()];
        let other = |t: &Tab| t.session_id == f.session_id && !both.contains(&t.id);
        if !self.tabs.iter().any(other) {
            self.create_group(&name, color.as_deref().unwrap_or("#5b8def"), &both);
        }
    }

    /// A new tab that loads behind the current one.
    pub fn open_behind(
        &mut self,
        url: Option<&str>,
        mode: Option<SessionMode>,
        session_id: Option<&str>,
        group_id: Option<&str>,
        now: i64,
    ) -> R<String> {
        let id = self.add_tab(url, mode, session_id, group_id, now)?;
        self.wake(std::slice::from_ref(&id));
        Ok(id)
    }

    /// A tab of an agent that the user does not see. Whatever is in front of the user plays no part in it.
    pub fn open_hidden(
        &mut self,
        url: Option<&str>,
        mode: Option<SessionMode>,
        session_id: Option<&str>,
        now: i64,
    ) -> R<String> {
        let mode = match mode {
            Some(SessionMode::Shared) => Some(SessionMode::Main),
            m => m,
        };
        let main = self.main_space();
        let here = std::mem::replace(&mut self.active_workspace_id, main);
        let front = self.active_tab_id.take();
        let id = self.add_tab(url, mode, session_id, None, now);
        (self.active_workspace_id, self.active_tab_id) = (here, front);
        let id = id?;
        if let Some(t) = self.tab_mut(&id) {
            t.workspace_id = AGENT_SPACE.into();
        }
        self.wake(std::slice::from_ref(&id));
        Ok(id)
    }

    /// Put a tab from out of sight at the end of workspace `ws`.
    pub fn unhide(&mut self, id: &str, ws: &str) -> bool {
        let Some(t) = self.tab_mut(id).filter(|t| t.workspace_id == AGENT_SPACE) else {
            return false;
        };
        t.workspace_id = ws.into();
        self.dirty = true;
        true
    }

    fn add_tab(
        &mut self,
        url: Option<&str>,
        mode: Option<SessionMode>,
        session_id: Option<&str>,
        group_id: Option<&str>,
        now: i64,
    ) -> R<String> {
        let url = match url.map(str::trim).filter(|u| !u.is_empty()) {
            Some(u) => upgrade_https(
                normalize_url(u, &self.settings.search_url)?,
                self.settings.https_upgrade,
            ),
            None => BLANK.to_string(),
        };
        let session_id = self.resolve_session(mode, session_id, now)?;
        let group_id = group_id
            .filter(|g| {
                self.groups
                    .iter()
                    .any(|x| x.id == *g && x.workspace_id == self.active_workspace_id)
            })
            .map(String::from);
        let title = own_page(&url).unwrap_or_default();
        Ok(self.insert_tab(url, title.into(), session_id, group_id, None, now))
    }

    fn insert_tab(
        &mut self,
        url: String,
        title: String,
        session_id: String,
        group_id: Option<String>,
        after: Option<&str>,
        now: i64,
    ) -> String {
        let id = new_id();
        let workspace_id = self.space_for(&session_id);
        let group_id = group_id.filter(|_| workspace_id == self.active_workspace_id);
        let favicon = self.known_icon(&session_id, &url);
        let tab = Tab {
            id: id.clone(),
            workspace_id,
            group_id: group_id.clone(),
            session_id,
            title: if title.is_empty() {
                "New tab".into()
            } else {
                title
            },
            url,
            custom_title: None,
            favicon,
            state: TabState::Unloaded,
            pinned: false,
            icon_only: false,
            icon_background: None,
            picture: None,
            can_go_back: false,
            can_go_forward: false,
            net_capture: false,
            user_agent: None,
            net_held: None,
            zoom: None,
            net_conditions_active: false,
            net_conditions: None,
            shield_blocked: 0,
            emulation: None,
            keep_awake: false,
            sleep_after: None,
            thumb: None,
            audible: false,
            muted: false,
            news: false,
            error: None,
            locked: false,
            last_active_at: now,
        };
        let pos = after
            .and_then(|a| self.tabs.iter().position(|t| t.id == a).map(|i| i + 1))
            .or_else(|| {
                group_id.as_ref().and_then(|g| {
                    self.tabs
                        .iter()
                        .rposition(|t| t.group_id.as_ref() == Some(g))
                        .map(|i| i + 1)
                })
            })
            .unwrap_or(self.tabs.len());
        self.tabs.insert(pos, tab);
        self.dirty = true;
        id
    }

    pub fn activate(&mut self, id: &str, now: i64) -> bool {
        let Some(t) = self.tab(id) else { return false };
        let ws = t.workspace_id.clone();
        // Nothing an agent does brings a tab from out of sight to the front; the user can (`unhide`).
        if ws == AGENT_SPACE {
            return false;
        }
        let sid = t.session_id.clone();
        let locked = self.tab_locked(id);
        // A locked tab in the main space can be in front and shows the lock; the space behind the lock cannot.
        if locked && self.space_owner(&ws).is_some_and(Session::locked) {
            return false;
        }
        if let Some(prev) = self.active_tab_id.clone()
            && prev != id
            && let Some(p) = self.tab_mut(&prev)
        {
            // Idle time counts from when the tab was left, not from when it was opened;
            // otherwise a long-used tab is suspended right after switching away.
            p.last_active_at = now;
            // One that still loads stays so until its page says that it is done.
            if p.state == TabState::Active {
                p.state = TabState::Background;
            }
        }
        if self.active_tab_id.as_deref() != Some(id) {
            self.linked = None;
        }
        let t = self.tab_mut(id).unwrap();
        t.last_active_at = now;
        t.news = t.news && locked;
        t.state = match t.state {
            // Drawn by the chrome: there is nothing to load, so it is ready at once.
            _ if is_chrome_page(&t.url) => TabState::Active,
            s if locked => s,
            TabState::Unloaded | TabState::Suspended | TabState::Idle | TabState::Crashed => {
                t.thumb = None;
                TabState::Loading
            }
            TabState::Loading => TabState::Loading,
            _ => TabState::Active,
        };
        self.active_workspace_id = ws;
        self.active_tab_id = Some(id.to_string());
        if let Some(s) = self.sessions.iter_mut().find(|s| s.id == sid) {
            s.last_used_at = now;
        }
        self.dirty = true;
        true
    }

    /// The page of this tab in another session, in the same place. It becomes a new tab with a new id: everything Flux
    /// knows about a tab hangs on its id, so nothing of the old session can come along. Returns the id it has now.
    pub fn convert_tab(
        &mut self,
        id: &str,
        mode: SessionMode,
        session_id: Option<&str>,
        now: i64,
    ) -> R<String> {
        let t = self.tab(id).ok_or("Unknown tab")?.clone();
        if self.tab_locked(id) {
            return Err(LOCKED.into());
        }
        // Pages of extensions and of Flux belong to where they are.
        let web = t.url.starts_with("https://") || t.url.starts_with("http://");
        if t.workspace_id == AGENT_SPACE || !(web || t.url == BLANK) {
            return Err("Only websites can move to another session".into());
        }
        // Its address would be remembered outside the lock. Tabs may go in, not out.
        let secret = self.secret().map(|s| s.id.as_str());
        if self.is_secret_tab(&t) && (mode != SessionMode::Existing || session_id != secret) {
            return Err("Tabs of the secret profile stay in it".into());
        }
        let accounts = self.settings.effective().isolated_accounts;
        let from = self.session(&t.session_id).cloned();
        let sid = match mode {
            SessionMode::Main => match self.main_session() {
                Some(s) => s.id.clone(),
                None => self.add_main(now),
            },
            SessionMode::Temporary if from.as_ref().is_some_and(|s| s.temporary) => {
                t.session_id.clone()
            }
            SessionMode::Temporary => {
                let n = self.sessions.iter().filter(|s| s.temporary).count() + 1;
                let sid = self.add_session(format!("Temporary {n}"), None, true, now);
                let made = self.sessions.iter_mut().find(|s| s.id == sid);
                if let (Some(s), Some(f)) = (made, from.clone()) {
                    // As in `open_private`: the page is not asked for around its proxy.
                    (s.proxy, s.user_agent) = (f.proxy, f.user_agent);
                    (s.shields, s.dns_server) = (f.shields, f.dns_server);
                }
                sid
            }
            SessionMode::Isolated if accounts => {
                if self.main_session().is_none() {
                    self.add_main(now);
                }
                let sid = self.add_isolated_session(now);
                self.note_site(&sid, &t.url);
                let made = self.sessions.iter_mut().find(|s| s.id == sid);
                if let (Some(s), Some(f)) = (made, &from) {
                    s.proxy.clone_from(&f.proxy);
                    s.user_agent.clone_from(&f.user_agent);
                    s.shields = f.shields;
                }
                sid
            }
            SessionMode::Existing => {
                let main = self.main_session().map(|s| s.id.as_str());
                let s = session_id
                    .and_then(|s| self.session(s))
                    .ok_or("Unknown session")?;
                if s.locked() {
                    return Err(LOCKED.into());
                }
                let isolated = s.may_be_main() && Some(s.id.as_str()) != main;
                if s.temporary || s.home.is_some() || (isolated && !accounts) {
                    return Err("A tab cannot move to this session".into());
                }
                s.id.clone()
            }
            _ => return Err("Isolated tabs are off".into()),
        };
        if sid == t.session_id {
            return Ok(t.id);
        }
        let own = self.session(&sid).and_then(|s| s.space.as_ref());
        let ws = match own.map(|p| p.workspace_id.clone()) {
            Some(ws) => ws,
            // A private tab may stand among the tabs of a profile, others are of no profile.
            None if mode != SessionMode::Temporary
                && self.space_owner(&t.workspace_id).is_some() =>
            {
                self.main_space()
            }
            None => t.workspace_id.clone(),
        };
        let front = self.active_tab_id.as_deref() == Some(id);
        // What a private page called itself is not written down because the address is.
        let private = |s: Option<&Session>| s.is_none_or(Session::discreet);
        let title = match private(from.as_ref()) && !private(self.session(&sid)) {
            true => host_of(&t.url).unwrap_or_default(),
            false => t.title,
        };
        let new = self.insert_tab(t.url, title, sid, None, Some(id), now);
        if ws == t.workspace_id {
            self.splits.iter_mut().for_each(|s| s.rename(id, &new));
        }
        if let Some(n) = self.tab_mut(&new) {
            n.group_id = t.group_id.filter(|_| ws == t.workspace_id);
            n.workspace_id = ws;
            n.custom_title = t.custom_title;
            n.pinned = t.pinned;
            n.icon_only = t.icon_only;
            n.icon_background = t.icon_background;
            n.emulation = t.emulation;
            n.muted = t.muted;
            n.keep_awake = t.keep_awake;
            n.sleep_after = t.sleep_after;
            // "Show" was said of the tab it was; a private one is discreet until asked again.
            n.picture = t.picture.filter(|p| *p != TabPicture::Show);
        }
        // The DNS server was chosen for this tab: its page is not looked up at another one.
        if mode == SessionMode::Isolated
            && let Some(dns) = from.and_then(|f| f.dns_server)
        {
            self.set_tab_dns(&new, Some(&dns), now)?;
        }
        if front {
            self.activate(&new, now);
        }
        self.close_inner(&[t.id], false, now);
        self.gc_temporary();
        Ok(new)
    }

    /// Closes tabs; returns ids actually closed.
    pub fn close_tabs(&mut self, ids: &[String], now: i64) -> Vec<String> {
        let closed = self.close_inner(ids, true, now);
        self.gc_temporary();
        closed
    }

    fn close_inner(&mut self, ids: &[String], remember: bool, now: i64) -> Vec<String> {
        let (mut closed, mut sids) = (vec![], vec![]);
        let was_active = self.active_tab_id.clone();
        let active_pos = was_active
            .as_ref()
            .and_then(|a| self.tabs.iter().position(|t| t.id == *a));
        for id in ids {
            if let Some(i) = self.tabs.iter().position(|t| t.id == *id) {
                let t = self.tabs.remove(i);
                let secret = self.is_secret_tab(&t);
                let hidden = t.workspace_id == AGENT_SPACE;
                sids.push(t.session_id.clone());
                if remember && !secret && !hidden && !t.url.starts_with(BLANK) && !t.url.is_empty()
                {
                    self.recently_closed.insert(
                        0,
                        Closed {
                            url: t.url,
                            title: t.title,
                            session_id: t.session_id,
                            picture: t.picture,
                        },
                    );
                    self.recently_closed.truncate(MAX_CLOSED);
                }
                closed.push(t.id);
            }
        }
        if closed.is_empty() {
            return closed;
        }
        if was_active.as_ref().is_some_and(|a| closed.contains(a)) {
            // Prefer the tab now at the old position (next), else the previous, within the workspace.
            let ws = self.active_workspace_id.clone();
            let in_ws: Vec<usize> = self
                .tabs
                .iter()
                .enumerate()
                .filter(|(_, t)| t.workspace_id == ws)
                .map(|(i, _)| i)
                .collect();
            let p = active_pos.unwrap_or(0);
            // Beside it was another tile: that one stays in view.
            let beside = was_active
                .as_deref()
                .and_then(|a| self.split_of(a))
                .and_then(|s| s.tabs().into_iter().find(|t| self.tab(t).is_some()));
            let next = in_ws
                .iter()
                .find(|&&i| i >= p.min(self.tabs.len()))
                .or(in_ws.last())
                .map(|&i| self.tabs[i].id.as_str());
            let next = beside.or(next).map(String::from);
            self.active_tab_id = None;
            if let Some(n) = next {
                self.activate(&n, now);
            }
        }
        self.drop_unused(&sids);
        self.dirty = true;
        closed
    }

    pub fn reopen_closed(&mut self, now: i64) -> R<String> {
        if self.recently_closed.is_empty() {
            return Err("Nothing to reopen".into());
        }
        let c = self.recently_closed.remove(0);
        let sid = if self.session(&c.session_id).is_some() {
            c.session_id
        } else {
            // Its own is gone: a main tab, as any other new one.
            self.resolve_session(Some(SessionMode::Main), None, now)?
        };
        let space = self.session(&sid).and_then(|s| s.space.as_ref());
        let space = space.map(|p| p.workspace_id.clone());
        let id = self.insert_tab(c.url, c.title, sid, None, None, now);
        if let Some(t) = self.tab_mut(&id) {
            t.picture = c.picture;
            if let Some(ws) = space {
                t.workspace_id = ws; // back among the tabs of its profile
            }
        }
        self.activate(&id, now);
        Ok(id)
    }

    /// Duplicates (config only, lazily loaded); returns new ids.
    pub fn duplicate_tabs(&mut self, ids: &[String], now: i64) -> Vec<String> {
        let mut out = vec![];
        for id in ids {
            if let Some(t) = self.tab(id).cloned() {
                let n = self.insert_tab(t.url, t.title, t.session_id, t.group_id, Some(id), now);
                if let Some(nt) = self.tab_mut(&n) {
                    nt.workspace_id = t.workspace_id;
                    nt.custom_title = t.custom_title;
                    nt.pinned = false;
                    nt.icon_only = t.icon_only;
                    nt.icon_background = t.icon_background;
                    nt.picture = t.picture;
                    nt.emulation = t.emulation;
                }
                out.push(n);
            }
        }
        out
    }

    /// Normalizes and stores the URL. Returns the url to load.
    pub fn navigate(&mut self, id: &str, input: &str, now: i64) -> R<String> {
        // Typed http:// addresses go to https:// (no silent fallback). Links and redirects are not rewritten.
        let url = upgrade_https(
            normalize_url(input, &self.settings.search_url)?,
            self.settings.https_upgrade,
        );
        let icon = self.next_icon(id, &url);
        let t = self.tab_mut(id).ok_or("Unknown tab")?;
        t.url = url.clone();
        t.favicon = icon;
        if is_chrome_page(&url) {
            t.title = own_page(&url).unwrap_or("New tab").into();
            t.favicon = None;
        }
        self.dirty = true;
        if self.tab(id).is_some_and(|t| !t.state.is_live()) {
            self.activate_if_current(id, now);
        }
        Ok(url)
    }

    fn activate_if_current(&mut self, id: &str, now: i64) {
        if self.active_tab_id.as_deref() == Some(id) {
            self.activate(id, now);
        } else {
            self.wake(&[id.to_string()]);
        }
    }

    /// Per-tab device emulation (None = off). False if the tab is unknown.
    pub fn set_emulation(&mut self, id: &str, e: Option<Emulation>) -> bool {
        let Some(t) = self.tab_mut(id) else {
            return false;
        };
        t.emulation = e;
        self.dirty = true;
        true
    }

    /// A tab of an imported session: stays `Unloaded` (no view, no navigation) until the user activates it.
    /// `url` must already be an http(s) address; `about:blank` makes a carrier tab for CDP calls.
    pub fn restore_tab(&mut self, url: &str, session_id: &str, now: i64) -> String {
        self.insert_tab(
            url.into(),
            String::new(),
            session_id.into(),
            None,
            None,
            now,
        )
    }

    pub fn pin_tabs(&mut self, ids: &[String], pinned: bool) {
        let ids = self.with_split(ids);
        for t in self.tabs.iter_mut().filter(|t| ids.contains(&t.id)) {
            t.pinned = pinned;
        }
        self.dirty = true;
    }

    pub fn icon_tabs(&mut self, ids: &[String], icon_only: bool) {
        for t in self.tabs.iter_mut().filter(|t| ids.contains(&t.id)) {
            t.icon_only = icon_only;
        }
        self.dirty = true;
    }

    pub fn icon_background(&mut self, ids: &[String], color: Option<&str>) -> R<()> {
        if color.is_some_and(|c| !crate::model::valid_color(c)) {
            return Err("invalid color".into());
        }
        for t in self.tabs.iter_mut().filter(|t| ids.contains(&t.id)) {
            t.icon_background = color.map(Into::into);
        }
        self.dirty = true;
        Ok(())
    }

    /// What the picture of this tab may show. A tab whose session is unknown counts as private.
    pub fn picture_of(&self, t: &Tab) -> TabPicture {
        t.picture.unwrap_or_else(|| {
            if self.session(&t.session_id).is_none_or(|s| s.discreet()) {
                self.settings.interface.private_picture
            } else {
                TabPicture::Show
            }
        })
    }

    pub fn set_picture(&mut self, ids: &[String], show: Option<TabPicture>) {
        self.change_pictures(|b| {
            for t in b.tabs.iter_mut().filter(|t| ids.contains(&t.id)) {
                t.picture = show;
            }
        });
        self.dirty = true;
    }

    /// Runs `change`; a tab whose picture may show something else afterwards loses the one it has.
    pub fn change_pictures<T>(&mut self, change: impl FnOnce(&mut Self) -> T) -> T {
        let rules =
            |b: &Self| -> Vec<TabPicture> { b.tabs.iter().map(|t| b.picture_of(t)).collect() };
        let was = rules(self);
        let r = change(self);
        let now = rules(self);
        for (t, _) in self
            .tabs
            .iter_mut()
            .zip(was.iter().zip(&now))
            .filter(|(_, (a, b))| a != b)
        {
            t.thumb = None;
        }
        r
    }

    pub fn rename_tab(&mut self, id: &str, title: Option<String>) {
        if let Some(t) = self.tab_mut(id) {
            t.custom_title = title.filter(|s| !s.trim().is_empty());
            self.dirty = true;
        }
    }

    /// `index` is the final position in the global `tabs` order (after removal and insertion).
    /// `group_id`: None = unchanged, Some(None) = ungroup, Some(Some(g)) = move into g.
    /// A tab of a split takes the others along: they land where it was let go, in the order of their tiles.
    pub fn move_tab(&mut self, id: &str, index: usize, group_id: Option<Option<String>>) -> R<()> {
        let from = self
            .tabs
            .iter()
            .position(|t| t.id == id)
            .ok_or("Unknown tab")?;
        if let Some(Some(g)) = &group_id {
            let ws = &self.tabs[from].workspace_id;
            if !self
                .groups
                .iter()
                .any(|x| x.id == *g && x.workspace_id == *ws)
            {
                return Err("Unknown group".into());
            }
        }
        let block: Vec<String> = match self.split_of(id) {
            Some(s) => s.tabs().into_iter().map(String::from).collect(),
            None => vec![id.into()],
        };
        // Both places are counted among the tabs that stay.
        let stays = |t: &&Tab| !block.contains(&t.id);
        let was = self.tabs[..from].iter().filter(stays).count();
        let rest = self.tabs.iter().filter(|t| t.id != id);
        let mut pos = rest.take(index).filter(stays).count();
        let (mut mine, mut others): (Vec<Tab>, Vec<Tab>) =
            self.tabs.drain(..).partition(|t| block.contains(&t.id));
        mine.sort_by_key(|t| block.iter().position(|b| *b == t.id));
        // Never between the tiles of another split: on to its far end, the way the tab was going.
        let joined = |a: &Tab, b: &Tab| self.splits.iter().any(|s| s.has(&a.id) && s.has(&b.id));
        while pos > 0 && pos < others.len() && joined(&others[pos - 1], &others[pos]) {
            if pos < was {
                pos -= 1;
            } else {
                pos += 1;
            }
        }
        if let Some(g) = group_id {
            mine.iter_mut().for_each(|t| t.group_id.clone_from(&g));
        }
        others.splice(pos..pos, mine);
        self.tabs = others;
        self.dirty = true;
        Ok(())
    }

    // ---------- groups ----------

    pub fn assign_group(&mut self, ids: &[String], group: Option<&str>) -> R<()> {
        if let Some(g) = group {
            let ws = &self.active_workspace_id;
            if !self
                .groups
                .iter()
                .any(|x| x.id == g && x.workspace_id == *ws)
            {
                return Err("Unknown group".into());
            }
        }
        // Group membership never touches the session.
        let ids = self.with_split(ids);
        for t in self.tabs.iter_mut().filter(|t| ids.contains(&t.id)) {
            t.group_id = group.map(String::from);
        }
        if let Some(g) = group {
            self.gather(g);
        }
        self.dirty = true;
        Ok(())
    }

    pub fn create_group(&mut self, name: &str, color: &str, tab_ids: &[String]) -> String {
        let id = new_id();
        let tab_ids = self.with_split(tab_ids);
        self.groups.push(Group {
            id: id.clone(),
            workspace_id: self.active_workspace_id.clone(),
            name: name.trim().to_string(),
            color: color.to_string(),
            collapsed: false,
        });
        for t in self
            .tabs
            .iter_mut()
            .filter(|t| tab_ids.contains(&t.id) && t.workspace_id == self.active_workspace_id)
        {
            t.group_id = Some(id.clone());
        }
        self.gather(&id);
        self.dirty = true;
        id
    }

    /// The tabs of a group stand side by side, where its first one is. Pinned tabs stay among the pinned ones.
    fn gather(&mut self, group: &str) {
        let of = |t: &Tab| !t.pinned && t.group_id.as_deref() == Some(group);
        let Some(at) = self.tabs.iter().position(of) else {
            return;
        };
        let (mine, mut rest): (Vec<Tab>, Vec<Tab>) = self.tabs.drain(..).partition(of);
        rest.splice(at..at, mine);
        self.tabs = rest;
    }

    pub fn update_group(
        &mut self,
        id: &str,
        name: Option<String>,
        color: Option<String>,
        collapsed: Option<bool>,
        index: Option<usize>,
    ) -> R<()> {
        let pos = self
            .groups
            .iter()
            .position(|g| g.id == id)
            .ok_or("Unknown group")?;
        let g = &mut self.groups[pos];
        if let Some(n) = name {
            g.name = n.trim().to_string();
        }
        if let Some(c) = color {
            g.color = c;
        }
        if let Some(c) = collapsed {
            g.collapsed = c;
        }
        if let Some(i) = index {
            let g = self.groups.remove(pos);
            let i = i.min(self.groups.len());
            self.groups.insert(i, g);
        }
        self.dirty = true;
        Ok(())
    }

    /// Never deletes sessions. Returns closed tab ids when `close_tabs`.
    pub fn delete_group(&mut self, id: &str, close_tabs: bool, now: i64) -> R<Vec<String>> {
        if !self.groups.iter().any(|g| g.id == id) {
            return Err("Unknown group".into());
        }
        let members: Vec<String> = self
            .tabs
            .iter()
            .filter(|t| t.group_id.as_deref() == Some(id))
            .map(|t| t.id.clone())
            .collect();
        let closed = if close_tabs {
            self.close_tabs(&members, now)
        } else {
            vec![]
        };
        for t in self
            .tabs
            .iter_mut()
            .filter(|t| t.group_id.as_deref() == Some(id))
        {
            t.group_id = None;
        }
        self.groups.retain(|g| g.id != id);
        self.dirty = true;
        Ok(closed)
    }

    // ---------- workspaces ----------

    pub fn create_workspace(&mut self, name: &str) -> R<String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("Workspace name is empty".into());
        }
        let id = new_id();
        self.workspaces.push(Workspace {
            id: id.clone(),
            name: name.to_string(),
        });
        self.dirty = true;
        Ok(id)
    }

    pub fn update_workspace(&mut self, id: &str, name: &str) -> R<()> {
        let w = self
            .workspaces
            .iter_mut()
            .find(|w| w.id == id)
            .ok_or("Unknown workspace")?;
        w.name = name.trim().to_string();
        self.dirty = true;
        Ok(())
    }

    pub fn switch_workspace(&mut self, id: &str, now: i64) -> R<()> {
        if !self.workspaces.iter().any(|w| w.id == id) {
            return Err("Unknown workspace".into());
        }
        if self.space_owner(id).is_some_and(Session::locked) {
            return Err(LOCKED.into());
        }
        if let Some(prev) = self.active_tab_id.take()
            && let Some(p) = self.tab_mut(&prev)
            && p.state == TabState::Active
        {
            p.state = TabState::Background;
        }
        self.active_workspace_id = id.to_string();
        // Each workspace "remembers" its active tab = its most recently active one.
        if let Some(t) = self.best_tab_in(id) {
            self.activate(&t, now);
        }
        self.dirty = true;
        Ok(())
    }

    /// Closes the workspace's tabs, drops its groups. The last workspace cannot be deleted.
    pub fn delete_workspace(&mut self, id: &str, now: i64) -> R<()> {
        if !self.workspaces.iter().any(|w| w.id == id) {
            return Err("Unknown workspace".into());
        }
        if self.space_owner(id).is_some() {
            return Err("This workspace belongs to a profile. Delete the profile instead".into());
        }
        if self.main_spaces().count() < 2 {
            return Err("Cannot delete the last workspace".into());
        }
        self.drop_workspace(id, now)
    }

    fn drop_workspace(&mut self, id: &str, now: i64) -> R<()> {
        let ids: Vec<String> = self
            .tabs
            .iter()
            .filter(|t| t.workspace_id == id)
            .map(|t| t.id.clone())
            .collect();
        self.close_inner(&ids, false, now);
        self.groups.retain(|g| g.workspace_id != id);
        self.workspaces.retain(|w| w.id != id);
        if self.active_workspace_id == id {
            let next = self.main_space();
            self.switch_workspace(&next, now)?;
        }
        self.gc_temporary();
        self.dirty = true;
        Ok(())
    }

    // ---------- profiles (OD-028) ----------

    /// The profile whose own workspace this is.
    pub fn space_owner(&self, ws: &str) -> Option<&Session> {
        self.sessions
            .iter()
            .find(|s| s.space.as_ref().is_some_and(|p| p.workspace_id == ws))
    }

    fn main_spaces(&self) -> impl Iterator<Item = &Workspace> {
        self.workspaces
            .iter()
            .filter(|w| self.space_owner(&w.id).is_none())
    }

    /// The first workspace that belongs to no profile. There always is one (`repair_spaces`).
    pub fn main_space(&self) -> String {
        self.main_spaces()
            .next()
            .map_or_else(String::new, |w| w.id.clone())
    }

    /// Where a new tab of this session goes: the workspace in front, unless that belongs to another profile.
    fn space_for(&self, sid: &str) -> String {
        let here = &self.active_workspace_id;
        let s = self.session(sid);
        match self.space_owner(here) {
            Some(p)
                if p.id != sid
                    && !s.is_some_and(|s| s.home.as_ref() == Some(&p.id))
                    && !(p.secret().is_none() && s.is_some_and(|s| s.temporary)) =>
            {
                self.main_space()
            }
            _ => here.clone(),
        }
    }

    /// Every profile has a workspace, there is one without a profile, and nobody starts behind the lock.
    fn repair_spaces(&mut self) {
        for i in 0..self.sessions.len() {
            let name = self.sessions[i].name.clone();
            let Some(p) = &mut self.sessions[i].space else {
                continue;
            };
            if !self.workspaces.iter().any(|w| w.id == p.workspace_id) {
                p.workspace_id = new_id();
                self.workspaces.push(Workspace {
                    id: p.workspace_id.clone(),
                    name,
                });
            }
        }
        if self.main_spaces().next().is_none() {
            self.workspaces.insert(
                0,
                Workspace {
                    id: new_id(),
                    name: "Main".into(),
                },
            );
        }
        if self
            .space_owner(&self.active_workspace_id)
            .is_some_and(Session::locked)
        {
            self.active_workspace_id = self.main_space();
        }
    }

    pub fn secret(&self) -> Option<&Session> {
        self.sessions.iter().find(|s| s.secret().is_some())
    }

    pub fn secret_locked(&self) -> bool {
        self.secret().is_some_and(Session::locked)
    }

    /// The tab is the secret profile's, wherever it is shown.
    pub fn is_secret_tab(&self, t: &Tab) -> bool {
        self.secret().is_some_and(|s| {
            t.session_id == s.id
                || s.space
                    .as_ref()
                    .is_some_and(|p| p.workspace_id == t.workspace_id)
        })
    }

    pub fn tab_locked(&self, id: &str) -> bool {
        self.secret_locked() && self.tab(id).is_some_and(|t| self.is_secret_tab(t))
    }

    fn secret_ids(&self) -> Vec<String> {
        self.tabs
            .iter()
            .filter(|t| self.is_secret_tab(t))
            .map(|t| t.id.clone())
            .collect()
    }

    /// The profile a session belongs to: itself, or the one it was made from for a DNS server.
    pub fn owner_profile(&self, session: &str) -> Option<&Session> {
        let s = self.session(session)?;
        match &s.home {
            Some(h) => self.session(h),
            None => Some(s),
        }
        .filter(|s| s.space.is_some())
    }

    fn profile_name(&self, name: &str, of: Option<&str>) -> R<String> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 40 {
            return Err("Give the profile a name of 1 to 40 characters".into());
        }
        let same = |s: &&Session| s.space.is_some() && s.name.eq_ignore_ascii_case(name);
        if self
            .sessions
            .iter()
            .filter(same)
            .any(|s| Some(s.id.as_str()) != of)
        {
            return Err("There is a profile with this name already".into());
        }
        Ok(name.to_string())
    }

    fn secret_mut(&mut self) -> Option<&mut SecretSpace> {
        self.sessions
            .iter_mut()
            .find_map(|s| s.space.as_mut()?.secret.as_mut())
    }

    /// A new profile with a workspace of its own. `secret`: at most one, and it begins unlocked.
    pub fn create_profile(
        &mut self,
        name: &str,
        color: Option<String>,
        user_agent: Option<String>,
        mut space: ProfileSpace,
        now: i64,
    ) -> R<String> {
        if space.secret.is_some() && self.secret().is_some() {
            return Err("There is a secret profile already".into());
        }
        let ua = user_agent
            .filter(|u| !u.trim().is_empty())
            .map(|u| valid_ua(&u))
            .transpose()?;
        let name = self.profile_name(name, None)?;
        if let Some(s) = &mut space.secret {
            s.lock_after_min = s.lock_after_min.min(LOCK_AFTER_MAX);
            (s.locked, s.disabled) = (false, false);
        }
        space.avatar = valid_avatar(space.avatar.as_deref().unwrap_or(""))?;
        space.workspace_id = self.create_workspace(&name)?;
        let id = self.add_session(name, color, false, now);
        if let Some(s) = self.sessions.iter_mut().find(|s| s.id == id) {
            s.user_agent = ua;
            s.space = Some(space);
        }
        Ok(id)
    }

    /// Options that may change later. `ua_fixed` only goes one way.
    pub fn update_profile(&mut self, id: &str, u: ProfileUpdate) -> R<()> {
        // Whatever can be refused comes first, so that nothing is half changed.
        let name = u
            .name
            .as_deref()
            .map(|n| self.profile_name(n, Some(id)))
            .transpose()?;
        if let Some(Some(ua)) = &u.user_agent
            && !ua.trim().is_empty()
        {
            valid_ua(ua)?;
        }
        let s = self
            .sessions
            .iter_mut()
            .find(|s| s.id == id)
            .ok_or("Unknown profile")?;
        if s.locked() {
            return Err(LOCKED.into());
        }
        let fixed = s.ua_fixed();
        let p = s.space.as_mut().ok_or("Unknown profile")?;
        if fixed && (u.ua_fixed == Some(false) || u.user_agent.is_some()) {
            return Err("The user agent of this profile was fixed when it was made".into());
        }
        if let Some(a) = &u.avatar {
            p.avatar = valid_avatar(a)?;
        }
        if let Some(x) = u.notify {
            p.notify = x;
        }
        if let Some(sec) = &mut p.secret {
            sec.notify_locked = u.notify_locked.unwrap_or(sec.notify_locked);
            sec.lock_after_min = u
                .lock_after_min
                .unwrap_or(sec.lock_after_min)
                .min(LOCK_AFTER_MAX);
        }
        self.dirty = true;
        self.update_session(id, name, u.color, u.user_agent, None)?;
        // Last: the user agent of this very change still counts.
        if let Some(p) = self
            .sessions
            .iter_mut()
            .find(|s| s.id == id)
            .and_then(|s| s.space.as_mut())
        {
            p.ua_fixed = p.ua_fixed || u.ua_fixed == Some(true);
        }
        Ok(())
    }

    /// When its picture is in the toolbar; `None` = of the main tabs. Says nothing about the profile, so a locked one
    /// can be changed too.
    pub fn set_profile_icon(&mut self, id: Option<&str>, show: String) -> R<()> {
        if !crate::model::ICON_RULES.contains(&show.as_str()) {
            return Err(format!("unknown value '{show}'"));
        }
        let to = match id {
            None => &mut self.settings.interface.main_icon,
            Some(id) => {
                let s = self.sessions.iter_mut().find(|s| s.id == id);
                let p = s.and_then(|s| s.space.as_mut());
                &mut p.ok_or("Unknown profile")?.icon
            }
        };
        *to = Some(show);
        self.dirty = true;
        Ok(())
    }

    /// Go to a profile's tabs; `None` = the main ones. There is always a tab to look at.
    pub fn switch_profile(&mut self, id: Option<&str>, now: i64) -> R<()> {
        let ws = match id {
            None => self.main_space(),
            Some(id) => {
                let p = self.session(id).and_then(|s| s.space.as_ref());
                p.ok_or("Unknown profile")?.workspace_id.clone()
            }
        };
        self.switch_workspace(&ws, now)?;
        if self.active_tab_id.is_none() {
            self.new_tab(None, None, None, None, now)?;
        }
        Ok(())
    }

    /// Bring tabs of a profile to the main tabs, or send them back. They keep their session either way.
    pub fn move_to_main(&mut self, ids: &[String], main: bool, now: i64) -> R<()> {
        let mut to = vec![];
        for id in ids {
            let t = self.tab(id).ok_or("Unknown tab")?;
            let home = self.session(&t.session_id).and_then(|s| {
                let own = s.space.as_ref().map(|p| p.workspace_id.clone());
                own.or_else(|| {
                    let h = self.session(s.home.as_ref()?)?;
                    h.space.as_ref().map(|p| p.workspace_id.clone())
                })
            });
            let home = home.ok_or("This tab belongs to no profile")?;
            if main && self.tab_locked(id) {
                return Err(LOCKED.into());
            }
            to.push((id.clone(), if main { self.main_space() } else { home }));
        }
        let mut left = false;
        for (id, ws) in &to {
            let active = self.active_tab_id.as_ref() == Some(id);
            if let Some(t) = self.tab_mut(id).filter(|t| t.workspace_id != *ws) {
                t.workspace_id.clone_from(ws);
                t.group_id = None;
                left |= active;
            }
        }
        self.dirty = true;
        match to.last() {
            Some((id, _)) if main => {
                self.activate(id, now);
            }
            _ if left => self.leave_active(now)?,
            _ => {}
        }
        Ok(())
    }

    /// The tab in front is not of the workspace in front any more: show another one.
    fn leave_active(&mut self, now: i64) -> R<()> {
        let ws = self.active_workspace_id.clone();
        self.switch_workspace(&ws, now)?;
        if self.active_tab_id.is_none() {
            self.new_tab(None, None, None, None, now)?;
        }
        Ok(())
    }

    /// Lock the secret profile. Its pages are closed.
    pub fn lock_secret(&mut self, now: i64) -> bool {
        self.lock_secret_but(now, &[])
    }

    /// The tabs in `stay` keep running, out of sight.
    pub fn lock_secret_but(&mut self, now: i64, stay: &[String]) -> bool {
        let Some(s) = self.secret_mut().filter(|s| !s.locked) else {
            return false;
        };
        s.locked = true;
        let tells = s.notify_locked;
        let ids = self.secret_ids();
        let front = self.active_tab_id.clone();
        for t in self.tabs.iter_mut().filter(|t| ids.contains(&t.id)) {
            t.thumb = None;
            t.news &= tells;
            if !stay.contains(&t.id) {
                t.state = TabState::Unloaded;
                (t.can_go_back, t.can_go_forward, t.audible) = (false, false, false);
            } else if t.state.is_live() && front.as_ref() == Some(&t.id) {
                t.state = TabState::Background;
            }
        }
        self.dirty = true;
        if self
            .space_owner(&self.active_workspace_id)
            .is_some_and(Session::locked)
        {
            // Cannot fail: the main space is never locked.
            let _ = self.switch_profile(None, now);
        }
        true
    }

    /// The password was right (checked by the caller). Also switches a disabled profile on again.
    pub fn unlock_secret(&mut self, now: i64) {
        let Some(s) = self.secret_mut() else { return };
        (s.locked, s.disabled) = (false, false);
        self.dirty = true;
        if let Some(id) = self.active_tab_id.clone() {
            self.activate(&id, now); // a tab that waited behind the lock loads now
        }
    }

    /// Switch the secret profile off: its tabs go back to it, and it is locked and out of sight.
    pub fn disable_secret(&mut self, now: i64) -> R<()> {
        let sid = self
            .secret()
            .ok_or("There is no secret profile")?
            .id
            .clone();
        self.lock_secret(now);
        if let Some(s) = self.secret_mut() {
            s.disabled = true;
        }
        let ids: Vec<String> = self
            .tabs
            .iter()
            .filter(|t| t.session_id == sid)
            .map(|t| t.id.clone())
            .collect();
        for t in self.tabs.iter_mut().filter(|t| ids.contains(&t.id)) {
            t.state = TabState::Unloaded;
        }
        self.move_to_main(&ids, false, now)
    }

    /// What the UI may know about locked tabs: that they are there. For everything sent, never for what is saved.
    pub fn mask(&self, st: &mut State) {
        let Some(s) = self.secret().filter(|s| s.locked()) else {
            return;
        };
        let ws = s.space.as_ref().map_or("", |p| p.workspace_id.as_str());
        for t in &mut st.tabs {
            if !self.is_secret_tab(t) {
                continue;
            }
            let group_id = t.group_id.take().filter(|_| t.workspace_id != ws);
            // Written out in full, so that a new field of a tab has to be thought about here.
            *t = Tab {
                id: std::mem::take(&mut t.id),
                workspace_id: std::mem::take(&mut t.workspace_id),
                group_id,
                session_id: s.id.clone(),
                url: String::new(),
                title: "Locked tab".into(),
                custom_title: None,
                favicon: None,
                state: TabState::Unloaded,
                pinned: t.pinned,
                icon_only: t.icon_only,
                icon_background: None,
                picture: None,
                can_go_back: false,
                can_go_forward: false,
                net_capture: false,
                zoom: None,
                net_held: None,
                user_agent: None,
                net_conditions_active: false,
                net_conditions: None,
                shield_blocked: 0,
                emulation: None,
                keep_awake: false,
                sleep_after: None,
                thumb: None,
                audible: false,
                muted: false,
                error: None,
                news: t.news, // that there is something, not where from; `lock_secret_but` decides
                locked: true,
                last_active_at: t.last_active_at,
            };
        }
        st.groups.retain(|g| g.workspace_id != ws);
        let hidden = self.secret_ids();
        st.splits.retain(|s| !hidden.iter().any(|t| s.has(t)));
        st.shield_stats.per_tab.retain(|t, _| !hidden.contains(t));
        for x in st.sessions.iter_mut().filter(|x| x.id == s.id) {
            (x.user_agent, x.proxy) = (None, None);
        }
    }

    /// The state for an agent: the secret profile is not in it, locked or not.
    pub fn without_secret(&self, st: &mut State) {
        let Some(s) = self.secret() else { return };
        let ws = s.space.as_ref().map_or("", |p| p.workspace_id.as_str());
        let hidden: Vec<String> = self.secret_ids();
        st.tabs.retain(|t| !hidden.contains(&t.id));
        st.devtools.retain(|t| !hidden.contains(t));
        st.splits.retain(|s| !hidden.iter().any(|t| s.has(t)));
        st.shield_stats.per_tab.retain(|t, _| !hidden.contains(t));
        if let Some(a) = &mut st.agent {
            a.tabs.retain(|t, _| !hidden.contains(t));
        }
        for e in &mut st.extensions {
            for l in [&mut e.off_sessions, &mut e.waiting, &mut e.copied] {
                l.retain(|x| *x != s.id);
            }
        }
        st.groups.retain(|g| g.workspace_id != ws);
        st.workspaces.retain(|w| w.id != ws);
        st.sessions.retain(|x| x.id != s.id);
        st.active_tab_id.take_if(|t| hidden.contains(t));
        if st.active_workspace_id == ws {
            st.active_workspace_id = self.main_space();
        }
    }

    // ---------- lifecycle ----------

    /// Reload of a tab without a view: activate it (if current) or wake it.
    pub fn activate_or_wake(&mut self, id: &str, now: i64) -> bool {
        if self.active_tab_id.as_deref() == Some(id) {
            self.activate(id, now)
        } else {
            !self.wake(&[id.to_string()]).is_empty()
        }
    }

    /// Hibernate a hidden live tab (snapshot already taken): its view is destroyed by the next sync.
    pub fn set_idle(&mut self, id: &str, thumb: Option<String>) -> bool {
        let active = self.active_tab_id.clone();
        let Some(t) = self.tab_mut(id) else {
            return false;
        };
        if !t.state.is_background() || active.as_deref() == Some(id) {
            return false;
        }
        t.state = TabState::Idle;
        t.thumb = thumb;
        t.can_go_back = false;
        t.can_go_forward = false;
        self.dirty = true;
        true
    }

    /// `minutes`: 0 = never sleeps, `None` = as the memory saver says.
    pub fn set_sleep_after(&mut self, id: &str, minutes: Option<u32>) {
        if let Some(t) = self.tab_mut(id) {
            t.keep_awake = minutes == Some(0);
            t.sleep_after = minutes.filter(|m| *m > 0);
            self.dirty = true;
        }
    }

    pub fn wake(&mut self, ids: &[String]) -> Vec<String> {
        let mut out = vec![];
        let ids: Vec<&String> = ids.iter().filter(|id| !self.tab_locked(id)).collect();
        for t in self.tabs.iter_mut().filter(|t| ids.contains(&&t.id)) {
            if matches!(
                t.state,
                TabState::Unloaded | TabState::Suspended | TabState::Idle | TabState::Crashed
            ) {
                t.state = TabState::Loading;
                t.thumb = None;
                out.push(t.id.clone());
            }
        }
        if !out.is_empty() {
            self.dirty = true;
        }
        out
    }

    /// Saver candidates, least recently active first. Exempt: pinned, the active tab, tabs in `playing`
    /// (audible), tabs not `Background` (loading, idle, crashed), and tabs active in the last 60 s.
    /// `timed` = for the time-based sleep, which leaves tabs with a time of their own alone (`saver_tick`).
    fn saver_candidates(&self, now: i64, playing: &[String], timed: bool) -> Vec<(i64, String)> {
        let mut cand: Vec<(i64, String)> = self
            .tabs
            .iter()
            .filter(|t| {
                t.state.is_background()
                    && !t.pinned
                    && !t.keep_awake
                    && !(timed && t.sleep_after.is_some())
                    && Some(&t.id) != self.active_tab_id.as_ref()
                    && !playing.contains(&t.id)
                    // Behind the lock a page only lives on to show notifications; asleep it could not.
                    && !self.tab_locked(&t.id)
                    && now - t.last_active_at >= 60_000
            })
            .map(|t| (t.last_active_at, t.id.clone()))
            .collect();
        cand.sort();
        cand
    }

    /// Website and session of each tab that was used in the last day of use (`perf::worth_sharing`).
    pub fn tabs_in_use(&self) -> Vec<(String, String)> {
        let last = self.tabs.iter().map(|t| t.last_active_at).max();
        let since = last.unwrap_or(0) - 86_400_000;
        let used = self.tabs.iter().filter(|t| t.last_active_at >= since);
        used.filter_map(|t| {
            let site = crate::site::Site::of(&t.url)?.name;
            Some((site, t.session_id.clone()))
        })
        .collect()
    }

    /// Forget one website, or all. Its pages that are open now would bring it back at once.
    pub fn forget_habits(&mut self, site: Option<&crate::site::Site>) {
        for t in &self.tabs {
            if site.is_none_or(|s| s.has_url(&t.url)) {
                self.habits.hush(&t.id, &t.url);
            }
        }
        self.habits.forget(|s| site.is_none_or(|x| x.name == s));
    }

    /// Nothing is learned from private tabs, the secret profile and the tabs of agents.
    pub fn habits_tick(&mut self, focused: bool, now: i64) {
        let mut h = std::mem::take(&mut self.habits);
        if self.settings.memory_saver.habits {
            h.closed(|id| self.tab(id).is_some());
            for t in &self.tabs {
                let known = self.session(&t.session_id).is_some_and(|s| !s.discreet());
                // A page that did not load is not in the history either.
                if known && t.workspace_id != AGENT_SPACE && !self.errors.contains_key(&t.id) {
                    let looks = self.is_on_screen(&t.id).then_some(focused);
                    h.tab(&t.id, &t.url, looks, now);
                }
            }
        } else {
            h.clear();
        }
        self.habits = h;
    }

    /// Seconds until this tab is unloaded, where others are after `usual`. Of a website used daily only the tab used last
    /// stays: thirty tabs of it would take the memory of all others.
    pub fn unload_after(&self, id: &str, usual: u32, now: i64) -> Option<u32> {
        let ms = &self.settings.memory_saver;
        let learned = ms.habits && ms.mode != crate::model::SaverMode::Custom;
        let Some(t) = self.tab(id).filter(|_| learned) else {
            return Some(usual);
        };
        let Some(site) = crate::site::Site::of(&t.url) else {
            return Some(usual);
        };
        let after = self.habits.unload(&site.name, usual, now);
        let newer = |o: &&Tab| {
            // A tab that is left gets the time of the one that is opened.
            o.id != t.id
                && (o.last_active_at > t.last_active_at || self.is_on_screen(&o.id))
                && o.session_id == t.session_id
                && o.state.is_live()
                && site.has_url(&o.url)
        };
        match after {
            None if self.tabs.iter().any(|o| newer(&o)) => Some(usual),
            a => a,
        }
    }

    /// Background tabs idle longer than `suspend_after_min` (0 = off). Read-only: the caller sleeps each
    /// one with a snapshot (`perf::idle_begin`). No view is destroyed here: a silent destroy reloads the
    /// page when the user comes back.
    pub fn idle_due(&self, now: i64, playing: &[String]) -> Vec<String> {
        // The memory saver's idle timer is the only time-based sleep (Off, or no timer = never).
        // Sleeping destroys the page, so returning to the tab reloads it.
        let Some(idle_s) = self.settings.memory_saver.idle_timer() else {
            return vec![];
        };
        let idle_ms = idle_s as i64 * 1000;
        self.saver_candidates(now, playing, true)
            .into_iter()
            .filter(|(at, _)| now - at > idle_ms)
            .map(|(_, id)| id)
            .collect()
    }

    /// Least-recently-active background tabs over `max_live_webviews`. Read-only: the caller freezes them
    /// (TrySuspend keeps the page state, so returning to one does not reload it).
    pub fn lru_overflow(&self, now: i64, playing: &[String]) -> Vec<String> {
        let live = self.live_count() as usize;
        let max = self.settings.max_live_webviews as usize;
        if live <= max {
            return vec![];
        }
        self.saver_candidates(now, playing, false)
            .into_iter()
            .take(live - max)
            .map(|(_, id)| id)
            .collect()
    }

    // ---------- updates reported by webviews ----------

    // Neither of these two marks `dirty`: the state of a tab is not saved.

    /// Memory saver: reflect trim/freeze in the tab state (only for hidden live tabs).
    pub fn set_saver_state(&mut self, id: &str, s: TabState) {
        if let Some(t) = self.tab_mut(id)
            && t.state.is_background()
            && t.state != s
        {
            t.state = s;
        }
    }

    pub fn set_loading(&mut self, id: &str, loading: bool) {
        let visible = self.is_on_screen(id);
        if let Some(t) = self.tab_mut(id) {
            if !t.state.is_live() {
                return;
            }
            t.state = if loading {
                TabState::Loading
            } else if visible {
                TabState::Active
            } else {
                TabState::Background
            };
        }
    }

    /// The icon this website has in another tab of this session or in a bookmark, so that it is there before the page is.
    /// Not from another session: an icon can show which account is signed in, or how many messages it has.
    fn known_icon(&self, sid: &str, url: &str) -> Option<String> {
        let host = host_of(url)?;
        let same = |u: &str| host_of(u).as_ref() == Some(&host);
        let tab = self.tabs.iter().filter(|t| t.session_id == sid);
        let mut tab = tab.filter(|t| t.favicon.is_some() && same(&t.url));
        let mark = || {
            self.bookmarks
                .iter()
                .find(|b| b.favicon.is_some() && same(&b.url))
        };
        let icon = tab.next().map(|t| t.favicon.clone());
        icon.or_else(|| mark().map(|b| b.favicon.clone()))?
    }

    /// The icon of a tab on its way to `url`: the one it has, within one website.
    fn next_icon(&self, id: &str, url: &str) -> Option<String> {
        let t = self.tab(id)?;
        match host_of(&t.url) == host_of(url) {
            true => t.favicon.clone(),
            false => self.known_icon(&t.session_id, url),
        }
    }

    pub fn set_url(&mut self, id: &str, url: &str) {
        let icon = self.next_icon(id, url);
        if let Some(t) = self.tab_mut(id) {
            let url = trunc(url, 4096);
            if t.url != url {
                t.url = url.clone();
                t.favicon = icon;
                if t.url == BLANK {
                    t.title = "New tab".into();
                    t.favicon = None;
                }
                self.dirty = true;
            }
        }
    }

    /// The tab shows a page of its website, not an error page: an address with a typing mistake is no website.
    /// True: its session got its website now.
    pub fn landed(&mut self, id: &str) -> bool {
        let at = self.tab(id).map(|t| (t.session_id.clone(), t.url.clone()));
        at.is_some_and(|(sid, url)| self.note_site(&sid, &url))
    }

    /// The page view reports its address. It leaves "view-source:" out, which must stay visible.
    pub fn arrived(&mut self, id: &str, url: &str) {
        let source = self
            .tab(id)
            .is_some_and(|t| t.url.strip_prefix("view-source:") == Some(url));
        if !source {
            self.set_url(id, url);
        }
    }

    pub fn set_title(&mut self, id: &str, title: &str) {
        if let Some(t) = self.tab_mut(id) {
            let title = trunc(title, 512);
            // The chrome names its own pages; a hidden about:blank view must not rename them.
            if t.title != title && !is_chrome_page(&t.url) {
                t.title = title;
                self.dirty = true;
            }
        }
    }

    /// The dot on a tab and on the picture of its profile: something new arrived, or the user has seen it.
    pub fn set_news(&mut self, id: &str, news: bool) -> bool {
        let Some(t) = self.tab_mut(id).filter(|t| t.news != news) else {
            return false;
        };
        t.news = news;
        self.dirty = true;
        true
    }

    /// None (the engine forgets the icon at every page load) changes nothing: another website takes it away (`next_icon`).
    pub fn set_favicon(&mut self, id: &str, icon: Option<String>) {
        let icon = icon.filter(|i| favicon_ok(i));
        if icon.is_none() {
            return;
        }
        let discreet = |t: &Tab| self.session(&t.session_id).is_none_or(Session::discreet);
        let discreet = self.tab(id).is_some_and(discreet);
        // Only as a picture: an address would be asked for outside the private or secret session.
        if discreet && !icon.as_ref().is_some_and(|i| i.starts_with("data:")) {
            return;
        }
        let mut saved: Option<(String, String)> = None;
        let mut changed = false;
        if let Some(t) = self.tab_mut(id) {
            if t.favicon != icon {
                t.favicon = icon.clone();
                changed = true;
            }
            saved = Some((stored_url(&t.url), icon.clone().unwrap_or_default()));
        }
        // A bookmark saved before its icon was known gets the icon the next time its page reports one.
        if let Some((url, icon)) = saved.filter(|(_, i)| !i.is_empty() && !discreet) {
            for b in self
                .bookmarks
                .iter_mut()
                .filter(|b| b.url == url && b.favicon.is_none())
            {
                b.favicon = Some(icon.clone());
                self.bookmarks_rev += 1;
                changed = true;
            }
        }
        if changed {
            self.dirty = true;
        }
    }

    pub fn set_audio(&mut self, id: &str, audible: bool, muted: bool) {
        if let Some(t) = self.tab_mut(id) {
            (t.audible, t.muted) = (audible, muted);
        }
    }

    /// Startup setting "new_tab": last time's tabs move to "recently closed" (pinned ones stay).
    pub fn start_fresh(&mut self, now: i64) {
        let old: Vec<String> = self
            .tabs
            .iter()
            .filter(|t| !t.pinned)
            .map(|t| t.id.clone())
            .collect();
        self.active_tab_id = None;
        self.close_inner(&old, true, now);
        let _ = self.new_tab(None, None, None, None, now);
    }

    pub fn set_nav(&mut self, id: &str, back: bool, fwd: bool) {
        if let Some(t) = self.tab_mut(id)
            && (t.can_go_back != back || t.can_go_forward != fwd)
        {
            t.can_go_back = back;
            t.can_go_forward = fwd;
            self.dirty = true;
        }
    }

    /// Set or clear a tab's load error. True = it changed.
    pub fn set_error(&mut self, id: &str, error: Option<LoadError>) -> bool {
        match error {
            Some(e) if self.tab(id).is_some() => self.errors.insert(id.to_string(), e) != Some(e),
            _ => self.errors.remove(id).is_some(),
        }
    }

    /// Errors of tabs that were closed.
    pub fn drop_stale_errors(&mut self) {
        let tabs = &self.tabs;
        self.errors.retain(|id, _| tabs.iter().any(|t| t.id == *id));
    }

    /// The tab shows a native page view (not one of the chrome's own pages, and not an error page).
    pub fn shows_page(&self, id: &str) -> bool {
        !self.errors.contains_key(id)
            && !self.tab_locked(id)
            && self.tab(id).is_some_and(|t| !is_chrome_page(&t.url))
    }

    /// The page of this tab is the one, or one of those, that the user sees now.
    pub fn page_on_screen(&self, id: &str) -> bool {
        self.is_on_screen(id) && self.shows_page(id)
    }

    pub fn set_crashed(&mut self, id: &str) {
        if let Some(t) = self.tab_mut(id) {
            t.state = TabState::Crashed;
            t.audible = false;
            self.dirty = true;
        }
    }

    /// A crashed view is dropped; if it was the visible tab the page area would stay blank. Reload it
    /// once (at most once per 30 s per tab, so a crash loop falls back to the toast). True = reloading.
    pub fn recover_crashed(&mut self, id: &str, now: i64) -> bool {
        let eligible = self.active_tab_id.as_deref() == Some(id)
            && self.tab(id).is_some_and(|t| t.state == TabState::Crashed)
            && self.crash_retry.get(id).is_none_or(|&at| now - at > 30_000);
        if eligible {
            self.crash_retry.insert(id.to_string(), now);
            self.activate(id, now);
        }
        eligible
    }

    /// App exit: temporary sessions and their tabs vanish; profiles queued for deletion.
    pub fn drop_temporary(&mut self) {
        let temp: Vec<String> = self
            .sessions
            .iter()
            .filter(|s| s.temporary)
            .map(|s| s.id.clone())
            .collect();
        self.tabs.retain(|t| !temp.contains(&t.session_id));
        for id in temp {
            self.remove_session(&id);
        }
        // Never leave the active id pointing at a removed tab.
        if self
            .active_tab_id
            .as_ref()
            .is_some_and(|id| !self.tabs.iter().any(|t| &t.id == id))
        {
            self.active_tab_id = None;
        }
    }
}

/// Typed http:// addresses become https:// when the setting is on. Used for every typed address
/// (navigation and new tabs). Links and redirects are never rewritten here.
pub fn upgrade_https(url: String, enabled: bool) -> String {
    if !enabled || url.len() < 7 || !url[..7].eq_ignore_ascii_case("http://") {
        return url;
    }
    // Same skip rules as docs/PRIVACY.md: local, LAN and single-label hosts, and non-default ports, stay http.
    let authority = url[7..].split(['/', '?', '#']).next().unwrap_or("");
    let explicit_port = authority
        .rsplit_once(':')
        .is_some_and(|(_, p)| !p.ends_with(']') && p != "80");
    let host = host_of(&url).unwrap_or_default();
    if explicit_port || is_local_host(&host) {
        return url;
    }
    format!("https://{}", &url[7..])
}

/// What goes there does not leave this computer.
pub fn on_this_computer(origin: &str) -> bool {
    let host = url::Url::parse(origin).ok();
    match host.as_ref().and_then(|u| u.host()) {
        Some(url::Host::Domain(d)) => d == "localhost" || d.ends_with(".localhost"),
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    }
}

/// Hosts that are never upgraded: loopback, LAN and link-local ranges, single-label and `.local/.lan/.internal` names.
fn is_local_host(host: &str) -> bool {
    let h = host.trim_matches(|c| c == '[' || c == ']');
    h.is_empty()
        || !h.contains('.') && !h.contains(':')
        || h == "localhost"
        || [".localhost", ".local", ".lan", ".internal"]
            .iter()
            .any(|s| h.ends_with(s))
        || h == "::1"
        || h.starts_with("fe80:")
        || h.starts_with("127.")
        || h.starts_with("10.")
        || h.starts_with("192.168.")
        || h.starts_with("169.254.")
        || h.strip_prefix("172.")
            .and_then(|r| r.split('.').next())
            .and_then(|o| o.parse::<u8>().ok())
            .is_some_and(|o| (16..=31).contains(&o))
}

/// What bookmarks and history store: no `user:pass@`, no query string, no fragment (tokens, codes and
/// reset links live there). The live tab keeps its real URL. Decided by the owner: strip them.
pub fn stored_url(url: &str) -> String {
    let u = redact_userinfo(url);
    u.split(['?', '#']).next().unwrap_or("").to_string()
}

/// Copy of an http(s) URL with any `user:pass@` removed. Use `stored_url` for anything written to disk.
pub fn redact_userinfo(url: &str) -> String {
    let Some(scheme_end) = url.find("://") else {
        return url.to_string();
    };
    let (scheme, rest) = url.split_at(scheme_end + 3);
    let auth_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    match rest[..auth_end].rfind('@') {
        Some(at) => format!("{scheme}{}{}", &rest[at + 1..auth_end], &rest[auth_end..]),
        None => url.to_string(),
    }
}

/// Lowercase host of an http(s) URL, without port or credentials. None for any other URL.
pub fn host_of(url: &str) -> Option<String> {
    let l = url.to_ascii_lowercase();
    let rest = l
        .strip_prefix("https://")
        .or_else(|| l.strip_prefix("http://"))?;
    let auth = rest.split(['/', '?', '#']).next()?.rsplit('@').next()?;
    let host = if let Some(v6) = auth.strip_prefix('[') {
        format!("[{}]", v6.split(']').next()?)
    } else {
        auth.split(':').next()?.to_string()
    };
    (!host.is_empty()).then_some(host)
}

fn trunc(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

/// Only https: and data:image/ favicons are kept (no http/file/javascript/blob).
pub fn favicon_ok(u: &str) -> bool {
    let l = u.to_ascii_lowercase();
    (l.starts_with("https://") || l.starts_with("data:image/")) && u.len() <= 262_144
}

/// Largest icon taken as a picture (platform.rs), as text of a data: address.
pub const ICON_MAX: usize = 16 * 1024;

/// A bookmark keeps the icon the tab strip shows: https or a data: image.
fn bookmark_icon(icon: Option<&String>) -> Option<String> {
    icon.filter(|i| {
        let l = i.to_ascii_lowercase();
        i.len() <= ICON_MAX && (l.starts_with("https://") || l.starts_with("data:image/"))
    })
    .cloned()
}

/// Address-bar text -> navigable URL. http(s) and about:blank only; everything else is rejected.
pub fn normalize_url(input: &str, search_url: &str) -> R<String> {
    let s = input.trim();
    if s.is_empty() {
        return Err("Empty address".into());
    }
    if s.chars().any(|c| c.is_control()) {
        return Err("Invalid address".into());
    }
    let lower = s.to_ascii_lowercase();
    if lower == BLANK {
        return Ok(BLANK.into());
    }
    if own_page(&lower).is_some() {
        return Ok(lower);
    }
    if crate::links::is_open_file(s) {
        return Ok(s.into());
    }
    if let Some((scheme, rest)) = lower.split_once("://") {
        if !scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c))
            || scheme.is_empty()
        {
            // "blob:https://x", "view-source:https://x": a scheme with a nested ':' is never a search.
            return if scheme.contains(':') && !scheme.contains(' ') {
                Err(format!(
                    "Blocked scheme: {}",
                    scheme.split(':').next().unwrap_or("")
                ))
            } else {
                Ok(search(s, search_url))
            };
        }
        return if (scheme == "http" || scheme == "https") && !rest.is_empty() && !s.contains(' ') {
            Ok(s.to_string())
        } else {
            Err(format!("Blocked scheme: {scheme}"))
        };
    }
    // "scheme:rest" without "//": javascript:, data:, mailto:, file:, about:x ... but not "host:port".
    if let Some((scheme, rest)) = lower.split_once(':') {
        let schemey = !scheme.is_empty()
            && scheme
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_alphabetic())
            && scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c));
        let port = rest.split('/').next().unwrap_or("");
        let is_host_port = !port.is_empty()
            && port.chars().all(|c| c.is_ascii_digit())
            && (scheme == "localhost" || scheme.contains('.'));
        if schemey && !is_host_port && !rest.starts_with(' ') && !s.contains(' ') {
            return Err(format!("Blocked scheme: {scheme}"));
        }
    }
    let host = lower.split(['/', '?', '#']).next().unwrap_or("");
    let hostname = host.rsplit_once(':').map(|(h, _)| h).unwrap_or(host);
    let looks_like_host = !s.contains(' ')
        && (hostname == "localhost"
            || hostname.contains('.')
            || hostname.starts_with('[')
            || host.contains(':'))
        && !hostname.ends_with('.');
    if looks_like_host {
        let local = hostname == "localhost"
            || hostname.starts_with("127.")
            || hostname.starts_with("192.168.")
            || hostname.starts_with("10.");
        return Ok(format!("{}://{s}", if local { "http" } else { "https" }));
    }
    Ok(search(s, search_url))
}

pub fn search(q: &str, search_url: &str) -> String {
    let enc = percent_encode(q);
    for ph in ["{q}", "{}", "%s"] {
        if search_url.contains(ph) {
            return search_url.replacen(ph, &enc, 1);
        }
    }
    format!("{search_url}{enc}")
}

pub fn percent_encode(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                o.push(b as char)
            }
            b' ' => o.push('+'),
            _ => o.push_str(&format!("%{b:02X}")),
        }
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: &str = "https://duckduckgo.com/?q={q}";

    fn b() -> Browser {
        Browser::default()
    }

    const Q9: &str = "https://dns.quad9.net/dns-query";

    #[test]
    fn links_of_an_isolated_tab_stay_together() {
        let mut b = b();
        b.settings.isolated_tabs = true;
        let main = b.new_tab(None, None, None, None, 1).unwrap();
        let open = |b: &mut Browser, u: &str| {
            let t = b.new_tab(Some(u), Some(SessionMode::Isolated), None, None, 2);
            let t = t.unwrap();
            b.landed(&t);
            t
        };
        let link = |b: &mut Browser, from: &str| {
            let n = b.open_linked(from, "https://x.test/", true, 3).unwrap();
            b.group_linked(from, &n);
            n
        };
        let group = |b: &Browser, t: &str| b.tab(t).unwrap().group_id.clone();
        let session = |b: &Browser, t: &str| b.tab(t).unwrap().session_id.clone();
        let m = link(&mut b, &main);
        assert!(group(&b, &m).is_none(), "normal tabs are not grouped");
        let a = open(&mut b, "https://mail.test/");
        let n = link(&mut b, &a);
        assert_eq!(session(&b, &a), session(&b, &n));
        let g = group(&b, &a).unwrap();
        assert_eq!(group(&b, &n).as_ref(), Some(&g));
        assert!(b.groups.iter().any(|x| x.id == g && x.name == "mail.test"));
        let third = link(&mut b, &n);
        assert_eq!(group(&b, &third), Some(g), "the same group");
        // The user took the group apart: it does not come back.
        b.assign_group(&[a.clone(), n.clone(), third], None)
            .unwrap();
        let later = link(&mut b, &a);
        assert!(group(&b, &later).is_none() && group(&b, &a).is_none());
        // To the main session: only from an isolated tab, and in no group.
        let out = b.open_in_main(&a, "https://y.test/", 4).unwrap();
        assert_eq!(session(&b, &out), b.main_session().unwrap().id);
        assert!(group(&b, &out).is_none());
        assert!(b.open_in_main(&main, "https://y.test/", 4).is_err());
    }

    #[test]
    fn a_tab_with_its_own_dns_server_has_its_own_session() {
        let mut b = b();
        let ids: Vec<String> = (0..3)
            .map(|i| b.new_tab(Some("a.com"), None, None, None, i).unwrap())
            .collect();
        let sid = |b: &Browser, i: usize| b.tab(&ids[i]).unwrap().session_id.clone();
        let home = sid(&b, 0);
        assert!(b.set_tab_dns(&ids[0], Some("http://x.example"), 5).is_err());
        assert!(b.set_tab_dns(&ids[0], Some(Q9), 5).unwrap().is_none());
        assert!(b.set_tab_dns(&ids[1], Some(Q9), 5).unwrap().is_none());
        // Never the cookies of the normal session; the same server shares one.
        assert_ne!(sid(&b, 0), home);
        assert_eq!(sid(&b, 0), sid(&b, 1));
        assert_eq!(sid(&b, 2), home);
        let s = b.session(&sid(&b, 0)).unwrap().clone();
        assert_eq!(
            (s.dns_server.as_deref(), s.home),
            (Some(Q9), Some(home.clone()))
        );
        // Another server is another session, still of the first one.
        b.set_tab_dns(&ids[0], Some("https://dns.google/dns-query"), 6)
            .unwrap();
        assert_ne!(sid(&b, 0), sid(&b, 1));
        assert_eq!(b.session(&sid(&b, 0)).unwrap().home.as_ref(), Some(&home));
        // A new tab beside it is a normal one, and None brings a tab back.
        b.activate(&ids[0], 7);
        let n = b.new_tab(Some("b.com"), None, None, None, 8).unwrap();
        assert_eq!(b.tab(&n).unwrap().session_id, home);
        b.set_tab_dns(&ids[0], None, 9).unwrap();
        assert_eq!(sid(&b, 0), home);
        // A proxy set later on the first session also holds for the one with the DNS server, and one that was
        // given another proxy is not joined.
        let px = Some("http://127.0.0.1:9".to_string());
        b.update_session(&home, None, None, None, Some(px.clone()))
            .unwrap();
        let dns = sid(&b, 1);
        assert_eq!(b.session(&dns).unwrap().proxy, px);
        b.update_session(&dns, None, None, None, Some(None))
            .unwrap();
        b.set_tab_dns(&ids[0], Some(Q9), 10).unwrap();
        assert_ne!(sid(&b, 0), dns);
        assert_eq!(b.session(&sid(&b, 0)).unwrap().proxy, px);
    }

    #[test]
    fn a_private_tab_keeps_its_session_with_another_dns_server() {
        let mut b = b();
        let id = b
            .new_tab(Some("a.com"), Some(SessionMode::Temporary), None, None, 1)
            .unwrap();
        let sid = b.tab(&id).unwrap().session_id.clone();
        let (changed, was) = b.set_tab_dns(&id, Some(Q9), 2).unwrap().unwrap();
        assert_eq!((changed, was.dns_server), (sid.clone(), None));
        assert_eq!(b.tab(&id).unwrap().session_id, sid);
        let s = b.session(&sid).unwrap();
        assert!(s.temporary && s.dns_server.as_deref() == Some(Q9));
    }

    #[test]
    fn source_view_keeps_its_address() {
        let mut b = b();
        let id = b.new_tab(Some("a.com"), None, None, None, 1).unwrap();
        b.set_url(&id, "view-source:https://a.com/");
        b.arrived(&id, "https://a.com/");
        assert_eq!(b.tab(&id).unwrap().url, "view-source:https://a.com/");
        b.arrived(&id, "https://b.com/");
        assert_eq!(b.tab(&id).unwrap().url, "https://b.com/");
    }

    #[test]
    fn a_tab_with_its_own_sleep_time_is_left_to_it() {
        let mut b = b();
        let a = b.new_tab(Some("a.com"), None, None, None, 1).unwrap();
        b.new_tab(Some("b.com"), None, None, None, 2).unwrap();
        b.tab_mut(&a).unwrap().state = TabState::Background;
        let due = |b: &Browser| {
            b.saver_candidates(10_000_000, &[], true)
                .iter()
                .any(|c| c.1 == a)
        };
        assert!(due(&b));
        for m in [0, 30] {
            b.set_sleep_after(&a, Some(m));
            assert!(!due(&b));
            assert_eq!(b.tab(&a).unwrap().keep_awake, m == 0);
        }
        b.set_sleep_after(&a, None);
        assert!(due(&b));
    }

    #[test]
    fn a_new_group_stands_together() {
        let mut b = b();
        let id: Vec<String> = (0..5)
            .map(|i| {
                b.new_tab(Some(&format!("{i}.com")), None, None, None, i)
                    .unwrap()
            })
            .collect();
        let first = b.tabs.len() - 5;
        let g = b.create_group("G", "#fff", &[id[1].clone(), id[4].clone()]);
        let order = |b: &Browser| -> Vec<usize> {
            let l = b.tabs[first..].iter();
            l.map(|t| id.iter().position(|i| *i == t.id).unwrap())
                .collect()
        };
        assert_eq!(order(&b), [0, 1, 4, 2, 3]);
        b.assign_group(&[id[3].clone()], Some(&g)).unwrap();
        assert_eq!(order(&b), [0, 1, 4, 3, 2]);
        b.assign_group(&[id[4].clone()], None).unwrap();
        assert_eq!(b.tabs.len(), first + 5);
    }

    #[test]
    fn open_behind_leaves_the_current_tab() {
        let mut b = b();
        let a = b.new_tab(Some("a.com"), None, None, None, 1).unwrap();
        let c = b.open_behind(Some("b.com"), None, None, None, 2).unwrap();
        assert_eq!(b.active_tab_id.as_deref(), Some(a.as_str()));
        assert!(b.tab(&c).is_some_and(|t| t.url == "https://b.com"));
    }

    #[test]
    fn url_normalization() {
        assert_eq!(
            normalize_url("example.com", S).unwrap(),
            "https://example.com"
        );
        assert_eq!(normalize_url("http://a.b/x", S).unwrap(), "http://a.b/x");
        assert_eq!(
            normalize_url("localhost:3000/x", S).unwrap(),
            "http://localhost:3000/x"
        );
        assert_eq!(
            normalize_url("hello world", S).unwrap(),
            "https://duckduckgo.com/?q=hello+world"
        );
        assert_eq!(
            normalize_url("rust", S).unwrap(),
            "https://duckduckgo.com/?q=rust"
        );
        assert_eq!(normalize_url("about:blank", S).unwrap(), BLANK);
        assert_eq!(normalize_url("about:settings", S).unwrap(), SETTINGS);
        assert_eq!(normalize_url("About:Downloads", S).unwrap(), DOWNLOADS);
        assert_eq!(normalize_url("about:sessions", S).unwrap(), SESSIONS);
        assert!(normalize_url("about:sessions#x", S).is_err());
        assert!(normalize_url("about:config", S).is_err());
        assert!(normalize_url("javascript:alert(1)", S).is_err());
        assert!(normalize_url("JaVaScRiPt:alert(1)", S).is_err());
        assert!(normalize_url("data:text/html,hi", S).is_err());
        assert!(normalize_url("file:///c:/x", S).is_err());
        assert!(normalize_url("ftp://x.com", S).is_err());
        assert!(normalize_url("mailto:a@b.c", S).is_err());
        assert!(normalize_url("", S).is_err());
        assert!(normalize_url("blob:https://a.com/uuid", S).is_err());
        assert!(normalize_url("view-source:https://a.com", S).is_err());
        assert!(normalize_url("javascript://%0aalert(1)", S).is_err());
        assert!(normalize_url("blob:foo", S).is_err());
    }

    /// The icon stays within a website, is there at once when the website is known, and never stays on another one.
    #[test]
    fn icons_are_there_early_and_belong_to_their_website() {
        let mut b = b();
        b.settings.isolated_tabs = true;
        let icon = |b: &Browser, t: &str| b.tab(t).unwrap().favicon.clone();
        let (a, x) = (
            Some("data:image/png;base64,AA".to_string()),
            Some("data:image/png;base64,XX".to_string()),
        );
        let t = b.new_tab(Some("a.com/1"), None, None, None, 1).unwrap();
        b.set_favicon(&t, a.clone());
        b.set_favicon(&t, None); // what WebView2 says while the next page loads
        b.arrived(&t, "https://a.com/2");
        assert_eq!(icon(&b, &t), a);
        let two = b.new_tab(Some("a.com/3"), None, None, None, 2).unwrap();
        assert_eq!(icon(&b, &two), a);
        b.navigate(&two, "b.com", 3).unwrap();
        assert_eq!(icon(&b, &two), None);
        b.arrived(&two, "https://a.com/4");
        assert_eq!(icon(&b, &two), a);
        // An icon can show who is signed in: not in a session of its own.
        let iso = Some(SessionMode::Isolated);
        let i = b.new_tab(Some("a.com"), iso, None, None, 4).unwrap();
        assert_eq!(icon(&b, &i), None);
        // What a private tab has seen shows nowhere else.
        let private = Some(SessionMode::Temporary);
        let p = b.new_tab(Some("x.com"), private, None, None, 4).unwrap();
        b.set_favicon(&p, x);
        let n = b.new_tab(Some("x.com"), None, None, None, 5).unwrap();
        assert_eq!(icon(&b, &n), None);
        b.toggle_bookmark(&n, 6).unwrap();
        b.set_favicon(&p, a);
        assert_eq!(b.bookmarks[0].favicon, None);
        b.set_favicon(&p, Some("https://x.com/f.ico".into()));
        assert!(icon(&b, &p).unwrap().starts_with("data:"));
    }

    #[test]
    fn favicon_and_truncation() {
        assert!(favicon_ok("https://a.com/f.ico") && favicon_ok("data:image/png;base64,AA"));
        assert!(!favicon_ok("http://a.com/f.ico") && !favicon_ok("javascript:1"));
        assert!(!favicon_ok("data:text/html,x") && !favicon_ok("file:///c:/x"));
        let mut b = b();
        let t = b.new_tab(Some("a.com"), None, None, None, 1).unwrap();
        b.set_title(&t, &"x".repeat(2000));
        assert_eq!(b.tab(&t).unwrap().title.chars().count(), 512);
        b.set_url(&t, &format!("https://a.com/{}", "y".repeat(9000)));
        assert_eq!(b.tab(&t).unwrap().url.chars().count(), 4096);
        b.set_favicon(&t, Some("http://a.com/f.ico".into()));
        assert!(b.tab(&t).unwrap().favicon.is_none());
    }

    #[test]
    fn tab_create_close_reopen() {
        let mut b = b();
        let t1 = b.new_tab(Some("a.com"), None, None, None, 1).unwrap();
        let t2 = b.new_tab(Some("b.com"), None, None, None, 2).unwrap();
        assert_eq!(b.active_tab_id.as_deref(), Some(t2.as_str()));
        // Left while it loads: it goes on, and says itself when it is done.
        assert_eq!(b.tab(&t1).unwrap().state, TabState::Loading);
        b.tab_mut(&t1).unwrap().state = TabState::Active;
        b.activate(&t1, 2);
        b.activate(&t2, 2);
        assert_eq!(b.tab(&t1).unwrap().state, TabState::Background);
        assert_eq!(b.tab(&t2).unwrap().state, TabState::Loading);
        b.close_tabs(std::slice::from_ref(&t2), 3);
        assert_eq!(b.active_tab_id.as_deref(), Some(t1.as_str()));
        assert_eq!(b.recently_closed.len(), 1);
        let t3 = b.reopen_closed(4).unwrap();
        assert_eq!(b.tab(&t3).unwrap().url, "https://b.com");
        assert!(b.recently_closed.is_empty());
        assert!(b.reopen_closed(5).is_err());
    }

    /// Developer Mode with isolated accounts and the isolated default (OD-001 option A).
    fn accounts() -> Browser {
        let mut b = b();
        b.settings.developer_mode = true;
        b.settings.developer.isolated_accounts = true;
        b.settings.default_session_mode = "isolated".into();
        b
    }

    #[test]
    fn only_a_page_in_front_is_seen() {
        let mut b = Browser::default();
        let mut open = |u: &str, now| b.new_tab(Some(u), None, None, None, now).unwrap();
        let (back, front) = (open("https://a.com", 1), open("https://b.com", 2));
        assert!(b.page_on_screen(&front));
        assert!(
            b.shows_page(&back) && !b.page_on_screen(&back),
            "a dot is due there"
        );
        b.activate(&back, 3);
        assert!(b.page_on_screen(&back) && !b.page_on_screen(&front));
    }

    #[test]
    fn a_tab_changes_its_session_and_takes_nothing_along() {
        use SessionMode::*;
        let mut b = accounts();
        let open =
            |b: &mut Browser, u: &str| b.new_tab(Some(u), Some(Main), None, None, 1).unwrap();
        let (_first, a, _last) = (
            open(&mut b, "https://x.com"),
            open(&mut b, "https://a.com/p"),
            open(&mut b, "https://y.com"),
        );
        let main = b.main_session().unwrap().id.clone();
        b.rename_tab(&a, Some("mine".into()));
        b.set_picture(std::slice::from_ref(&a), Some(TabPicture::Show));
        b.tab_mut(&a).unwrap().thumb = Some("data:".into());
        b.tab_mut(&a).unwrap().can_go_back = true;
        b.activate(&a, 2);

        // Private: a new tab in the same place, in front, in a session nobody else has.
        let p = b.convert_tab(&a, Temporary, None, 3).unwrap();
        assert!(
            p != a && b.tab(&a).is_none(),
            "a new id, the old tab is gone"
        );
        assert_eq!(b.tabs.iter().position(|t| t.id == p), Some(1));
        assert_eq!(b.active_tab_id.as_deref(), Some(p.as_str()));
        let t = b.tab(&p).unwrap().clone();
        let s = b.session(&t.session_id).unwrap().clone();
        assert!(s.temporary && s.id != main);
        assert_eq!(
            (t.url.as_str(), t.state),
            ("https://a.com/p", TabState::Loading)
        );
        assert_eq!(t.custom_title.as_deref(), Some("mine"));
        assert!(!t.can_go_back && t.thumb.is_none());
        assert_eq!(b.picture_of(&t), TabPicture::Hide, "Show does not go along");
        assert!(b.recently_closed.is_empty(), "nothing was closed");
        assert_eq!(b.convert_tab(&p, Temporary, None, 4).unwrap(), p);

        // Isolated: named after its website; the private session is gone with its profile.
        let i = b.convert_tab(&p, Isolated, None, 5).unwrap();
        assert!(b.session(&s.id).is_none() && b.deleted_profiles.contains(&s.profile));
        let one = b.session(&b.tab(&i).unwrap().session_id).unwrap().clone();
        assert_eq!(
            (one.site.as_deref(), one.name.as_str()),
            (Some("a.com"), "a.com")
        );

        // Another isolated session, and back to the normal tabs; the isolated ones stay for later.
        let other = b.new_tab(Some("https://b.com"), Some(Isolated), None, None, 6);
        let two = b.tab(&other.unwrap()).unwrap().session_id.clone();
        let j = b.convert_tab(&i, Existing, Some(&two), 7).unwrap();
        assert_eq!(b.tab(&j).unwrap().session_id, two);
        assert!(b.session(&one.id).is_some());
        let n = b.convert_tab(&j, Main, None, 8).unwrap();
        assert_eq!(b.tab(&n).unwrap().session_id, main);

        // What is refused.
        let hidden = b.convert_tab(&n, Temporary, None, 9).unwrap();
        let private = b.tab(&hidden).unwrap().session_id.clone();
        let y = b.tabs.last().unwrap().id.clone();
        assert!(b.convert_tab(&y, Existing, Some(&private), 9).is_err());
        assert!(b.convert_tab(&y, Existing, Some("none"), 9).is_err());
        assert!(b.convert_tab(&y, Shared, None, 9).is_err());
        b.tab_mut(&y).unwrap().url = "chrome-extension://x/p.html".into();
        assert!(b.convert_tab(&y, Main, None, 9).is_err());
        b.tab_mut(&y).unwrap().url = "https://b.com".into();
        b.settings.developer_mode = false;
        assert!(!b.settings.effective().isolated_accounts);
        assert!(b.convert_tab(&y, Isolated, None, 9).is_err());
        assert!(b.convert_tab(&hidden, Existing, Some(&one.id), 9).is_err());
    }

    #[test]
    fn a_converted_tab_keeps_its_place() {
        use SessionMode::*;
        let mut b = accounts();
        let open =
            |b: &mut Browser, u: &str| b.new_tab(Some(u), Some(Main), None, None, 1).unwrap();
        let (x, y) = (open(&mut b, "https://x.com"), open(&mut b, "https://y.com"));
        let main = b.main_session().unwrap().id.clone();
        let s = b.sessions.iter_mut().find(|s| s.id == main).unwrap();
        (s.proxy, s.shields) = (Some("http://127.0.0.1:8".into()), Some(false));

        // Side by side: the same tile, whether or not it has the keyboard.
        b.split_make(&[x.clone(), y.clone()], crate::split::Layout::Columns, 2)
            .unwrap();
        b.activate(&y, 2);
        let x = b.convert_tab(&x, Isolated, None, 3).unwrap();
        assert_eq!(b.splits[0].tabs(), [x.as_str(), y.as_str()]);
        assert_eq!(b.active_tab_id.as_deref(), Some(y.as_str()));
        let y = b.convert_tab(&y, Temporary, None, 4).unwrap();
        b.splits_tidy(4);
        assert_eq!(b.splits[0].tabs(), [x.as_str(), y.as_str()]);
        assert!(b.page_on_screen(&x) && b.page_on_screen(&y));
        for t in [&x, &y] {
            let s = b.session(&b.tab(t).unwrap().session_id).unwrap();
            assert!(
                s.proxy.is_some() && s.shields == Some(false),
                "same way out"
            );
        }
        b.split_end(&b.splits[0].id.clone());

        // A DNS server of its own stays, in the new account.
        let d = b.new_tab(Some("https://d.com"), Some(Main), None, None, 4);
        let d = d.unwrap();
        let srv = "https://dns.example/dns-query";
        b.set_tab_dns(&d, Some(srv), 4).unwrap();
        let d = b.convert_tab(&d, Isolated, None, 4).unwrap();
        let of = b.tab(&d).unwrap().session_id.clone();
        assert_eq!(b.session(&of).unwrap().dns_server.as_deref(), Some(srv));
        assert_ne!(b.account(&of), main);

        // Pinned, and in a group.
        let g = b.create_group("G", "red", std::slice::from_ref(&x));
        b.pin_tabs(std::slice::from_ref(&y), true);
        let (x, y) = (
            b.convert_tab(&x, Main, None, 5).unwrap(),
            b.convert_tab(&y, Main, None, 5).unwrap(),
        );
        assert_eq!(b.tab(&x).unwrap().group_id, Some(g));
        assert!(b.tab(&y).unwrap().pinned);
        assert!(b.session(&main).is_some());
    }

    #[test]
    fn a_tab_of_a_profile_is_converted_but_none_of_the_secret_one() {
        use SessionMode::*;
        let mut b = accounts();
        let mut open = crate::model::ProfileSpace::unreadable();
        open.secret = None;
        let own = b.create_profile("P", None, None, open, 1).unwrap();
        let ws = |b: &Browser, s: &str| {
            let s = b.session(s).unwrap().space.clone();
            s.unwrap().workspace_id
        };
        let first = b.new_tab(Some("https://z.com"), Some(Main), None, None, 1);
        let first = first.unwrap();
        let home = b.tab(&first).unwrap().workspace_id.clone();
        let t = b.convert_tab(&first, Existing, Some(&own), 2).unwrap();
        assert_eq!(b.tab(&t).unwrap().workspace_id, ws(&b, &own));
        // Private stays among the tabs of the profile, a normal one does not.
        let t = b.convert_tab(&t, Temporary, None, 3).unwrap();
        assert_eq!(b.tab(&t).unwrap().workspace_id, ws(&b, &own));
        b.tab_mut(&t).unwrap().title = "Private words".into();
        let t = b.convert_tab(&t, Main, None, 4).unwrap();
        let now = b.tab(&t).unwrap();
        assert_eq!(
            (now.workspace_id.as_str(), now.title.as_str()),
            (home.as_str(), "z.com")
        );

        // Into the secret profile, and not out again, however it is asked for.
        let hidden = crate::model::ProfileSpace::unreadable();
        let sid = b.create_profile("S", None, None, hidden, 5).unwrap();
        let s = b.convert_tab(&t, Existing, Some(&sid), 6).unwrap();
        assert!(b.is_secret_tab(b.tab(&s).unwrap()));
        assert_eq!(b.tab(&s).unwrap().workspace_id, ws(&b, &sid));
        for (mode, to) in [
            (Main, None),
            (Temporary, None),
            (Isolated, None),
            (Existing, Some(own.as_str())),
        ] {
            assert!(b.convert_tab(&s, mode, to, 7).is_err());
        }
        assert_eq!(b.convert_tab(&s, Existing, Some(&sid), 7).unwrap(), s);
        // Locked: neither out nor in.
        let more = b.new_tab(Some("https://y.com"), Some(Main), None, None, 8);
        assert!(b.lock_secret(9));
        assert!(b.convert_tab(&s, Existing, Some(&sid), 9).is_err());
        let more = more.unwrap();
        assert!(b.convert_tab(&more, Existing, Some(&sid), 9).is_err());
        assert!(b.tab(&more).is_some());
    }

    #[test]
    fn a_closed_tab_comes_back_with_its_picture_rule() {
        let mut b = Browser::default();
        let t = b
            .new_tab(Some("https://a.com"), None, None, None, 1)
            .unwrap();
        b.set_picture(std::slice::from_ref(&t), Some(TabPicture::Hide));
        b.close_tabs(&[t], 2);
        let t = b.reopen_closed(3).unwrap();
        assert_eq!(b.picture_of(b.tab(&t).unwrap()), TabPicture::Hide);
    }

    #[test]
    fn pictures_of_private_tabs_are_hidden_unless_chosen() {
        use TabPicture::*;
        let mut b = Browser::default();
        let normal = b.new_tab(Some("a.com"), None, None, None, 1).unwrap();
        let private = |b: &mut Browser, now| {
            b.new_tab(Some("b.com"), Some(SessionMode::Temporary), None, None, now)
                .unwrap()
        };
        let (own, usual) = (private(&mut b, 2), private(&mut b, 3));
        let rule = |b: &Browser, id: &str| b.picture_of(b.tab(id).unwrap());
        assert_eq!((rule(&b, &normal), rule(&b, &usual)), (Show, Hide));
        b.set_picture(std::slice::from_ref(&own), Some(Show));
        assert_eq!((rule(&b, &own), rule(&b, &usual)), (Show, Hide));

        // A picture goes as soon as the tab may show something else, and only then.
        for t in &mut b.tabs {
            t.thumb = Some("data:".into());
        }
        b.change_pictures(|b| b.settings.interface.private_picture = Blur);
        let kept = |b: &Browser, id: &str| b.tab(id).unwrap().thumb.is_some();
        assert!(kept(&b, &normal) && kept(&b, &own) && !kept(&b, &usual));
        assert_eq!(rule(&b, &usual), Blur);
        b.set_picture(&[normal.clone(), own.clone()], Some(Hide));
        assert!(!kept(&b, &normal) && !kept(&b, &own));
        b.set_picture(std::slice::from_ref(&own), None);
        assert_eq!(rule(&b, &own), Blur);

        // A copy is as discreet as its original; a tab without a known session counts as private.
        let copy = b.duplicate_tabs(std::slice::from_ref(&normal), 4);
        assert_eq!(rule(&b, &copy[0]), Hide);
        b.set_picture(std::slice::from_ref(&normal), None);
        b.tab_mut(&normal).unwrap().session_id = "gone".into();
        assert_eq!(rule(&b, &normal), Blur);
    }

    #[test]
    fn normal_tabs_share_one_profile_without_developer_mode() {
        let mut b = b();
        assert!(
            !b.settings.developer_mode,
            "Developer Mode is off by default"
        );
        let t1 = b.new_tab(Some("a.com"), None, None, None, 1).unwrap();
        let t2 = b
            .new_tab(Some("b.com"), Some(SessionMode::Isolated), None, None, 2)
            .unwrap();
        assert_eq!(b.profile_of(&t1), b.profile_of(&t2));
        assert_eq!(b.sessions.len(), 1);
        // A private tab in front never becomes the shared session.
        let p = b
            .new_tab(Some("c.com"), Some(SessionMode::Temporary), None, None, 3)
            .unwrap();
        let t3 = b.new_tab(Some("d.com"), None, None, None, 4).unwrap();
        assert_ne!(b.profile_of(&t3), b.profile_of(&p));
        assert_eq!(b.profile_of(&t3), b.profile_of(&t1));
        // With only a private session left, a new normal one is made.
        b.close_tabs(&[t1, t2, t3], 5);
        b.sessions.retain(|s| s.temporary);
        let t4 = b.new_tab(None, None, None, None, 6).unwrap();
        let sid = b.tab(&t4).unwrap().session_id.clone();
        assert!(!b.session(&sid).unwrap().temporary);
    }

    #[test]
    fn isolated_tabs_only_when_asked_for() {
        use SessionMode::*;
        let mut b = b();
        b.settings.isolated_tabs = true;
        b.settings.default_session_mode = "isolated".into(); // as stored by every older version
        let t1 = b.new_tab(Some("a.com"), None, None, None, 1).unwrap();
        let main = b.profile_of(&t1);
        let iso = b
            .new_tab(Some("a.com"), Some(Isolated), None, None, 2)
            .unwrap();
        let iso2 = b
            .new_tab(Some("a.com"), Some(Isolated), None, None, 3)
            .unwrap();
        assert_ne!(b.profile_of(&iso), main);
        assert_ne!(b.profile_of(&iso), b.profile_of(&iso2));
        // An isolated or a private tab is in front: a plain new tab is a main one all the same.
        for front in [Isolated, Temporary] {
            for mode in [None, Some(Shared)] {
                b.new_tab(None, Some(front), None, None, 4).unwrap();
                let t = b.new_tab(None, mode, None, None, 5).unwrap();
                assert_eq!(b.profile_of(&t), main);
            }
        }
        // "New tab in this session" names it.
        let sid = b.tab(&iso).unwrap().session_id.clone();
        b.activate(&iso, 6);
        for mode in [Shared, Existing] {
            let t = b.new_tab(None, Some(mode), Some(&sid), None, 7).unwrap();
            assert_eq!(b.profile_of(&t), b.profile_of(&iso));
        }
        // Switched off: nothing new is isolated any more, whichever tab is in front.
        b.settings.isolated_tabs = false;
        let private = b.new_tab(None, Some(Temporary), None, None, 8).unwrap();
        for front in [&t1, &iso, &private] {
            for mode in [None, Some(Shared), Some(Isolated)] {
                b.activate(front, 9);
                let t = b.new_tab(None, mode, None, None, 9).unwrap();
                assert_eq!(b.profile_of(&t), main);
            }
        }
    }

    /// An isolated tab belongs to one website and is called after it.
    #[test]
    fn isolated_sessions_are_named_after_their_website() {
        let mut b = accounts();
        let main = b.new_tab(Some("github.com"), None, None, None, 1).unwrap();
        let iso = |b: &mut Browser, url: Option<&str>| {
            let t = b.new_tab(url, Some(SessionMode::Isolated), None, None, 2);
            t.unwrap()
        };
        let name = |b: &Browser, t: &str| {
            let s = b.session(&b.tab(t).unwrap().session_id).unwrap();
            (s.name.clone(), s.site.clone().unwrap_or_default())
        };
        let is = |n: &str, s: &str| (n.to_string(), s.to_string());
        let one = iso(&mut b, None);
        assert_eq!(name(&b, &one), is("Isolated tab", ""));
        // Looking for the website is not the website.
        b.navigate(&one, "how to sign in", 3).unwrap();
        assert_eq!(name(&b, &one), is("Isolated tab", ""));
        b.arrived(&one, "https://gihtub.invalid/");
        assert_eq!(name(&b, &one), is("Isolated tab", ""), "an error page");
        let land = |b: &mut Browser, t: &str, url: &str| {
            b.arrived(t, url);
            b.landed(t);
        };
        land(&mut b, &one, "https://www.github.com/login");
        assert_eq!(name(&b, &one), is("github.com", "github.com"));
        // A sign-in somewhere else on the way changes nothing.
        land(&mut b, &one, "https://accounts.google.com/x");
        assert_eq!(name(&b, &one), is("github.com", "github.com"));
        let two = iso(&mut b, Some("github.com"));
        assert_eq!(name(&b, &two), is("Isolated tab", ""), "not there yet");
        land(&mut b, &two, "https://github.com/");
        assert_eq!(name(&b, &two), is("github.com 2", "github.com"));
        // A name of the user's own stays; the main session never belongs to a website.
        let mine = iso(&mut b, None);
        let sid = b.tab(&mine).unwrap().session_id.clone();
        b.update_session(&sid, Some("Work".into()), None, None, None)
            .unwrap();
        land(&mut b, &mine, "https://x.com/");
        assert_eq!(name(&b, &mine), is("Work", "x.com"));
        assert_eq!(name(&b, &main), is("Main", ""));
        // Opened and closed without a website: gone. With one: kept, with its sign-ins.
        let blank = iso(&mut b, None);
        let gone = b.tab(&blank).unwrap().session_id.clone();
        let kept = b.tab(&two).unwrap().session_id.clone();
        b.close_tabs(&[blank, two], 4);
        assert!(b.session(&gone).is_none() && b.session(&kept).is_some());
        assert_eq!(b.deleted_profiles.len(), 1);
    }

    /// Older versions numbered every session, the main one too.
    #[test]
    fn old_numbered_sessions_get_their_names() {
        let mut b = accounts();
        b.new_tab(Some("a.com"), None, None, None, 1).unwrap();
        for url in [Some("www.x.com/home"), None] {
            b.new_tab(url, Some(SessionMode::Isolated), None, None, 2)
                .unwrap();
        }
        b.create_session("Work", None, false, 3).unwrap();
        for (i, s) in b.sessions.iter_mut().enumerate().take(3) {
            (s.name, s.site) = (format!("Session {}", i + 4), None);
        }
        b.name_old_sessions();
        let names: Vec<&str> = b.sessions.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["Main", "x.com", "Session 6", "Work"]);
        // The first session of all is the main one, also when somebody asks for another.
        let mut new = accounts();
        let work = new.create_session("Work", None, false, 1).unwrap();
        assert!(new
            .main_session()
            .is_some_and(|m| m.name == MAIN && m.id != work));
        // It may hold sign-ins, nobody knows of which website: closing its tab keeps it.
        let last = b.tabs[2].id.clone();
        b.close_tabs(&[last], 5);
        assert_eq!(b.sessions.len(), 4);
        // Without the main session an isolated one must not take its place.
        let main = b.sessions[0].id.clone();
        b.delete_session(&main, 6).unwrap();
        let t = b.new_tab(None, None, None, None, 7).unwrap();
        let s = b.session(&b.tab(&t).unwrap().session_id).unwrap();
        assert_eq!((s.name.as_str(), s.id == main), (MAIN, false));
        assert_eq!(b.sessions.len(), 4);
    }

    #[test]
    fn load_errors_are_per_tab_and_hide_the_page() {
        let mut b = b();
        let t = b.new_tab(Some("a.com"), None, None, None, 1).unwrap();
        assert!(b.shows_page(&t));
        assert!(b.set_error(&t, Some(LoadError::Offline)));
        assert!(!b.set_error(&t, Some(LoadError::Offline)), "no change");
        assert!(!b.shows_page(&t));
        assert_eq!(b.tab(&t).unwrap().url, "https://a.com", "Reload retries it");
        assert!(b.set_error(&t, None));
        assert!(b.shows_page(&t));
        assert!(!b.set_error("nope", Some(LoadError::Failed)));
        b.record_visit(&t, 10);
        b.record_visit(&t, 100_000);
        b.forget_visit(&t, 100_500);
        assert_eq!(b.history.len(), 1, "only the failed visit goes");
        b.forget_visit(&t, 100_500);
        assert_eq!(b.history.len(), 1);
    }

    #[test]
    fn session_modes() {
        let mut b = accounts();
        let t1 = b.new_tab(Some("a.com"), None, None, None, 1).unwrap();
        let t2 = b
            .new_tab(Some("b.com"), Some(SessionMode::Isolated), None, None, 2)
            .unwrap();
        let t3 = b
            .new_tab(Some("c.com"), Some(SessionMode::Shared), None, None, 3)
            .unwrap();
        let s = |b: &Browser, t: &str| b.tab(t).unwrap().session_id.clone();
        assert_ne!(s(&b, &t1), s(&b, &t2));
        assert_eq!(s(&b, &t1), s(&b, &t3));
        // What an agent gets for "shared": the tab in front, isolated or not.
        assert_eq!(b.front_session(), Some(s(&b, &t3)));
        b.activate(&t2, 3);
        assert_eq!(b.front_session(), Some(s(&b, &t2)));
        let t4 = b
            .new_tab(
                None,
                Some(SessionMode::Existing),
                Some(&s(&b, &t1)),
                None,
                4,
            )
            .unwrap();
        assert_eq!(s(&b, &t4), s(&b, &t1));
        assert!(b
            .new_tab(None, Some(SessionMode::Existing), Some("nope"), None, 5)
            .is_err());
        assert!(b
            .new_tab(Some("javascript:1"), None, None, None, 6)
            .is_err());
    }

    #[test]
    fn group_reassign_keeps_session_and_delete_keeps_sessions() {
        let mut b = accounts();
        let t1 = b.new_tab(Some("a.com"), None, None, None, 1).unwrap();
        let iso = Some(SessionMode::Isolated);
        let t2 = b.new_tab(Some("b.com"), iso, None, None, 2).unwrap();
        let (s1, s2) = (
            b.tab(&t1).unwrap().session_id.clone(),
            b.tab(&t2).unwrap().session_id.clone(),
        );
        let g1 = b.create_group("G1", "#ff0000", std::slice::from_ref(&t1));
        let g2 = b.create_group("G2", "#00ff00", &[]);
        assert_eq!(b.tab(&t1).unwrap().group_id.as_deref(), Some(g1.as_str()));
        b.assign_group(&[t1.clone(), t2.clone()], Some(&g2))
            .unwrap();
        assert_eq!(b.tab(&t1).unwrap().session_id, s1);
        assert_eq!(b.tab(&t2).unwrap().session_id, s2);
        b.delete_group(&g2, false, 3).unwrap();
        assert_eq!(b.sessions.len(), 2);
        assert_eq!(b.tabs.len(), 2);
        assert!(b.tab(&t1).unwrap().group_id.is_none());
        assert!(b.deleted_profiles.is_empty());
        // close_tabs variant closes tabs but still keeps the (non-temporary) sessions
        let g3 = b.create_group("G3", "#0000ff", std::slice::from_ref(&t1));
        let closed = b.delete_group(&g3, true, 4).unwrap();
        assert_eq!(closed, vec![t1]);
        assert_eq!(b.sessions.len(), 2);
        assert!(b.assign_group(&[t2], Some("missing")).is_err());
    }

    #[test]
    fn temporary_session_gc_and_delete_session() {
        let mut b = b();
        let t1 = b
            .new_tab(Some("a.com"), Some(SessionMode::Temporary), None, None, 1)
            .unwrap();
        let sid = b.tab(&t1).unwrap().session_id.clone();
        let profile = b.session(&sid).unwrap().profile.clone();
        assert!(profile.starts_with("s-"));
        b.close_tabs(&[t1], 2);
        assert!(b.session(&sid).is_none());
        assert_eq!(b.deleted_profiles, vec![profile]);
        b.deleted_profiles.clear();

        let t2 = b
            .new_tab(Some("a.com"), Some(SessionMode::Isolated), None, None, 3)
            .unwrap();
        let t3 = b
            .new_tab(
                None,
                Some(SessionMode::Existing),
                Some(&b.tab(&t2).unwrap().session_id.clone()),
                None,
                4,
            )
            .unwrap();
        let sid = b.tab(&t2).unwrap().session_id.clone();
        b.delete_session(&sid, 5).unwrap();
        assert!(b.tab(&t2).is_none() && b.tab(&t3).is_none());
        assert_eq!(b.deleted_profiles.len(), 1);
        assert!(b.recently_closed.iter().all(|c| c.session_id != sid));
    }

    #[test]
    fn workspace_switch_remembers_active() {
        let mut b = b();
        let w1 = b.active_workspace_id.clone();
        let a = b.new_tab(Some("a.com"), None, None, None, 1).unwrap();
        let w2 = b.create_workspace("Two").unwrap();
        b.switch_workspace(&w2, 2).unwrap();
        assert!(b.active_tab_id.is_none());
        let c = b.new_tab(Some("c.com"), None, None, None, 3).unwrap();
        assert_eq!(b.tab(&c).unwrap().workspace_id, w2);
        b.switch_workspace(&w1, 4).unwrap();
        assert_eq!(b.active_tab_id.as_deref(), Some(a.as_str()));
        assert_eq!(b.tab(&c).unwrap().state, TabState::Loading); // it goes on out of sight
        b.tab_mut(&c).unwrap().state = TabState::Active;
        b.switch_workspace(&w2, 4).unwrap();
        b.switch_workspace(&w1, 4).unwrap();
        assert_eq!(b.tab(&c).unwrap().state, TabState::Background);
        assert!(b.delete_workspace(&w1, 5).is_ok());
        assert_eq!(b.active_workspace_id, w2);
        assert!(b.delete_workspace(&w2, 6).is_err());
    }

    #[test]
    fn loading_and_saver_state_are_not_saved() {
        let mut b = b();
        let x = b.new_tab(Some("a.com"), None, None, None, 1).unwrap();
        b.new_tab(Some("b.com"), None, None, None, 2).unwrap();
        b.dirty = false;
        b.set_loading(&x, true);
        b.set_loading(&x, false);
        b.set_saver_state(&x, TabState::Frozen);
        assert_eq!(b.tab(&x).unwrap().state, TabState::Frozen);
        assert!(!b.dirty);
    }

    #[test]
    fn suspension_lru_and_idle() {
        let mut b = b();
        b.settings.max_live_webviews = 2;
        b.settings.memory_saver.mode = crate::model::SaverMode::Off;
        let ids: Vec<String> = (0..4)
            .map(|i| b.new_tab(Some("a.com"), None, None, None, 10 + i).unwrap())
            .collect();
        for id in &ids {
            b.set_loading(id, false);
        }
        b.pin_tabs(&[ids[0].clone()], true);
        let over = b.lru_overflow(100_000, &[]);
        // live=4, max=2: oldest unpinned backgrounds go first (ids[1], ids[2]); ids[0] pinned, ids[3] active.
        assert_eq!(over, vec![ids[1].clone(), ids[2].clone()]);
        // Read-only: overflow tabs stay live (views kept) and keep their state.
        assert_eq!(b.live_count(), 4);
        assert_eq!(b.tab(&ids[1]).unwrap().state, TabState::Background);
        assert_eq!(b.tab(&ids[3]).unwrap().state, TabState::Active);
        assert!(b.idle_due(100_000, &[]).is_empty()); // by default only after an hour

        // idle rule
        let mut b = Browser::default();
        b.settings.max_live_webviews = 50;
        let mut ms = crate::model::MemorySaverSettings::default();
        ms.mode = crate::model::SaverMode::Custom;
        ms.idle_s = 300;
        b.settings.memory_saver = ms;
        let a = b.new_tab(Some("a.com"), None, None, None, 0).unwrap();
        let c = b.new_tab(Some("c.com"), None, None, None, 1_000).unwrap();
        b.set_loading(&a, false);
        b.set_loading(&c, false);
        assert!(b.idle_due(60_000, &[]).is_empty());
        assert_eq!(b.idle_due(6 * 60_000, &[]), vec![a.clone()]);
        // audible / recently active tabs are exempt even over the live-webview cap
        b.wake(std::slice::from_ref(&a));
        b.set_loading(&a, false);
        b.activate(&a, 7 * 60_000);
        b.activate(&c, 7 * 60_000 + 1);
        b.settings.max_live_webviews = 1;
        assert!(b
            .lru_overflow(8 * 60_000, std::slice::from_ref(&a))
            .is_empty());
        assert!(b.lru_overflow(7 * 60_000 + 30_000, &[]).is_empty());
        assert_eq!(b.lru_overflow(8 * 60_000 + 1, &[]), vec![a.clone()]);
        // overflow only marks the tab for freezing: its state stays live (no destroy, no reload)
        assert_eq!(b.tab(&a).unwrap().state, TabState::Background);
    }

    #[test]
    fn a_link_opens_beside_its_tab() {
        let mut b = Browser::default();
        let mut open = |n: i64| b.new_tab(Some("a.com"), None, None, None, n).unwrap();
        let t: Vec<String> = (0..5).map(&mut open).collect();
        let order = |b: &Browser| -> Vec<String> { b.tabs.iter().map(|t| t.id.clone()).collect() };
        let at = |b: &Browser, id: &str| b.tabs.iter().position(|t| t.id == id).unwrap();
        let first = at(&b, &t[0]);
        b.activate(&t[1], 10);
        let mut link =
            |from: &str, back: bool| b.open_linked(from, "https://x.test/", back, 11).unwrap();
        let (x, y) = (link(&t[1], true), link(&t[1], true));
        assert_eq!(
            order(&b)[first..first + 5],
            [&t[0], &t[1], &x, &y, &t[2]].map(String::clone)
        );
        // After a look at another tab the next link stands beside its page again.
        b.activate(&t[3], 12);
        b.activate(&t[1], 13);
        let z = b.open_linked(&t[1], "https://x.test/", false, 14).unwrap();
        assert_eq!(at(&b, &z), at(&b, &t[1]) + 1);
        assert_eq!(b.active_tab_id.as_ref(), Some(&z));
        // From the last one it is the end; from a pinned one the first place after the pinned.
        let end = b.open_linked(&t[4], "https://x.test/", true, 15).unwrap();
        assert_eq!(order(&b).last(), Some(&end));
        b.pin_tabs(&[t[0].clone(), t[2].clone()], true);
        let p = b.open_linked(&t[2], "https://x.test/", true, 16).unwrap();
        let loose = b.tabs.iter().filter(|t| !t.pinned);
        assert_eq!(loose.map(|t| &t.id).next(), Some(&p));
        let q = b.open_linked(&t[2], "https://x.test/", true, 17).unwrap();
        assert_eq!(at(&b, &q), at(&b, &p) + 1);
    }

    #[test]
    fn a_link_opens_beside_a_split_and_in_its_group() {
        let mut b = Browser::default();
        let mut open = |n: i64| b.new_tab(Some("a.com"), None, None, None, n).unwrap();
        let t: Vec<String> = (0..5).map(&mut open).collect();
        let at = |b: &Browser, id: &str| b.tabs.iter().position(|t| t.id == id).unwrap();
        let g = b.create_group("G", "blue", &[t[1].clone(), t[2].clone()]);
        let n = b.open_linked(&t[1], "https://x.test/", true, 9).unwrap();
        assert_eq!(b.tab(&n).unwrap().group_id, Some(g));
        assert_eq!(
            [at(&b, &n), at(&b, &t[2])],
            [at(&b, &t[1]) + 1, at(&b, &t[1]) + 2]
        );
        // From a pinned tab of a group: to the others of it, not among strangers.
        let (mut b, t) = (b, t);
        b.create_group("H", "red", &[t[0].clone(), t[4].clone()]);
        b.pin_tabs(&t[..1], true);
        let n = b.open_linked(&t[0], "https://x.test/", true, 10).unwrap();
        assert_eq!(at(&b, &n) + 1, at(&b, &t[4]));
    }

    #[test]
    fn habits_are_learned_from_normal_tabs_only() {
        let (mut b, min) = (Browser::default(), 60_000);
        let n = b
            .new_tab(Some("https://a.com"), None, None, None, 1)
            .unwrap();
        b.activate(&n, 1);
        b.habits_tick(false, 1);
        assert_eq!(b.habits.json(), "{}", "the user works elsewhere");
        b.habits_tick(true, 1);
        assert!(b.habits.json().contains("a.com"));
        let p = b
            .new_tab(
                Some("https://p.com"),
                Some(SessionMode::Temporary),
                None,
                None,
                2,
            )
            .unwrap();
        b.activate(&p, 2);
        b.habits_tick(true, 2);
        b.habits_tick(true, 2 + 11 * min);
        assert!(!b.habits.json().contains("p.com"));
        assert_eq!(b.unload_after(&n, 3600, 3), Some(3600));
        b.activate(&n, 3);
        b.clear_history(HistoryRange::All, 3);
        b.habits_tick(true, 4);
        assert_eq!(
            b.habits.json(),
            "{}",
            "the open page does not bring it back"
        );
        b.tab_mut(&n).unwrap().url = "https://a.com/next".into();
        b.habits_tick(true, 5);
        assert!(b.habits.json().contains("a.com"));
        b.clear_site_history(&crate::site::Site::of("https://a.com").unwrap());
        b.habits_tick(true, 6);
        assert_eq!(b.habits.json(), "{}");
        for d in 0..5 {
            b.habits.seen("a.com", false, d * 1440 * min);
        }
        let now = 4 * 1440 * min;
        assert_eq!(b.unload_after(&n, 3600, now), None, "used daily");
        let m = b
            .new_tab(Some("https://a.com/2"), None, None, None, now)
            .unwrap();
        b.activate(&m, now);
        assert_eq!(
            b.unload_after(&n, 3600, now),
            Some(3600),
            "a newer tab of it"
        );
        assert_eq!(b.unload_after(&m, 3600, now), None);
        b.settings.memory_saver.habits = false;
        b.habits_tick(true, now);
        assert_eq!(b.habits.json(), "{}");
        assert_eq!(b.unload_after(&m, 3600, now), Some(3600));
    }

    #[test]
    fn switching_away_from_long_used_tab_does_not_suspend_it() {
        let mut b = Browser::default();
        b.settings.max_live_webviews = 50;
        let mut ms = crate::model::MemorySaverSettings::default();
        ms.mode = crate::model::SaverMode::Custom;
        ms.idle_s = 1200;
        b.settings.memory_saver = ms;
        let a = b.new_tab(Some("a.com"), None, None, None, 0).unwrap();
        let c = b.new_tab(Some("c.com"), None, None, None, 1).unwrap();
        b.set_loading(&a, false);
        b.set_loading(&c, false);
        b.activate(&a, 2);
        let t = 30 * 60_000; // used for 30 min, then switch away
        b.activate(&c, t);
        assert_eq!(b.tab(&a).unwrap().state, TabState::Background);
        assert!(b.idle_due(t + 5_000, &[]).is_empty());
        assert!(b.idle_due(t + 60_000, &[]).is_empty());
        // switching back shows it without a reload (still live, not Loading)
        b.activate(&a, t + 61_000);
        assert_eq!(b.tab(&a).unwrap().state, TabState::Active);
        // it still goes to sleep (with a snapshot, in the app) once genuinely idle past the limit
        b.activate(&c, t + 62_000);
        assert_eq!(b.idle_due(t + 62_000 + 21 * 60_000, &[]), vec![a]);
    }

    #[test]
    fn crashed_active_tab_reloads_once_then_falls_back() {
        let mut b = Browser::default();
        let a = b.new_tab(Some("a.com"), None, None, None, 0).unwrap();
        let c = b.new_tab(Some("c.com"), None, None, None, 1).unwrap();
        b.activate(&a, 2);
        b.set_crashed(&c);
        assert!(!b.recover_crashed(&c, 10)); // background tab: reloads when shown
        b.set_crashed(&a);
        assert!(b.recover_crashed(&a, 10));
        assert_eq!(b.tab(&a).unwrap().state, TabState::Loading);
        b.set_crashed(&a);
        assert!(!b.recover_crashed(&a, 20_000)); // crash loop: left to the toast
        b.set_crashed(&a);
        assert!(b.recover_crashed(&a, 40_000));
    }

    #[test]
    fn presets_and_settings_patch() {
        let mut s = Settings::default();
        s.apply(SettingsPatch {
            perf_mode: Some(PerfMode::Eco),
            ..Default::default()
        })
        .unwrap();
        assert_eq!((s.max_live_webviews, s.suspend_after_min), (3, 5));
        s.apply(SettingsPatch {
            perf_mode: Some(PerfMode::Performance),
            ..Default::default()
        })
        .unwrap();
        assert_eq!((s.max_live_webviews, s.suspend_after_min), (15, 0));
        assert!(s
            .apply(SettingsPatch {
                theme: Some("neon".into()),
                ..Default::default()
            })
            .is_err());
        assert!(s
            .apply(SettingsPatch {
                search_url: Some("javascript:1".into()),
                ..Default::default()
            })
            .is_err());
    }

    #[test]
    fn move_and_state_roundtrip() {
        let mut b = b();
        let a = b.new_tab(Some("a.com"), None, None, None, 1).unwrap();
        let c = b.new_tab(Some("c.com"), None, None, None, 2).unwrap();
        b.move_tab(&c, 0, None).unwrap();
        assert_eq!(b.tabs[0].id, c);
        b.move_tab(&a, 99, None).unwrap();
        assert_eq!(b.tabs[1].id, a);
        let st = b.state(Metrics::default());
        let nb = Browser::from_state(st);
        assert!(nb
            .tabs
            .iter()
            .all(|t| t.state != TabState::Active || t.state == TabState::Unloaded));
        assert_eq!(nb.tabs.len(), 2);
    }

    #[test]
    fn a_link_in_a_private_tab_keeps_the_proxy() {
        let mut b = accounts();
        let t = b.new_tab(Some("a.com"), None, None, None, 1).unwrap();
        let sid = b.tab(&t).unwrap().session_id.clone();
        let s = b.sessions.iter_mut().find(|s| s.id == sid).unwrap();
        s.proxy = Some("socks5://127.0.0.1:9050".into());
        s.user_agent = Some("UA/1".into());
        s.shields = Some(false);
        let p = b.open_private(&t, "https://b.com/", 2).unwrap();
        let n = b.session(&b.tab(&p).unwrap().session_id).unwrap();
        assert!(n.temporary && n.id != sid);
        assert_eq!(n.proxy.as_deref(), Some("socks5://127.0.0.1:9050"));
        assert_eq!(
            (n.user_agent.as_deref(), n.shields),
            (Some("UA/1"), Some(false))
        );
        assert!(b.open_private("nope", "https://b.com/", 3).is_err());
    }

    #[test]
    fn new_tab_session_defaults_and_inheritance() {
        let mut b = accounts();
        // blank new tab: about:blank, a session and profile are created and exist
        let t1 = b.new_tab(None, None, None, None, 1).unwrap();
        assert_eq!(b.tab(&t1).unwrap().url, BLANK);
        let s1 = b.tab(&t1).unwrap().session_id.clone();
        assert!(b.session(&s1).is_some_and(|s| !s.temporary));
        assert_eq!(b.profile_of(&t1), Some(format!("s-{s1}")));
        // whatever older versions stored: a new tab is a main one
        let t2 = b.new_tab(Some("a.com"), None, None, None, 2).unwrap();
        assert_eq!(b.tab(&t2).unwrap().session_id, s1);
        assert_eq!(b.sessions.len(), 1);
        // explicit session_id (no mode) means Existing and stays in that session
        let iso = Some(SessionMode::Isolated);
        let t3 = b.new_tab(Some("b.com"), iso, None, None, 3).unwrap();
        let s3 = b.tab(&t3).unwrap().session_id.clone();
        assert_ne!(s3, s1);
        let t4 = b.new_tab(None, None, Some(&s1), None, 4).unwrap();
        assert_eq!(b.tab(&t4).unwrap().session_id, s1);
        assert_eq!(b.active_tab_id.as_deref(), Some(t4.as_str()));
        assert_eq!(b.sessions.len(), 2);
        // duplicate keeps the session too
        let d = b.duplicate_tabs(std::slice::from_ref(&t3), 5);
        assert_eq!(b.tab(&d[0]).unwrap().session_id, s3);
    }

    #[test]
    fn reopen_closed_restores_url_and_session() {
        let mut b = b();
        let t1 = b.new_tab(Some("a.com"), None, None, None, 1).unwrap();
        let s1 = b.tab(&t1).unwrap().session_id.clone();
        let t2 = b
            .new_tab(Some("b.com/x?y=1"), None, Some(&s1), None, 2)
            .unwrap();
        b.close_tabs(std::slice::from_ref(&t2), 3);
        let r = b.reopen_closed(4).unwrap();
        assert_eq!(b.tab(&r).unwrap().url, "https://b.com/x?y=1");
        assert_eq!(b.tab(&r).unwrap().session_id, s1);
        assert_eq!(b.active_tab_id.as_deref(), Some(r.as_str()));
        assert_eq!(b.sessions.len(), 1, "no new session for a live one");
        // blank tabs are not remembered
        let blank = b.new_tab(None, None, Some(&s1), None, 5).unwrap();
        b.close_tabs(&[blank], 6);
        assert!(b.reopen_closed(7).is_err());
        // most recently closed comes back first
        b.close_tabs(std::slice::from_ref(&r), 8);
        b.close_tabs(std::slice::from_ref(&t1), 9);
        let first = b.reopen_closed(10).unwrap();
        assert_eq!(b.tab(&first).unwrap().url, "https://a.com");
        // closed tab whose session was deleted: reopened into a fresh session, not a dangling id
        let sid = b.tab(&first).unwrap().session_id.clone();
        b.close_tabs(&[first], 11);
        b.sessions.retain(|s| s.id != sid);
        let again = b.reopen_closed(12).unwrap();
        let t = b.tab(&again).unwrap();
        assert!(b.session(&t.session_id).is_some());
    }

    #[test]
    fn temporary_tab_closed_cannot_be_reopened() {
        let mut b = b();
        let keep = b.new_tab(Some("k.com"), None, None, None, 1).unwrap();
        let t = b
            .new_tab(Some("t.com"), Some(SessionMode::Temporary), None, None, 2)
            .unwrap();
        b.close_tabs(&[t], 3);
        assert!(b.recently_closed.is_empty());
        assert!(b.reopen_closed(4).is_err());
        assert_eq!(b.active_tab_id.as_deref(), Some(keep.as_str()));
    }

    #[test]
    fn active_tab_stays_valid_across_activate_move_close() {
        let mut b = b();
        let ids: Vec<String> = (0..4)
            .map(|i| b.new_tab(Some("a.com"), None, None, None, 10 + i).unwrap())
            .collect();
        let valid = |b: &Browser| match &b.active_tab_id {
            Some(a) => b.tab(a).is_some(),
            None => b.tabs.is_empty(),
        };
        assert!(!b.activate("missing", 20));
        assert_eq!(b.active_tab_id.as_deref(), Some(ids[3].as_str()));
        assert!(b.activate(&ids[1], 21));
        assert_eq!(b.active_tab_id.as_deref(), Some(ids[1].as_str()));
        // moving the active tab or others never changes which tab is active
        b.move_tab(&ids[1], 3, None).unwrap();
        assert_eq!(b.active_tab_id.as_deref(), Some(ids[1].as_str()));
        assert_eq!(b.tabs[3].id, ids[1]);
        b.move_tab(&ids[0], 99, None).unwrap();
        assert_eq!(b.active_tab_id.as_deref(), Some(ids[1].as_str()));
        assert!(b.move_tab("missing", 0, None).is_err());
        assert!(valid(&b));
        // order is now [2, 3, 1, 0]. Closing a non-active tab keeps the active one.
        b.close_tabs(std::slice::from_ref(&ids[2]), 30);
        assert_eq!(b.active_tab_id.as_deref(), Some(ids[1].as_str()));
        // closing the active tab picks the neighbour at its old position
        b.close_tabs(std::slice::from_ref(&ids[1]), 31);
        assert_eq!(b.active_tab_id.as_deref(), Some(ids[0].as_str()));
        assert!(valid(&b));
        // closing the last tab in the strip falls back to the previous one
        b.close_tabs(std::slice::from_ref(&ids[0]), 32);
        assert_eq!(b.active_tab_id.as_deref(), Some(ids[3].as_str()));
        b.close_tabs(std::slice::from_ref(&ids[3]), 33);
        assert!(b.tabs.is_empty());
        assert!(b.active_tab_id.is_none() && valid(&b));
        // closing unknown ids is a no-op
        assert!(b.close_tabs(&["nope".into()], 34).is_empty());
    }

    #[test]
    fn from_state_drops_temporary_sessions_with_their_tabs() {
        let mut b = b();
        let keep = b.new_tab(Some("k.com"), None, None, None, 1).unwrap();
        let t = b
            .new_tab(Some("t.com"), Some(SessionMode::Temporary), None, None, 2)
            .unwrap();
        let tsid = b.tab(&t).unwrap().session_id.clone();
        assert_eq!(b.active_tab_id.as_deref(), Some(t.as_str()));
        let nb = Browser::from_state(b.state(Metrics::default()));
        assert!(nb.session(&tsid).is_none());
        assert!(
            nb.tab(&t).is_none(),
            "temporary tab must not survive a restart (it would point at a deleted session)"
        );
        assert!(nb.tabs.iter().all(|x| nb.session(&x.session_id).is_some()));
        assert_eq!(nb.active_tab_id.as_deref(), Some(keep.as_str()));
    }

    #[test]
    fn session_ua_and_proxy() {
        let mut b = b();
        let t = b.new_tab(Some("a.com"), None, None, None, 1).unwrap();
        let sid = b.tab(&t).unwrap().session_id.clone();
        let some = |x: &str| Some(Some(x.to_string()));
        b.update_session(
            &sid,
            None,
            None,
            some("Mozilla/5.0 Test"),
            some("socks5://127.0.0.1:1080"),
        )
        .unwrap();
        let s = b.session(&sid).unwrap();
        assert_eq!(s.user_agent.as_deref(), Some("Mozilla/5.0 Test"));
        assert_eq!(s.proxy.as_deref(), Some("socks5://127.0.0.1:1080"));
        // a bad value rejects the whole update
        assert!(b
            .update_session(&sid, Some("x".into()), None, some("ok"), some("ftp://h:1"))
            .is_err());
        assert_eq!(b.session(&sid).unwrap().name, MAIN);
        assert_eq!(
            b.session(&sid).unwrap().user_agent.as_deref(),
            Some("Mozilla/5.0 Test")
        );
        // absent = keep, "" or null = clear
        b.update_session(&sid, None, None, None, Some(None))
            .unwrap();
        assert_eq!(b.session(&sid).unwrap().proxy, None);
        assert!(b.session(&sid).unwrap().user_agent.is_some());
        b.update_session(&sid, None, None, some(" "), None).unwrap();
        assert_eq!(b.session(&sid).unwrap().user_agent, None);
        // proxy validation
        for ok in ["http://h:80", "https://a.b-c:8443", "socks5://[::1]:1080"] {
            assert!(valid_proxy(ok).is_ok(), "{ok}");
        }
        for bad in [
            "h:80",
            "http://h",
            "http://h:0",
            "http://u:p@h:1",
            "http://h:1/x",
            "http://h :1",
            "ftp://h:1",
            "http://h:99999",
            "http://:80",
        ] {
            assert!(valid_proxy(bad).is_err(), "{bad}");
        }
        assert!(valid_ua("a\nb").is_err() && valid_ua("").is_err());
        // global proxy setting: validated, "" / null clear
        let mut st = Settings::default();
        let set = |st: &mut Settings, p: Option<Option<&str>>| {
            st.apply(SettingsPatch {
                proxy: p.map(|x| x.map(String::from)),
                ..Default::default()
            })
        };
        set(&mut st, Some(Some("http://h:8080"))).unwrap();
        assert_eq!(st.proxy.as_deref(), Some("http://h:8080"));
        assert!(set(&mut st, Some(Some("nope"))).is_err());
        set(&mut st, None).unwrap();
        assert!(st.proxy.is_some(), "absent = unchanged");
        set(&mut st, Some(None)).unwrap();
        assert_eq!(st.proxy, None);
    }
}

#[cfg(test)]
mod bookmark_history_tests {
    use super::*;

    fn web_tab(b: &mut Browser, url: &str, mode: Option<SessionMode>, now: i64) -> String {
        let id = b.new_tab(Some(url), mode, None, None, now).unwrap();
        b.set_loading(&id, false);
        id
    }

    #[test]
    fn bookmark_toggles_and_rejects_non_web_pages() {
        let mut b = Browser::default();
        let t = web_tab(&mut b, "https://a.example/", None, 1);
        assert_eq!(b.toggle_bookmark(&t, 2), Ok(true));
        assert_eq!(b.bookmarks.len(), 1);
        assert_eq!(b.bookmarks[0].url, "https://a.example/");
        assert_eq!(b.toggle_bookmark(&t, 3), Ok(false));
        assert!(b.bookmarks.is_empty());
        let blank = b.new_tab(None, None, None, None, 4).unwrap();
        assert!(b.toggle_bookmark(&blank, 5).is_err());
        assert!(b.remove_bookmark("nope").is_err());
    }

    #[test]
    fn history_skips_temporary_sessions_and_non_web_pages() {
        let mut b = Browser::default();
        let normal = web_tab(&mut b, "https://a.example/", None, 1);
        let temp = web_tab(
            &mut b,
            "https://secret.example/",
            Some(SessionMode::Temporary),
            2,
        );
        b.record_visit(&normal, 10_000);
        b.record_visit(&temp, 10_000);
        let blank = b.new_tab(None, None, None, None, 3).unwrap();
        b.record_visit(&blank, 10_000);
        assert_eq!(
            b.history.len(),
            1,
            "temporary and blank tabs must not be recorded"
        );
        assert_eq!(b.history[0].url, "https://a.example/");
    }

    #[test]
    fn reload_within_a_minute_is_not_a_new_visit_and_cap_holds() {
        let mut b = Browser::default();
        let t = web_tab(&mut b, "https://a.example/", None, 1);
        b.record_visit(&t, 100_000);
        b.record_visit(&t, 120_000);
        assert_eq!(b.history.len(), 1);
        b.record_visit(&t, 200_000);
        assert_eq!(b.history.len(), 2);
        for i in 0..(HISTORY_MAX + 5) {
            b.history.insert(
                0,
                HistoryEntry {
                    id: i.to_string(),
                    url: "https://x.example/".into(),
                    title: String::new(),
                    at: 0,
                },
            );
        }
        b.history.truncate(HISTORY_MAX);
        assert_eq!(b.history.len(), HISTORY_MAX);
    }

    #[test]
    fn clear_history_ranges() {
        let mut b = Browser::default();
        let now = 10 * 86_400_000;
        let h = |at: i64| HistoryEntry {
            id: at.to_string(),
            url: "https://a.example/".into(),
            title: String::new(),
            at,
        };
        b.history = vec![
            h(now - 1_000),
            h(now - 5 * 3_600_000),
            h(now - 2 * 86_400_000),
        ];
        b.clear_history(HistoryRange::LastHour, now);
        assert_eq!(b.history.len(), 2);
        b.clear_history(HistoryRange::LastDay, now);
        assert_eq!(b.history.len(), 1);
        b.clear_history(HistoryRange::All, now);
        assert!(b.history.is_empty());
    }

    #[test]
    fn host_of_handles_ports_credentials_and_ipv6() {
        assert_eq!(
            host_of("https://A.Example:8443/x?q#f").as_deref(),
            Some("a.example")
        );
        assert_eq!(
            host_of("http://user:pw@b.example/").as_deref(),
            Some("b.example")
        );
        assert_eq!(host_of("https://[::1]:8080/").as_deref(), Some("[::1]"));
        assert_eq!(host_of("about:blank"), None);
        assert_eq!(host_of("data:text/html,x"), None);
        assert_eq!(host_of("https:///path"), None);
    }

    #[test]
    fn typed_http_is_upgraded_only_when_enabled() {
        let mut b = Browser::default();
        let t = web_tab(&mut b, "https://a.example/", None, 1);
        b.settings.https_upgrade = true;
        assert_eq!(
            b.navigate(&t, "http://plain.example/p", 2).unwrap(),
            "https://plain.example/p"
        );
        b.settings.https_upgrade = false;
        assert_eq!(
            b.navigate(&t, "http://plain.example/p", 3).unwrap(),
            "http://plain.example/p"
        );
    }

    #[test]
    fn site_zoom_stores_non_default_levels_only() {
        let mut b = Browser::default();
        b.set_site_zoom("a.example", Some(1.25));
        assert_eq!(b.site_zoom.get("a.example"), Some(&1.25));
        b.set_site_zoom("a.example", Some(1.0));
        assert!(!b.site_zoom.contains_key("a.example"));
    }
}

#[cfg(test)]
mod privacy_rule_tests {
    use super::*;

    #[test]
    fn userinfo_is_removed_only_from_the_authority() {
        assert_eq!(
            redact_userinfo("https://u:p@a.example/x?q=1"),
            "https://a.example/x?q=1"
        );
        assert_eq!(
            redact_userinfo("http://a.example/p@th"),
            "http://a.example/p@th"
        );
        assert_eq!(redact_userinfo("https://a.example"), "https://a.example");
    }

    #[test]
    fn new_tab_typed_http_is_upgraded_and_temporary_bookmark_refused() {
        let mut b = Browser::default();
        let t = b
            .new_tab(Some("http://plain.example/"), None, None, None, 1)
            .unwrap();
        assert_eq!(b.tab(&t).unwrap().url, "https://plain.example/");
        let tmp = b
            .new_tab(
                Some("https://secret.example/"),
                Some(SessionMode::Temporary),
                None,
                None,
                2,
            )
            .unwrap();
        assert!(b.toggle_bookmark(&tmp, 3).is_err());
        assert!(b.bookmarks.is_empty());
    }

    #[test]
    fn bookmark_stores_redacted_url() {
        let mut b = Browser::default();
        let t = b
            .new_tab(Some("https://u:p@a.example/"), None, None, None, 1)
            .unwrap();
        b.set_loading(&t, false);
        assert_eq!(b.toggle_bookmark(&t, 2), Ok(true));
        assert_eq!(b.bookmarks[0].url, "https://a.example/");
        assert_eq!(
            b.tab(&t).unwrap().url,
            "https://u:p@a.example/",
            "live tab keeps its real URL"
        );
    }

    #[test]
    fn https_upgrade_skips_local_lan_and_nondefault_port() {
        let up = |u: &str| upgrade_https(u.to_string(), true);
        assert_eq!(up("http://localhost:3000"), "http://localhost:3000");
        assert_eq!(up("http://127.0.0.1/"), "http://127.0.0.1/");
        assert_eq!(up("http://192.168.1.5/"), "http://192.168.1.5/");
        assert_eq!(up("http://10.0.0.2/"), "http://10.0.0.2/");
        assert_eq!(up("http://172.20.1.1/"), "http://172.20.1.1/");
        assert_eq!(up("http://router/"), "http://router/", "single-label host");
        assert_eq!(up("http://nas.local/"), "http://nas.local/");
        assert_eq!(up("http://[::1]:8080/"), "http://[::1]:8080/");
        assert_eq!(
            up("http://example.com:8080/"),
            "http://example.com:8080/",
            "non-default port"
        );
        assert_eq!(up("http://example.com/"), "https://example.com/");
        assert_eq!(up("http://example.com:80/"), "https://example.com:80/");
        assert_eq!(
            upgrade_https("http://example.com/".into(), false),
            "http://example.com/"
        );
    }

    #[test]
    fn stored_urls_drop_query_and_fragment() {
        assert_eq!(
            stored_url("https://u:p@a.example/reset?token=abc#x"),
            "https://a.example/reset"
        );
        assert_eq!(
            stored_url("https://a.example/search?q=rust"),
            "https://a.example/search"
        );
    }

    #[test]
    fn temporary_session_zoom_is_never_persisted() {
        let mut b = Browser::default();
        let normal = b
            .new_tab(Some("https://a.example/"), None, None, None, 1)
            .unwrap();
        let tmp = b
            .new_tab(
                Some("https://secret.example/"),
                Some(SessionMode::Temporary),
                None,
                None,
                2,
            )
            .unwrap();
        assert!(b.zoom_persists(&normal));
        assert!(!b.zoom_persists(&tmp));
        assert!(!b.zoom_persists("no-such-tab"));
    }
}
