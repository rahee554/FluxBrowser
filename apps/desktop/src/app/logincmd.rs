//! Saved passwords (OD-031, docs/IPC.md "Saved passwords"): what the page in front reports about its login fields,
//! the offer to fill, the question to save, and the commands of the settings page. Pages get no bridge: a script in
//! an isolated world answers one pending `Runtime.evaluate` and is asked again (login_page.js).
//! Nothing here logs an origin, a username or a password.
use super::*;
use crate::logins::{self, origin_of, Password, Seal};
use crate::vault::{Private, Public, Record};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::mpsc;

const PAGE_JS: &str = include_str!("login_page.js");
/// `Ev::Shortcut` with this name: a thread has put its answer into `LoginState::rx`.
pub(super) const WAKE: &str = "login_wake";

const FILL_AFTER: Duration = Duration::from_millis(300);
const BLUR_AFTER: Duration = Duration::from_millis(200);
const ASK_AFTER: Duration = Duration::from_secs(2);
const ASK_EVERY: Duration = Duration::from_secs(10);
const HOLD_FOR: Duration = Duration::from_secs(60);
const NAME_FOR: Duration = Duration::from_secs(5 * 60);
const CHECK_FOR: Duration = Duration::from_secs(2 * 60);
const CLIPBOARD_FOR: Duration = Duration::from_secs(30);
/// Wrong answers before the first pause, as in profilecmd.rs, with which the counter is shared.
const FREE_TRIES: u32 = 5;
const AUTH: &str = "secret_auth";
const FAILS: &str = "secret_fails";
const UNAVAILABLE: &str = "These passwords are not available";

#[derive(Deserialize, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Answer {
    Save,
    Never,
    No,
}

#[derive(Serialize, Debug)]
pub struct Item {
    id: String,
    scope: String,
    origin: String,
    username: String,
    created: i64,
    changed: i64,
    used: i64,
    never: bool,
}

#[derive(Serialize, Debug)]
pub struct OfferItem {
    id: String,
    scope: String,
    username: String,
    origin: String,
    exact: bool,
}

/// Window logical px.
#[derive(Serialize, Clone, Copy, PartialEq, Debug, Default)]
pub struct Spot {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

/// One answer of the script.
#[derive(Deserialize)]
struct Said {
    origin: String,
    events: Vec<PageEvent>,
}

/// What the script says.
#[derive(Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
enum PageEvent {
    Focus {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        kind: String,
        new: bool,
    },
    Blur,
    Moved,
    Submit {
        username: String,
        password: String,
    },
    User {
        username: String,
    },
}

/// CSS px of the main frame -> logical px of the window. `corner` = top left of the page area.
fn in_window(css: [f64; 4], zoom: f64, corner: (f64, f64)) -> Spot {
    let [x, y, w, h] = css.map(|v| if v.is_finite() { v * zoom } else { 0.0 });
    Spot {
        x: corner.0 + x,
        y: corner.1 + y,
        w,
        h,
    }
}

/// What goes there does not leave this computer.
fn on_this_computer(origin: &str) -> bool {
    let host = url::Url::parse(origin).ok();
    match host.as_ref().and_then(|u| u.host()) {
        Some(url::Host::Domain(d)) => d == "localhost" || d.ends_with(".localhost"),
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    }
}

/// The scope a tab belongs to: "" = the main tabs, else the id of a profile.
fn scope_of(b: &Browser, tab: &str) -> Option<String> {
    let t = b.tab(tab)?;
    let s = b.session(&t.session_id)?;
    let profile = |x: &Session| x.space.is_some().then(|| x.id.clone());
    let of = if s.temporary {
        // A private tab belongs to the profile whose tabs it is among.
        let owner = b.sessions.iter().find(|p| {
            p.space
                .as_ref()
                .is_some_and(|p| p.workspace_id == t.workspace_id)
        });
        owner.and_then(profile)
    } else if let Some(home) = &s.home {
        b.session(home).and_then(profile)
    } else {
        profile(s)
    };
    Some(of.unwrap_or_default())
}

/// Whether `scope` exists and may be used now. `key` = the Secret profile's private key is at hand.
fn scope_open(b: &Browser, scope: &str, key: bool) -> bool {
    if scope.is_empty() {
        return true;
    }
    match b.session(scope) {
        Some(s) if s.space.is_some() => match s.secret() {
            Some(x) => !x.locked && !x.disabled && key,
            None => true,
        },
        _ => false,
    }
}

/// Whether to ask about a submitted login: `None` = no, else the username and "a password changes".
fn question(
    store: &Store,
    scope: &str,
    seal: Seal,
    url: &str,
    username: &str,
    password: &Password,
) -> logins::Result<Option<(String, bool)>> {
    if store.login_is_never(scope, seal, url)? {
        return Ok(None);
    }
    let found = store.login_candidates(scope, seal, url)?;
    let mut name = username.to_string();
    // A change form often has no name field.
    if name.is_empty() {
        for c in found.iter().filter(|c| c.exact) {
            if store.login_password(scope, seal, &c.id)?.expose() == password.expose() {
                return Ok(None);
            }
        }
        let mut exact = found.iter().filter(|c| c.exact);
        if let (Some(one), None) = (exact.next(), exact.next()) {
            name.clone_from(&one.username);
        }
    }
    let mut update = false;
    for c in found.iter().filter(|c| c.username == name) {
        if store.login_password(scope, seal, &c.id)?.expose() == password.expose() {
            return Ok(None);
        }
        update |= c.exact;
    }
    Ok(Some((name, update)))
}

/// Documents of a tab that something is remembered about, by the id the engine gives each of them (its loader). Going
/// back can bring one of them back as it was.
#[derive(Default)]
struct Docs {
    /// Whether the document shown is one of them. True while the tab goes somewhere, until it is known where to.
    now: bool,
    seen: Vec<String>,
}

impl Docs {
    /// More than the engine keeps for going back.
    const MOST: usize = 32;

    fn add(&mut self, loader: &str) {
        self.now = true;
        self.remember(loader);
    }
    fn remember(&mut self, loader: &str) {
        if !loader.is_empty() && !self.seen.iter().any(|s| s == loader) {
            self.seen.push(loader.into());
            if self.seen.len() > Self::MOST {
                self.seen.remove(0);
            }
        }
    }
    fn goes(&mut self) {
        self.now = !self.seen.is_empty() || self.now;
    }
    fn shows(&mut self, loader: &str, going: bool) {
        // On the way somewhere the old document is still there: that says nothing about the next one.
        self.now = self.seen.iter().any(|s| s == loader) || (going && self.now);
    }
}

#[derive(Default)]
struct TabDocs {
    /// Counts the navigations, so that a late answer is not taken for the current document.
    starts: u32,
    /// Between the start of a navigation and its new document (or its end without one).
    going: bool,
    /// The document shown is already known as one an agent was in.
    noted: bool,
    /// A password was filled in or sent there: closed to agents.
    password: Docs,
    /// An agent, or a request rule of one, had its hands on them: no password is filled in there.
    agent: Docs,
}

impl TabDocs {
    fn start(&mut self) {
        self.starts = self.starts.wrapping_add(1);
        (self.going, self.noted) = (true, false);
        self.password.goes();
        self.agent.goes();
    }
    fn arrived(&mut self) {
        (self.going, self.noted) = (false, false);
    }
    fn shows(&mut self, loader: &str) {
        self.password.shows(loader, self.going);
        self.agent.shows(loader, self.going);
    }
}

struct Offer {
    tab: String,
    origin: String,
    spot: Spot,
    /// (login id, scope)
    ids: Vec<(String, String)>,
    shown: Instant,
    close_at: Option<Instant>,
}

impl Offer {
    fn allows(&self, tab: &str, scope: &str, id: &str, now: Instant) -> bool {
        self.tab == tab
            && now.duration_since(self.shown) >= FILL_AFTER
            && self.ids.iter().any(|(i, s)| i == id && s == scope)
    }
}

struct Candidate {
    ask: u64,
    tab: String,
    scope: String,
    origin: String,
    username: String,
    password: Password,
    until: Instant,
    ask_at: Option<Instant>,
    asked: bool,
}

/// The script in the page of one tab.
struct Armed {
    tab: String,
    /// Of the document the script is in.
    loader: String,
    frame_origin: String,
    context: i64,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Op {
    Reveal,
    Copy,
    Export,
}

impl Op {
    fn name(self) -> &'static str {
        match self {
            Op::Reveal => "login_reveal",
            Op::Copy => "login_copy",
            Op::Export => "logins_export",
        }
    }
}

struct Wanted {
    op: Op,
    scope: String,
    id: String,
}

enum Done {
    Hello(Wanted, platform::Hello),
    Pin(Wanted, Result<bool, ()>),
}

pub struct LoginState {
    /// Private key of the Secret profile while it is open.
    secret_key: Option<Private>,
    armed: Option<Armed>,
    /// Counts the arming calls, so that a late answer is not taken for the current one.
    generation: u64,
    offer: Option<Offer>,
    candidates: Vec<Candidate>,
    next_ask: u64,
    asked_at: HashMap<String, Instant>,
    /// Username-first logins: tab -> (origin, username, when).
    names: HashMap<String, (String, String, Instant)>,
    docs: HashMap<String, TabDocs>,
    verified: HashMap<String, Instant>,
    /// Windows said it cannot check the user, so the user's own "sure" counts.
    no_hello: bool,
    busy: bool,
    listed: bool,
    clipboard: Option<(u32, Instant)>,
    tx: mpsc::Sender<Done>,
    rx: mpsc::Receiver<Done>,
}

impl Default for LoginState {
    fn default() -> Self {
        let (tx, rx) = mpsc::channel();
        LoginState {
            secret_key: None,
            armed: None,
            generation: 0,
            offer: None,
            candidates: vec![],
            next_ask: 0,
            asked_at: Default::default(),
            names: Default::default(),
            docs: Default::default(),
            verified: Default::default(),
            no_hello: false,
            busy: false,
            listed: false,
            clipboard: None,
            tx,
            rx,
        }
    }
}

impl LoginState {
    pub(super) fn due(&self) -> Option<Instant> {
        let asks = self
            .candidates
            .iter()
            .flat_map(|c| [Some(c.until), c.ask_at.filter(|_| !c.asked)]);
        asks.chain([
            self.offer.as_ref().and_then(|o| o.close_at),
            self.clipboard.map(|c| c.1),
        ])
        .flatten()
        .min()
    }
}

impl App {
    /// From the fill, or the submit of a password, while its document is there: agents must not read it.
    pub(crate) fn login_shields(&self, tab: &str) -> bool {
        self.logins.docs.get(tab).is_some_and(|d| d.password.now)
    }

    fn login_docs(&mut self, tab: &str) -> &mut TabDocs {
        let loading = self.net.booting(tab)
            || self
                .b
                .tab(tab)
                .is_some_and(|t| t.state == TabState::Loading);
        let new = || TabDocs {
            going: loading,
            ..Default::default()
        };
        self.logins.docs.entry(tab.into()).or_insert_with(new)
    }

    fn login_shield(&mut self, tab: &str, loader: &str) {
        let d = self.login_docs(tab);
        d.password.add(loader);
        // What the page sent while the password was typed.
        if let Some(t) = self.net.tabs.get_mut(tab) {
            t.forget_bodies(10.0);
        }
        self.login_look(tab);
    }

    /// An agent runs something in the page: what it leaves there could read a password filled in later.
    pub(super) fn login_agent_in(&mut self, tab: &str) {
        let d = self.login_docs(tab);
        if d.noted {
            return;
        }
        d.agent.now = true;
        let t = tab.to_string();
        self.cdp(tab, "Page.getFrameTree", json!({}), move |app, r| {
            app.login_agent_was_in(&t, r);
            // The document can have changed between the question and the script. The script is sent by now, so the
            // second answer has the document it runs in, or a later one.
            let t2 = t.clone();
            app.cdp(&t, "Page.getFrameTree", json!({}), move |app, r| {
                app.login_agent_was_in(&t2, r);
                app.login_look(&t2);
            });
        });
    }

    fn login_agent_was_in(&mut self, tab: &str, r: Result<Value, String>) {
        let loader = r.ok().and_then(|v| loader_of(&v));
        if let (Some(d), Some(l)) = (self.logins.docs.get_mut(tab), loader) {
            d.agent.remember(&l);
            d.noted = !d.going;
        }
    }

    /// The document that request `id` brings is of an agent's making. For a page, that is the id of its loader.
    pub(super) fn login_agent_made(&mut self, tab: &str, id: &str) {
        let d = self.login_docs(tab);
        d.agent.remember(id);
        self.login_agent_in(tab);
    }

    /// Which document is there now? A navigation can end without a new one (a download, an empty answer), and going
    /// back can show an old one again.
    pub(super) fn login_look(&mut self, tab: &str) {
        let Some(starts) = self.logins.docs.get(tab).map(|d| d.starts) else {
            return;
        };
        let t = tab.to_string();
        self.cdp(tab, "Page.getFrameTree", json!({}), move |app, r| {
            let Some(loader) = r.ok().and_then(|v| loader_of(&v)) else {
                return;
            };
            if let Some(d) = app.logins.docs.get_mut(&t).filter(|d| d.starts == starts) {
                d.shows(&loader);
            }
        });
    }

    /// The new document is there, or the navigation ended without one.
    pub(super) fn login_arrived(&mut self, tab: &str) {
        if let Some(d) = self.logins.docs.get_mut(tab) {
            d.arrived();
        }
        self.login_look(tab);
    }

    /// The private key of the Secret profile, from where its password was checked. Without it the profile's
    /// passwords stay closed.
    pub(super) fn login_secret_opened(&mut self, key: Private) {
        self.logins.secret_key = Some(key);
    }

    fn login_on(&self) -> bool {
        self.b.settings.privacy.password_manager
    }

    fn secret_public(&self) -> Option<Public> {
        let j = self.store.kv_get(AUTH).ok().flatten()?;
        serde_json::from_str::<Record>(&j).ok()?.public()
    }

    /// Run `f` with the seal of `scope`; `None` while the scope is not open.
    fn sealed<T>(&self, scope: &str, f: impl FnOnce(&Store, Seal) -> T) -> Option<T> {
        let key = self.logins.secret_key.as_ref();
        if !scope_open(&self.b, scope, key.is_some()) {
            return None;
        }
        if self
            .b
            .session(scope)
            .and_then(|s| s.secret().map(|_| ()))
            .is_none()
        {
            return Some(f(&self.store, Seal::Own));
        }
        let public = self.secret_public()?;
        let seal = Seal::Vault {
            public: &public,
            private: key,
        };
        Some(f(&self.store, seal))
    }

    // ---------- the script ----------

    /// The tab whose page is to be listened to.
    fn login_wanted(&self) -> Option<String> {
        if !self.login_on() {
            return None;
        }
        let id = self.b.active_tab_id.clone()?;
        let t = self.b.tab(&id)?;
        let web = t.url.starts_with("http://") || t.url.starts_with("https://");
        let agent = self.net.agent.recent(&id) && !self.net.agent.taken(&id);
        let ok = web && !agent && !self.b.tab_locked(&id) && self.b.shows_page(&id);
        (ok && self.views.get(&id).is_some()).then_some(id)
    }

    /// From `finish`: follow the tab in front, the lock and the switch.
    pub(super) fn login_sync(&mut self) {
        self.login_lock_sync();
        if !self.login_on() {
            let tabs: Vec<String> = self
                .logins
                .candidates
                .iter()
                .map(|c| c.tab.clone())
                .collect();
            for t in tabs {
                self.login_drop(&t);
            }
        }
        let wanted = self.login_wanted();
        if self.logins.armed.as_ref().map(|a| &a.tab) != wanted.as_ref() {
            self.login_disarm();
            if let Some(t) = wanted {
                self.login_arm(&t);
            }
        }
        let b = &self.b;
        self.logins.docs.retain(|t, _| b.tab(t).is_some());
        self.logins.names.retain(|t, _| b.tab(t).is_some());
        self.logins.asked_at.retain(|t, _| b.tab(t).is_some());
    }

    /// Everything of a locked Secret profile goes.
    fn login_lock_sync(&mut self) {
        let Some(s) = self.b.secret() else {
            self.logins.secret_key = None;
            return;
        };
        if !s.locked() {
            return;
        }
        let id = s.id.clone();
        self.logins.secret_key = None;
        self.logins.verified.remove(&id);
        let mut tabs: Vec<String> = self
            .logins
            .candidates
            .iter()
            .filter(|c| c.scope == id || self.b.tab_locked(&c.tab))
            .map(|c| c.tab.clone())
            .collect();
        tabs.extend(
            self.logins
                .offer
                .iter()
                .filter(|o| self.b.tab_locked(&o.tab) || o.ids.iter().any(|i| i.1 == id))
                .map(|o| o.tab.clone()),
        );
        for t in tabs {
            self.login_drop(&t);
        }
        let b = &self.b;
        self.logins.names.retain(|t, _| !b.tab_locked(t));
    }

    /// Forget what waits for a tab, and tell the chrome.
    fn login_drop(&mut self, tab: &str) {
        self.login_close(Some(tab));
        let gone: Vec<(u64, bool)> = self
            .logins
            .candidates
            .iter()
            .filter(|c| c.tab == tab)
            .map(|c| (c.ask, c.asked))
            .collect();
        self.logins.candidates.retain(|c| c.tab != tab);
        if gone.iter().any(|g| g.1) {
            self.login_withdraw(tab);
        }
    }

    fn login_withdraw(&self, tab: &str) {
        self.send(&Msg::LoginAsk {
            ask: None,
            tab_id: tab,
            origin: "",
            username: "",
            update: false,
        });
    }

    fn login_close(&mut self, tab: Option<&str>) {
        if let Some(o) = self
            .logins
            .offer
            .take_if(|o| tab.is_none_or(|t| o.tab == t))
        {
            self.send(&Msg::LoginOffer {
                tab_id: &o.tab,
                rect: Spot::default(),
                insecure: false,
                items: &[],
            });
        }
    }

    fn login_disarm(&mut self) {
        self.login_close(None);
        if let Some(a) = self.logins.armed.take() {
            self.logins.generation += 1;
            let p = json!({"contextId": a.context, "expression": format!("({PAGE_JS})('stop')")});
            if a.context != 0 && self.views.get(&a.tab).is_some() {
                self.cdp(&a.tab, "Runtime.evaluate", p, |_, _| {});
            }
        }
    }

    /// Put the script into the document the tab shows now, unless it is there.
    pub(super) fn login_arm(&mut self, tab: &str) {
        if self.login_wanted().as_deref() != Some(tab) {
            return;
        }
        let gen = self.logins.generation;
        let t = tab.to_string();
        self.cdp(tab, "Page.getFrameTree", json!({}), move |app, r| {
            if gen != app.logins.generation || app.login_wanted().as_deref() != Some(t.as_str()) {
                return;
            }
            let Some((frame, loader, origin)) = r.ok().and_then(|v| main_frame(&v)) else {
                return;
            };
            if let Some(a) = app.logins.armed.as_ref().filter(|a| a.tab == t) {
                if a.loader == loader {
                    return;
                }
            }
            app.login_close(Some(&t));
            app.logins.generation += 1;
            let gen = app.logins.generation;
            app.logins.armed = Some(Armed {
                tab: t.clone(),
                loader,
                frame_origin: origin,
                context: 0,
            });
            let p = json!({"frameId": frame, "worldName": "flux-login"});
            let t2 = t.clone();
            app.cdp(&t, "Page.createIsolatedWorld", p, move |app, r| {
                if gen != app.logins.generation {
                    return;
                }
                let ctx = r.ok().and_then(|v| v["executionContextId"].as_i64());
                let Some(a) = app.logins.armed.as_mut() else {
                    return;
                };
                let Some(c) = ctx else {
                    app.logins.armed = None;
                    return;
                };
                a.context = c;
                // Is it in the document it was made for? Another one can have come in between.
                let t3 = t2.clone();
                app.cdp(&t2, "Page.getFrameTree", json!({}), move |app, r| {
                    if gen != app.logins.generation {
                        return;
                    }
                    let now = r.ok().and_then(|v| loader_of(&v));
                    if app.logins.armed.as_ref().map(|a| &a.loader) == now.as_ref() {
                        app.login_listen(&t3, c, gen);
                    } else {
                        app.logins.armed = None;
                        app.login_arm(&t3);
                    }
                });
            });
        });
    }

    /// Wait for the next events of the script.
    fn login_listen(&mut self, tab: &str, context: i64, gen: u64) {
        let p = json!({
            "contextId": context, "awaitPromise": true, "returnByValue": true,
            "expression": format!("({PAGE_JS})('next')"),
        });
        let t = tab.to_string();
        // Taken now: the next document may be armed before this one's last answer is here.
        let Some((origin, loader)) = self
            .logins
            .armed
            .as_ref()
            .map(|a| (a.frame_origin.clone(), a.loader.clone()))
        else {
            return;
        };
        self.cdp(tab, "Runtime.evaluate", p, move |app, r| {
            let events = r
                .ok()
                .and_then(|v| platform::cdp_result(&v).ok())
                .and_then(|v| serde_json::from_value::<Said>(v).ok())
                // The script can land in a document that came a moment later than the one it was made for.
                .filter(|s| origin_of(&s.origin).is_ok_and(|o| o == origin))
                .map(|s| s.events);
            let current = gen == app.logins.generation;
            let Some(events) = events else {
                // The document is gone. The next one arms again.
                if current {
                    app.logins.armed = None;
                }
                return;
            };
            // At once: the request with the password is right behind.
            if app.login_on() && events.iter().any(|e| matches!(e, PageEvent::Submit { .. })) {
                app.login_shield(&t, &loader);
            }
            // Ask Rust's view of the page again: the answer belongs to the document only while it is there.
            let t2 = t.clone();
            app.cdp(&t, "Page.getFrameTree", json!({}), move |app, r| {
                let now = r.ok().and_then(|v| main_frame(&v));
                let same = now.as_ref().is_some_and(|f| f.2 == origin);
                for e in events {
                    // After a submit the tab may be on another site already.
                    if same || matches!(e, PageEvent::Submit { .. } | PageEvent::User { .. }) {
                        app.login_event(&t2, &origin, e);
                    }
                }
                if gen == app.logins.generation {
                    app.login_listen(&t2, context, gen);
                }
            });
        });
    }

    fn login_event(&mut self, tab: &str, origin: &str, e: PageEvent) {
        if !self.login_on() || self.b.tab_locked(tab) || origin_of(origin).is_err() {
            return;
        }
        match e {
            PageEvent::Focus {
                x,
                y,
                w,
                h,
                kind,
                new,
            } => {
                tracing::debug!("login: field in focus ({kind})");
                if new {
                    return self.login_close(Some(tab));
                }
                self.login_offer(tab, origin, [x, y, w, h]);
            }
            PageEvent::Blur => {
                if let Some(o) = self.logins.offer.as_mut().filter(|o| o.tab == tab) {
                    o.close_at = Some(Instant::now() + BLUR_AFTER);
                    self.flush_wake();
                }
            }
            PageEvent::Moved => self.login_close(Some(tab)),
            PageEvent::User { username } => {
                if username.len() <= logins::MAX_USERNAME {
                    let v = (origin.to_string(), username, Instant::now());
                    self.logins.names.insert(tab.to_string(), v);
                }
            }
            PageEvent::Submit { username, password } => {
                self.login_submitted(tab, origin, username, Password::new(password))
            }
        }
    }

    /// Timers are read by the event loop after each event, so there is nothing to do but to have one.
    fn flush_wake(&self) {
        let _ = self.proxy.send_event(Ev::Shortcut(WAKE));
    }

    fn login_offer(&mut self, tab: &str, origin: &str, css: [f64; 4]) {
        if self.b.active_tab_id.as_deref() != Some(tab) {
            return;
        }
        let Some(scope) = scope_of(&self.b, tab) else {
            return;
        };
        let found = self.sealed(&scope, |s, seal| s.login_candidates(&scope, seal, origin));
        let found = match found {
            Some(Ok(f)) => f,
            Some(Err(e)) => {
                tracing::warn!("login: candidates not read: {e}");
                vec![]
            }
            None => vec![],
        };
        tracing::debug!("login: {} candidates", found.len());
        if found.is_empty() {
            return self.login_close(Some(tab));
        }
        let plain = origin.starts_with("http:");
        let items: Vec<OfferItem> = found
            .into_iter()
            .filter(|c| c.exact || !plain)
            .map(|c| OfferItem {
                id: c.id,
                scope: scope.clone(),
                username: c.username,
                origin: c.origin,
                exact: c.exact,
            })
            .collect();
        let l = &self.views.layout;
        let corner = if self.views.page_full {
            (0.0, 0.0)
        } else {
            (l.left, l.top)
        };
        let zoom = self.zoom.get(tab).copied().unwrap_or(1.0);
        let spot = in_window(css, zoom, corner);
        let ids: Vec<(String, String)> = items
            .iter()
            .map(|i| (i.id.clone(), i.scope.clone()))
            .collect();
        // The same offer again (the field got its focus back) keeps its age.
        let shown = self
            .logins
            .offer
            .as_ref()
            .filter(|o| o.tab == tab && o.spot == spot && o.ids == ids)
            .map_or_else(Instant::now, |o| o.shown);
        self.send(&Msg::LoginOffer {
            tab_id: tab,
            rect: spot,
            insecure: plain && !on_this_computer(origin),
            items: &items,
        });
        self.logins.offer = Some(Offer {
            tab: tab.into(),
            origin: origin.into(),
            spot,
            ids,
            shown,
            close_at: None,
        });
    }

    fn login_submitted(&mut self, tab: &str, origin: &str, mut username: String, pw: Password) {
        if pw.expose().is_empty() {
            return;
        }
        self.login_close(Some(tab));
        let Some(scope) = scope_of(&self.b, tab) else {
            return;
        };
        let private = self
            .b
            .tab(tab)
            .and_then(|t| self.b.session(&t.session_id))
            .is_none_or(|s| s.temporary);
        if private || self.sealed(&scope, |_, _| ()).is_none() {
            return;
        }
        if username.is_empty() {
            if let Some((o, name, at)) = self.logins.names.get(tab) {
                if o == origin && at.elapsed() < NAME_FOR {
                    username.clone_from(name);
                }
            }
        }
        tracing::debug!("login: submit candidate received");
        let now = Instant::now();
        // Enter, click and submit report the same: the latest one counts, the question stays where it was.
        let mut ask_at = now + ASK_AFTER;
        if let Some(i) = self.logins.candidates.iter().position(|c| c.tab == tab) {
            let old = self.logins.candidates.remove(i);
            ask_at = old.ask_at.unwrap_or(ask_at);
            if old.asked {
                self.login_withdraw(tab);
                ask_at = now + ASK_AFTER;
            }
        }
        self.logins.next_ask += 1;
        self.logins.candidates.push(Candidate {
            ask: self.logins.next_ask,
            tab: tab.into(),
            scope,
            origin: origin.into(),
            username,
            password: pw,
            until: now + HOLD_FOR,
            ask_at: Some(ask_at),
            asked: false,
        });
        self.flush_wake();
    }

    /// A new document is there.
    pub(super) fn login_loaded(&mut self, tab: &str, finished: bool) {
        if finished {
            let now = Instant::now();
            for c in &mut self.logins.candidates {
                if c.tab == tab && !c.asked {
                    c.ask_at = Some(now);
                }
            }
            self.login_arrived(tab);
        } else if let Some(d) = self.logins.docs.get_mut(tab) {
            d.start();
        }
        self.login_arm(tab);
    }

    pub(super) fn login_navigated(&mut self, tab: &str) {
        self.login_close(Some(tab));
    }

    // ---------- timers and threads ----------

    pub(super) fn login_due(&mut self) {
        let now = Instant::now();
        if self
            .logins
            .offer
            .as_ref()
            .and_then(|o| o.close_at)
            .is_some_and(|t| now >= t)
        {
            self.login_close(None);
        }
        if self.logins.clipboard.is_some_and(|c| now >= c.1) {
            self.login_clipboard_clear();
        }
        let old: Vec<String> = self
            .logins
            .candidates
            .iter()
            .filter(|c| now >= c.until)
            .map(|c| c.tab.clone())
            .collect();
        for t in old {
            self.login_drop(&t);
        }
        let ready: Vec<u64> = self
            .logins
            .candidates
            .iter()
            .filter(|c| !c.asked && c.ask_at.is_some_and(|t| now >= t))
            .map(|c| c.ask)
            .collect();
        for ask in ready {
            self.login_ask(ask, now);
        }
    }

    fn login_ask(&mut self, ask: u64, now: Instant) {
        let Some(i) = self.logins.candidates.iter().position(|c| c.ask == ask) else {
            return;
        };
        let c = &self.logins.candidates[i];
        let soon = self
            .logins
            .asked_at
            .get(&c.tab)
            .is_some_and(|t| now.duration_since(*t) < ASK_EVERY);
        let q = self.sealed(&c.scope, |s, seal| {
            question(s, &c.scope, seal, &c.origin, &c.username, &c.password)
        });
        let q = match q {
            Some(Ok(q)) => q,
            Some(Err(e)) => {
                tracing::warn!("login: not asked: {e}");
                None
            }
            None => None,
        };
        let Some((username, update)) = q.filter(|_| !soon) else {
            tracing::debug!("login: nothing to ask");
            self.logins.candidates.remove(i);
            return;
        };
        let c = &mut self.logins.candidates[i];
        c.asked = true;
        c.username = username;
        let (tab, origin, username) = (c.tab.clone(), c.origin.clone(), c.username.clone());
        self.logins.asked_at.insert(tab.clone(), now);
        tracing::debug!("login: asking to save (update: {update})");
        self.send(&Msg::LoginAsk {
            ask: Some(ask),
            tab_id: &tab,
            origin: &origin,
            username: &username,
            update,
        });
    }

    fn login_clipboard_clear(&mut self) {
        if let Some((seq, _)) = self.logins.clipboard.take() {
            platform::clear_clipboard_if(seq);
        }
    }

    pub(super) fn login_exit(&mut self) {
        self.login_clipboard_clear();
    }

    pub(super) fn login_woken(&mut self) {
        while let Ok(d) = self.logins.rx.try_recv() {
            self.logins.busy = false;
            match d {
                Done::Hello(w, r) => match r {
                    platform::Hello::Yes => self.login_verified(w),
                    platform::Hello::No => {
                        self.login_result(w.op.name(), Err("Windows could not confirm it is you"))
                    }
                    platform::Hello::Unavailable => {
                        self.logins.no_hello = true;
                        self.login_need(w.op, "sure");
                    }
                },
                Done::Pin(w, Ok(true)) => {
                    self.store.kv_del(FAILS);
                    self.login_verified(w);
                }
                Done::Pin(w, Ok(false)) => {
                    self.login_result(w.op.name(), Err("Wrong PIN or password"))
                }
                Done::Pin(w, Err(())) => {
                    self.store.kv_del(FAILS);
                    self.login_result(w.op.name(), Err("The password cannot be checked"))
                }
            }
        }
    }

    // ---------- commands ----------

    fn login_result(&self, op: &str, r: Result<(), &str>) {
        self.send(&Msg::LoginResult {
            op,
            ok: r.is_ok(),
            error: r.err(),
            need: None,
            added: None,
            updated: None,
            skipped: None,
        });
    }

    fn login_need(&self, op: Op, need: &str) {
        self.send(&Msg::LoginResult {
            op: op.name(),
            ok: false,
            error: None,
            need: Some(need),
            added: None,
            updated: None,
            skipped: None,
        });
    }

    fn login_send_list(&mut self) {
        let mut scopes = vec![String::new()];
        scopes.extend(
            self.b
                .sessions
                .iter()
                .filter(|s| s.space.is_some())
                .map(|s| s.id.clone()),
        );
        let mut items = vec![];
        let mut error = None;
        for scope in scopes {
            match self.sealed(&scope, |s, seal| s.login_list(&scope, seal)) {
                Some(Ok(list)) => items.extend(list.into_iter().map(|l| Item {
                    id: l.id,
                    scope: scope.clone(),
                    origin: l.origin,
                    username: l.username,
                    created: l.created,
                    changed: l.changed,
                    used: l.used,
                    never: l.never,
                })),
                Some(Err(e)) => error = Some(e.to_string()),
                None => {}
            }
        }
        self.send(&Msg::Logins {
            items: &items,
            error: error.as_deref(),
        });
    }

    fn login_changed(&mut self) {
        if self.logins.listed {
            self.login_send_list();
        }
    }

    /// Answer a change: the result, then the new list.
    fn login_done(&mut self, op: &str, r: Option<logins::Result<()>>) {
        match r {
            Some(Ok(())) => {
                self.login_result(op, Ok(()));
                self.login_changed();
            }
            Some(Err(e)) => self.login_result(op, Err(&e.to_string())),
            None => self.login_result(op, Err(UNAVAILABLE)),
        }
    }

    pub(super) fn login_cmd(&mut self, cmd: Cmd) {
        match cmd {
            Cmd::LoginsList {} => {
                self.logins.listed = true;
                self.login_send_list();
            }
            Cmd::LoginFill {
                tab_id,
                scope,
                login_id,
            } => self.login_fill(tab_id, scope, login_id),
            Cmd::LoginSave {
                ask,
                answer,
                username,
            } => self.login_save(ask, answer, username),
            Cmd::LoginPut {
                scope,
                login_id,
                url,
                username,
                password,
            } => {
                let pw = password.map(|p| Password::new(p.text().into()));
                let r = self.sealed(&scope, |s, seal| {
                    put(s, &scope, seal, login_id.as_deref(), &url, &username, pw)
                });
                self.login_done("login_put", r);
            }
            Cmd::LoginDelete { scope, login_id } => {
                let r = self.sealed(&scope, |s, seal| s.login_delete(&scope, seal, &login_id));
                self.login_done("login_delete", r);
            }
            Cmd::LoginReveal {
                scope,
                login_id,
                pin,
                sure,
            } => self.login_protected(Op::Reveal, scope, login_id, pin, sure),
            Cmd::LoginCopy {
                scope,
                login_id,
                pin,
                sure,
            } => self.login_protected(Op::Copy, scope, login_id, pin, sure),
            Cmd::LoginsExport { scope, pin, sure } => {
                self.login_protected(Op::Export, scope, String::new(), pin, sure)
            }
            Cmd::LoginsImport { scope } => self.logins_import(scope),
            _ => {}
        }
    }

    /// Whether an agent could read along in this page. The user is told, and gets a clean page where that helps.
    fn login_agents_there(&mut self, tab: &str) -> bool {
        if self.agent_changes_requests(tab) {
            self.toast(
                "info",
                "Not filled in: an agent can change what this page loads. Turn off its request rules and the interceptor first.",
            );
            return true;
        }
        let used = self.logins.docs.get(tab).is_some_and(|d| d.agent.now);
        if used {
            self.toast(
                "info",
                "An agent has used this page, so it was loaded again. Choose the password once more.",
            );
            self.nav(tab, "reload");
        }
        used
    }

    fn login_fill(&mut self, tab: String, scope: String, id: String) {
        let allowed = self
            .logins
            .offer
            .as_ref()
            .is_some_and(|o| o.allows(&tab, &scope, &id, Instant::now()));
        if !allowed
            || self.login_wanted().as_deref() != Some(tab.as_str())
            || scope_of(&self.b, &tab).as_deref() != Some(scope.as_str())
        {
            tracing::debug!("login: fill refused");
            return;
        }
        let origin = self
            .logins
            .offer
            .as_ref()
            .map(|o| o.origin.clone())
            .unwrap_or_default();
        self.login_close(Some(&tab));
        if self.login_agents_there(&tab) {
            return;
        }
        let t = tab.clone();
        self.cdp(&tab, "Page.getFrameTree", json!({}), move |app, r| {
            let now = r.ok().and_then(|v| main_frame(&v));
            let Some((context, loader)) = app
                .logins
                .armed
                .as_ref()
                .filter(|a| a.tab == t && a.context != 0)
                .filter(|a| {
                    now.as_ref()
                        .is_some_and(|f| f.1 == a.loader && f.2 == origin)
                })
                .map(|a| (a.context, a.loader.clone()))
            else {
                return;
            };
            if app.login_agents_there(&t) {
                return;
            }
            let got = app.sealed(&scope, |s, seal| {
                let c = s
                    .login_candidates(&scope, seal, &origin)?
                    .into_iter()
                    .find(|c| c.id == id && (c.exact || origin.starts_with("https:")))
                    .ok_or(logins::Error::NotFound)?;
                let password = s.login_password(&scope, seal, &id)?;
                // Not worth failing a fill for.
                let _ = s.login_touch(&scope, seal, &id);
                Ok::<_, logins::Error>((c.username, password))
            });
            let Some(Ok((username, password))) = got else {
                return app.toast("error", "The password could not be filled in");
            };
            let arg =
                json!({"origin": origin, "username": username, "password": password.expose()});
            let p = json!({
                "contextId": context, "returnByValue": true,
                "expression": format!("({PAGE_JS})('fill',{arg})"),
            });
            app.login_shield(&t, &loader);
            app.cdp(&t, "Runtime.evaluate", p, |_, r| {
                let filled = r
                    .ok()
                    .and_then(|v| platform::cdp_result(&v).ok())
                    .and_then(|v| v.as_bool());
                tracing::debug!("login: filled: {}", filled == Some(true));
            });
        });
    }

    fn login_save(&mut self, ask: u64, answer: Answer, username: Option<String>) {
        let Some(i) = self
            .logins
            .candidates
            .iter()
            .position(|c| c.ask == ask && c.asked)
        else {
            return;
        };
        let c = self.logins.candidates.remove(i);
        let name = username.unwrap_or_else(|| c.username.clone());
        let r = match answer {
            Answer::No => return,
            Answer::Never => self.sealed(&c.scope, |s, seal| {
                s.login_set_never(&c.scope, seal, &c.origin, true)
            }),
            Answer::Save => self.sealed(&c.scope, |s, seal| {
                s.login_put(&c.scope, seal, &c.origin, &name, &c.password)
                    .map(|_| ())
            }),
        };
        match r {
            Some(Ok(())) => self.login_changed(),
            Some(Err(e)) => self.toast("error", &e.to_string()),
            None => self.toast("error", UNAVAILABLE),
        }
    }

    /// Showing, copying and exporting: first make sure it is the user.
    fn login_protected(
        &mut self,
        op: Op,
        scope: String,
        id: String,
        pin: Option<sessionio::Secret>,
        sure: bool,
    ) {
        if self.sealed(&scope, |_, _| ()).is_none() {
            return self.login_result(op.name(), Err(UNAVAILABLE));
        }
        if self.logins.busy {
            return;
        }
        let w = Wanted { op, scope, id };
        if self
            .logins
            .verified
            .get(&w.scope)
            .is_some_and(|t| t.elapsed() < CHECK_FOR)
        {
            return self.login_run(w);
        }
        let secret = self.b.session(&w.scope).and_then(Session::secret).is_some();
        let (tx, proxy) = (self.logins.tx.clone(), self.proxy.clone());
        let wake = move |d| {
            let _ = tx.send(d);
            let _ = proxy.send_event(Ev::Shortcut(WAKE));
        };
        if secret {
            let Some(pin) = pin else {
                return self.login_need(op, "pin");
            };
            let record = match self.login_try() {
                Ok(r) => r,
                Err(e) => return self.login_result(op.name(), Err(&e)),
            };
            self.logins.busy = true;
            std::thread::spawn(move || {
                let r = record.open(pin.text()).map(|k| k.is_some());
                wake(Done::Pin(w, r.map_err(|_| ())));
            });
        } else if sure && self.logins.no_hello {
            self.login_verified(w);
        } else {
            use tao::platform::windows::WindowExtWindows;
            self.logins.busy = true;
            platform::hello(
                self.win.hwnd(),
                "Flux wants to show a saved password",
                move |r| wake(Done::Hello(w, r)),
            );
        }
    }

    /// Count a try at the PIN before it is checked, with the pauses of the unlock (profilecmd.rs).
    fn login_try(&mut self) -> Result<Record, String> {
        #[derive(Serialize, Deserialize, Default)]
        struct Fails {
            n: u32,
            until: i64,
        }
        let read = |k: &str| self.store.kv_get(k).ok().flatten();
        let now = now_ms();
        let mut f: Fails = read(FAILS)
            .and_then(|j| serde_json::from_str(&j).ok())
            .unwrap_or_default();
        if f.until > now {
            let s = (f.until - now + 999) / 1000;
            return Err(format!("Too many tries. Wait {s} seconds"));
        }
        let record = read(AUTH)
            .and_then(|j| serde_json::from_str(&j).ok())
            .ok_or("The password cannot be checked")?;
        f.n = f.n.saturating_add(1);
        f.until = now + pause_ms(f.n);
        let saved = serde_json::to_string(&f).unwrap_or_default();
        self.store
            .kv_set(FAILS, &saved)
            .map_err(|_| "The password cannot be checked now")?;
        Ok(record)
    }

    fn login_verified(&mut self, w: Wanted) {
        self.logins.verified.insert(w.scope.clone(), Instant::now());
        self.login_run(w);
    }

    fn login_run(&mut self, w: Wanted) {
        let op = w.op.name();
        if w.op == Op::Export {
            return self.logins_export(w.scope);
        }
        let got = self.sealed(&w.scope, |s, seal| s.login_password(&w.scope, seal, &w.id));
        match got {
            Some(Ok(p)) if w.op == Op::Reveal => self.send(&Msg::LoginRevealed {
                login_id: &w.id,
                password: ipc::Hidden(p.expose()),
            }),
            Some(Ok(p)) => match platform::copy_secret(p.expose()) {
                Some(seq) => {
                    self.logins.clipboard = Some((seq, Instant::now() + CLIPBOARD_FOR));
                    self.login_result(op, Ok(()));
                }
                None => self.login_result(op, Err("The password could not be copied")),
            },
            Some(Err(e)) => self.login_result(op, Err(&e.to_string())),
            None => self.login_result(op, Err(UNAVAILABLE)),
        }
    }

    fn logins_import(&mut self, scope: String) {
        const OP: &str = "logins_import";
        if self.sealed(&scope, |_, _| ()).is_none() {
            return self.login_result(OP, Err(UNAVAILABLE));
        }
        let Some(file) = rfd::FileDialog::new()
            .set_parent(&self.win)
            .add_filter("Passwords (CSV)", &["csv"])
            .pick_file()
        else {
            return self.login_result(OP, Err(""));
        };
        let mut bytes = match read_limited(&file, logins::MAX_CSV) {
            Ok(b) => b,
            Err(e) => {
                tracing::warn!("password import not read: {:?}", e.kind());
                return self.login_result(OP, Err("The file could not be read"));
            }
        };
        let r = self.sealed(&scope, |s, seal| s.login_import(&scope, seal, &bytes));
        bytes.fill(0);
        std::hint::black_box(&bytes);
        match r {
            Some(Ok(n)) => {
                self.send(&Msg::LoginResult {
                    op: OP,
                    ok: true,
                    error: None,
                    need: None,
                    added: Some(n.added),
                    updated: Some(n.updated),
                    skipped: Some(n.skipped),
                });
                self.login_changed();
            }
            Some(Err(e)) => self.login_result(OP, Err(&e.to_string())),
            None => self.login_result(OP, Err(UNAVAILABLE)),
        }
    }

    fn logins_export(&mut self, scope: String) {
        const OP: &str = "logins_export";
        let Some(file) = rfd::FileDialog::new()
            .set_parent(&self.win)
            .add_filter("Passwords (CSV)", &["csv"])
            .set_file_name("passwords.csv")
            .save_file()
        else {
            return self.login_result(OP, Err(""));
        };
        // The dialog ran the event loop: the profile may have been locked meanwhile.
        self.login_lock_sync();
        let csv = match self.sealed(&scope, |s, seal| s.login_export(&scope, seal)) {
            Some(Ok(c)) => c,
            Some(Err(e)) => return self.login_result(OP, Err(&e.to_string())),
            None => return self.login_result(OP, Err(UNAVAILABLE)),
        };
        let written = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&file)
            .and_then(|mut f| std::io::Write::write_all(&mut f, csv.expose().as_bytes()));
        match written {
            Ok(()) => {
                self.toast(
                    "info",
                    "Passwords exported. The file is readable by everyone who can open it: delete it when you are done.",
                );
                self.login_result(OP, Ok(()));
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                self.login_result(OP, Err("That file exists. Choose a new name"))
            }
            Err(e) => {
                tracing::warn!("password export not written: {:?}", e.kind());
                self.login_result(OP, Err("The file could not be written"))
            }
        }
    }

    /// A profile was deleted: its passwords go with it.
    pub(super) fn login_profile_gone(&mut self, id: &str) {
        match self.store.login_delete_scope(id) {
            Ok(n) if n > 0 => self.login_changed(),
            Ok(_) => {}
            Err(e) => tracing::error!("saved logins of a deleted profile stay: {e}"),
        }
    }
}

/// 30 s after the fifth wrong answer, doubling up to an hour (as profilecmd.rs).
fn pause_ms(n: u32) -> i64 {
    match n.checked_sub(FREE_TRIES) {
        None => 0,
        Some(k) => (30_000i64 << k.min(7)).min(3_600_000),
    }
}

/// `login_put`: add, or change the login `login_id` (without a password it keeps the one it has).
fn put(
    store: &Store,
    scope: &str,
    seal: Seal,
    login_id: Option<&str>,
    url: &str,
    username: &str,
    password: Option<Password>,
) -> logins::Result<()> {
    if let Some(id) = login_id {
        let list = store.login_list(scope, seal)?;
        let old = list.iter().find(|l| l.id == id);
        let old = old.ok_or(logins::Error::NotFound)?;
        // Moved to a site of one's own, a password could be filled in and read there without Windows Hello.
        if password.is_none() && origin_of(url)? != old.origin {
            return Err(logins::Error::Value);
        }
    }
    let password = match (password, login_id) {
        (Some(p), _) => p,
        (None, Some(id)) => store.login_password(scope, seal, id)?,
        (None, None) => return Err(logins::Error::Value),
    };
    let new = store.login_put(scope, seal, url, username, &password)?;
    match login_id {
        Some(old) if old != new => store.login_delete(scope, seal, old),
        _ => Ok(()),
    }
}

/// (frame id, loader id, origin) of the page itself.
fn loader_of(v: &Value) -> Option<String> {
    v.pointer("/frameTree/frame/loaderId")?
        .as_str()
        .map(Into::into)
}

fn main_frame(v: &Value) -> Option<(String, String, String)> {
    let f = v.pointer("/frameTree/frame")?;
    Some((
        f["id"].as_str()?.into(),
        f["loaderId"].as_str()?.into(),
        origin_of(f["url"].as_str()?).ok()?,
    ))
}

/// At most `max` bytes and one more, so that the parser says when a file is too large.
fn read_limited(file: &std::path::Path, max: usize) -> std::io::Result<Vec<u8>> {
    use std::io::Read;
    let mut out = Vec::new();
    std::fs::File::open(file)?
        .take(max as u64 + 1)
        .read_to_end(&mut out)?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const URL: &str = "https://a.example.com/login";

    fn pw(s: &str) -> Password {
        Password::new(s.into())
    }

    /// With its folder, which goes when the test ends.
    struct Tmp(Option<Store>, std::path::PathBuf);
    impl std::ops::Deref for Tmp {
        type Target = Store;
        fn deref(&self) -> &Store {
            self.0.as_ref().unwrap()
        }
    }
    impl Drop for Tmp {
        fn drop(&mut self) {
            self.0 = None; // closes the file
            let _ = std::fs::remove_dir_all(&self.1);
        }
    }

    fn store(name: &str) -> Tmp {
        let d = std::env::temp_dir().join(format!("flux-logincmd-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Tmp(Store::open(&d.join("flux.db"), false).ok(), d)
    }

    fn open_tab(b: &mut Browser, mode: SessionMode, n: i64) -> String {
        b.new_tab(Some(URL), Some(mode), None, None, n).unwrap();
        b.tabs.last().unwrap().id.clone()
    }

    #[test]
    fn scopes() {
        let mut b = Browser::default();
        let main = open_tab(&mut b, SessionMode::Shared, 1);
        let private = open_tab(&mut b, SessionMode::Temporary, 2);
        assert_eq!(scope_of(&b, &main).unwrap(), "");
        assert_eq!(scope_of(&b, &private).unwrap(), "");
        let space = ProfileSpace {
            secret: None,
            ..ProfileSpace::unreadable()
        };
        let p = b.create_profile("P", None, None, space, 3).unwrap();
        b.switch_profile(Some(&p), 4).unwrap();
        let mine = open_tab(&mut b, SessionMode::Shared, 5);
        let mine_private = open_tab(&mut b, SessionMode::Temporary, 6);
        assert_eq!(scope_of(&b, &mine).unwrap(), p);
        assert_eq!(scope_of(&b, &mine_private).unwrap(), p);
        // A session made for a DNS server belongs to where it came from.
        let dns = b.sessions.iter().find(|s| s.id == p).unwrap().clone();
        b.sessions.push(Session {
            id: "dns".into(),
            home: Some(p.clone()),
            space: None,
            ..dns
        });
        let i = b.tabs.iter().position(|t| t.id == mine).unwrap();
        b.tabs[i].session_id = "dns".into();
        assert_eq!(scope_of(&b, &mine).unwrap(), p);
        assert!(scope_open(&b, "", false) && scope_open(&b, &p, false));
        assert!(!scope_open(&b, "dns", true) && !scope_open(&b, "nothing", true));
        assert_eq!(scope_of(&b, "nothing"), None);
    }

    #[test]
    fn the_secret_scope_needs_to_be_unlocked_and_its_key() {
        let mut b = Browser::default();
        let space = ProfileSpace {
            secret: ProfileSpace::unreadable().secret,
            ..ProfileSpace::unreadable()
        };
        let id = b.create_profile("S", None, None, space, 1).unwrap();
        b.switch_profile(Some(&id), 2).unwrap();
        let open = b.secret().unwrap().secret().unwrap();
        let usable = !open.locked && !open.disabled;
        assert_eq!(scope_open(&b, &id, true), usable);
        assert!(!scope_open(&b, &id, false));
        b.lock_secret(3);
        assert!(b.secret_locked());
        assert!(!scope_open(&b, &id, true));
    }

    #[test]
    fn ids_of_another_scope_do_not_work() {
        let s = store("ids");
        let id = s.login_put("p", Seal::Own, URL, "u", &pw("x")).unwrap();
        assert!(s.login_password("", Seal::Own, &id).is_err());
        let r = put(&s, "", Seal::Own, Some(&id), URL, "u", None);
        assert_eq!(r, Err(logins::Error::NotFound));
    }

    #[test]
    fn an_offer_allows_only_its_logins_after_a_moment() {
        let t = Instant::now();
        let o = Offer {
            tab: "t".into(),
            origin: "https://a.example.com".into(),
            spot: Spot::default(),
            ids: vec![("1".into(), "".into())],
            shown: t,
            close_at: None,
        };
        let later = t + FILL_AFTER;
        assert!(o.allows("t", "", "1", later));
        assert!(!o.allows("t", "", "1", t + Duration::from_millis(299)));
        assert!(!o.allows("u", "", "1", later));
        assert!(!o.allows("t", "p", "1", later));
        assert!(!o.allows("t", "", "2", later));
    }

    #[test]
    fn when_to_ask() {
        let s = store("ask");
        let ask = |u: &str, p: &str| question(&s, "", Seal::Own, URL, u, &pw(p)).unwrap();
        assert_eq!(ask("u", "one"), Some(("u".into(), false)));
        s.login_put("", Seal::Own, URL, "u", &pw("one")).unwrap();
        assert_eq!(ask("u", "one"), None);
        assert_eq!(ask("u", "two"), Some(("u".into(), true)));
        assert_eq!(ask("v", "one"), Some(("v".into(), false)));
        // No name field: the one login of the page is meant.
        assert_eq!(ask("", "one"), None);
        assert_eq!(ask("", "two"), Some(("u".into(), true)));
        s.login_set_never("", Seal::Own, URL, true).unwrap();
        assert_eq!(ask("u", "two"), None);
    }

    #[test]
    fn changing_a_login_keeps_or_moves_it() {
        let s = store("put");
        let id = s.login_put("", Seal::Own, URL, "u", &pw("one")).unwrap();
        put(&s, "", Seal::Own, Some(&id), URL, "w", None).unwrap();
        // To another site it only goes with the password typed again.
        let now = s.login_list("", Seal::Own).unwrap()[0].id.clone();
        let other = "https://mine.example/login";
        assert!(put(&s, "", Seal::Own, Some(&now), other, "w", None).is_err());
        let list = s.login_list("", Seal::Own).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].username, "w");
        let p = s.login_password("", Seal::Own, &list[0].id).unwrap();
        assert_eq!(p.expose(), "one");
    }

    #[test]
    fn a_document_with_a_password_stays_closed_until_another_one_is_there() {
        let mut d = TabDocs::default();
        d.start();
        assert!(!d.password.now); // nothing to remember in this tab
        d.arrived();
        d.password.add("A");
        d.start();
        assert!(
            d.password.now,
            "it is still there while the tab goes somewhere"
        );
        d.arrived();
        d.shows("A"); // a download or an empty answer: nothing new came
        assert!(d.password.now);
        d.start();
        d.arrived();
        d.shows("B");
        assert!(!d.password.now && !d.agent.now);
        d.start();
        assert!(d.password.now, "it may be going back");
        d.shows("B");
        assert!(d.password.now, "B is only what it is leaving");
        d.arrived();
        d.shows("A");
        assert!(d.password.now);
        for i in 0..100 {
            d.password.remember(&format!("x{i}"));
        }
        assert_eq!(d.password.seen.len(), Docs::MOST);
    }

    #[test]
    fn only_this_computer_needs_no_encryption() {
        for yes in [
            "http://localhost:5173",
            "http://app.localhost",
            "http://127.0.0.1:80",
            "http://[::1]:3000",
        ] {
            assert!(on_this_computer(yes), "{yes}");
        }
        for no in [
            "http://192.168.1.4",
            "http://localhost.example.com",
            "http://127.0.0.1.example.com",
            "x",
        ] {
            assert!(!on_this_computer(no), "{no}");
        }
    }

    #[test]
    fn page_px_to_window_px() {
        let r = in_window([10.0, 20.0, 100.0, 30.0], 1.5, (48.0, 80.0));
        assert_eq!((r.x, r.y, r.w, r.h), (63.0, 110.0, 150.0, 45.0));
        assert_eq!(in_window([f64::NAN; 4], 2.0, (1.0, 2.0)).x, 1.0);
    }

    #[test]
    fn old_settings_have_the_password_manager_on() {
        let mut v = serde_json::to_value(crate::shield::PrivacySettings::default()).unwrap();
        v.as_object_mut().unwrap().remove("password_manager");
        let p: crate::shield::PrivacySettings = serde_json::from_value(v).unwrap();
        assert!(p.password_manager);
    }

    #[test]
    fn commands_are_strict_and_hide_secrets() {
        use crate::ipc::parse;
        for ok in [
            r#"{"cmd":"logins_list"}"#,
            r#"{"cmd":"login_fill","tab_id":"t","scope":"","login_id":"i"}"#,
            r#"{"cmd":"login_save","ask":1,"answer":"never"}"#,
            r#"{"cmd":"login_put","scope":"","url":"https://a.com","username":"u","password":"MARK"}"#,
            r#"{"cmd":"login_delete","scope":"","login_id":"i"}"#,
            r#"{"cmd":"login_reveal","scope":"","login_id":"i","pin":"MARK"}"#,
            r#"{"cmd":"login_copy","scope":"","login_id":"i","sure":true}"#,
            r#"{"cmd":"logins_import","scope":""}"#,
            r#"{"cmd":"logins_export","scope":""}"#,
        ] {
            let c = parse(ok).unwrap();
            assert!(!format!("{c:?}").contains("MARK"));
            let extra = format!("{},\"zz\":1}}", &ok[..ok.len() - 1]);
            assert!(parse(&extra).is_err(), "{extra}");
        }
        assert!(parse(r#"{"cmd":"login_save","ask":1,"answer":"maybe"}"#).is_err());
    }
}
