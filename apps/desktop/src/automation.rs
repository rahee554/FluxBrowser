//! Local automation API (docs/MCP.md). Runs only while Developer Mode and its agent control switch are on
//! (OD-021). 127.0.0.1 only, per-run token,
//! one JSON line in -> one JSON line out. The listener thread never touches WebViews: it parses,
//! authenticates, forwards `Ev::Auto` to the event loop and waits for the reply on a channel.
use crate::{ipc::Cmd, pagectl as pc, Ev};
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
        script: String,
    },
    Screenshot {
        id: String,
    },
    Net(Box<Net>),
    /// Files downloaded since the browser started.
    Downloads,
    /// Run the smart-cache trim now (keep this many minutes of cache; default 0). Dev/test only.
    CacheTrim {
        keep_minutes: u32,
    },
    /// Session / cookie import and export: an IPC command whose reply carries its result (UI thread).
    Io(Cmd),
    /// Multi-step page control; runs on the connection thread, never sent to the event loop.
    Flow(Flow),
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
    /// The page as a PDF in `<root>/exports`.
    Pdf {
        id: String,
        #[serde(default)]
        landscape: bool,
    },
}

pub struct Req {
    pub kind: Kind,
    /// The tabs it is about: refused while the user has taken one of them over.
    pub tabs: Vec<String>,
    pub tx: mpsc::Sender<String>,
}

#[derive(Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case", deny_unknown_fields)]
enum Extra {
    GetState {},
    Eval { id: String, script: String },
    Screenshot { id: String },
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
    let many = obj.get("ids").and_then(Value::as_array);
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
        .chain(many.into_iter().flatten())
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
        "net_list" | "net_get" | "net_export_har" | "net_rule_list" | "net_rule_add"
        | "net_intercept" | "console_logs" | "cookies_list" | "cookie_set" | "cookie_delete"
        | "cdp" | "page_info" | "handle_dialog" => Kind::Net(Box::new(
            serde_json::from_value(v).map_err(|e| e.to_string())?,
        )),
        "processes" => Kind::Procs,
        "downloads_list" => Kind::Downloads,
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
        | "locator" | "drop" => Kind::Flow(serde_json::from_value(v).map_err(|e| e.to_string())?),
        "get_state" | "eval" | "screenshot" => match serde_json::from_value::<Extra>(v) {
            Ok(Extra::GetState {}) => Kind::State,
            Ok(Extra::Eval { id, script }) => Kind::Eval { id, script },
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
            // Where every site's address comes from.
            ("dns_server", s.dns_server.is_some()),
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
        // The same answer given beforehand. Taking a permission away is fine.
        "permission_set" if v["state"] != "ask" && v["state"] != "block" => {
            Err("only the user can allow a site something".into())
        }
        "update_check" | "update_install" => Err("only the user can update Flux".into()),
        "agent_pause" => Err("only the user can take a tab over or hand it back".into()),
        _ => Ok(()),
    }
}

/// How long the event loop may take to answer. Session/cookie files involve slow key derivation.
fn reply_limit(kind: &Kind) -> Duration {
    Duration::from_secs(match kind {
        Kind::Io(_) => 120,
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
}

/// Hand one request to the event loop and wait for its single reply.
fn roundtrip(line: &Line, kind: Kind) -> Value {
    let off = || json!({"ok": false, "error": OFF});
    if line.live.stop.load(Relaxed) {
        return off();
    }
    let (tx, rx) = mpsc::channel();
    let limit = reply_limit(&kind);
    let late = if matches!(&kind, Kind::Net(n) if matches!(&**n, Net::Cdp { .. })) {
        "no answer from the page in time; it may be busy. The action may have run: check with snapshot"
    } else {
        "Flux did not answer in time; the request may have run: check with get_state"
    };
    if line
        .proxy
        .send_event(Ev::Auto(Box::new(Req {
            kind,
            tabs: line.tabs.to_vec(),
            tx,
        })))
        .is_err()
    {
        return json!({"ok": false, "error": "app is shutting down"});
    }
    match rx.recv_timeout(limit) {
        // Turned off (and maybe on again) while it ran: nothing more goes to this connection.
        _ if line.live.stop.load(Relaxed) => off(),
        Ok(r) => serde_json::from_str(&r).unwrap_or(json!({"ok": false})),
        Err(_) => json!({"ok": false, "error": late}),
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
    let page = pc::Page {
        call: &call,
        info: &info,
    };
    let end = std::time::Instant::now() + Duration::from_secs(15);
    let mut doc = None;
    let r = loop {
        match info() {
            Ok(i) if i["booting"] == true && std::time::Instant::now() < end => {
                std::thread::sleep(Duration::from_millis(30))
            }
            Ok(i) => {
                doc = i["doc"].as_u64();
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

fn run_flow(f: Flow, line: &Line, root: &Path) -> Value {
    let text = |r: Result<String, String>| r.map(Value::String);
    let on = |id: &str, f: &dyn Fn(pc::Page) -> Result<Value, String>| on_page(line, id, f);
    match f {
        Flow::Hover { id, r } => on(&id, &|p| text(pc::hover(p, &r))),
        Flow::Mouse { id, action, x, y } => on(&id, &|p| text(pc::mouse_at(p, &action, x, y))),
        Flow::Scroll { id, r, dx, dy } => on(&id, &|p| text(pc::scroll(p, r.as_deref(), dx, dy))),
        Flow::Drag { id, from, to } => on(&id, &|p| text(pc::drag(p, &from, &to))),
        Flow::SelectOption { id, r, values } => {
            on(&id, &|p| text(pc::select_option(p, &r, &values)))
        }
        Flow::FillForm { id, fields, submit } => {
            on(&id, &|p| text(pc::fill_form(p, &fields, submit)))
        }
        Flow::Upload { id, r, files } => {
            on(&id, &|p| text(pc::upload(p, r.as_deref(), &files, root)))
        }
        Flow::FindText { id, text: t } => on(&id, &|p| text(pc::find_text(p, &t))),
        Flow::EvalOn { id, r, script } => on(&id, &|p| {
            Ok(json!({"result": pc::eval_on(p, &r, &script)?}))
        }),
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
        Flow::Click { id, r, options } => on(&id, &|p| text(pc::click(p, &r, &options))),
        Flow::Type {
            id,
            r,
            text: t,
            slowly,
            submit,
        } => on(&id, &|p| {
            text(pc::type_text(p, r.as_deref(), &t, slowly, submit))
        }),
        Flow::PressKey { id, key, r } => on(&id, &|p| text(pc::press_key(p, &key, r.as_deref()))),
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

fn serve(s: TcpStream, token: &str, proxy: &EventLoopProxy<Ev>, root: &Path, live: &Live) {
    let log = &root.join("logs").join("automation.log");
    let _ = s.set_read_timeout(Some(Duration::from_secs(60)));
    let Ok(mut out) = s.try_clone() else { return };
    let mut lines = BufReader::new(s);
    loop {
        let mut line = String::new();
        // Cap a request at 1 MiB.
        let n = (&mut lines).take(1 << 20).read_line(&mut line);
        if !matches!(n, Ok(n) if n > 0) {
            return;
        }
        if live.stop.load(Relaxed) {
            let _ = writeln!(out, "{}", json!({"ok": false, "error": OFF}));
            return;
        }
        let reply = match serde_json::from_str::<Value>(&line)
            .map_err(|e| e.to_string())
            .and_then(|v| parse(v, token))
        {
            Err(e) => json!({"ok": false, "error": e}),
            Ok((name, tabs, kind)) => {
                live.used.store(crate::model::now_ms(), Relaxed);
                audit(
                    log,
                    &format!("{name} tab={}", tabs.first().map_or("-", |t| t)),
                );
                let line_to = Line {
                    proxy,
                    live,
                    tabs: &tabs,
                };
                match kind {
                    Kind::Flow(f) => run_flow(f, &line_to, root),
                    kind => roundtrip(&line_to, kind),
                }
            }
        };
        if writeln!(out, "{reply}").is_err() {
            return;
        }
    }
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
pub const OFF: &str = "agent control is off (Flux: Settings > Developer > Agent control)";
/// An agent counts as active for this long after its last command.
const ACTIVE_MS: i64 = 5_000;

#[derive(Default)]
struct Live {
    stop: AtomicBool,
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
    pub fn view(&self) -> crate::model::AgentView {
        crate::model::AgentView {
            exe: std::env::current_exe()
                .map(|p| p.display().to_string())
                .unwrap_or_default(),
            active: crate::model::now_ms() - self.live.used.load(Relaxed) < ACTIVE_MS,
            tabs: Default::default(),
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
            ("dns_server", json!("https://dns.google/dns-query")),
            ("auto_update", json!(false)),
        ] {
            let e = p(json!({"cmd":"set_settings","settings":{k:v}})).unwrap_err();
            assert!(e.contains(k), "{e}");
        }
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
                    }
                }
            }
        }
        assert!(p(json!({"cmd":"cdp","id":"a","method":"DOM.setFileInputFiles"})).is_err());
        assert!(p(json!({"cmd":"cdp","id":"a","method":"Input.dispatchDragEvent"})).is_err());
        assert!(p(json!({"cmd":"page_refs","id":"a","doc":1})).is_err());
        assert!(p(json!({"cmd":"set_settings","settings":{"theme":"dark"}})).is_ok());
        assert!(p(json!({"cmd":"ext_install_file","path":null})).is_err());
        assert!(p(json!({"cmd":"ext_load_unpacked"})).is_err());
        let e = p(json!({"cmd":"agent_pause","id":"a","paused":false})).unwrap_err();
        assert!(e.contains("only the user"), "{e}");
        let e = p(json!({"cmd":"permission_answer","id":1,"answer":"always"})).unwrap_err();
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
