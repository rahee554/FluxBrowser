//! Local automation API (docs/MCP.md). Runs only while Developer Mode and its AI Agent Control switch are on
//! (OD-021). 127.0.0.1 only, per-run token,
//! one JSON line in -> one JSON line out. The listener thread never touches WebViews: it parses,
//! authenticates, forwards `Ev::Auto` to the event loop and waits for the reply on a channel.
use crate::{
    app::guard::{self, Risk, Who},
    ipc::Cmd,
    pagectl as pc, Ev,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicI64, Ordering::Relaxed},
        mpsc, Arc,
    },
    time::Duration,
};
use tao::event_loop::EventLoopProxy;

pub enum Kind {
    Cmd(Cmd),
    State,
    /// Latest task-manager sample (task_manager must be on).
    Procs,
    Eval {
        id: String,
        script: Script,
    },
    Screenshot {
        id: String,
    },
    Net(Box<Net>),
    /// Files downloaded since the browser started.
    Downloads,
    /// Hidden helper for a script (scriptcmd.rs).
    ScriptHost(crate::app::scriptcmd::Host),
    /// Run the smart-cache trim now (keep this many minutes of cache; default 0). Dev/test only.
    CacheTrim {
        keep_minutes: u32,
    },
    /// Session / cookie import and export: an IPC command whose reply carries its result (UI thread).
    Io(Cmd),
    /// Multi-step page control; runs on the connection thread, never sent to the event loop.
    Flow(Flow),
    /// Ask the user before a step (app/guard.rs). Not a request of the API.
    Ask {
        kind: Risk,
        what: String,
        tab: String,
    },
    /// Is the tab still one this agent may see? Not a request of the API.
    Still,
    Tool(Tool),
}

/// The tools of OD-033 that work from what the browser holds.
#[derive(Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case", deny_unknown_fields)]
pub enum Tool {
    /// What the user pointed at and asked for: `list`, `take`, `done`.
    UserRequests {
        action: String,
        ask: Option<u64>,
        reply: Option<String>,
    },
    /// The last seconds of a tab.
    Moment {
        id: String,
        seconds: Option<u32>,
        #[serde(default)]
        pictures: bool,
    },
    MomentRecord {
        id: String,
        on: bool,
    },
    /// `save`, `list`, `restore`, `delete`.
    SavePoint {
        action: String,
        id: Option<String>,
        name: Option<String>,
        point: Option<u64>,
    },
}

/// Network / console / cookie / raw-CDP requests that need a reply with data (UI thread).
#[derive(Deserialize)]
#[serde(tag = "cmd", deny_unknown_fields)]
pub enum Net {
    #[serde(rename = "net_list")]
    List {
        id: String,
        text: Option<String>,
        #[serde(rename = "type")]
        rtype: Option<String>,
        status: Option<String>,
        domain: Option<String>,
        method: Option<String>,
        limit: Option<usize>,
    },
    #[serde(rename = "net_get")]
    Get {
        id: String,
        req_id: String,
        #[serde(default)]
        body: bool,
        #[serde(default)]
        include_secrets: bool,
    },
    #[serde(rename = "net_export_har")]
    ExportHar {
        id: String,
        #[serde(default)]
        include_secrets: bool,
    },
    #[serde(rename = "net_intercept")]
    Intercept {
        id: String,
        req: crate::app::intercept::InterceptReq,
    },
    #[serde(rename = "net_rule_list")]
    RuleList {},
    #[serde(rename = "net_rule_add")]
    RuleAdd { rule: Value },
    #[serde(rename = "console_logs")]
    Console {
        id: String,
        level: Option<String>,
        limit: Option<usize>,
    },
    #[serde(rename = "cookies_list")]
    CookiesList {
        session_id: String,
        url: Option<String>,
    },
    #[serde(rename = "cookie_set")]
    CookieSet {
        session_id: String,
        cookie: crate::net::Cookie,
    },
    #[serde(rename = "cookie_delete")]
    CookieDelete {
        session_id: String,
        name: String,
        domain: String,
        path: String,
    },
    #[serde(rename = "cdp")]
    Cdp {
        id: String,
        /// Session of an iframe in another process; empty = the page.
        #[serde(default)]
        session: String,
        method: String,
        #[serde(default)]
        params: Value,
    },
    /// Frames, open dialog and load state of a tab; the first call prepares it for page control.
    #[serde(rename = "page_info")]
    Info { id: String },
    /// Refs of this document were just handed out (`page_info` says which one it is). Not a request of the API.
    #[serde(skip)]
    Refs { id: String, doc: u64 },
    /// Steps of a comparison or a speed report (compare.rs). Not a request of the API.
    #[serde(skip)]
    Look {
        id: String,
        method: String,
        params: Value,
    },
    /// Answer the open JavaScript dialog, or set how the next ones are answered.
    #[serde(rename = "handle_dialog")]
    Dialog {
        id: String,
        action: String,
        text: Option<String>,
    },
}

/// Page-control flows (docs/MCP.md): built on `Net::Cdp` round trips. `ref` = snapshot ref or locator.
#[derive(Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case", deny_unknown_fields)]
pub enum Flow {
    Snapshot {
        id: String,
        #[serde(rename = "ref")]
        r: Option<String>,
        #[serde(default)]
        interactive: bool,
        /// Only lines with this text, and what they are inside of.
        find: Option<String>,
    },
    /// Outline an element in the window, or remove the outline (no ref).
    Highlight {
        id: String,
        #[serde(rename = "ref")]
        r: Option<String>,
    },
    /// A locator that means exactly this element.
    Locator {
        id: String,
        #[serde(rename = "ref")]
        r: String,
    },
    /// Drop files or text on an element, as if dragged in from another program.
    Drop {
        id: String,
        #[serde(rename = "ref")]
        r: String,
        #[serde(default)]
        files: Vec<String>,
        text: Option<String>,
    },
    Click {
        id: String,
        #[serde(rename = "ref")]
        r: String,
        #[serde(default)]
        options: pc::ClickOpts,
    },
    Type {
        id: String,
        #[serde(rename = "ref")]
        r: Option<String>,
        text: String,
        #[serde(default)]
        slowly: bool,
        #[serde(default)]
        submit: bool,
    },
    PressKey {
        id: String,
        key: String,
        #[serde(rename = "ref")]
        r: Option<String>,
    },
    WaitFor {
        id: String,
        text: Option<String>,
        selector: Option<String>,
        #[serde(default)]
        gone: bool,
        timeout_ms: Option<u64>,
    },
    WaitLoad {
        id: String,
        timeout_ms: Option<u64>,
        /// After an action that may not navigate at all: do not wait long for a navigation to begin.
        #[serde(default)]
        quick: bool,
    },
    Expect {
        id: String,
        #[serde(rename = "ref")]
        r: Option<String>,
        state: String,
        value: Option<String>,
        timeout_ms: Option<u64>,
    },
    NetWaitFor {
        id: String,
        url_pattern: String,
        timeout_ms: Option<u64>,
    },
    Hover {
        id: String,
        #[serde(rename = "ref")]
        r: String,
    },
    Mouse {
        id: String,
        action: String,
        x: f64,
        y: f64,
    },
    Scroll {
        id: String,
        #[serde(rename = "ref")]
        r: Option<String>,
        #[serde(default)]
        dx: f64,
        #[serde(default)]
        dy: f64,
    },
    Drag {
        id: String,
        from: String,
        to: String,
    },
    SelectOption {
        id: String,
        #[serde(rename = "ref")]
        r: String,
        values: Vec<String>,
    },
    FillForm {
        id: String,
        fields: Vec<pc::Field>,
        #[serde(default)]
        submit: bool,
    },
    Upload {
        id: String,
        #[serde(rename = "ref")]
        r: Option<String>,
        files: Vec<String>,
    },
    FindText {
        id: String,
        text: String,
    },
    EvalOn {
        id: String,
        #[serde(rename = "ref")]
        r: String,
        script: String,
        args: Option<Value>,
        timeout_ms: Option<u64>,
    },
    Emulate {
        id: String,
        options: pc::Emulate,
    },
    /// Picture of the visible page, one element or the whole page, returned inline as base64.
    Capture {
        id: String,
        #[serde(rename = "ref")]
        r: Option<String>,
        #[serde(default)]
        full_page: bool,
        /// JPEG quality 1-100; absent = PNG.
        jpeg: Option<u8>,
        /// Also save it in `<root>/screenshots` (never for a private tab).
        #[serde(default)]
        save: bool,
    },
    /// The page now against the page as it was at `before`.
    Compare {
        id: String,
        action: crate::compare::Action,
        /// Load it again first, so that both are measured the same way.
        #[serde(default = "yes")]
        reload: bool,
    },
    /// What makes the page slow.
    Speed {
        id: String,
        #[serde(default = "yes")]
        reload: bool,
    },
    /// The page as a PDF in `<root>/exports`.
    Pdf {
        id: String,
        #[serde(default)]
        landscape: bool,
    },
}

fn yes() -> bool {
    true
}

/// What `eval` runs.
pub struct Script {
    pub text: String,
    /// The script reads it as `args`.
    pub args: Option<Value>,
    pub timeout_ms: Option<u64>,
}

/// How long a script may run: 30 s, or as asked, at most 5 minutes.
pub fn script_ms(timeout_ms: Option<u64>) -> u64 {
    timeout_ms.unwrap_or(30_000).clamp(1, 300_000)
}

pub struct Req {
    pub kind: Kind,
    /// The tabs it is about: refused while the user has taken one of them over.
    pub tabs: Vec<String>,
    /// The command, for the rules of the user (app/guard.rs).
    pub name: String,
    pub who: Arc<Who>,
    /// The user paused this agent.
    pub paused: Arc<AtomicBool>,
    /// The site the user said yes for: the step is not for another one.
    pub host: Option<String>,
    pub tx: mpsc::Sender<String>,
}

#[derive(Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case", deny_unknown_fields)]
enum Extra {
    GetState {},
    Eval {
        id: String,
        script: String,
        args: Option<Value>,
        timeout_ms: Option<u64>,
    },
    Screenshot {
        id: String,
    },
}

fn ct_eq(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}

/// Authenticate and parse a request. Returns (cmd name, tab id for the audit log, kind).
fn parse(mut v: Value, token: &str) -> Result<(String, Vec<String>, Kind), String> {
    let obj = v.as_object_mut().ok_or("expected a JSON object")?;
    let t = obj.remove("token");
    if !t
        .as_ref()
        .and_then(Value::as_str)
        .is_some_and(|t| ct_eq(t, token))
    {
        return Err("unauthorized".into());
    }
    let name = obj
        .get("cmd")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let many = ["ids", "tab_ids"]
        .iter()
        .filter_map(|k| obj.get(*k)?.as_array());
    // Everything the command is about: tabs, and also their session, group or workspace.
    let others = [
        "tab_id",
        "session_id",
        "into_session_id",
        "group_id",
        "workspace_id",
    ];
    let mut tabs: Vec<String> = obj
        .get("id")
        .into_iter()
        .chain(many.flatten())
        .chain(others.iter().filter_map(|k| obj.get(*k)))
        .filter_map(|x| x.as_str().map(String::from))
        .collect();
    if everywhere(&name, obj) {
        tabs.push(EVERYWHERE.into());
    }
    refuse(&name, &v)?;
    let kind = match name.as_str() {
        // The upload action checks the files; the raw call does not.
        "cdp"
            if ["DOM.setFileInputFiles", "Input.dispatchDragEvent"]
                .iter()
                .any(|m| v["method"] == *m) =>
        {
            return Err("use upload to add files, and drag to drag elements".into())
        }
        // It would give the body of a sign-in, which net_get does not have.
        "cdp" if v["method"] == "Network.getRequestPostData" => {
            return Err("use net_get to read the body of a request".into())
        }
        "net_list" | "net_get" | "net_export_har" | "net_rule_list" | "net_rule_add"
        | "net_intercept" | "console_logs" | "cookies_list" | "cookie_set" | "cookie_delete"
        | "cdp" | "page_info" | "handle_dialog" => Kind::Net(Box::new(
            serde_json::from_value(v).map_err(|e| e.to_string())?,
        )),
        "processes" => Kind::Procs,
        "downloads_list" => Kind::Downloads,
        "script_host" => Kind::ScriptHost(crate::app::scriptcmd::parse(v)?),
        "cache_trim_now" => Kind::CacheTrim {
            keep_minutes: v["keep_minutes"].as_u64().unwrap_or(0).min(1440) as u32,
        },
        "session_export" | "session_import" | "cookies_export" | "cookies_import" => {
            Kind::Io(serde_json::from_value(v).map_err(|e| e.to_string())?)
        }
        // A native dialog would block the UI waiting for a human.
        "pick_file" => return Err("pick_file is not available over automation".into()),
        "snapshot" | "click" | "type" | "press_key" | "wait_for" | "net_wait_for" | "hover"
        | "scroll" | "drag" | "select_option" | "fill_form" | "find_text" | "capture" | "mouse"
        | "wait_load" | "expect" | "upload" | "eval_on" | "emulate" | "pdf" | "highlight"
        | "locator" | "drop" | "compare" | "speed" => {
            Kind::Flow(serde_json::from_value(v).map_err(|e| e.to_string())?)
        }
        "user_requests" | "moment" | "moment_record" | "save_point" => {
            Kind::Tool(serde_json::from_value(v).map_err(|e| e.to_string())?)
        }
        "get_state" | "eval" | "screenshot" => match serde_json::from_value::<Extra>(v) {
            Ok(Extra::GetState {}) => Kind::State,
            Ok(Extra::Eval {
                id,
                script: text,
                args,
                timeout_ms,
            }) => Kind::Eval {
                id,
                script: Script {
                    text,
                    args,
                    timeout_ms,
                },
            },
            Ok(Extra::Screenshot { id }) => Kind::Screenshot { id },
            Err(e) => return Err(e.to_string()),
        },
        _ => Kind::Cmd(serde_json::from_value(v).map_err(|e| e.to_string())?),
    };
    // Looked at after parsing: serde accepts more than one shape for the same setting.
    if let Kind::Cmd(Cmd::SetSettings { settings: s }) = &kind {
        for (k, set) in [
            ("developer_mode", s.developer_mode.is_some()),
            ("developer", s.developer.is_some()),
            ("isolated_tabs", s.isolated_tabs.is_some()),
            // Sign-ins of extensions would go from one session to another.
            ("ext_share", s.ext_share.is_some()),
            // Where every site's address comes from.
            ("dns_server", s.dns_server.is_some()),
            // The user runs these later, perhaps in a page the agent may not touch.
            ("snippets", s.snippets.is_some()),
            ("api_requests", s.api_requests.is_some()),
            ("api_vars", s.api_vars.is_some()),
            ("agent_rules", s.agent_rules.is_some()),
            (
                "password_manager",
                s.privacy
                    .as_ref()
                    .is_some_and(|p| p.password_manager.is_some()),
            ),
            // What sites may ask the user for, and which website gets the e-mail links.
            ("never_ask", s.never_ask.is_some()),
            ("ask_session", s.ask_session.is_some()),
            ("mail_links", s.mail_links.is_some()),
            ("phone_links", s.phone_links.is_some()),
            (
                "private_picture",
                (s.interface.as_ref()).is_some_and(|i| i.private_picture.is_some()),
            ),
            // Which program runs next time.
            ("auto_update", s.auto_update.is_some()),
        ] {
            if set {
                return Err(format!("setting '{k}' cannot be changed over automation"));
            }
        }
    }
    Ok((name, tabs, kind))
}

/// A command that opens a native file dialog would block the UI waiting for a human.
/// Among the targets of a request: it reaches every tab.
pub const EVERYWHERE: &str = "*";

/// Commands that change all tabs at once, or end the browser and with it the memory of which tabs the user took over.
fn everywhere(name: &str, v: &serde_json::Map<String, Value>) -> bool {
    match name {
        "window" => v.get("action").is_some_and(|a| a == "close"),
        "set_user_agent" => v.get("scope").is_some_and(|s| s == "all"),
        "end_process"
        | "set_settings"
        | "clear_browsing_data"
        | "clear_cache_keep_logins"
        | "net_rule_add"
        | "net_rule_upsert"
        | "net_rule_delete"
        | "net_rule_move" => true,
        _ => false,
    }
}

fn refuse(name: &str, v: &Value) -> Result<(), String> {
    match name {
        "ext_install_file" | "ext_load_unpacked" if !v["path"].is_string() => {
            Err(format!("{name} over automation needs a path"))
        }
        "permission_answer" => Err("only the user can answer a site's question".into()),
        "sign_in_with" => Err("only the user can choose the session to sign in with".into()),
        "ext_set_isolated" | "ext_set_sites" => {
            Err("only the user can choose where extensions run".into())
        }
        "ext_set_key" | "ext_ask_key" => {
            Err("only the user can choose the keys of an extension".into())
        }
        "ext_copy_data" | "ext_revoke_data" => {
            Err("only the user can copy the data of an extension".into())
        }
        "ext_panel_area" => Err("only the interface knows where the side panel goes".into()),
        // The same answer given beforehand. Taking a permission away is fine.
        "permission_set" if v["state"] != "ask" && v["state"] != "block" => {
            Err("only the user can allow a site something".into())
        }
        "split_make" | "split_add" | "split_swap" | "split_pick" | "split_take_out"
        | "split_end" | "split_share" | "split_layout" => {
            Err("only the user can arrange tabs side by side".into())
        }
        "site_clear" | "history_remove" | "history_remove_site" => {
            Err("only the user can clear a website".into())
        }
        "default_browser" => Err("only the user can choose the default browser".into()),
        "update_check" | "update_install" | "restart" => {
            Err("only the user can update or restart Flux".into())
        }
        // Where a site's address comes from, as with the setting for all tabs.
        "set_tab_dns" => Err("only the user can choose a DNS server".into()),
        // It could put a page an agent chose among the user's sign-ins.
        "tab_convert" => Err("only the user can move a tab to another session".into()),
        "tab_picture" => Err("only the user can choose what pictures of tabs show".into()),
        "tabs_to_main" => Err("only the user can work with profiles".into()),
        n if n.starts_with("profile_") => Err("only the user can work with profiles".into()),
        "snippet_run" | "page_check" | "page_check_show" | "site_reset" | "local_servers"
        | "api_send" | "net_export" => {
            Err("this tool belongs to the developer dock; agents have tools of their own".into())
        }
        n if n.starts_with("login_") || n.starts_with("logins_") => {
            Err("only the user can work with saved passwords".into())
        }
        "agent_pause" => Err("only the user can take a tab over or hand it back".into()),
        n if n.starts_with("agent_") || n == "agents_list" => {
            Err("only the user can answer for agents, pause or show them".into())
        }
        n if [
            "ask_",
            "asks_",
            "page_compare",
            "page_speed",
            "point_",
            "points_",
        ]
        .iter()
        .any(|p| n.starts_with(p))
            || ["moment_get", "moment_rec"].contains(&n) =>
        {
            Err("this tool belongs to the developer dock; agents have tools of their own".into())
        }
        _ => Ok(()),
    }
}

/// How long the event loop may take to answer. Session/cookie files involve slow key derivation.
fn reply_limit(kind: &Kind) -> Duration {
    Duration::from_secs(match kind {
        Kind::Io(_) => 120,
        Kind::Ask { .. } => guard::ANSWER_IN.as_secs() + 10,
        // A little longer than the script may run, so that its own end is what gets reported.
        Kind::Eval { script, .. } => script_ms(script.timeout_ms).div_ceil(1000) + 2,
        Kind::ScriptHost(crate::app::scriptcmd::Host::Eval { timeout_ms, .. }) => {
            timeout_ms.min(&300_000).div_ceil(1000) + 2
        }
        // Waits for the frame to be drawn; one that never is must not hold up the whole action.
        Kind::Net(n) if matches!(&**n, Net::Cdp { session, method, .. } if !session.is_empty() && method.starts_with("Accessibility.")) => {
            4
        }
        _ => 30,
    })
}

/// The way to the event loop for one connection. It ends with the switch, also in the middle of an action.
struct Line<'a> {
    proxy: &'a EventLoopProxy<Ev>,
    live: &'a Live,
    tabs: &'a [String],
    name: &'a str,
    who: &'a Arc<Who>,
    paused: &'a Arc<AtomicBool>,
    /// Instead of the usual time to answer.
    limit: Option<Duration>,
    /// What the user just said yes to: the kind of step, and the site.
    yes: &'a std::cell::RefCell<Option<(Risk, String)>>,
}

impl Line<'_> {
    /// The site a step must still be on. After a press the page may go anywhere; only the press itself is bound.
    fn host(&self, kind: &Kind) -> Option<String> {
        let press = matches!(kind, Kind::Net(n) if matches!(&**n, Net::Cdp { method, params, .. }
            if method.starts_with("Input.") && ["mousePressed", "keyDown", "rawKeyDown"].iter().any(|t| params["type"] == *t)));
        let yes = self.yes.borrow();
        let (risk, host) = yes.as_ref()?;
        (press || *risk != Risk::Act).then(|| host.clone())
    }
}

const NO_ANSWER: &str =
    "no answer from the page in time; it may be busy. The action may have run: check with snapshot";

/// A script that did not end in time: stop it, but only if the page answers nothing else. Terminating an idle
/// page would hit whatever it runs next.
fn unstick(line: &Line, tab: &str) {
    let line = Line {
        limit: Some(Duration::from_secs(2)),
        ..*line
    };
    let run = |method: &str, params: Value| {
        ask(
            &line,
            Net::Cdp {
                id: tab.into(),
                session: String::new(),
                method: method.into(),
                params,
            },
        )
    };
    if run("Runtime.evaluate", json!({"expression": "1"})).is_err_and(|e| e == NO_ANSWER) {
        let _ = run("Runtime.terminateExecution", json!({}));
    }
}

/// Hand one request to the event loop and wait for its single reply.
fn rx_value(r: Result<String, mpsc::RecvTimeoutError>) -> Value {
    let v = r.ok().and_then(|r| serde_json::from_str(&r).ok());
    v.unwrap_or(json!({"ok": false}))
}

fn roundtrip(line: &Line, kind: Kind) -> Value {
    let off = || json!({"ok": false, "error": OFF});
    if line.live.stop.load(Relaxed) {
        return off();
    }
    let (tx, rx) = mpsc::channel();
    let limit = line.limit.unwrap_or_else(|| reply_limit(&kind));
    let host = line.host(&kind);
    // With a list of sites the page is looked at again before its answer goes out: it can have moved on meanwhile.
    let again = line.live.strict.load(Relaxed)
        && match &kind {
            Kind::Eval { .. } | Kind::Screenshot { .. } => true,
            Kind::Net(n) => matches!(
                &**n,
                Net::Cdp { .. } | Net::Info { .. } | Net::Look { .. } | Net::Console { .. }
            ),
            _ => false,
        };
    let script_tab = match &kind {
        Kind::Eval { id, .. } => Some(id.clone()),
        _ => None,
    };
    let late = if matches!(&kind, Kind::Net(n) if matches!(&**n, Net::Cdp { .. })) {
        NO_ANSWER
    } else {
        "Flux did not answer in time; the request may have run: check with get_state"
    };
    if line
        .proxy
        .send_event(Ev::Auto(Box::new(Req {
            kind,
            tabs: line.tabs.to_vec(),
            name: line.name.to_string(),
            who: line.who.clone(),
            paused: line.paused.clone(),
            host,
            tx,
        })))
        .is_err()
    {
        return json!({"ok": false, "error": "app is shutting down"});
    }
    let r = rx.recv_timeout(limit);
    match r {
        // Turned off (and maybe on again) while it ran: nothing more goes to this connection.
        _ if line.live.stop.load(Relaxed) => off(),
        Ok(_) if again && !line.who.is_user() => {
            let r = rx_value(r);
            let still = roundtrip(line, Kind::Still);
            match still["ok"] == true {
                true => r,
                false => still,
            }
        }
        Ok(r) => rx_value(Ok(r)),
        Err(_) => {
            let Some(tab) = script_tab else {
                return json!({"ok": false, "error": late});
            };
            unstick(line, &tab);
            json!({"ok": false, "error": "the script did not end within its timeout_ms; a loop was stopped, a promise that never settles is left as it is"})
        }
    }
}

impl Kind {
    /// What an agent makes carries its name, whichever command it uses.
    pub fn by_agent(&mut self) {
        if let Kind::Cmd(Cmd::NetRuleUpsert { rule }) = self {
            rule.by_agent = true;
        }
    }
}

/// A `Net` request that answers with `result`.
fn ask(line: &Line, n: Net) -> Result<Value, String> {
    let r = roundtrip(line, Kind::Net(Box::new(n)));
    if r["ok"] == true {
        Ok(r["result"].clone())
    } else {
        Err(r["error"].as_str().unwrap_or("cdp failed").to_string())
    }
}

/// Run `f` on a tab once its first page is on the way.
fn on_page(line: &Line, id: &str, f: impl FnOnce(pc::Page) -> Result<Value, String>) -> Value {
    // Sessions in which this action made remote objects: only those have something to give back.
    let made = std::cell::RefCell::new(std::collections::BTreeSet::new());
    let call = |session: &str, method: &str, params: Value| {
        use crate::compare::{ERRORS, LOOK, RELOAD};
        if let Some(method) = [RELOAD, LOOK, ERRORS].into_iter().find(|m| *m == method) {
            let (id, method) = (id.into(), method.into());
            return ask(line, Net::Look { id, method, params });
        }
        if params["objectGroup"].is_string() && !made.borrow().contains(session) {
            made.borrow_mut().insert(session.to_string());
        }
        ask(
            line,
            Net::Cdp {
                id: id.into(),
                session: session.into(),
                method: method.into(),
                params,
            },
        )
    };
    let info = || ask(line, Net::Info { id: id.into() });
    let mut page = pc::Page {
        call: &call,
        info: &info,
        began: false,
    };
    let end = std::time::Instant::now() + Duration::from_secs(15);
    let mut doc = None;
    let r = loop {
        match info() {
            Ok(i) if i["booting"] == true && std::time::Instant::now() < end => {
                page.began = true;
                std::thread::sleep(Duration::from_millis(5))
            }
            Ok(i) => {
                doc = i["doc"].as_u64();
                page.began |= i["began"] == true;
                break f(page);
            }
            Err(e) => break Err(e),
        }
    };
    // A snapshot, or a list to choose from: these refs are good for as long as the page shows this document. The ref in
    // "clicked ..." does not count: it would make the refs of an older snapshot good again.
    let has_refs = |t: &str| t.contains("[ref=");
    if let (Some(doc), true) = (
        doc,
        match &r {
            Ok(Value::String(t)) => t.starts_with("page: ") && has_refs(t),
            Ok(_) => false,
            Err(t) => has_refs(t),
        },
    ) {
        let _ = ask(line, Net::Refs { id: id.into(), doc });
    }
    pc::locate::release(page, &made.take());
    match r {
        Ok(Value::String(t)) => json!({"ok": true, "text": t}),
        Ok(mut v) => {
            v["ok"] = json!(true);
            v
        }
        Err(e) => json!({"ok": false, "error": e}),
    }
}

/// Base64 data to a file; returns its path and size.
fn save_file(dir: &Path, name: &str, data: &str) -> Result<(String, usize), String> {
    use base64::Engine;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data)
        .map_err(|_| "bad file data")?;
    let path = dir.join(name);
    std::fs::create_dir_all(dir)
        .and_then(|_| std::fs::write(&path, &bytes))
        .map_err(|e| format!("could not save the file: {e}"))?;
    Ok((path.display().to_string(), bytes.len()))
}

/// A page tool the user started in the developer dock. Blocks: call it on a thread of its own.
pub fn by_user(proxy: &EventLoopProxy<Ev>, f: Flow, id: &str) -> Value {
    let line = Line {
        proxy,
        live: &Live::default(),
        tabs: &[id.to_string()],
        name: "page_tool",
        who: &Arc::new(Who::user()),
        paused: &Default::default(),
        limit: None,
        yes: &Default::default(),
    };
    run_flow(f, &line, Path::new(""))
}

/// The user's yes, if they want to be asked about this kind of step.
fn may(line: &Line, tab: &str, kind: Risk, what: String) -> Result<(), String> {
    if !line.live.ask.load(Relaxed) {
        return Ok(());
    }
    let ask = Kind::Ask {
        kind,
        what,
        tab: tab.into(),
    };
    // Its own time to answer, whatever the step has.
    let r = roundtrip(
        &Line {
            limit: None,
            ..*line
        },
        ask,
    );
    if r["ok"] != true {
        return Err(r["error"].as_str().unwrap_or("not allowed").to_string());
    }
    let host = r["host"].as_str().filter(|h| !h.is_empty());
    *line.yes.borrow_mut() = host.map(|h| (kind, h.to_string()));
    Ok(())
}

/// Ask before a click or a key on something that says it pays, sends or deletes.
fn may_press(
    line: &Line,
    tab: &str,
    name: impl FnOnce() -> Result<String, String>,
) -> Result<(), String> {
    if !line.live.ask.load(Relaxed) {
        return Ok(());
    }
    let name = name()?;
    match guard::risky(&name) {
        true => may(line, tab, Risk::Act, format!("press {name}")),
        false => Ok(()),
    }
}

fn run_flow(f: Flow, line: &Line, root: &Path) -> Value {
    let text = |r: Result<String, String>| r.map(Value::String);
    let on = |id: &str, f: &dyn Fn(pc::Page) -> Result<Value, String>| on_page(line, id, f);
    match f {
        Flow::Hover { id, r } => on(&id, &|p| text(pc::hover(p, &r))),
        Flow::Mouse { id, action, x, y } => on(&id, &|p| {
            if action != "move" {
                may_press(line, &id, || pc::name_at(p, x, y))?;
            }
            text(pc::mouse_at(p, &action, x, y))
        }),
        Flow::Scroll { id, r, dx, dy } => on(&id, &|p| text(pc::scroll(p, r.as_deref(), dx, dy))),
        Flow::Drag { id, from, to } => on(&id, &|p| text(pc::drag(p, &from, &to))),
        Flow::SelectOption { id, r, values } => {
            on(&id, &|p| text(pc::select_option(p, &r, &values)))
        }
        Flow::FillForm { id, fields, submit } => on(&id, &|p| {
            if submit {
                let first = fields.first().map(|f| f.r.as_str());
                may_press(line, &id, || pc::name_of_submit(p, first))?;
            }
            text(pc::fill_form(p, &fields, submit))
        }),
        Flow::Upload { id, r, files } => {
            on(&id, &|p| text(pc::upload(p, r.as_deref(), &files, root)))
        }
        Flow::FindText { id, text: t } => on(&id, &|p| text(pc::find_text(p, &t))),
        Flow::EvalOn {
            id,
            r,
            script,
            args,
            timeout_ms,
        } => {
            let line = Line {
                limit: timeout_ms.map(|m| Duration::from_millis(script_ms(Some(m)).max(2000))),
                ..*line
            };
            let v = on_page(&line, &id, |p| {
                Ok(json!({"result": pc::eval_on(p, &r, &script, args.as_ref())?}))
            });
            if v["error"] == NO_ANSWER {
                unstick(&line, &id);
            }
            v
        }
        Flow::Emulate { id, options } => on(&id, &|p| text(pc::emulate(p, &options))),
        Flow::Highlight { id, r } => on(&id, &|p| text(pc::highlight(p, r.as_deref()))),
        Flow::Locator { id, r } => on(&id, &|p| text(pc::locate::suggest(p, &r))),
        Flow::Drop {
            id,
            r,
            files,
            text: t,
        } => on(&id, &|p| {
            text(pc::drop_on(p, &r, &files, t.as_deref(), root))
        }),
        Flow::Capture {
            id,
            r,
            full_page,
            jpeg,
            save,
        } => on(&id, &|p| {
            let data = pc::capture(p, r.as_deref(), full_page, jpeg)?;
            let mut v = json!({});
            if save && (p.info)()?["private"] != true {
                let ext = if jpeg.is_some() { "jpg" } else { "png" };
                let tab = &id[..8.min(id.len())];
                let name = format!("{tab}-{}.{ext}", crate::model::now_ms());
                v["path"] = json!(save_file(&root.join("screenshots"), &name, &data)?.0);
            }
            v["data"] = json!(data);
            Ok(v)
        }),
        Flow::Pdf { id, landscape } => on(&id, &|p| {
            if (p.info)()?["private"] == true {
                return Err("pages of private tabs are not saved to disk; use screenshot".into());
            }
            let name = format!("page-{}.pdf", crate::model::now_ms());
            let (path, bytes) = save_file(&root.join("exports"), &name, &pc::pdf(p, landscape)?)?;
            Ok(json!({"path": path, "bytes": bytes}))
        }),
        Flow::Snapshot {
            id,
            r,
            interactive,
            find,
        } => on(&id, &|p| {
            text(pc::snapshot(p, r.as_deref(), interactive, find.as_deref()))
        }),
        Flow::Click { id, r, options } => on(&id, &|p| {
            may_press(line, &id, || pc::name_of(p, &r))?;
            text(pc::click(p, &r, &options))
        }),
        Flow::Compare { id, action, reload } => {
            let owner = line.who.id.clone();
            on(&id, &|p| {
                crate::compare::run(p, &id, &owner, action, reload)
            })
        }
        Flow::Speed { id, reload } => on(&id, &|p| crate::compare::speed(p, reload)),
        Flow::Type {
            id,
            r,
            text: t,
            slowly,
            submit,
        } => on(&id, &|p| {
            if submit || (slowly && t.contains('\n')) {
                may_press(line, &id, || pc::name_of_submit(p, r.as_deref()))?;
            }
            text(pc::type_text(p, r.as_deref(), &t, slowly, submit))
        }),
        Flow::PressKey { id, key, r } => on(&id, &|p| {
            if key.contains("Enter") || key == "Space" || key == " " {
                may_press(line, &id, || pc::name_of_submit(p, r.as_deref()))?;
            }
            text(pc::press_key(p, &key, r.as_deref()))
        }),
        Flow::WaitFor {
            id,
            text: t,
            selector,
            gone,
            timeout_ms,
        } => on(&id, &|p| {
            text(pc::wait_for(
                p,
                t.as_deref(),
                selector.as_deref(),
                gone,
                timeout_ms,
            ))
        }),
        Flow::WaitLoad {
            id,
            timeout_ms,
            quick,
        } => on(&id, &|p| text(pc::wait_load(p, timeout_ms, quick))),
        Flow::Expect {
            id,
            r,
            state,
            value,
            timeout_ms,
        } => on(&id, &|p| {
            text(pc::expect(
                p,
                r.as_deref(),
                &state,
                value.as_deref(),
                timeout_ms,
            ))
        }),
        Flow::NetWaitFor {
            id,
            url_pattern,
            timeout_ms,
        } => {
            let end = std::time::Instant::now()
                + Duration::from_millis(timeout_ms.unwrap_or(10_000).clamp(100, 60_000));
            loop {
                let r = roundtrip(
                    line,
                    Kind::Net(Box::new(Net::List {
                        id: id.clone(),
                        text: None,
                        rtype: None,
                        status: None,
                        domain: None,
                        method: None,
                        limit: Some(500),
                    })),
                );
                if r["ok"] != true {
                    return r;
                }
                let hit = r["entries"].as_array().into_iter().flatten().find(|e| {
                    crate::net::glob_match(&url_pattern, e["url"].as_str().unwrap_or(""))
                        && (!e["status"].is_null() || !e["failed"].is_null())
                });
                if let Some(e) = hit {
                    return json!({"ok": true, "entry": e});
                }
                if r["capture"] != true {
                    return json!({"ok": false, "error": "capture is off for this tab; call net_start_capture first"});
                }
                if std::time::Instant::now() >= end {
                    return json!({"ok": false, "error": format!("timed out waiting for {url_pattern}")});
                }
                std::thread::sleep(Duration::from_millis(250));
            }
        }
    }
}

const MAX_REQUEST: u64 = 1 << 20;
const MAX_CONNECTIONS: usize = 200;

fn serve(s: TcpStream, token: &str, proxy: &EventLoopProxy<Ev>, root: &Path, live: &Live) {
    let log = &root.join("logs").join("automation.log");
    let _ = s.set_read_timeout(Some(Duration::from_secs(60)));
    let _ = s.set_nodelay(true);
    let Ok(mut out) = s.try_clone() else { return };
    let mut lines = BufReader::new(s);
    loop {
        let mut line = vec![];
        let n = (&mut lines).take(MAX_REQUEST).read_until(b'\n', &mut line);
        if !matches!(n, Ok(n) if n > 0) {
            return;
        }
        // Its other half would be read as the next request, and every later answer would belong to the one before.
        if line.len() as u64 >= MAX_REQUEST && line.last() != Some(&b'\n') {
            let e = "a request can be 1 MB at most";
            let _ = writeln!(out, "{}", json!({"ok": false, "error": e}));
            // Closed with bytes unread, Windows throws the answer away before the other side has read it.
            let _ = out.shutdown(std::net::Shutdown::Write);
            let _ = out.set_read_timeout(Some(Duration::from_secs(2)));
            let (end, mut rest) = (
                std::time::Instant::now() + Duration::from_secs(5),
                [0; 65536],
            );
            while std::time::Instant::now() < end && lines.read(&mut rest).is_ok_and(|n| n > 0) {}
            return;
        }
        if live.stop.load(Relaxed) {
            let _ = writeln!(out, "{}", json!({"ok": false, "error": OFF}));
            return;
        }
        let mut who = None;
        let reply = match serde_json::from_slice::<Value>(&line)
            .map_err(|e| e.to_string())
            .and_then(|mut v| {
                who = v.as_object_mut().and_then(|o| o.remove("agent"));
                parse(v, token)
            }) {
            Err(e) => json!({"ok": false, "error": e}),
            Ok((name, tabs, kind)) => {
                let who = Arc::new(Who::of(who));
                live.used.store(crate::model::now_ms(), Relaxed);
                // An agent that waits for wishes looks again and again.
                let looks = matches!(&kind, Kind::Tool(Tool::UserRequests { action, .. }) if action == "list");
                if !looks {
                    let tab = tabs.first().map_or("-", |t| t).chars();
                    let tab: String = tab.filter(|c| !c.is_control()).take(64).collect();
                    audit(log, &format!("{name} tab={tab}"));
                }
                let quiet = ["get_state", "script_host", "user_requests"].contains(&name.as_str());
                let page = page_tab(&kind, &tabs);
                let (paused, held) = {
                    let mut b = guard::lock(&live.board);
                    let paused = b.enter(&who, &name);
                    (paused, page.map_or(Ok(()), |t| b.hold(&who, t)))
                };
                let line_to = Line {
                    proxy,
                    live,
                    tabs: &tabs,
                    name: &name,
                    who: &who,
                    paused: &paused,
                    limit: None,
                    yes: &Default::default(),
                };
                let may = held.and_then(|()| match guard::risk(&kind, &tabs) {
                    Some((k, tab, what)) => may(&line_to, &tab, k, what),
                    None => Ok(()),
                });
                let r = match (may, kind) {
                    (Err(e), _) => json!({"ok": false, "error": e}),
                    (_, Kind::Flow(f)) => run_flow(f, &line_to, root),
                    (_, kind) => roundtrip(&line_to, kind),
                };
                let mut b = guard::lock(&live.board);
                let new = r["tab_id"].as_str();
                if let Some(t) = new {
                    let _ = b.hold(&who, t);
                }
                if !quiet {
                    let tab = new.or(page).or(tabs.first().map(String::as_str));
                    b.did(&who, &name, tab, r["error"].as_str());
                }
                r
            }
        };
        // In one piece: many small ones wait for each other on a connection that is used again.
        if out.write_all(format!("{reply}\n").as_bytes()).is_err() {
            return;
        }
    }
}

/// The tab whose page this is about: one agent at a time.
fn page_tab<'a>(k: &Kind, tabs: &'a [String]) -> Option<&'a str> {
    let page = match k {
        Kind::Flow(_) | Kind::Eval { .. } | Kind::Screenshot { .. } => true,
        Kind::Net(n) => matches!(
            &**n,
            Net::Cdp { .. } | Net::Info { .. } | Net::Dialog { .. } | Net::Intercept { .. }
        ),
        Kind::Cmd(c) => matches!(
            c,
            Cmd::Navigate { .. } | Cmd::Back { .. } | Cmd::Forward { .. } | Cmd::Reload { .. }
        ),
        Kind::Tool(Tool::MomentRecord { .. }) => true,
        Kind::Tool(Tool::SavePoint { action, .. }) => action != "list",
        _ => false,
    };
    tabs.first().filter(|_| page).map(String::as_str)
}

/// Audit log: command name + tab id only (never script bodies or the token).
fn audit(log: &Path, what: &str) {
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log)
    {
        let _ = writeln!(f, "{} {what}", crate::model::now_ms());
    }
}

/// Answer to every request that arrives after the switch was turned off.
pub const OFF: &str = "AI Agent Control is off (Flux: Settings > Developer > AI Agent Control)";
/// An agent counts as active for this long after its last command.
const ACTIVE_MS: i64 = 5_000;

#[derive(Default)]
struct Live {
    stop: AtomicBool,
    /// The user wants to be asked before risky steps.
    ask: AtomicBool,
    /// Agents may use only some sites.
    strict: AtomicBool,
    board: guard::Shared,
    /// Time of the last command (ms).
    used: AtomicI64,
}

/// The running listener. Dropping it deletes the token file, closes the port and refuses open connections.
pub struct Server {
    live: Arc<Live>,
    port: u16,
    info: PathBuf,
}

impl Server {
    /// Since the last command. Very long when there was none.
    pub fn idle(&self) -> Duration {
        let ms = crate::model::now_ms() - self.live.used.load(Relaxed);
        Duration::from_millis(ms.max(0) as u64)
    }

    pub fn board(&self) -> guard::Shared {
        self.live.board.clone()
    }

    pub fn rules(&self, r: &crate::model::AgentRules) {
        self.live.ask.store(r.ask, Relaxed);
        self.live.strict.store(r.only, Relaxed);
    }

    pub fn view(&self) -> crate::model::AgentView {
        crate::model::AgentView {
            exe: std::env::current_exe()
                .map(|p| p.display().to_string())
                .unwrap_or_default(),
            active: crate::model::now_ms() - self.live.used.load(Relaxed) < ACTIVE_MS,
            tabs: Default::default(),
            names: Default::default(),
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.live.stop.store(true, Relaxed);
        let _ = std::fs::remove_file(&self.info);
        // Wakes the accept loop so that it sees the flag and gives the port back.
        let _ = TcpStream::connect_timeout(
            &([127, 0, 0, 1], self.port).into(),
            Duration::from_millis(200),
        );
        tracing::info!("automation API stopped");
    }
}

/// Bind 127.0.0.1, write `<root>/automation.json` {port, token, pid}, spawn the accept loop.
pub fn start(root: &Path, proxy: EventLoopProxy<Ev>) -> std::io::Result<Server> {
    let info = root.join("automation.json");
    let _ = std::fs::remove_file(&info); // never leave a stale token behind
    let port = std::env::var("FLUX_AUTOMATION_PORT").unwrap_or_else(|_| "0".into());
    let l = TcpListener::bind(format!("127.0.0.1:{port}"))?;
    let token = format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    );
    let port = l.local_addr()?.port();
    std::fs::write(
        &info,
        json!({"port": port, "token": token, "pid": std::process::id()}).to_string(),
    )?;
    let root = root.to_path_buf();
    tracing::info!("automation API on 127.0.0.1:{port} ({})", info.display());
    let live = Arc::new(Live::default());
    let l2 = live.clone();
    std::thread::spawn(move || {
        for s in l.incoming().flatten() {
            if l2.stop.load(Relaxed) {
                return;
            }
            // Each connection holds a copy, and is a thread of its own.
            if Arc::strong_count(&l2) > MAX_CONNECTIONS {
                tracing::warn!("too many automation connections");
                continue;
            }
            let (token, proxy, root, live) =
                (token.clone(), proxy.clone(), root.clone(), l2.clone());
            std::thread::spawn(move || serve(s, &token, &proxy, &root, &live));
        }
    });
    Ok(Server { live, port, info })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_self_escalation_and_dialogs() {
        let p = |mut v: Value| {
            v["token"] = json!("tok");
            parse(v, "tok").map(|_| ())
        };
        for (k, v) in [
            ("developer_mode", json!(false)),
            ("developer", json!({"cookie_tools": true})),
            ("isolated_tabs", json!(true)),
            ("ext_share", json!(true)),
            ("dns_server", json!("https://dns.google/dns-query")),
            ("auto_update", json!(false)),
            ("never_ask", json!([])),
            ("ask_session", json!(false)),
            ("mail_links", json!("ask")),
            ("phone_links", json!("off")),
            ("snippets", json!([])),
            ("api_requests", json!([])),
            ("api_vars", json!("a=b")),
        ] {
            let e = p(json!({"cmd":"set_settings","settings":{k:v}})).unwrap_err();
            assert!(e.contains(k), "{e}");
        }
        let privacy = |k: &str| p(json!({"cmd":"set_settings","settings":{"privacy":{k:false}}}));
        assert!(privacy("password_manager")
            .unwrap_err()
            .contains("over automation"));
        assert!(privacy("gpc").is_ok());
        // The same patch by position instead of by name: whatever parses must not carry a locked setting.
        for at in 0..60 {
            for v in [json!(true), json!({"cookie_tools": true}), json!([true])] {
                let mut list = vec![Value::Null; 60];
                list[at] = v;
                for n in at + 1..=60 {
                    let r = parse(
                        json!({"token":"tok","cmd":"set_settings","settings":list[..n]}),
                        "tok",
                    );
                    if let Ok((_, _, Kind::Cmd(Cmd::SetSettings { settings: s }))) = r {
                        assert!(s.developer_mode.is_none() && s.developer.is_none());
                        assert!(s.snippets.is_none() && s.ext_share.is_none());
                        assert!(s.api_requests.is_none() && s.api_vars.is_none());
                    }
                }
            }
        }
        // A rule made through the command of the window is the agent's all the same.
        let rule = json!({"id":"r","scope":{"kind":"global"},"enabled":true,"pattern":"*","by_agent":false,
                          "action":{"kind":"redirect","url":"http://127.0.0.1/"}});
        let r = parse(
            json!({"token":"tok","cmd":"net_rule_upsert","rule":rule}),
            "tok",
        );
        let Ok((_, _, mut kind)) = r else {
            panic!("not understood")
        };
        kind.by_agent();
        assert!(matches!(kind, Kind::Cmd(Cmd::NetRuleUpsert { rule }) if rule.by_agent));
        assert!(p(json!({"cmd":"cdp","id":"a","method":"DOM.setFileInputFiles"})).is_err());
        assert!(p(json!({"cmd":"cdp","id":"a","method":"Network.getRequestPostData"})).is_err());
        assert!(p(json!({"cmd":"cdp","id":"a","method":"Input.dispatchDragEvent"})).is_err());
        assert!(p(json!({"cmd":"page_refs","id":"a","doc":1})).is_err());
        assert!(p(json!({"cmd":"set_settings","settings":{"theme":"dark"}})).is_ok());
        assert!(p(json!({"cmd":"ext_install_file","path":null})).is_err());
        assert!(p(json!({"cmd":"ext_load_unpacked"})).is_err());
        let e = p(json!({"cmd":"agent_pause","id":"a","paused":false})).unwrap_err();
        assert!(e.contains("only the user"), "{e}");
        for c in [
            "snippet_run",
            "page_check",
            "page_check_show",
            "site_reset",
            "local_servers",
        ] {
            let e = p(json!({"cmd":c,"id":"a","code":"1","at":0})).unwrap_err();
            assert!(e.contains("developer dock"), "{e}");
        }
        for c in ["login_list", "login_fill", "login_save", "logins_export"] {
            let e = p(json!({"cmd":c})).unwrap_err();
            assert!(e.contains("only the user"), "{e}");
        }
        let e = p(json!({"cmd":"set_tab_dns","ids":["a"],"server":null})).unwrap_err();
        assert!(e.contains("only the user"), "{e}");
        let e = p(json!({"cmd":"tab_convert","ids":["a"],"mode":"main"})).unwrap_err();
        assert!(e.contains("only the user"), "{e}");
        let e = p(json!({"cmd":"tab_picture","ids":["a"],"show":"show"})).unwrap_err();
        assert!(e.contains("only the user"), "{e}");
        let look = json!({"interface":{"private_picture":"show"}});
        let e = p(json!({"cmd":"set_settings","settings":look})).unwrap_err();
        assert!(e.contains("private_picture"), "{e}");
        let e = p(json!({"cmd":"permission_answer","id":1,"answer":"always"})).unwrap_err();
        assert!(e.contains("only the user"), "{e}");
        let e = p(json!({"cmd":"sign_in_with","tab":"a","session":null})).unwrap_err();
        assert!(e.contains("only the user"), "{e}");
        let set = |s: &str| {
            p(json!({"cmd":"permission_set","origin":"https://a.com","kind":"camera","state":s}))
        };
        assert!(set("allow").unwrap_err().contains("only the user"));
        assert!(set("ask").is_ok());
        // Every tab a command is about is known, so a tab the user took over cannot be reached in a list.
        let r = parse(
            json!({"token":"tok","cmd":"reload_tabs","ids":["a","b"]}),
            "tok",
        );
        assert_eq!(r.map(|x| x.1).unwrap(), ["a", "b"]);
        let about = |v: Value| {
            let mut v = v;
            v["token"] = json!("tok");
            parse(v, "tok").map(|x| x.1).unwrap()
        };
        assert_eq!(
            about(json!({"cmd":"new_tab","mode":"existing","session_id":"s"})),
            ["s"]
        );
        assert_eq!(
            about(json!({"cmd":"window","action":"close"})),
            [EVERYWHERE]
        );
        assert!(about(json!({"cmd":"window","action":"minimize"})).is_empty());
        assert_eq!(
            about(json!({"cmd":"create_group","name":"n","color":"red","tab_ids":["a","b"]})),
            ["a", "b"]
        );
        for v in [
            json!({"cmd":"hover","id":"a","ref":"e1"}),
            json!({"cmd":"scroll","id":"a","dy":100}),
            json!({"cmd":"drag","id":"a","from":"e1","to":"e2"}),
            json!({"cmd":"select_option","id":"a","ref":"e1","values":["x"]}),
            json!({"cmd":"fill_form","id":"a","fields":[{"ref":"e1","text":"x"}]}),
            json!({"cmd":"find_text","id":"a","text":"x"}),
            json!({"cmd":"capture","id":"a","full_page":true}),
        ] {
            assert!(p(v.clone()).is_ok(), "{v}");
        }
        assert!(p(json!({"cmd":"drag","id":"a","from":"e1"})).is_err());
        assert!(p(json!({"cmd":"fill_form","id":"a","fields":[{"ref":"e1","x":1}]})).is_err());
    }

    #[test]
    fn auth_and_parse() {
        let p = |s: &str| parse(serde_json::from_str(s).unwrap(), "tok");
        assert!(p(r#"{"cmd":"get_state"}"#).is_err());
        assert!(p(r#"{"token":"bad","cmd":"get_state"}"#).is_err());
        assert!(matches!(
            p(r#"{"token":"tok","cmd":"get_state"}"#),
            Ok((_, _, Kind::State))
        ));
        assert!(matches!(
            p(r#"{"token":"tok","cmd":"eval","id":"a","script":"1"}"#),
            Ok((_, _, Kind::Eval { .. }))
        ));
        assert!(p(r#"{"token":"tok","cmd":"eval","id":"a"}"#).is_err());
        assert!(matches!(
            p(r#"{"token":"tok","cmd":"close_tabs","ids":["a"]}"#),
            Ok((_, _, Kind::Cmd(_)))
        ));
        assert!(p(r#"{"token":"tok","cmd":"rm_rf"}"#).is_err());
        assert!(matches!(
            p(r#"{"token":"tok","cmd":"net_list","id":"a","type":"xhr"}"#),
            Ok((_, _, Kind::Net(_)))
        ));
        assert!(p(r#"{"token":"tok","cmd":"net_list","id":"a","bogus":1}"#).is_err());
        assert!(matches!(
            p(r#"{"token":"tok","cmd":"click","id":"a","ref":"e5"}"#),
            Ok((_, _, Kind::Flow(_)))
        ));
        assert!(p(r#"{"token":"tok","cmd":"click","id":"a"}"#).is_err());
        assert!(matches!(
            p(r#"{"token":"tok","cmd":"cookies_export","session_id":"a","format":"json"}"#),
            Ok((_, _, Kind::Io(_)))
        ));
        assert!(p(r#"{"token":"tok","cmd":"pick_file","purpose":"export"}"#).is_err());
        assert!(matches!(
            p(r#"{"token":"tok","cmd":"set_emulation","ids":["a"],"emulation":null}"#),
            Ok((_, _, Kind::Cmd(_)))
        ));
        // plain IPC commands still flow through as Cmd
        assert!(matches!(
            p(r#"{"token":"tok","cmd":"net_capture","id":"a","on":true}"#),
            Ok((_, _, Kind::Cmd(_)))
        ));
        assert!(ct_eq("abc", "abc") && !ct_eq("abc", "abd") && !ct_eq("abc", "ab"));
    }
}
