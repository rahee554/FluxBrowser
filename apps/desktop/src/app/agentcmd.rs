//! Tabs an agent works in (docs/MCP.md): iframes in other processes, JavaScript dialogs and drags, collected from
//! CDP events. A tab is prepared at the agent's first page command; tabs no agent touched cost nothing.
use super::netcmd::{reply, Reply};
use super::*;
use crate::automation::{script_ms, Script};
use serde_json::{json, Value};

/// How long after its last command a tab is kept from being frozen or put to sleep.
const KEEP: Duration = Duration::from_secs(5 * 60);
/// How long after its last command a background tab keeps rendering.
const DRAW: Duration = Duration::from_secs(10);
/// How long after its last command a tab counts as under the agent's control: marked, and closed to the user's input.
const HOLD: Duration = Duration::from_secs(30);
/// Answer to every request for a tab the user took over.
pub(super) const FILLED: &str =
    "the user has signed in on this page with a password; it can be read again after its next navigation or reload";
pub(super) const TAKEN: &str =
    "the user has taken over this tab, or one that this would change. Ask them before you go on; they can hand it back in Flux";
const MAX_WAITING: usize = 64;

/// A page that was asked for counts as loading for this long, until its loading really begins.
const BEGIN: Duration = Duration::from_secs(2);
/// The kind of a "Leave site?" question.
const LEAVE: &str = "beforeunload";

struct Frame {
    n: u32,
    /// Frame id = target id.
    id: String,
    session: String,
    parent: String,
}

struct AgentTab {
    used: Instant,
    /// Shown off-screen, so that a background tab renders while the agent works in it.
    drawn: bool,
    /// Paused since: its page does not count as focused, until the next command.
    still: bool,
    frames: Vec<Frame>,
    next: u32,
    /// Open dialog: (kind, message).
    dialog: Option<(String, String)>,
    /// How dialogs are answered from now on: (accept, prompt text). None = the agent (or the user) answers.
    auto: Option<(bool, Option<String>)>,
    drag: Value,
    /// Counts the documents the tab has shown since it was prepared.
    doc: u64,
    /// The document whose refs the agent was given last. Refs of an older one could mean another element now.
    refs: Option<u64>,
    /// Calls without an answer yet. A dialog stops the page, so they are told about it instead.
    waiting: Vec<Reply>,
}

impl AgentTab {
    fn new() -> Self {
        AgentTab {
            used: Instant::now(),
            drawn: true,
            still: false,
            frames: vec![],
            next: 1,
            dialog: None,
            auto: None,
            drag: Value::Null,
            doc: 0,
            refs: None,
            waiting: vec![],
        }
    }

    /// How a dialog is answered without asking. Only while an agent works in the tab: afterwards it is the user's
    /// tab again, and so are its questions. Leaving a page is what the agent asked for.
    fn answer(&self, kind: &str) -> Option<(bool, Option<String>)> {
        match self.used.elapsed() {
            t if kind == LEAVE => (t < DRAW).then_some((true, None)),
            t => self.auto.clone().filter(|_| t < KEEP),
        }
    }
}

/// Tabs with an agent; tabs the user took over; tabs an agent made or navigated.
#[derive(Default)]
pub struct Agents(
    HashMap<String, AgentTab>,
    std::collections::HashSet<String>,
    std::collections::HashSet<String>,
);

/// Tab id -> "working" or "paused" (`AgentView::tabs`).
pub type Marks = std::collections::BTreeMap<String, String>;

fn dialog_text((kind, message): &(String, String)) -> String {
    let short: String = message.chars().take(300).collect();
    format!(
        "the page opened a {kind} dialog: \"{short}\". Answer it with handle_dialog, then go on"
    )
}

impl Agents {
    pub fn forget(&mut self, tab: &str) {
        self.0.remove(tab);
    }

    pub fn retain(&mut self, live: impl Fn(&str) -> bool) {
        self.0.retain(|id, _| live(id));
    }

    pub fn taken(&self, tab: &str) -> bool {
        self.1.contains(tab)
    }

    /// An agent made this tab or sent it somewhere. Stays until the tab is closed.
    pub fn mark_made(&mut self, tab: &str) {
        self.2.insert(tab.into());
    }

    /// The tab goes on under another id (`convert_tab`): what the user and Flux remember of it does too.
    pub fn renamed(&mut self, old: &str, new: &str) {
        for marks in [&mut self.1, &mut self.2] {
            if marks.contains(old) {
                marks.insert(new.into());
            }
        }
    }

    pub fn made(&self, tab: &str) -> bool {
        self.2.contains(tab)
    }

    fn marks(&self) -> Marks {
        let held = self.0.iter().filter(|(_, t)| t.used.elapsed() < HOLD);
        let mut m: Marks = held.map(|(id, _)| (id.clone(), "working".into())).collect();
        m.extend(self.1.iter().map(|id| (id.clone(), "paused".into())));
        m
    }

    pub fn recent(&self, tab: &str) -> bool {
        self.0.get(tab).is_some_and(|t| t.used.elapsed() < KEEP)
    }

    /// The tab may sleep, although an agent used it a moment ago. The next call wakes it.
    pub fn let_go(&mut self, tab: &str) {
        if let (Some(t), Some(past)) = (self.0.get_mut(tab), Instant::now().checked_sub(KEEP)) {
            t.used = past;
        }
    }

    /// Before a call: why it cannot run now. Otherwise it is remembered, should a dialog open.
    pub fn block(&mut self, tab: &str, tx: &Reply) -> Option<String> {
        let t = self.0.get_mut(tab)?;
        t.used = Instant::now();
        if let Some(d) = &t.dialog {
            return Some(dialog_text(d));
        }
        // Answered calls stay in the list; sending to them again does nothing.
        if t.waiting.len() >= MAX_WAITING {
            t.waiting.remove(0);
        }
        t.waiting.push(tx.clone());
        None
    }
}

impl App {
    /// `page_info`. The first call turns on what page control needs in this tab.
    pub(super) fn agent_info(&mut self, id: &str, tx: Reply) {
        if !self.ensure_live(id) {
            return reply(&tx, json!({"ok": false, "error": "unknown tab"}));
        }
        let still = |t: &mut AgentTab| std::mem::take(&mut t.still);
        if self.net.agent.0.get_mut(id).is_some_and(still) {
            self.wake_one(id);
            self.agent_focus(id, true);
        }
        self.show_offscreen(id);
        if let Some(t) = self.net.agent.0.get_mut(id) {
            t.used = Instant::now();
            t.drawn = true;
            return self.agent_answer(id, &tx);
        }
        self.wake_one(id); // a frozen page answers nothing
        self.net.agent.0.insert(id.to_string(), AgentTab::new());
        self.agents_mark();
        self.cdp0(id, "Page.enable", json!({}));
        self.cdp0(id, "DOM.enable", json!({}));
        self.agent_focus(id, true);
        let tab = id.to_string();
        // Frames that are already there are reported before this call completes.
        self.cdp(
            id,
            "Target.setAutoAttach",
            auto_attach(true),
            move |app, _| app.agent_answer(&tab, &tx),
        );
    }

    /// The page behaves as focused even while the user works in another window.
    fn agent_focus(&mut self, id: &str, on: bool) {
        let p = json!({ "enabled": on });
        self.cdp0(id, "Emulation.setFocusEmulationEnabled", p);
    }

    /// Before a pause: a page that counts as focused, or is drawn off-screen, goes on although the engine says it paused.
    pub(super) fn agent_still(&mut self, id: &str) {
        let Some(t) = self.net.agent.0.get_mut(id).filter(|t| !t.still) else {
            return;
        };
        t.still = true;
        if std::mem::take(&mut t.drawn) {
            self.hide_offscreen(id);
        }
        self.agent_focus(id, false);
    }

    fn agent_answer(&mut self, id: &str, tx: &Reply) {
        // Said once: a page can be there before anybody looks, and nobody has to wait for it to begin.
        let began = self.net.asked_began(id);
        let (Some(t), Some(b)) = (self.net.agent.0.get(id), self.b.tab(id)) else {
            return reply(tx, json!({"ok": false, "error": "tab was closed"}));
        };
        let frames: Vec<Value> = t
            .frames
            .iter()
            .map(|f| json!({"n": f.n, "id": f.id, "session": f.session, "parent": f.parent}))
            .collect();
        let asked = !crate::browser::is_chrome_page(&b.url)
            && matches!(self.net.asked.get(id), Some((t, false)) if t.elapsed() < BEGIN);
        // `wait_load` works wherever the tab went: that it has loaded, but not what.
        let (title, url) = match (self.guard_shows(b), self.guard_foreign(id)) {
            (true, false) => (b.title.as_str(), b.url.as_str()),
            (true, true) => ("", b.url.as_str()), // the title can still be that of the page before
            _ => ("a site agents may not use", super::guard::name_of(&b.url)),
        };
        let result = json!({
            "frames": frames, "drag": t.drag, "dialog": t.dialog.as_ref().map(dialog_text),
            "loading": b.state == TabState::Loading || asked, "began": began, "booting": self.net.booting(id),
            "url": url, "title": title, "error": self.b.errors.get(id),
            "kept": super::guard::kept(id), "doc": t.doc, "refs": t.refs, "private": self.is_private_tab(id),
        });
        reply(tx, json!({"ok": true, "result": result}));
    }

    /// A command from the API that loads a page: whoever waits for it must not take the old page for the new one.
    pub(super) fn agent_asks(&mut self, cmd: &Cmd) {
        if let Cmd::Navigate { id, .. }
        | Cmd::Back { id }
        | Cmd::Forward { id }
        | Cmd::Reload { id, .. } = cmd
        {
            self.net.asked.insert(id.clone(), (Instant::now(), false));
            self.net.agent.mark_made(id);
        }
    }

    /// A raw call may be the first one in a tab, or the first since it was paused: prepare it, so that `agents_leave`
    /// finds and resets it.
    pub(super) fn agent_prepare(&mut self, id: &str) {
        if self.net.agent.0.get(id).is_none_or(|t| t.still) {
            let (quiet, _) = std::sync::mpsc::channel();
            self.agent_info(id, quiet);
        }
    }

    /// Run a script the way a console does: `const` may be repeated and `await` works at the top.
    pub(super) fn eval_script(&mut self, id: String, script: &Script, tx: Reply) {
        /// The result, with what the console got meanwhile.
        fn answer(app: &App, tab: &str, from: u64, tx: &Reply, r: Result<Value, String>) {
            let log = app.net.tabs.get(tab).map(|t| t.console_since(from));
            let log = log.filter(|l| !l.is_empty());
            let v = match r.and_then(|v| platform::cdp_result(&v)) {
                Ok(v) => {
                    let mut out = json!({"ok": true, "result": v});
                    if let Some(l) = log {
                        out["console"] = json!(l);
                    }
                    out
                }
                Err(mut e) => {
                    if let Some(l) = log {
                        e = format!("{e}\nconsole during the script:\n{l}");
                    }
                    json!({"ok": false, "error": e})
                }
            };
            reply(tx, v);
        }
        let tab = id.clone();
        let from = self.net.tabs.get(&id).map_or(0, |t| t.pushed);
        let p = evaluate_params(script);
        let (limit, started) = (script_ms(script.timeout_ms), Instant::now());
        self.cdp(&id, "Runtime.evaluate", p, move |app, r| {
            // CDP calls a script it had to end an "Internal error".
            let r = r.map_err(
                |e| match started.elapsed() >= Duration::from_millis(limit) {
                    true => format!("the script was stopped after {limit} ms (timeout_ms)"),
                    false => e,
                },
            );
            // replMode does not wait for a promise the script returns. The second call does, and turns objects into JSON.
            let object = match &r {
                Ok(v) if v.get("exceptionDetails").is_none() => v["result"]["objectId"].as_str(),
                _ => None,
            };
            let Some(object) = object else {
                return answer(app, &tab, from, &tx, r);
            };
            let p = json!({"objectId": object, "functionDeclaration": "function(){return this}",
                           "awaitPromise": true, "returnByValue": true, "userGesture": true});
            let (t, held) = (tab.clone(), object.to_string());
            app.cdp(&tab, "Runtime.callFunctionOn", p, move |app, r| {
                answer(app, &t, from, &tx, r);
                app.cdp0(&t, "Runtime.releaseObject", json!({"objectId": held}));
            });
        });
    }

    /// Refs of this document went to the agent.
    pub(super) fn agent_refs(&mut self, id: &str, doc: u64, tx: &Reply) {
        if let Some(t) = self.net.agent.0.get_mut(id) {
            t.refs = Some(doc);
        }
        reply(tx, json!({"ok": true}));
    }

    /// Events of agent tabs. True = handled here.
    pub(super) fn agent_event(
        &mut self,
        tab: &str,
        session: &str,
        method: &str,
        v: &Value,
    ) -> bool {
        let s = |v: &Value| v.as_str().unwrap_or("").to_string();
        if !matches!(
            method,
            "Target.attachedToTarget"
                | "Target.detachedFromTarget"
                | "Page.javascriptDialogOpening"
                | "Page.javascriptDialogClosed"
                | "Page.frameNavigated"
                | "Input.dragIntercepted"
        ) {
            return false;
        }
        let shows = self.b.tab(tab).is_none_or(|t| self.guard_shows(t));
        let Some(t) = self.net.agent.0.get_mut(tab) else {
            return true;
        };
        match method {
            "Target.attachedToTarget" => {
                let (id, child) = (s(&v["targetInfo"]["targetId"]), s(&v["sessionId"]));
                if v["targetInfo"]["type"] != "iframe" || child.is_empty() {
                    return true;
                }
                t.frames.retain(|f| f.id != id);
                t.frames.push(Frame {
                    n: t.next,
                    id,
                    session: child.clone(),
                    parent: session.to_string(),
                });
                t.next += 1;
                // Frames inside this one, and what locating elements in it needs.
                for (m, p) in [
                    ("DOM.enable", json!({})),
                    ("Target.setAutoAttach", auto_attach(true)),
                ] {
                    self.cdp_in(tab, &child, m, p, |_, _| {});
                }
            }
            "Target.detachedFromTarget" => {
                // The frames inside it are gone too; their own events went to the closed session.
                let mut gone = vec![s(&v["sessionId"])];
                while let Some(x) = gone.pop() {
                    gone.extend(
                        t.frames
                            .iter()
                            .filter(|f| f.parent == x)
                            .map(|f| f.session.clone()),
                    );
                    t.frames.retain(|f| f.session != x);
                }
            }
            "Page.javascriptDialogOpening" => {
                let kind = s(&v["type"]);
                // What it settled for its own pages is no answer for another site.
                match t.answer(&kind).filter(|_| shows || kind == LEAVE) {
                    Some((accept, text)) => self.agent_close_dialog(tab, accept, text),
                    None => {
                        let said = match shows {
                            true => s(&v["message"]),
                            false => "(from a site agents may not use)".into(),
                        };
                        let d = (kind, said);
                        let e = json!({"ok": false, "error": dialog_text(&d)});
                        t.dialog = Some(d);
                        for tx in std::mem::take(&mut t.waiting) {
                            reply(&tx, e.clone());
                        }
                    }
                }
            }
            "Page.javascriptDialogClosed" => t.dialog = None,
            "Page.frameNavigated" => {
                if session.is_empty() && v["frame"]["parentId"].is_null() {
                    t.doc += 1;
                }
            }
            _ => t.drag = v["data"].clone(),
        }
        true
    }

    fn agent_close_dialog(&mut self, tab: &str, accept: bool, text: Option<String>) {
        let mut p = json!({"accept": accept});
        if let Some(t) = text {
            p["promptText"] = json!(t);
        }
        self.cdp0(tab, "Page.handleJavaScriptDialog", p);
    }

    /// `handle_dialog`: accept / dismiss the open one, or auto_accept / auto_dismiss / ask for the next ones.
    pub(super) fn agent_dialog(&mut self, id: &str, action: &str, text: Option<String>, tx: Reply) {
        let Some(t) = self.net.agent.0.get_mut(id) else {
            // Nothing was done in this tab yet: prepare it first, then come back.
            if self.b.tab(id).is_none() || !action.starts_with("auto_") {
                return reply(
                    &tx,
                    json!({"ok": false, "error": "no dialog is open in this tab"}),
                );
            }
            self.agent_prepare(id);
            if self.net.agent.0.contains_key(id) {
                self.agent_dialog(id, action, text, tx);
            }
            return;
        };
        let open = t.dialog.is_some();
        let done = |m: &str| json!({"ok": true, "result": m});
        match action {
            "accept" | "dismiss" if !open => reply(
                &tx,
                json!({"ok": false, "error": "no dialog is open in this tab"}),
            ),
            "accept" | "dismiss" => {
                t.dialog = None;
                self.agent_close_dialog(id, action == "accept", text);
                reply(&tx, done(&format!("dialog {action}ed")));
            }
            "auto_accept" | "auto_dismiss" => {
                let accept = action == "auto_accept";
                t.auto = Some((accept, text.clone()));
                if t.dialog.take().is_some() {
                    self.agent_close_dialog(id, accept, text);
                }
                reply(
                    &tx,
                    done("dialogs in this tab are now answered by themselves"),
                );
            }
            "ask" => {
                t.auto = None;
                reply(&tx, done("dialogs in this tab wait for an answer again"));
            }
            a => reply(
                &tx,
                json!({"ok": false, "error": format!("unknown action '{a}' (accept, dismiss, auto_accept, auto_dismiss, ask)")}),
            ),
        }
    }

    /// The window has another size: background tabs an agent works in get it too, not only the tab in front.
    pub(super) fn agents_resized(&self) {
        let drawn = self.net.agent.0.iter().filter(|(_, t)| t.drawn);
        drawn.for_each(|(id, _)| self.show_offscreen(id));
    }

    /// Background tabs the agent left alone for a moment stop rendering again.
    pub(super) fn agents_rest(&mut self) {
        let mut rest = vec![];
        for (id, t) in &mut self.net.agent.0 {
            if t.drawn && t.used.elapsed() > DRAW {
                t.drawn = false;
                rest.push(id.clone());
            }
        }
        rest.iter().for_each(|id| self.hide_offscreen(id));
        self.agents_mark();
    }

    /// Bring the marks in the tab strip and the input locks in line with what agents are doing.
    pub(super) fn agents_mark(&mut self) {
        self.net.agent.1.retain(|id| self.b.tab(id).is_some());
        self.net.agent.2.retain(|id| self.b.tab(id).is_some());
        let now = self.net.agent.marks();
        if now == self.agent_marks {
            return;
        }
        let held = |m: &Marks, id: &str| m.get(id).is_some_and(|s| s == "working");
        for t in &self.b.tabs {
            let on = held(&now, &t.id);
            if on == held(&self.agent_marks, &t.id) {
                continue;
            }
            if self.views.get(&t.id).is_some() {
                self.views.lock(&t.id, on);
                // The keys the user presses next must not reach the page either.
                if on && self.focused && self.b.active_tab_id.as_deref() == Some(t.id.as_str()) {
                    let _ = self.chrome.focus();
                }
            }
        }
        self.agent_marks = now;
        self.touch();
    }

    /// Does a new tab of an agent that names no session get one of its own?
    pub(super) fn agent_apart(&self) -> bool {
        self.b.settings.effective().isolated_accounts
            && self.b.settings.default_session_mode != "shared"
    }

    /// Is this about a tab the user took over? Also through its session, group or workspace, or all tabs at once.
    pub(super) fn agent_barred(&self, r: &crate::automation::Req) -> bool {
        use crate::{automation::Kind, ipc::Cmd, model::SessionMode};
        let taken: Vec<_> = self
            .b
            .tabs
            .iter()
            .filter(|t| self.net.agent.taken(&t.id))
            .collect();
        if taken.is_empty() {
            return false;
        }
        // The session a new tab would join, as `Kind::Cmd` in app.rs works it out.
        let main = || self.b.main_session().map(|s| s.id.clone());
        let joins = match &r.kind {
            Kind::Cmd(Cmd::NewTab {
                mode,
                hidden,
                session_id,
                ..
            }) => match mode {
                Some(SessionMode::Isolated | SessionMode::Temporary) => None,
                Some(SessionMode::Main) => main(),
                Some(SessionMode::Shared) if *hidden => main(),
                _ if session_id.is_some() => session_id.clone(),
                Some(SessionMode::Shared) => self.b.front_session().or_else(main),
                None if self.agent_apart() => None,
                _ => main(),
            },
            _ => None,
        };
        taken.iter().any(|t| {
            joins.as_ref() == Some(&t.session_id)
                || r.tabs.iter().any(|x| {
                    x == crate::automation::EVERYWHERE
                        || *x == t.id
                        || *x == t.session_id
                        || *x == t.workspace_id
                        || t.group_id.as_ref() == Some(x)
                })
        })
    }

    /// The user takes a tab over: whatever the agent is doing there ends now. Or hands it back.
    pub(super) fn agent_pause(&mut self, id: &str, paused: bool) {
        if self.b.tab(id).is_none() {
            return;
        }
        self.net_forget_tab(id);
        if paused {
            self.script_hosts_end();
            self.net.agent.1.insert(id.to_string());
            if let Some(t) = self.net.agent.0.remove(id) {
                for tx in &t.waiting {
                    reply(tx, json!({"ok": false, "error": TAKEN}));
                }
                self.agent_leave(id);
            }
        } else {
            self.net.agent.1.remove(id);
        }
        super::guard::yours(id);
        self.agents_mark();
    }

    /// Its agent was paused: whatever runs in these tabs ends, and they are the user's again.
    pub(super) fn agent_let_go(&mut self, tabs: &[String]) {
        for id in tabs {
            super::guard::yours(id);
            if self.net.icpt.by_agent(id) {
                self.intercept_off(id); // or the page would go on waiting for the agent
            }
            if let Some(t) = self.net.agent.0.remove(id) {
                for tx in &t.waiting {
                    reply(tx, json!({"ok": false, "error": super::guard::PAUSED}));
                }
                self.agent_leave(id);
            }
        }
        self.agents_mark();
    }

    /// Agent control was turned off: leave every tab as it was found.
    pub(super) fn agents_leave(&mut self) {
        let all = std::mem::take(&mut self.net.agent);
        self.net.agent.2 = all.2;
        for id in all.0.into_keys() {
            self.agent_leave(&id);
        }
    }

    fn agent_leave(&mut self, id: &str) {
        self.hide_offscreen(id);
        self.cdp0(id, "Target.setAutoAttach", auto_attach(false));
        self.agent_focus(id, false);
        // A drag that was cut off.
        self.cdp0(id, "Input.setInterceptDrags", json!({"enabled": false}));
        for (m, p) in crate::pagectl::emulate_reset() {
            self.cdp0(id, m, p);
        }
        self.cdp0(id, "Overlay.disable", json!({}));
        self.cdp0(id, "DOM.disable", json!({}));
        self.cdp0(id, "Page.disable", json!({}));
    }
}

/// `args` goes in as data: a JSON text in a string literal, on the script's first line so that line numbers stay.
/// In a block, so that neither the page nor the next script can read it.
fn evaluate_params(s: &Script) -> Value {
    let expression = match &s.args {
        Some(a) => format!(
            "{{let args=JSON.parse({});{}\n}}",
            Value::String(a.to_string()),
            s.text
        ),
        None => s.text.clone(),
    };
    // `timeout` ends a script that never gives the page back, such as `for(;;){}`.
    json!({"expression": expression, "awaitPromise": true, "replMode": true,
           "timeout": script_ms(s.timeout_ms)})
}

fn auto_attach(on: bool) -> Value {
    json!({"autoAttach": on, "waitForDebuggerOnStart": false, "flatten": true, "filter": [{"type": "iframe"}]})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dialog_answers_the_calls_it_blocks() {
        let mut a = Agents::default();
        let (tx, rx) = std::sync::mpsc::channel();
        assert!(a.block("t", &tx).is_none() && !a.recent("t")); // not an agent tab
        a.0.insert("t".into(), AgentTab::new());
        for _ in 0..MAX_WAITING + 5 {
            assert!(a.block("t", &tx).is_none());
        }
        assert!(a.recent("t"));
        let t = a.0.get_mut("t").unwrap();
        assert_eq!(t.waiting.len(), MAX_WAITING);
        t.dialog = Some(("confirm".into(), "Delete?".into()));
        let why = a.block("t", &tx).unwrap();
        assert!(why.starts_with("the page opened a confirm dialog: \"Delete?\""));
        assert!(crate::pagectl::locate::fatal(&why));
        assert!(rx.try_recv().is_err());
        assert_eq!(a.marks().get("t").unwrap(), "working");
        a.1.insert("t".into());
        assert!(a.taken("t") && a.marks()["t"] == "paused");
        assert!(crate::pagectl::locate::fatal(TAKEN));
        a.retain(|_| false);
        assert!(!a.recent("t"));
    }

    #[test]
    fn script_arguments_are_data_not_code() {
        let mut s = Script {
            text: "args.a".into(),
            args: Some(json!({"a": "\");alert(1)//", "__proto__": 1})),
            timeout_ms: Some(999_999),
        };
        let p = evaluate_params(&s);
        let e = p["expression"].as_str().unwrap();
        // The literal reads back as exactly the JSON text of the arguments.
        let lit = &e["{let args=JSON.parse(".len()..e.len() - ");args.a\n}".len()];
        let json: String = serde_json::from_str(lit).unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&json).unwrap(),
            s.args.clone().unwrap()
        );
        assert_eq!(p["timeout"], 300_000);
        s.args = None;
        assert_eq!(evaluate_params(&s)["expression"], "args.a");
    }

    #[test]
    fn dialogs_are_the_users_again_when_the_agent_is_done() {
        let mut t = AgentTab::new();
        assert_eq!(t.answer(LEAVE), Some((true, None)));
        assert_eq!(t.answer("confirm"), None);
        t.auto = Some((false, None));
        assert_eq!(t.answer("confirm"), Some((false, None)));
        let ago = |d: Duration| {
            Instant::now()
                .checked_sub(d + Duration::from_secs(1))
                .unwrap()
        };
        t.used = ago(DRAW);
        assert_eq!(t.answer(LEAVE), None);
        assert!(t.answer("confirm").is_some());
        t.used = ago(KEEP);
        assert_eq!(t.answer("confirm"), None);
    }
}
