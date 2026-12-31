//! What agents may do, and who they are (docs/MCP.md "Safety rules", OD-033): the sites they may use, a question to
//! the user before a risky step, who is connected, and what they did. Rust checks every request; an agent can neither
//! change the rules nor answer the question.
use super::netcmd::{reply, Reply};
use super::*;
use crate::automation::{Kind, Net, Req};
use crate::model::AgentRules;
use serde_json::{json, Value};
use std::collections::{HashSet, VecDeque};
use std::sync::{
    atomic::{AtomicBool, Ordering::Relaxed},
    Arc, Mutex,
};

/// Lines of the log that are kept, in memory only.
const LOG: usize = 300;
/// Agents that said nothing for this long leave the board, and their tabs out of sight close.
const GONE: Duration = Duration::from_secs(10 * 60);
/// A tab belongs to the agent that used it last for this long; another one has to wait.
const HELD: Duration = Duration::from_secs(30);
/// How long the user has to answer.
pub const ANSWER_IN: Duration = Duration::from_secs(60);

const SITE: &str = "is not a site agents may use here. Only the user can add it: Flux, Settings > Developer > Agent rules";
const SIGNED_IN: &str = "the user keeps agents out of this session. Open a tab with session:\"isolated\", or ask the user to open this one to agents: Flux, Settings > Developer > Agent rules";
pub const OTHER_SITE: &str = "the page asked another site for this, one agents may not use here (Flux, Settings > Developer > Agent rules)";
const NOT_YET: &str = "this tab just came from a site agents may not use here, and nothing of that is shown. Wait until the page has loaded";
const ALL_TABS: &str = "this reaches further than the sites and sessions agents may use here (Flux, Settings > Developer > Agent rules)";
pub const PAUSED: &str =
    "the user has paused this agent. Ask them before you go on; they can let it go on in Flux";

/// Who sent a request, as it calls itself. A name is a label, never a permission.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Who {
    pub id: String,
    pub name: String,
}

impl Who {
    /// The person at the window: page tools they start themselves. No request can carry this id (`of`).
    pub fn user() -> Who {
        Who {
            id: "\0".into(),
            name: "You".into(),
        }
    }

    pub fn is_user(&self) -> bool {
        self.id == "\0"
    }

    /// `agent` of a request: `{id, name}`. Anything else is a program without a name.
    pub fn of(v: Option<Value>) -> Who {
        let part = |k: &str, max: usize| {
            let t = v.as_ref().and_then(|v| v[k].as_str()).unwrap_or("");
            // No control characters, and none that are not seen or turn the direction of the text.
            let seen = |c: &char| c.is_alphanumeric() || (' '..='~').contains(c);
            let t: String = t.chars().filter(seen).take(max).collect();
            Some(t.trim().to_string()).filter(|t| !t.is_empty())
        };
        // Names that would read as the person or the browser.
        let taken = |n: &String| ["you", "flux", "flux browser"].contains(&&*n.to_lowercase());
        match part("id", 64) {
            Some(id) => Who {
                name: part("name", 40)
                    .filter(|n| !taken(n))
                    .unwrap_or_else(|| "Agent".into()),
                id,
            },
            None => Who {
                id: String::new(),
                name: "A program".into(),
            },
        }
    }
}

struct Agent {
    name: String,
    since: i64,
    last: Instant,
    last_ms: i64,
    /// Its last command.
    doing: String,
    count: u32,
    paused: Arc<AtomicBool>,
    /// Tabs it used, with the time.
    tabs: HashMap<String, Instant>,
}

#[derive(serde::Serialize, Clone)]
pub struct Did {
    at: i64,
    agent: String,
    cmd: String,
    tab_id: Option<String>,
    /// Why it did not work or was refused.
    error: Option<String>,
}

/// Agents and their log, shared by the connection threads and the UI thread.
#[derive(Default)]
pub struct Board {
    agents: HashMap<String, Agent>,
    log: VecDeque<Did>,
}

pub type Shared = Arc<Mutex<Board>>;

pub fn lock(b: &Shared) -> std::sync::MutexGuard<'_, Board> {
    b.lock().unwrap_or_else(|e| e.into_inner())
}

impl Board {
    /// A request comes in. Gives the switch that pauses the agent.
    pub fn enter(&mut self, who: &Who, cmd: &str) -> Arc<AtomicBool> {
        let now = Instant::now();
        // A program that makes up a new id for every request must not fill the memory.
        if self.agents.len() >= 64 && !self.agents.contains_key(&who.id) {
            let idle = self.agents.iter().filter(|(_, a)| !a.paused.load(Relaxed));
            if let Some(k) = idle.min_by_key(|(_, a)| a.last).map(|(k, _)| k.clone()) {
                self.agents.remove(&k);
            }
        }
        let a = self.agents.entry(who.id.clone()).or_insert_with(|| Agent {
            name: who.name.clone(),
            since: now_ms(),
            last: now,
            last_ms: 0,
            doing: String::new(),
            count: 0,
            paused: Default::default(),
            tabs: HashMap::new(),
        });
        a.name = who.name.clone();
        (a.last, a.last_ms) = (now, now_ms());
        a.doing = cmd.into();
        a.count += 1;
        a.paused.clone()
    }

    /// The tab now belongs to `who`, unless another agent is at work in it: then its name.
    pub fn hold(&mut self, who: &Who, tab: &str) -> Result<(), String> {
        let other = self
            .agents
            .iter()
            .find(|(id, a)| **id != who.id && a.tabs.get(tab).is_some_and(|t| t.elapsed() < HELD));
        if let Some((_, a)) = other.filter(|(id, _)| !who.id.is_empty() && !id.is_empty()) {
            return Err(format!(
                "another agent ({}) is at work in this tab. Use a tab of your own, or wait",
                a.name
            ));
        }
        if let Some(a) = self.agents.get_mut(&who.id) {
            a.tabs.insert(tab.into(), Instant::now());
        }
        Ok(())
    }

    pub fn did(&mut self, who: &Who, cmd: &str, tab: Option<&str>, error: Option<&str>) {
        // One line for a run of the same command.
        let same = |d: &&mut Did| {
            d.agent == who.name && d.cmd == cmd && d.tab_id.as_deref() == tab && error.is_none()
        };
        if let Some(d) = self
            .log
            .back_mut()
            .filter(same)
            .filter(|d| d.error.is_none())
        {
            d.at = now_ms();
            return;
        }
        if self.log.len() >= LOG {
            self.log.pop_front();
        }
        self.log.push_back(Did {
            at: now_ms(),
            agent: who.name.clone(),
            cmd: cmd.into(),
            tab_id: tab.map(String::from),
            // The first line: a snapshot of the page can follow it.
            error: error.map(|e| e.lines().next().unwrap_or("").chars().take(200).collect()),
        });
    }

    fn sweep(&mut self) {
        self.agents
            .retain(|_, a| a.last.elapsed() < GONE || a.paused.load(Relaxed));
        for a in self.agents.values_mut() {
            a.tabs.retain(|_, t| t.elapsed() < GONE);
        }
    }

    /// Who used this tab last.
    fn last_in(&self, tab: &str) -> Option<(&String, &Agent)> {
        let used = self.agents.iter().filter(|(_, a)| a.tabs.contains_key(tab));
        used.max_by_key(|(_, a)| a.tabs[tab])
    }

    /// The tabs in which `id` was the last at work: not those another agent went on with.
    fn tabs_of(&self, id: &str) -> Vec<String> {
        let all = self.agents.get(id).into_iter().flat_map(|a| a.tabs.keys());
        all.filter(|t| self.last_in(t).is_some_and(|(last, _)| last == id))
            .cloned()
            .collect()
    }

    /// Who used each of these tabs last.
    pub fn names<'a>(
        &self,
        tabs: impl Iterator<Item = &'a String>,
    ) -> std::collections::BTreeMap<String, String> {
        tabs.filter_map(|t| Some((t.clone(), self.last_in(t)?.1.name.clone())))
            .collect()
    }

    fn ids(&self) -> HashSet<String> {
        self.agents.keys().cloned().collect()
    }

    fn uses(&self, tab: &str) -> bool {
        self.agents.values().any(|a| a.tabs.contains_key(tab))
    }
}

struct Question {
    who: Who,
    /// `None`: it is about a session or the whole browser.
    tab: Option<String>,
    host: String,
    kind: Risk,
    what: String,
    until: Instant,
    tx: Reply,
}

/// What the user is asked about.
#[derive(serde::Serialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Risk {
    /// A button that pays, sends or deletes.
    Act,
    /// JavaScript or raw input in the page.
    Script,
    /// A request made or changed by hand.
    Request,
    /// Sign-in data, or something that is gone afterwards.
    Data,
}

#[derive(Default)]
pub struct Guard {
    /// What agents opened: theirs to move and close wherever it went.
    tabs: HashSet<String>,
    sessions: HashSet<String>,
    /// Sessions of tabs out of sight: deleted with their last tab.
    loose: HashSet<String>,
    asked: Vec<(u64, Question)>,
    next: u64,
    /// Allowed until Flux closes: agent, site, kind.
    yes: HashSet<(String, String, Risk)>,
    /// Tabs that show, or just showed, a site agents may not use: what was recorded of them stays closed, and is
    /// dropped once an allowed page is there. Only filled while the list of sites counts.
    foreign: HashSet<String>,
    /// When the user last heard that a tab was kept from going somewhere.
    told: Option<Instant>,
}

/// The list of sites at work, for the handlers of the engine. They run on the UI thread like the commands of agents, so
/// between "this command may go to that tab" and "that tab may go there" nothing can happen.
#[derive(Default)]
struct Fence {
    rules: AgentRules,
    tabs: HashMap<String, Here>,
}

/// One tab. The engine keeps what is sent to a tab during a page change, and gives it to the next page.
#[derive(Default)]
struct Here {
    /// Agents work here: frames keep to the list.
    inside: bool,
    /// Opened by a page an agent was at work in: stays so.
    made: bool,
    /// The last command of an agent. `None`: the user has moved the tab since.
    last: Option<Instant>,
    /// Page changes under way, with the host if it is not on the list.
    open: Vec<(u64, Option<String>)>,
    /// Something an agent sent may be waiting for the end of them.
    sent: bool,
    /// The user has just sent the tab somewhere, and the engine has not begun yet.
    user: Option<Instant>,
    /// The last page change was the user's own.
    mine: bool,
    /// The page that is there is not on the list.
    out: bool,
    /// The host this tab was kept from.
    kept: Option<(String, Instant)>,
}

const USER_GOES: &str = "the user is just sending this tab to another page. Try again in a moment";
/// The engine takes a moment to begin what the user asked for, longer if the page asks "Leave this site?".
const BEGINS: Duration = Duration::from_secs(3);

impl Here {
    /// Is an agent at work here?
    fn held(&self) -> bool {
        self.last.is_some_and(|t| t.elapsed() < HELD)
    }

    fn left(&mut self, id: u64) {
        self.open.retain(|(n, _)| *n != id);
        self.sent &= !self.open.is_empty();
    }

    fn keep(&mut self, url: &str) {
        self.kept = Some((name_of(url).into(), Instant::now()));
    }
}

/// `None` = every site.
static FENCE: std::sync::RwLock<Option<Fence>> = std::sync::RwLock::new(None);

fn fence<T: Default>(f: impl FnOnce(&mut Fence) -> T) -> T {
    let mut l = FENCE.write().unwrap_or_else(|e| e.into_inner());
    l.as_mut().map(f).unwrap_or_default()
}

fn here<T: Default>(tab: &str, f: impl FnOnce(&mut Here) -> T) -> T {
    fence(|l| l.tabs.get_mut(tab).map(f).unwrap_or_default())
}

/// The list as it is now. `mine` = tabs that agents opened.
fn fence_rules(rules: AgentRules, mine: &HashSet<String>) {
    let mut l = FENCE.write().unwrap_or_else(|e| e.into_inner());
    if !rules.only {
        *l = None;
        return;
    }
    // What is under way stays under way. The page that is there is judged by its address again.
    let f = l.get_or_insert_default();
    for h in f.tabs.values_mut() {
        h.out = false;
        for (_, host) in &mut h.open {
            *host = host
                .take()
                .filter(|h| !allows(&rules, &format!("https://{h}/")));
        }
    }
    f.rules = rules;
    for t in mine {
        f.tabs.entry(t.clone()).or_default().inside = true;
    }
}

/// What a page wrote itself.
fn own(url: &str) -> bool {
    ["about:", "blob:", "data:"]
        .iter()
        .any(|s| url.starts_with(s))
}

/// May a frame of this tab go there? An agent could put a site it may not use into a frame of one it may.
/// Called by the engine for each frame; without a list of sites this is one free lock.
pub fn frame_ok(tab: &str, url: &str) -> bool {
    let f = FENCE.read().unwrap_or_else(|e| e.into_inner());
    let Some(f) = f.as_ref() else { return true };
    // A page that is not on the list is closed to agents as a whole.
    let free = f.tabs.get(tab).is_none_or(|h| !h.inside || h.out);
    free || own(url) || allows(&f.rules, url)
}

/// May this tab itself go there? Not while an agent is at work in it, nor while something an agent sent waits for the
/// page change to end: it would run in the new page. The user, and a page an agent has left alone, go where they like.
/// Called at the start of every page change (`id`), and again for each redirect.
pub fn nav_ok(tab: &str, id: u64, url: &str) -> bool {
    if FENCE.read().unwrap_or_else(|e| e.into_inner()).is_none() {
        return true;
    }
    fence(|f| {
        let ok = own(url) || allows(&f.rules, url);
        let h = f.tabs.entry(tab.into()).or_default();
        let old = h.open.iter().position(|(n, _)| *n == id);
        if old.is_none() {
            let user = h.user.take().is_some_and(|t| t.elapsed() < BEGINS);
            h.sent |= !user && h.held();
            h.mine = user;
        }
        let stop = !ok && h.sent;
        h.kept = None;
        if stop {
            h.keep(url);
        }
        let host = (!ok && !stop).then(|| name_of(url).to_string());
        match old {
            Some(i) => h.open[i].1 = host,
            None if !stop => h.open.push((id, host)),
            None => h.sent &= !h.open.is_empty(),
        }
        Some(!stop)
    })
    .unwrap_or(true)
}

/// The page of this change is there now.
pub fn nav_in(tab: &str, id: u64) {
    here(tab, |h| {
        if let Some((_, host)) = h.open.iter().find(|(n, _)| *n == id) {
            h.out = host.is_some();
        }
        h.left(id);
    });
}

/// This change is over, with a new page or without.
pub fn nav_done(tab: &str, id: u64) {
    here(tab, |h| h.left(id));
}

/// The tab has a new view: what was under way in the old one is gone.
pub fn view_made(tab: &str) {
    here(tab, |h| {
        h.open.clear();
        (h.sent, h.out, h.user) = (false, false, None);
    });
}

/// May a page of this tab open that address in a new tab?
pub fn popup_ok(tab: &str, url: &str) -> bool {
    fence(|f| {
        let ok = own(url) || allows(&f.rules, url);
        let h = f.tabs.get_mut(tab).filter(|h| !ok && h.held());
        Some(h.map(|h| h.keep(url)).is_none())
    })
    .unwrap_or(true)
}

/// The user has this tab back.
pub fn yours(tab: &str) {
    here(tab, |h| h.last = None);
}

/// Shields stopped the page change that has just begun, and loads a better form of the address: still the user's, if it was.
pub fn goes_again(tab: &str) {
    here(tab, |h| {
        if h.mine {
            (h.last, h.user) = (None, Some(Instant::now()));
        }
    });
}

/// The user sends this tab somewhere. True: a page change is under way with something of an agent behind it, and has to
/// be stopped first.
pub fn user_goes(tab: &str) -> bool {
    here(tab, |h| {
        (h.last, h.user) = (None, Some(Instant::now()));
        h.sent
    })
}

fn look<T>(tab: &str, f: impl FnOnce(&Here) -> Option<T>) -> Option<T> {
    let l = FENCE.read().unwrap_or_else(|e| e.into_inner());
    f(l.as_ref()?.tabs.get(tab)?)
}

/// The host that is not on the list and to which this tab is on its way.
fn going(tab: &str) -> Option<String> {
    look(tab, |h| h.open.iter().find_map(|(_, host)| host.clone()))
}

/// The host this tab was just kept from.
pub fn kept(tab: &str) -> Option<String> {
    look(tab, |h| h.kept.clone())
        .filter(|(_, at)| at.elapsed() < HELD)
        .map(|(host, _)| host)
}

/// Commands that name no tab and reach nobody else's.
const FREE: [&str; 8] = [
    "new_tab",
    "create_session",
    "create_group",
    "create_workspace",
    "window",
    "window_size",
    "switch_workspace",
    "downloads_list",
];
/// What an agent may do with a tab it opened, wherever that tab went.
const LEAVE: [&str; 6] = [
    "navigate",
    "back",
    "forward",
    "stop",
    "close_tabs",
    "wait_load",
];

impl App {
    fn site_ok(&self, url: &str) -> bool {
        allows(&self.b.settings.agent_rules, url)
    }

    fn session_ok(&self, sid: &str) -> bool {
        let r = &self.b.settings.agent_rules;
        r.signed_in || self.guard.sessions.contains(sid) || r.sessions.iter().any(|s| s == sid)
    }

    /// The address of the document a tab shows. The address bar is ahead of it while another page is on its way.
    fn shown(&self, tab: &str) -> String {
        let shown = self.views.get(tab).filter(|_| !self.net.booting(tab));
        shown.and_then(|v| v.url().ok()).unwrap_or_else(|| {
            let t = self.b.tab(tab);
            t.map(|t| t.url.clone()).unwrap_or_default()
        })
    }

    /// Are the page in this tab and the one on its way both allowed?
    fn page_ok(&self, t: &crate::model::Tab) -> bool {
        !self.b.settings.agent_rules.only
            || self.site_ok(&t.url)
                && self.site_ok(&self.shown(&t.id))
                && going(&t.id).is_none()
                && look(&t.id, |h| h.out.then_some(())).is_none()
    }

    /// May agents know this tab?
    fn tab_ok(&self, t: &crate::model::Tab) -> bool {
        self.session_ok(&t.session_id) && (self.guard.tabs.contains(&t.id) || self.page_ok(t))
    }

    /// Is this a group or a workspace in which agents may know every tab?
    fn all_ok(&self, id: &str) -> bool {
        let known = self.b.groups.iter().any(|g| g.id == id)
            || self.b.workspaces.iter().any(|w| w.id == id);
        let inside =
            |t: &&crate::model::Tab| t.group_id.as_deref() == Some(id) || t.workspace_id == id;
        known && self.b.tabs.iter().filter(inside).all(|t| self.tab_ok(t))
    }

    /// The rules changed: nothing recorded before tells whether it is from a site on the list.
    pub(super) fn guard_rules(&mut self) {
        let rules = self.b.settings.agent_rules.clone();
        if let Some(a) = &self.agents {
            a.rules(&rules);
        }
        self.guard.foreign.clear();
        fence_rules(rules, &self.guard.tabs);
        let tabs: Vec<String> = self.b.tabs.iter().map(|t| t.id.clone()).collect();
        for t in tabs {
            if self.site_ok(&self.shown(&t)) {
                self.guard_drop(&t);
            } else {
                self.guard.foreign.insert(t);
            }
        }
        self.ask_drop_before(None);
    }

    /// Another document is in the tab.
    pub(super) fn guard_moved(&mut self, tab: &str, url: &str) {
        if self.b.settings.agent_rules.only && !self.site_ok(url) {
            self.guard.foreign.insert(tab.into());
        }
    }

    /// It has loaded. Pictures of the page before can come until then.
    pub(super) fn guard_loaded(&mut self, tab: &str) {
        if self.guard.foreign.contains(tab) && self.site_ok(&self.shown(tab)) {
            self.guard.foreign.remove(tab);
            self.guard_drop(tab);
        }
    }

    fn guard_drop(&mut self, tab: &str) {
        self.moment_forget(tab);
        self.net.icpt.forget(tab);
        if let Some(n) = self.net.tabs.get_mut(tab) {
            n.clear();
            n.console.clear();
        }
    }

    pub(super) fn guard_foreign(&self, tab: &str) -> bool {
        self.guard.foreign.contains(tab)
    }

    /// The user said yes for `host`; does the tab still show it?
    pub(super) fn guard_moved_on(&self, r: &Req) -> bool {
        let tab = r.tabs.first().filter(|t| self.b.tab(t).is_some());
        match (&r.host, tab) {
            (Some(h), Some(t)) => name_of(&self.shown(t)) != h,
            _ => false,
        }
    }

    /// May agents know the title, address and dialogs of this tab? Always, as long as every site is theirs.
    pub(super) fn guard_shows(&self, t: &crate::model::Tab) -> bool {
        self.page_ok(t)
    }

    /// May agents know something the user said about `url` in this tab?
    pub(super) fn guard_sees(&self, t: &crate::model::Tab, url: &str) -> bool {
        self.session_ok(&t.session_id) && self.site_ok(url)
    }

    pub(super) fn guard_sees_point(&self, session: &str, url: &str) -> bool {
        self.session_ok(session) && self.site_ok(url)
    }

    pub(super) fn guard_sees_url(&self, url: &str) -> bool {
        self.site_ok(url)
    }

    /// May agents know what a page asked for here? What it carries itself is no other site.
    pub(super) fn guard_sees_request(&self, url: &str) -> bool {
        let at = url.strip_prefix("blob:").unwrap_or(url);
        url.starts_with("data:") || self.site_ok(at)
    }

    /// Why the rules of the user do not let this request through.
    pub(super) fn guard_barred(&self, r: &Req) -> Option<String> {
        let rules = &self.b.settings.agent_rules;
        if !rules.only && rules.signed_in {
            return None;
        }
        // What the address bar makes of it. What it does not take, nobody else may get either.
        let to = |url: Option<&str>| {
            let u = url.map(str::trim).filter(|u| !u.is_empty())?;
            match crate::browser::normalize_url(u, &self.b.settings.search_url) {
                Ok(u) if self.site_ok(&u) => None,
                Ok(u) => Some(format!("{} {SITE}", name_of(&u))),
                Err(_) if !rules.only => None,
                Err(e) => Some(e),
            }
        };
        // Never words to search for: it goes to the engine as it is.
        let raw = |url: Option<&str>| {
            let u = url?;
            (!self.site_ok(u)).then(|| format!("{} {SITE}", name_of(u)))
        };
        // Cookies know no port: a page on `localhost:5173` sets those of `localhost`.
        let jar = |domain: &str| {
            let d = domain.trim_start_matches('.');
            (!holds(rules, d)).then(|| format!("{d} {SITE}"))
        };
        match &r.kind {
            Kind::Cmd(Cmd::NewTab {
                url,
                mode,
                session_id,
                group_id,
                ..
            }) => {
                use crate::model::SessionMode as M;
                let own = match mode {
                    Some(M::Isolated) => self.b.settings.effective().isolated_accounts,
                    Some(M::Temporary) => true,
                    Some(M::Existing) => session_id.as_ref().is_some_and(|s| self.session_ok(s)),
                    Some(M::Main) => {
                        let main = self.b.main_session();
                        main.is_some_and(|s| self.session_ok(&s.id))
                    }
                    _ => false,
                };
                if !rules.signed_in && !own {
                    return Some(SIGNED_IN.into());
                }
                let strange = group_id.as_deref().is_some_and(|g| !self.all_ok(g));
                return to(url.as_deref()).or_else(|| strange.then(|| ALL_TABS.into()));
            }
            Kind::Cmd(Cmd::Navigate { url, .. }) => {
                if let Some(no) = to(Some(url)) {
                    return Some(no);
                }
            }
            Kind::Net(n) => match &**n {
                Net::CookiesList { url, .. } => match url {
                    None if rules.only => return Some(
                        "name the url whose cookies you need: agents may use only some sites here"
                            .into(),
                    ),
                    u => {
                        if let Some(no) = raw(u.as_deref()) {
                            return Some(no);
                        }
                    }
                },
                Net::CookieSet { cookie, .. } => {
                    if let Some(no) = jar(&cookie.domain) {
                        return Some(no);
                    }
                }
                Net::CookieDelete { domain, .. } => {
                    if let Some(no) = jar(domain) {
                        return Some(no);
                    }
                }
                // A request sent by hand goes wherever its new address says.
                Net::Intercept {
                    req:
                        super::intercept::InterceptReq::Continue { edit, .. }
                        | super::intercept::InterceptReq::Resend { edit, .. },
                    ..
                } => {
                    if let Some(no) = raw(edit.url.as_deref()) {
                        return Some(no);
                    }
                }
                Net::RuleAdd { .. } => return Some(ALL_TABS.into()),
                Net::List { id, .. }
                | Net::Get { id, .. }
                | Net::ExportHar { id, .. }
                | Net::Console { id, .. }
                | Net::Intercept { id, .. }
                    if self.guard.foreign.contains(id) =>
                {
                    return Some(NOT_YET.into())
                }
                _ => {}
            },
            Kind::Tool(crate::automation::Tool::Moment { id, .. })
                if self.guard.foreign.contains(id) =>
            {
                return Some(NOT_YET.into())
            }
            Kind::Cmd(Cmd::NetReplay { id, req_id }) => {
                let rec = self.net.tabs.get(id).and_then(|t| t.get(req_id));
                if self.guard.foreign.contains(id) {
                    return Some(NOT_YET.into());
                }
                if rec.is_some_and(|r| !self.guard_sees_request(&r.e.url)) {
                    return Some(OTHER_SITE.into());
                }
            }
            // A list without the tabs that are none of its business.
            Kind::State | Kind::ScriptHost(_) | Kind::Tool(_) => {}
            Kind::Io(_) | Kind::CacheTrim { .. } | Kind::Procs | Kind::Downloads => {
                return Some(ALL_TABS.into())
            }
            _ => {}
        }
        for x in &r.tabs {
            if let Some(t) = self.b.tab(x) {
                if !self.session_ok(&t.session_id) {
                    return Some(SIGNED_IN.into());
                }
                if rules.only && look(x, |h| h.user.filter(|t| t.elapsed() < BEGINS)).is_some() {
                    return Some(USER_GOES.into());
                }
                let leaves = self.guard.tabs.contains(x) && LEAVE.contains(&r.name.as_str());
                if !leaves && !self.page_ok(t) {
                    let at = match (self.site_ok(&t.url), going(x)) {
                        (true, Some(host)) => host,
                        (true, None) => name_of(&self.shown(x)).into(),
                        (false, _) => name_of(&t.url).into(),
                    };
                    return Some(format!("{at} {SITE}"));
                }
            } else if self.b.session(x).is_some() {
                if !self.session_ok(x) {
                    return Some(SIGNED_IN.into());
                }
                // Its proxy, its user agent and its end concern every site of it.
                let cookies = matches!(r.kind, Kind::Net(_));
                if !cookies && !self.guard.sessions.contains(x) {
                    return Some(ALL_TABS.into());
                }
            } else if *x == crate::automation::EVERYWHERE {
                if r.name != "window" {
                    return Some(ALL_TABS.into());
                }
            } else if !matches!(r.kind, Kind::ScriptHost(_)) {
                // A group or a workspace, if everything in it is allowed. Anything else is not theirs to change.
                if !self.all_ok(x) {
                    return Some(ALL_TABS.into());
                }
            }
        }
        let bare = r.tabs.is_empty() && matches!(r.kind, Kind::Cmd(_));
        (bare && !FREE.contains(&r.name.as_str())).then(|| ALL_TABS.into())
    }

    /// Take out of the state what the rules keep from agents.
    pub(super) fn guard_hide(&self, st: &mut State) {
        let rules = &self.b.settings.agent_rules;
        if !rules.only && rules.signed_in {
            return;
        }
        st.tabs.retain(|t| self.tab_ok(t));
        let left = |id: &String| st.tabs.iter().any(|t| t.id == *id);
        st.active_tab_id.take_if(|t| !left(t));
        st.devtools.retain(left);
        st.shield_stats.per_tab.retain(|t, _| left(t));
        if let Some(a) = &mut st.agent {
            a.tabs.retain(|t, _| left(t));
        }
        for t in &mut st.tabs {
            // The title and the icon can still be those of the page before.
            if self.guard.foreign.contains(&t.id) {
                (t.title, t.favicon, t.thumb) = (String::new(), None, None);
            }
            // One of its own that went elsewhere.
            if !self.b.tab(&t.id).is_some_and(|t| self.page_ok(t)) {
                (t.title, t.favicon, t.thumb) = ("(not a site agents may use)".into(), None, None);
                t.url = name_of(&t.url).to_string();
            }
        }
        if rules.signed_in {
            st.history.retain(|h| self.site_ok(&h.url));
            st.bookmarks.retain(|b| self.site_ok(&b.url));
            st.recently_closed.retain(|c| self.site_ok(&c.url));
        } else {
            st.history.clear();
            st.bookmarks.clear();
            st.recently_closed.clear();
            st.sessions.retain(|s| self.session_ok(&s.id));
        }
        // A session of an isolated tab carries the name of its website.
        for s in &mut st.sessions {
            let strange = |site: &String| !self.site_ok(&format!("https://{site}/"));
            if let Some(site) = s.site.take_if(|x| strange(x))
                && s.name.starts_with(&site)
            {
                s.name = crate::browser::ISOLATED.into();
            }
        }
        st.site_zoom.clear();
        st.net_rules.clear();
        st.shield_sites_disabled.clear();
    }

    /// An agent's command made these.
    pub(super) fn guard_made(&mut self, tab: Option<&str>, session: Option<&str>) {
        self.guard.tabs.extend(tab.map(String::from));
        if let Some(t) = tab {
            fence(|f| {
                let h = f.tabs.entry(t.into()).or_default();
                (h.inside, h.last) = (true, Some(Instant::now()));
            });
        }
        self.guard.sessions.extend(session.map(String::from));
        let hidden = tab
            .and_then(|t| self.b.tab(t))
            .is_some_and(|t| t.workspace_id == crate::browser::AGENT_SPACE);
        if let Some(s) = session.filter(|_| hidden) {
            self.guard.loose.insert(s.into());
        }
    }

    /// The agents on the board.
    pub(super) fn guard_agents(&self) -> HashSet<String> {
        let b = self.agents.as_ref().map(|a| a.board());
        b.map_or_else(HashSet::new, |b| lock(&b).ids())
    }

    /// Ask the user, or answer at once when they said yes to this before.
    pub(super) fn guard_ask(&mut self, who: Who, tab: String, kind: Risk, what: String, tx: Reply) {
        if !self.b.settings.agent_rules.ask {
            return reply(&tx, json!({"ok": true}));
        }
        let (mut tab, mut what) = (Some(tab), what);
        if tab.as_deref().is_none_or(|t| self.b.tab(t).is_none())
            && let Some(s) = tab.take().and_then(|s| self.b.session(&s))
        {
            what = format!("{what} (session {})", s.name);
        }
        let host = tab.as_deref().map(|t| name_of(&self.shown(t)).to_string());
        let host = host.unwrap_or_default();
        let ok = || json!({"ok": true, "host": host});
        if self
            .guard
            .yes
            .contains(&(who.id.clone(), host.clone(), kind))
        {
            return reply(&tx, ok());
        }
        if self.headless == Some(true) {
            let e = "this step needs the user's yes, and Flux runs without a window. Show it with the window tool, or ask the user to switch the question off (Settings > Developer > Agent rules)";
            return reply(&tx, json!({"ok": false, "error": e}));
        }
        self.guard.next += 1;
        let q = Question {
            who,
            tab,
            host: host.clone(),
            kind,
            what: what.chars().filter(|c| !c.is_control()).take(160).collect(),
            until: Instant::now() + ANSWER_IN,
            tx,
        };
        self.guard.asked.push((self.guard.next, q));
        // The user may be in another window. The taskbar button lights up; nothing takes the keyboard.
        self.win
            .request_user_attention(Some(tao::window::UserAttentionType::Informational));
        self.guard_show();
    }

    /// One question at a time.
    fn guard_show(&self) {
        let ask = self.guard.asked.first().map(|(n, q)| {
            json!({"ask": n, "agent": q.who.name, "site": q.host, "kind": q.kind, "what": q.what, "tab_id": q.tab,
                   "title": q.tab.as_ref().and_then(|t| self.b.tab(t)).map(|t| t.title.clone())})
        });
        self.send_json(&json!({"type": "agent_ask", "ask": ask}));
    }

    /// The user's answer. `always` = until Flux closes, for this agent, site and kind of step.
    pub(super) fn guard_answer(&mut self, ask: u64, ok: bool, always: bool) {
        let Some(i) = self.guard.asked.iter().position(|(n, _)| *n == ask) else {
            return;
        };
        let (_, q) = self.guard.asked.remove(i);
        // Without a site the yes is for this one step.
        if ok && !q.host.is_empty() && (always || q.kind == Risk::Script) {
            let key = (q.who.id.clone(), q.host.clone(), q.kind);
            self.guard.yes.insert(key);
        }
        reply(
            &q.tx,
            match ok {
                true => json!({"ok": true, "host": q.host}),
                false => json!({"ok": false, "error": "the user said no to this step"}),
            },
        );
        self.guard_show();
    }

    pub(super) fn guard_tick(&mut self) {
        let now = Instant::now();
        let before = self.guard.asked.len();
        let b = &self.b;
        let shown = self.guard.asked.first().map(|a| a.0);
        self.guard.asked.retain(|(n, q)| {
            let live = q.until > now && q.tab.as_ref().is_none_or(|t| b.tab(t).is_some());
            if !live {
                let e = match shown == Some(*n) {
                    true => "the user did not answer in time, so the step was not done",
                    false => "the user was still answering another question, so the step was not done. Try it again",
                };
                reply(&q.tx, json!({"ok": false, "error": e}));
            }
            live
        });
        if self.guard.asked.len() != before {
            self.guard_show();
        }
        if let Some(a) = &self.agents {
            lock(&a.board()).sweep();
        }
        self.guard_loose_ends();
    }

    /// Tabs out of sight whose agent is gone, and the sessions they had to themselves.
    fn guard_loose_ends(&mut self) {
        let hidden = |t: &crate::model::Tab| t.workspace_id == crate::browser::AGENT_SPACE;
        if self.b.tabs.iter().any(hidden) {
            let board = self.agents.as_ref().map(|a| a.board());
            let used = |id: &str| board.as_ref().is_some_and(|b| lock(b).uses(id));
            let old: Vec<String> = self
                .b
                .tabs
                .iter()
                .filter(|t| hidden(t) && !used(&t.id))
                .map(|t| t.id.clone())
                .collect();
            if !old.is_empty() {
                self.b.close_tabs(&old, now_ms());
            }
        }
        let b = &self.b;
        self.guard.tabs.retain(|t| b.tab(t).is_some());
        self.guard.foreign.retain(|t| b.tab(t).is_some());
        if b.settings.agent_rules.only {
            let board = self.agents.as_ref().map(|a| a.board());
            let used = |id: &str| board.as_ref().is_some_and(|b| lock(b).uses(id));
            fence(|f| {
                f.tabs.retain(|t, _| b.tab(t).is_some());
                for (t, h) in &mut f.tabs {
                    h.inside = h.made || self.guard.tabs.contains(t) || used(t);
                }
            });
        }
        let done: Vec<String> = self
            .guard
            .loose
            .iter()
            .filter(|s| !b.tabs.iter().any(|t| t.session_id == **s))
            .cloned()
            .collect();
        for s in done {
            self.guard.loose.remove(&s);
            if self.b.session(&s).is_some() {
                let _ = self.b.delete_session(&s, now_ms());
            }
        }
        let b = &self.b;
        self.guard.sessions.retain(|s| b.session(s).is_some());
    }

    /// An agent is at work in these tabs: from now on they and their frames keep to the list of sites.
    pub(super) fn guard_enter(&self, r: &Req) {
        if !self.b.settings.agent_rules.only {
            return;
        }
        for t in r.tabs.iter().filter_map(|t| self.b.tab(t)) {
            // Its own tab on another site: nothing but "go away" and "is it there yet" gets through.
            if self.page_ok(t) {
                fence(|f| {
                    let h = f.tabs.entry(t.id.clone()).or_default();
                    (h.inside, h.last) = (true, Some(Instant::now()));
                    h.sent |= !h.open.is_empty();
                });
            }
        }
    }

    /// A page an agent is at work in opened this tab: the list of sites counts there from the start.
    pub(super) fn guard_popup(&mut self, from: &str, tab: &str) {
        fence(|f| {
            if f.tabs.get(from).is_some_and(Here::held) {
                let h = f.tabs.entry(tab.into()).or_default();
                (h.inside, h.made, h.last) = (true, true, Some(Instant::now()));
            }
        });
    }

    /// Say it where the user looks, or a click that does nothing is a riddle. A page can try again and again.
    pub(super) fn guard_kept(&mut self, tab: &str, url: &str, popup: bool) {
        // The address bar may be ahead already. It must not name a site that is not there.
        let busy = look(tab, |h| (!h.open.is_empty()).then_some(())).is_some();
        if !popup && !busy && !self.net.booting(tab) && self.views.get(tab).is_some() {
            let mut at = self.shown(tab);
            if crate::newtab::is_start_page(&at) {
                at = crate::browser::BLANK.into();
            }
            if super::allowed_nav(&at) {
                self.b.arrived(tab, &at);
            }
            self.b.set_loading(tab, false);
            self.finish();
        }
        let told = self
            .guard
            .told
            .is_some_and(|t| t.elapsed() < Duration::from_secs(10));
        if told || self.b.active_tab_id.as_deref() != Some(tab) {
            return;
        }
        self.guard.told = Some(Instant::now());
        let host = name_of(url);
        self.toast("info", &format!("An agent is at work in this tab, and {host} is not a site agents may use. Pause the agent to go there."));
    }

    /// AI Agent Control was switched off: nobody waits for an answer any more, and nothing stays allowed.
    pub(super) fn guard_end(&mut self) {
        for (_, q) in std::mem::take(&mut self.guard.asked) {
            reply(&q.tx, json!({"ok": false, "error": crate::automation::OFF}));
        }
        self.guard.yes.clear();
        self.moments_end(true);
        self.points_end(true);
        crate::compare::retain_owner(&Who::user().id);
        self.guard_show();
        self.guard_loose_ends();
        // `guard_rules` makes it again.
        *FENCE.write().unwrap_or_else(|e| e.into_inner()) = None;
    }

    /// `agents`: who is connected, with their tabs, and what was done. Only the user sees it.
    pub(super) fn agents_list(&self) {
        let Some(a) = &self.agents else {
            return self.send_json(&json!({"type": "agents", "items": [], "log": []}));
        };
        let board = a.board();
        let board = lock(&board);
        let secret = |t: &str| self.is_secret(t);
        let tab = |id: &str| {
            let t = self.b.tab(id).filter(|_| !secret(id))?;
            Some(
                json!({"id": id, "title": t.title, "url": t.url, "favicon": t.favicon,
                        "hidden": t.workspace_id == crate::browser::AGENT_SPACE,
                        "state": self.agent_marks.get(id)}),
            )
        };
        let mut items: Vec<(i64, Value)> = board
            .agents
            .iter()
            .map(|(id, a)| {
                let mut tabs: Vec<(&String, &Instant)> = a.tabs.iter().collect();
                tabs.sort_by_key(|(_, t)| std::cmp::Reverse(**t));
                let v = json!({"id": id, "name": a.name, "since": a.since, "last": a.last_ms, "doing": a.doing,
                    "count": a.count, "paused": a.paused.load(Relaxed), "active": a.last.elapsed() < Duration::from_secs(5),
                    "tabs": tabs.iter().filter_map(|(t, _)| tab(t)).collect::<Vec<_>>()});
                (a.since, v)
            })
            .collect();
        items.sort_by_key(|(t, _)| *t);
        let log: Vec<Value> = board
            .log
            .iter()
            .rev()
            .map(|d| {
                let mut v = json!(d);
                let t = d.tab_id.as_deref().and_then(|t| self.b.tab(t));
                v["title"] = json!(t.filter(|t| !secret(&t.id)).map(|t| t.title.clone()));
                v
            })
            .collect();
        let items: Vec<Value> = items.into_iter().map(|x| x.1).collect();
        self.send_json(&json!({"type": "agents", "items": items, "log": log}));
    }

    /// Pause one agent everywhere, or let it go on.
    pub(super) fn agent_stop(&mut self, id: &str, paused: bool) {
        let Some(a) = &self.agents else { return };
        let tabs: Vec<String> = {
            let board = a.board();
            let board = lock(&board);
            let Some(a) = board.agents.get(id) else {
                return;
            };
            a.paused.store(paused, Relaxed);
            board.tabs_of(id)
        };
        if paused {
            // Whatever it is waiting for ends now.
            self.guard.asked.retain(|(_, q)| {
                if q.who.id == id {
                    reply(&q.tx, json!({"ok": false, "error": PAUSED}));
                }
                q.who.id != id
            });
            self.guard_show();
            self.moments_end_if(|r| r.by.as_deref() == Some(id));
            self.agent_let_go(&tabs);
        }
        self.agents_list();
    }

    /// Bring a tab from out of sight into the strip.
    pub(super) fn agent_show(&mut self, id: &str) {
        let ws = self.b.active_workspace_id.clone();
        let secret = self
            .b
            .secret()
            .and_then(|s| s.space.as_ref())
            .is_some_and(|p| p.workspace_id == ws);
        let ws = if secret { self.b.main_space() } else { ws };
        if self.b.unhide(id, &ws) {
            if let Some(s) = self.b.tab(id).map(|t| t.session_id.clone()) {
                self.guard.loose.remove(&s);
            }
            self.b.activate(id, now_ms());
        }
        self.agents_list();
    }
}

/// The host of an address, for a message.
pub fn name_of(url: &str) -> &str {
    match crate::net::host_of(url) {
        "" => "this page",
        h => h,
    }
}

/// Is this address inside the rules?
pub fn allows(r: &AgentRules, url: &str) -> bool {
    if !r.only || url.is_empty() || url == "about:blank" || url == crate::browser::BLANK {
        return true;
    }
    let Ok(u) = url::Url::parse(url) else {
        return false;
    };
    let Some(host) = u
        .host_str()
        .filter(|_| matches!(u.scheme(), "http" | "https"))
    else {
        return false;
    };
    let port = u.port_or_known_default();
    r.sites.iter().any(|s| {
        let (h, p) = split(s);
        p.is_none_or(|p| Some(p) == port)
            && (host == h
                || host
                    .strip_suffix(h)
                    .is_some_and(|x| x.ends_with('.') && u.domain().is_some()))
    })
}

/// Is this host inside the rules, at whatever port?
fn holds(r: &AgentRules, host: &str) -> bool {
    let hosts = r.sites.iter().map(|s| split(s).0.to_string()).collect();
    let any = AgentRules {
        sites: hosts,
        ..r.clone()
    };
    allows(&any, &format!("https://{host}/"))
}

/// `host` or `host:port`; `[::1]:80` too.
fn split(s: &str) -> (&str, Option<u16>) {
    match s.rsplit_once(':') {
        Some((h, p)) if !h.ends_with(':') && !p.is_empty() => match p.parse() {
            Ok(p) if !h.contains(':') || h.ends_with(']') => (h, Some(p)),
            _ => (s, None),
        },
        _ => (s, None),
    }
}

/// What the user typed as sites, as hosts. An address is cut down to its host.
pub fn valid_sites(l: Vec<String>) -> Result<Vec<String>, String> {
    if l.len() > 200 {
        return Err("at most 200 sites".into());
    }
    let mut out: Vec<String> = vec![];
    for s in l {
        let t = s.trim().trim_start_matches("*.");
        if t.is_empty() {
            continue;
        }
        let full = if t.contains("://") {
            t.to_string()
        } else {
            format!("http://{t}")
        };
        let u = url::Url::parse(&full).map_err(|_| format!("“{t}” is not a site"))?;
        let h = u
            .host_str()
            .filter(|h| !h.is_empty())
            .ok_or_else(|| format!("“{t}” is not a site"))?;
        // A whole country is a mistake; `localhost` is not.
        if psl::suffix(h.as_bytes()).is_some_and(|x| x.is_known() && x.as_bytes() == h.as_bytes()) {
            return Err(format!("“{h}” is not one site"));
        }
        let e = match u.port() {
            Some(p) => format!("{h}:{p}"),
            None => h.to_string(),
        };
        if !out.contains(&e) {
            out.push(e);
        }
    }
    Ok(out)
}

/// Does the name of a button say that it pays, sends or deletes? Whole words, in the languages below.
pub fn risky(name: &str) -> bool {
    const WORDS: [&str; 86] = [
        "pay",
        "payment",
        "buy",
        "purchase",
        "order",
        "checkout",
        "subscribe",
        "unsubscribe",
        "donate",
        "transfer",
        "withdraw",
        "bid",
        "send",
        "publish",
        "post",
        "tweet",
        "share",
        "submit",
        "delete",
        "remove",
        "erase",
        "discard",
        "destroy",
        "deactivate",
        "terminate",
        "revoke",
        "reset",
        "wipe",
        "confirm",
        "deploy",
        "merge",
        "kaufen",
        "bezahlen",
        "zahlen",
        "bestellen",
        "abonnieren",
        "kündigen",
        "überweisen",
        "senden",
        "absenden",
        "veröffentlichen",
        "löschen",
        "entfernen",
        "bestätigen",
        "payer",
        "acheter",
        "commander",
        "envoyer",
        "publier",
        "supprimer",
        "effacer",
        "confirmer",
        "résilier",
        "pagar",
        "comprar",
        "pedir",
        "enviar",
        "publicar",
        "eliminar",
        "borrar",
        "confirmar",
        "suscribirse",
        "excluir",
        "apagar",
        "paga",
        "acquista",
        "compra",
        "ordina",
        "invia",
        "pubblica",
        "elimina",
        "cancella",
        "conferma",
        "betalen",
        "kopen",
        "verzenden",
        "verwijderen",
        "bevestigen",
        "zapłać",
        "kup",
        "wyślij",
        "usuń",
        "satın",
        "gönder",
        "sil",
        "öde",
    ];
    name.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .any(|w| WORDS.contains(&w))
}

/// What to ask before a request runs, if anything: kind, tab, and what to tell the user. Clicks and keys are asked
/// about where the element is known (automation.rs).
pub fn risk(k: &Kind, tabs: &[String]) -> Option<(Risk, String, String)> {
    use super::intercept::InterceptReq as I;
    use crate::automation::Flow;
    let tab = tabs.first().cloned().unwrap_or_default();
    let (kind, what) = match k {
        Kind::Eval { .. } | Kind::Flow(Flow::EvalOn { .. }) => {
            (Risk::Script, "run its own scripts in this page")
        }
        Kind::Io(_) => (Risk::Data, "copy sign-in data to or from a file"),
        Kind::Net(n) => match &**n {
            Net::Cdp { .. } => (Risk::Script, "run its own scripts in this page"),
            Net::Get {
                include_secrets: true,
                ..
            }
            | Net::ExportHar {
                include_secrets: true,
                ..
            }
            | Net::Intercept {
                req:
                    I::Get {
                        include_secrets: true,
                        ..
                    },
                ..
            } => (Risk::Data, "read requests with their sign-in data"),
            Net::CookiesList { .. } => (Risk::Data, "read cookies, which can hold your sign-in"),
            Net::CookieSet { .. } | Net::CookieDelete { .. } => (Risk::Data, "change cookies"),
            Net::Intercept {
                req: I::Resend { .. } | I::Respond { .. },
                ..
            } => (Risk::Request, "send a request or an answer it wrote itself"),
            Net::Intercept {
                req: I::Continue { edit, .. },
                ..
            } if !edit.is_empty() => (Risk::Request, "change a request before it is sent"),
            _ => return None,
        },
        Kind::Cmd(c) => match c {
            Cmd::NetReplay { .. } => (Risk::Request, "send a request again"),
            Cmd::ClearBrowsingData { .. } => (Risk::Data, "clear browsing data"),
            Cmd::ClearSessionData { .. } => (Risk::Data, "clear a session with its sign-ins"),
            Cmd::DeleteSession { .. } => (Risk::Data, "delete a session with its sign-ins"),
            Cmd::ExtInstallFile { .. } | Cmd::ExtLoadUnpacked { .. } => {
                (Risk::Data, "install an extension")
            }
            Cmd::SetSettings { .. } => (Risk::Data, "change settings of Flux"),
            _ => return None,
        },
        Kind::Tool(crate::automation::Tool::SavePoint { action, .. }) if action == "restore" => {
            (Risk::Data, "put an earlier sign-in of a site back")
        }
        _ => return None,
    };
    Some((kind, tab, what.into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rules(l: &[&str]) -> AgentRules {
        AgentRules {
            only: true,
            sites: valid_sites(l.iter().map(|s| s.to_string()).collect()).unwrap(),
            ..Default::default()
        }
    }

    #[test]
    fn sites_match_whole_names() {
        let r = rules(&[
            "https://Example.com/path",
            "*.shop.test",
            "localhost:5173",
            "127.0.0.1",
        ]);
        assert_eq!(
            r.sites,
            ["example.com", "shop.test", "localhost:5173", "127.0.0.1"]
        );
        for ok in [
            "https://example.com/",
            "http://a.b.example.com/x?y",
            "https://shop.test/",
            "http://localhost:5173/",
            "http://127.0.0.1:99/",
            "about:blank",
            crate::browser::BLANK,
        ] {
            assert!(allows(&r, ok), "{ok}");
        }
        for no in [
            "https://notexample.com/",
            "https://example.com.evil.test/",
            "https://evil.test/?example.com",
            "https://example.com@evil.test/",
            "http://localhost:80/",
            "http://1.127.0.0.1.test/",
            "file:///C:/x",
            "data:text/html,example.com",
            "javascript:1",
            "nonsense",
        ] {
            assert!(!allows(&r, no), "{no}");
        }
        assert!(allows(&AgentRules::default(), "https://any.test/"));
        assert!(!allows(&rules(&[]), "https://any.test/"));
    }

    #[test]
    fn sites_are_checked() {
        let one = |s: &str| valid_sites(vec![s.into()]);
        assert_eq!(one("[::1]:80").unwrap(), ["[::1]"]);
        assert_eq!(one("[::1]:81").unwrap(), ["[::1]:81"]);
        assert!(
            allows(&rules(&["[::1]:81"]), "http://[::1]:81/")
                && !allows(&rules(&["[::1]:81"]), "http://[::1]/")
        );
        assert!(one("com").is_err() && one("co.uk").is_err() && one("a b").is_err());
        assert!(one("  ").unwrap().is_empty());
        assert!(valid_sites(vec!["a.com".into(); 201]).is_err());
    }

    #[test]
    fn risky_words() {
        for s in [
            "button \"Pay now\"",
            "Delete account",
            "link \"KAUFEN\"",
            "Place order",
            "Löschen",
        ] {
            assert!(risky(s), "{s}");
        }
        for s in [
            "Repay calculator",
            "Sign in",
            "Posts",
            "Search",
            "Next page",
            "",
        ] {
            assert!(!risky(s), "{s}");
        }
    }

    #[test]
    fn one_agent_at_a_time_in_a_tab() {
        let who = |i: &str| Who {
            id: i.into(),
            name: format!("agent {i}"),
        };
        let (a, b, none) = (who("a"), who("b"), Who::of(None));
        let mut l = Board::default();
        for w in [&a, &b, &none] {
            l.enter(w, "click");
        }
        assert!(l.hold(&a, "t").is_ok() && l.hold(&a, "t").is_ok());
        assert!(l.hold(&b, "t").unwrap_err().contains("agent a"));
        assert!(l.hold(&b, "u").is_ok());
        // A program without a name is not told apart from others.
        assert!(l.hold(&none, "t").is_ok());
        l.did(&a, "click", Some("t"), None);
        l.did(&a, "click", Some("t"), None);
        l.did(&a, "click", Some("t"), Some("no\nsecret page text"));
        assert_eq!((l.log.len(), l.log[1].error.as_deref()), (2, Some("no")));
        for i in 0..200 {
            l.enter(&who(&i.to_string()), "x");
        }
        assert!(l.agents.len() <= 64);
    }

    #[test]
    fn names_are_labels() {
        let w = Who::of(Some(
            json!({"id": "x\n", "name": format!("Claude\u{7}{}", "e".repeat(99))}),
        ));
        assert_eq!((w.id.as_str(), w.name.chars().count()), ("x", 40));
        assert_eq!(Who::of(Some(json!({"id": 5}))).name, "A program");
        // Nobody passes as the person or the browser, also not with letters that are not seen.
        for n in [
            "You",
            " FLUX ",
            "Flux Browser",
            "Y\u{200b}ou",
            "\u{202e}you",
        ] {
            assert_eq!(Who::of(Some(json!({"id": "a", "name": n}))).name, "Agent");
        }
        assert!(!Who::of(Some(json!({"id": "\0"}))).is_user() && Who::user().is_user());
    }

    #[test]
    fn pausing_one_agent_leaves_the_tabs_of_another() {
        let who = |i: &str| Who {
            id: i.into(),
            name: format!("agent {i}"),
        };
        let (a, none) = (who("a"), Who::of(None));
        let mut l = Board::default();
        l.enter(&none, "new_tab");
        l.enter(&a, "click");
        l.hold(&none, "t").unwrap();
        l.hold(&none, "u").unwrap();
        std::thread::sleep(Duration::from_millis(2));
        l.hold(&a, "t").unwrap();
        assert_eq!(l.tabs_of(&none.id), ["u"]);
        assert_eq!(l.tabs_of("a"), ["t"]);
        assert!(l.tabs_of("nobody").is_empty());
        let names = l.names(["t".to_string(), "u".into(), "x".into()].iter());
        assert_eq!(
            (names["t"].as_str(), names["u"].as_str()),
            ("agent a", "A program")
        );
        assert_eq!(names.len(), 2);
    }

    /// The only test that sets the list of sites for frames.
    #[test]
    fn tabs_and_frames_keep_to_the_sites() {
        assert!(frame_ok("t", "https://evil.test/"));
        const BAD: &str = "https://evil.test/x";
        const GOOD: &str = "https://example.com/";
        let set = |f| *FENCE.write().unwrap() = f;
        set(Some(Fence {
            rules: rules(&["example.com"]),
            ..Default::default()
        }));
        // What a command of an agent does here (`guard_enter`), and time that passes.
        let agent = || {
            fence(|f| {
                let h = f.tabs.entry("t".into()).or_default();
                (h.inside, h.last) = (true, Some(Instant::now()));
                h.sent |= !h.open.is_empty();
            })
        };
        let later = || here("t", |h| h.last = None);
        assert!(frame_ok("t", BAD) && nav_ok("t", 1, GOOD));
        nav_in("t", 1);
        agent();
        assert!(frame_ok("t", "https://a.example.com/") && frame_ok("t", "about:srcdoc"));
        assert!(!frame_ok("t", BAD) && !frame_ok("t", "view-source:https://evil.test/"));
        assert!(frame_ok("a tab of the user", BAD));
        // The tab itself: not while the agent is at work in it.
        assert!(!nav_ok("t", 2, BAD) && going("t").is_none());
        assert_eq!(kept("t").as_deref(), Some("evil.test"));
        assert!(!popup_ok("t", BAD) && popup_ok("t", GOOD));
        // Nobody at work: it goes, and is closed until it is there. Then its frames are the user's business.
        later();
        assert!(nav_ok("t", 3, BAD) && going("t").is_some());
        // A change inside the old page takes nothing back.
        assert!(nav_ok("t", 4, GOOD) && going("t").is_some());
        nav_done("t", 4);
        assert!(going("t").is_some());
        nav_in("t", 3);
        assert!(going("t").is_none() && frame_ok("t", BAD));
        // Back on the list, slowly. What was sent meanwhile waits for the next page, however long that takes, also
        // when the agent was paused since.
        assert!(nav_ok("t", 5, GOOD));
        agent();
        later();
        yours("t");
        assert!(
            !nav_ok("t", 5, BAD),
            "a redirect takes a waiting script along"
        );
        // The user goes somewhere: that change is stopped first.
        assert!(user_goes("t"));
        nav_done("t", 5);
        assert!(nav_ok("t", 6, BAD) && nav_ok("t", 6, "https://www.evil.test/"));
        nav_in("t", 6);
        // An agent asks between the user's Enter and the engine's start.
        assert!(!user_goes("t"));
        agent();
        assert!(nav_ok("t", 7, BAD));
        view_made("t");
        assert!(going("t").is_none());
        set(None);
        assert!(frame_ok("t", BAD) && nav_ok("t", 8, BAD));
    }
}
