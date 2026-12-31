//! Network tools core (docs/NETWORK.md). Pure: CDP events in; entries, rules, HAR, cURL out.
//! No WebView access here, so everything is unit-tested. Bodies and cookie values are never logged.
pub use crate::cookie::Cookie;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet, VecDeque};

pub const RING: usize = 2000;
pub const CONSOLE_RING: usize = 500;
/// Most characters of one previewed object or uncaught error.
const TEXT_CAP: usize = 4000;
pub const BODY_CAP: usize = 5 * 1024 * 1024;
/// CDP events forwarded to the event loop for every page view.
pub const CDP_EVENTS: &[&str] = &[
    "Network.requestWillBeSent",
    "Network.requestWillBeSentExtraInfo",
    "Network.responseReceived",
    "Network.responseReceivedExtraInfo",
    "Network.loadingFinished",
    "Network.loadingFailed",
    "Network.requestServedFromCache",
    "Fetch.requestPaused",
    "Runtime.consoleAPICalled",
    "Runtime.exceptionThrown",
    "Log.entryAdded",
    // Page control for agents (agentcmd.rs)
    "Target.attachedToTarget",
    "Target.detachedFromTarget",
    "Page.javascriptDialogOpening",
    "Page.javascriptDialogClosed",
    "Page.frameNavigated",
    "Input.dragIntercepted",
    // Pictures of a recorded tab (momentcmd.rs)
    "Page.screencastFrame",
];

/// Headers redacted from HAR output (and automation replies) unless secrets are requested.
const SECRET_HEADERS: [&str; 4] = [
    "cookie",
    "set-cookie",
    "authorization",
    "proxy-authorization",
];

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct NetEntry {
    pub req_id: String,
    pub method: String,
    pub url: String,
    pub rtype: String,
    pub status: Option<u16>,
    pub mime: Option<String>,
    pub size: Option<u64>,
    pub start_ms: f64,
    pub ttfb_ms: Option<f64>,
    pub total_ms: Option<f64>,
    pub from_cache: bool,
    pub failed: Option<String>,
    pub blocked_by_rule: Option<String>,
    pub mocked_by_rule: Option<String>,
    /// Blocked by Flux Shields (the response is a synthetic 403).
    #[serde(default)]
    pub blocked_by_shield: bool,
}

pub type Headers = Vec<(String, String)>;

/// Entry plus the bulky parts that only travel on demand.
#[derive(Clone, Debug, Default)]
pub struct Rec {
    pub e: NetEntry,
    pub req_headers: Headers,
    pub res_headers: Headers,
    pub post: Option<String>,
    ts: f64, // CDP monotonic seconds at requestWillBeSent
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct ConsoleMsg {
    pub ts: i64,
    pub level: String,
    pub text: String,
    pub url: Option<String>,
}

#[derive(Default)]
pub struct TabNet {
    pub capture: bool,
    recs: VecDeque<Rec>,
    dirty: HashSet<String>,
    /// Fetch decisions that arrived before their Network entry: networkId -> (mocked?, rule id).
    marks: HashMap<String, (bool, String)>,
    /// Shields blocks whose Network entry has not arrived yet (url -> count).
    shield_marks: HashMap<String, u32>,
    /// ExtraInfo headers that arrived before requestWillBeSent / responseReceived.
    extra_req: HashMap<String, Headers>,
    extra_res: HashMap<String, Headers>,
    pub console: VecDeque<ConsoleMsg>,
    /// Console messages not yet streamed to the UI.
    pub console_out: Vec<ConsoleMsg>,
    /// Messages pushed so far, also those the ring has dropped.
    pub pushed: u64,
    seq: u32,
}

#[derive(Default)]
pub struct Filter {
    pub text: Option<String>,
    pub rtype: Option<String>,
    pub status: Option<String>,
    pub domain: Option<String>,
    pub method: Option<String>,
}

fn hdrs(v: &Value) -> Headers {
    v.as_object()
        .map(|o| {
            o.iter()
                .map(|(k, v)| {
                    (
                        k.clone(),
                        v.as_str().map_or_else(|| v.to_string(), String::from),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

fn rtype(t: &str) -> String {
    match t {
        "Image" => "img".into(),
        "Stylesheet" => "css".into(),
        "WebSocket" => "ws".into(),
        "" => "other".into(),
        t => t.to_ascii_lowercase(),
    }
}

pub fn host_of(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |x| x.1);
    let auth = rest.split(['/', '?', '#']).next().unwrap_or("");
    auth.rsplit('@').next().unwrap_or("")
}

impl TabNet {
    fn find(&mut self, id: &str) -> Option<&mut Rec> {
        self.recs.iter_mut().rev().find(|r| r.e.req_id == id)
    }

    pub fn get(&self, id: &str) -> Option<&Rec> {
        self.recs.iter().rev().find(|r| r.e.req_id == id)
    }

    /// Drop what the newest requests sent, those of the last `secs` seconds.
    pub fn forget_bodies(&mut self, secs: f64) {
        let from = self.recs.back().map_or(0.0, |r| r.ts) - secs;
        for r in self.recs.iter_mut().rev().take_while(|r| r.ts >= from) {
            r.post = None;
        }
    }

    pub fn clear(&mut self) {
        self.recs.clear();
        self.dirty.clear();
        self.marks.clear();
        self.shield_marks.clear();
        self.extra_req.clear();
        self.extra_res.clear();
    }

    /// Nothing reads the requests any more: they go, and so does the room they took.
    pub fn release_requests(&mut self) {
        self.recs = Default::default();
        self.dirty = Default::default();
        self.marks = Default::default();
        self.shield_marks = Default::default();
        self.extra_req = Default::default();
        self.extra_res = Default::default();
    }

    /// The same for the console lines.
    pub fn release_console(&mut self) {
        self.console = Default::default();
        self.console_out = Default::default();
    }

    /// Nothing recorded and not recording: the tab needs no entry.
    pub fn idle(&self) -> bool {
        !self.capture && self.recs.is_empty() && self.console.is_empty()
    }

    pub fn len(&self) -> usize {
        self.recs.len()
    }

    /// A Fetch rule decision for CDP network id `nid`.
    pub fn mark(&mut self, nid: &str, mocked: bool, rule: &str) {
        if let Some(r) = self.find(nid) {
            if mocked {
                r.e.mocked_by_rule = Some(rule.into());
            } else {
                r.e.blocked_by_rule = Some(rule.into());
            }
            self.dirty.insert(nid.into());
        } else {
            if self.marks.len() > 200 {
                self.marks.clear();
            }
            self.marks.insert(nid.into(), (mocked, rule.into()));
        }
    }

    /// Shields blocked a request for `url`: flag its entry (or remember it until the entry arrives).
    pub fn shield_mark(&mut self, url: &str) {
        if let Some(r) = self
            .recs
            .iter_mut()
            .rev()
            .find(|r| r.e.url == url && !r.e.blocked_by_shield)
        {
            r.e.blocked_by_shield = true;
            self.dirty.insert(r.e.req_id.clone());
        } else {
            if self.shield_marks.len() > 200 {
                self.shield_marks.clear();
            }
            *self.shield_marks.entry(url.into()).or_default() += 1;
        }
    }

    /// Entries changed since the last call (for net_batch).
    pub fn take_dirty(&mut self) -> Vec<NetEntry> {
        let ids = std::mem::take(&mut self.dirty);
        self.recs
            .iter()
            .filter(|r| ids.contains(&r.e.req_id))
            .map(|r| r.e.clone())
            .collect()
    }

    pub fn has_dirty(&self) -> bool {
        !self.dirty.is_empty()
    }

    /// Apply one `Network.*` CDP event. `now` is unix ms (fallback when wallTime is absent).
    pub fn event(&mut self, method: &str, p: &Value, now: i64) {
        let Some(id) = p["requestId"].as_str() else {
            return;
        };
        let ts = p["timestamp"].as_f64().unwrap_or(0.0);
        match method {
            "Network.requestWillBeSent" => {
                if let Some(old) = p.get("redirectResponse").filter(|r| r.is_object()) {
                    self.seq += 1;
                    let n = self.seq;
                    let mut renamed = None;
                    if let Some(r) = self.find(id) {
                        r.e.status = old["status"].as_u64().map(|s| s as u16);
                        r.res_headers = hdrs(&old["headers"]);
                        r.e.total_ms = Some(((ts - r.ts) * 1000.0).max(0.0));
                        r.e.req_id = format!("{id}~{n}");
                        renamed = Some(r.e.req_id.clone());
                    }
                    self.dirty.extend(renamed);
                }
                let q = &p["request"];
                let mut rec = Rec {
                    e: NetEntry {
                        req_id: id.into(),
                        method: q["method"].as_str().unwrap_or("GET").into(),
                        url: q["url"].as_str().unwrap_or("").into(),
                        rtype: rtype(p["type"].as_str().unwrap_or("")),
                        start_ms: p["wallTime"]
                            .as_f64()
                            .map_or(now as f64, |w| (w * 1000.0).round()),
                        ..Default::default()
                    },
                    req_headers: hdrs(&q["headers"]),
                    post: q["postData"].as_str().map(String::from),
                    ts,
                    ..Default::default()
                };
                if let Some(h) = self.extra_req.remove(id) {
                    rec.req_headers = h;
                }
                if let Some(n) = self.shield_marks.get_mut(&rec.e.url) {
                    rec.e.blocked_by_shield = true;
                    *n -= 1;
                    if *n == 0 {
                        self.shield_marks.remove(&rec.e.url);
                    }
                }
                if let Some((mocked, rule)) = self.marks.remove(id) {
                    if mocked {
                        rec.e.mocked_by_rule = Some(rule);
                    } else {
                        rec.e.blocked_by_rule = Some(rule);
                    }
                }
                if self.recs.len() >= RING
                    && let Some(old) = self.recs.pop_front()
                {
                    self.dirty.remove(&old.e.req_id);
                }
                self.dirty.insert(id.into());
                self.recs.push_back(rec);
            }
            "Network.requestWillBeSentExtraInfo" => {
                let h = hdrs(&p["headers"]);
                match self.find(id) {
                    Some(r) => r.req_headers = h,
                    None => {
                        self.extra_req.insert(id.into(), h);
                    }
                }
            }
            "Network.responseReceivedExtraInfo" => {
                let h = hdrs(&p["headers"]);
                match self.find(id) {
                    Some(r) => r.res_headers = h,
                    None => {
                        self.extra_res.insert(id.into(), h);
                    }
                }
            }
            "Network.responseReceived" => {
                let extra = self.extra_res.remove(id);
                let Some(r) = self.find(id) else { return };
                let res = &p["response"];
                r.e.status = res["status"].as_u64().map(|s| s as u16);
                r.e.mime = res["mimeType"].as_str().map(String::from);
                r.res_headers = extra.unwrap_or_else(|| hdrs(&res["headers"]));
                r.e.from_cache = res["fromDiskCache"].as_bool().unwrap_or(false);
                if let Some(t) = p["type"].as_str() {
                    r.e.rtype = rtype(t);
                }
                r.e.ttfb_ms = res["timing"]["receiveHeadersEnd"]
                    .as_f64()
                    .filter(|t| *t >= 0.0)
                    .or_else(|| Some(((ts - r.ts) * 1000.0).max(0.0)));
                self.dirty.insert(id.into());
            }
            "Network.requestServedFromCache" => {
                if let Some(r) = self.find(id) {
                    r.e.from_cache = true;
                    self.dirty.insert(id.into());
                }
            }
            "Network.loadingFinished" => {
                let Some(r) = self.find(id) else { return };
                r.e.total_ms = Some(((ts - r.ts) * 1000.0).max(0.0));
                r.e.size = p["encodedDataLength"].as_f64().map(|s| s as u64);
                self.dirty.insert(id.into());
            }
            "Network.loadingFailed" => {
                let Some(r) = self.find(id) else { return };
                r.e.total_ms = Some(((ts - r.ts) * 1000.0).max(0.0));
                let mut why = p["errorText"].as_str().unwrap_or("failed").to_string();
                if let Some(b) = p["blockedReason"].as_str() {
                    why = format!("{why} ({b})");
                }
                r.e.failed = Some(why);
                self.dirty.insert(id.into());
            }
            _ => {}
        }
    }

    /// Matching entries, oldest first; at most the newest `limit`.
    pub fn list(&self, f: &Filter, limit: usize) -> Vec<&Rec> {
        let m: Vec<&Rec> = self.recs.iter().filter(|r| f.matches(&r.e)).collect();
        m[m.len().saturating_sub(limit)..].to_vec()
    }

    /// Report everything once more, for a list that starts now.
    pub fn again(&mut self) {
        self.dirty = self.recs.iter().map(|r| r.e.req_id.clone()).collect();
    }

    pub fn all(&self) -> Vec<&Rec> {
        self.recs.iter().collect()
    }

    pub fn push_console(&mut self, m: ConsoleMsg) {
        if self.console.len() >= CONSOLE_RING {
            self.console.pop_front();
        }
        if self.console_out.len() < CONSOLE_RING {
            self.console_out.push(m.clone());
        }
        self.console.push_back(m);
        self.pushed += 1;
    }

    /// What was written since `pushed` was `from`, one line each; "" when nothing was. Bounded.
    pub fn console_since(&self, from: u64) -> String {
        let new = self
            .pushed
            .saturating_sub(from)
            .min(self.console.len() as u64) as usize;
        let lines: Vec<_> = self
            .console
            .iter()
            .skip(self.console.len() - new)
            .map(|m| format!("{}: {}", m.level, m.text))
            .collect();
        bounded(lines.join("\n"))
    }

    /// Console events: `Runtime.consoleAPICalled`, `Runtime.exceptionThrown`, `Log.entryAdded`.
    pub fn console_event(&mut self, method: &str, p: &Value, now: i64) {
        let m = match method {
            "Runtime.consoleAPICalled" => {
                let t = p["type"].as_str().unwrap_or("log");
                if !matches!(
                    t,
                    "log" | "debug" | "info" | "error" | "warning" | "assert" | "trace" | "dir"
                ) {
                    return;
                }
                let text = p["args"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|a| match a.get("value") {
                        Some(Value::String(s)) => s.clone(),
                        Some(v) => v.to_string(),
                        None => preview(a),
                    })
                    .collect::<Vec<_>>()
                    .join(" ");
                ConsoleMsg {
                    ts: now,
                    level: level(t),
                    text,
                    url: p["stackTrace"]["callFrames"][0]["url"]
                        .as_str()
                        .map(String::from),
                }
            }
            "Runtime.exceptionThrown" => {
                let d = &p["exceptionDetails"];
                let head = d["text"].as_str().unwrap_or("Uncaught");
                // An Error's description has its stack; a thrown value has only itself.
                let ex = &d["exception"];
                let what = match ex.get("value") {
                    Some(Value::String(s)) => s.clone(),
                    Some(v) => v.to_string(),
                    None => preview(ex),
                };
                let top = &d["stackTrace"]["callFrames"][0];
                let at = d["url"].as_str().or_else(|| top["url"].as_str());
                ConsoleMsg {
                    ts: now,
                    level: "error".into(),
                    text: bounded(format!("{head} {what}").trim_end().to_string()),
                    // CDP counts lines from 0.
                    url: at
                        .filter(|u| !u.is_empty())
                        .map(|u| format!("{u}:{}", d["lineNumber"].as_u64().unwrap_or(0) + 1)),
                }
            }
            "Log.entryAdded" => ConsoleMsg {
                ts: now,
                level: level(p["entry"]["level"].as_str().unwrap_or("info")),
                text: p["entry"]["text"].as_str().unwrap_or("").into(),
                url: p["entry"]["url"].as_str().map(String::from),
            },
            _ => return,
        };
        self.push_console(m);
    }
}

fn bounded(mut t: String) -> String {
    if let Some((i, _)) = t.char_indices().nth(TEXT_CAP) {
        t.truncate(i);
        t.push_str("...[truncated]");
    }
    t
}

/// A logged object with its fields, as far as CDP's preview has them; else its description.
fn preview(a: &Value) -> String {
    let description = a["description"].as_str().unwrap_or("");
    let p = &a["preview"];
    let array = a["subtype"] == "array" || a["subtype"] == "typedarray";
    if !p.is_object()
        || !matches!(
            a["subtype"].as_str(),
            None | Some("array" | "typedarray" | "map" | "set")
        )
    {
        return description.to_string();
    }
    let value = |v: &Value| {
        let t = v["value"]
            .as_str()
            .or_else(|| v["description"].as_str())
            .unwrap_or("");
        match v["type"].as_str() {
            Some("string") => format!("{t:?}"),
            _ => t.to_string(),
        }
    };
    let list = |k: &str| p[k].as_array().into_iter().flatten();
    let mut fields: Vec<String> = list("properties")
        // A Map or Set says its size here and its content in `entries`.
        .filter(|_| p["entries"].is_null())
        .map(|f| match array {
            true => value(f),
            false => format!("{}: {}", f["name"].as_str().unwrap_or(""), value(f)),
        })
        .collect();
    fields.extend(list("entries").map(|e| match e.get("key") {
        Some(k) => format!("{} => {}", value(k), value(&e["value"])),
        None => value(&e["value"]),
    }));
    if p["overflow"] == true {
        fields.push("...".into());
    }
    let inner = fields.join(", ");
    bounded(match (array, description) {
        (true, _) => format!("[{inner}]"),
        (false, "Object") => format!("{{{inner}}}"),
        (false, d) => format!("{d} {{{inner}}}"),
    })
}

fn level(t: &str) -> String {
    match t {
        "warning" => "warn",
        "verbose" | "trace" | "dir" => "debug",
        "assert" => "error",
        t => t,
    }
    .into()
}

impl Filter {
    pub fn matches(&self, e: &NetEntry) -> bool {
        let lc = |s: &str| s.to_ascii_lowercase();
        if let Some(t) = self.text.as_deref().filter(|t| !t.is_empty())
            && !lc(&e.url).contains(&lc(t))
        {
            return false;
        }
        if let Some(t) = &self.rtype
            && lc(t) != e.rtype
        {
            return false;
        }
        if let Some(d) = &self.domain
            && !lc(host_of(&e.url)).contains(&lc(d))
        {
            return false;
        }
        if let Some(m) = &self.method
            && !m.eq_ignore_ascii_case(&e.method)
        {
            return false;
        }
        match self.status.as_deref().map(lc).as_deref() {
            None | Some("") => true,
            Some("failed") => e.failed.is_some(),
            Some(s) => match (
                s.strip_suffix("xx").and_then(|c| c.parse::<u16>().ok()),
                e.status,
            ) {
                (Some(c), Some(st)) => st / 100 == c,
                (None, Some(st)) => s.parse() == Ok(st),
                _ => false,
            },
        }
    }
}

// ---------------- rules ----------------

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Scope {
    Global,
    Session { id: String },
    Tab { id: String },
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Action {
    Block,
    Mock {
        status: u16,
        headers: Headers,
        body: String,
    },
    ModifyHeaders {
        set: Headers,
        remove: Vec<String>,
    },
    /// The answer still comes from the server; only its headers change.
    ModifyResponse {
        set: Headers,
        remove: Vec<String>,
    },
    /// A `*` at the end takes over what the `*` at the end of the pattern stood for.
    Redirect {
        url: String,
    },
    Delay {
        ms: u64,
    },
}

impl Action {
    /// Acts when the server has answered, not before the request leaves.
    pub fn on_answer(&self) -> bool {
        matches!(self, Self::ModifyResponse { .. })
    }
}

/// `headers` with some set and some removed; names in any case.
pub fn change_headers(mut headers: Headers, set: &Headers, remove: &[String]) -> Headers {
    headers.retain(|(k, _)| {
        !remove.iter().any(|r| r.eq_ignore_ascii_case(k))
            && !set.iter().any(|(s, _)| s.eq_ignore_ascii_case(k))
    });
    headers.extend(set.iter().cloned());
    headers
}

/// Where a redirect rule sends `url`.
pub fn redirect_to(pattern: &str, to: &str, url: &str) -> String {
    let (Some(p), Some(t)) = (pattern.strip_suffix('*'), to.strip_suffix('*')) else {
        return to.to_string();
    };
    let end = url
        .char_indices()
        .map(|(i, _)| i)
        .chain([url.len()])
        .find(|i| glob_match(p, &url[..*i]));
    format!("{t}{}", end.map_or("", |i| &url[i..]))
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct NetRule {
    pub id: String,
    pub scope: Scope,
    pub enabled: bool,
    pub pattern: String,
    pub action: Action,
    /// An agent made it, or changed it last.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub by_agent: bool,
}

/// `*` = any run, `?` = one char; case-insensitive (same wildcard syntax CDP Fetch patterns use).
pub fn glob_match(pat: &str, text: &str) -> bool {
    let (p, t): (Vec<char>, Vec<char>) = (
        pat.to_lowercase().chars().collect(),
        text.to_lowercase().chars().collect(),
    );
    let (mut pi, mut ti, mut star, mut mark) = (0, 0, None, 0);
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) && p[pi] != '*' {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            mark = ti;
            pi += 1;
        } else if let Some(s) = star {
            pi = s + 1;
            mark += 1;
            ti = mark;
        } else {
            return false;
        }
    }
    p[pi..].iter().all(|c| *c == '*')
}

fn scope_rank(s: &Scope, tab: &str, session: &str) -> Option<u8> {
    match s {
        Scope::Tab { id } if id == tab => Some(0),
        Scope::Session { id } if id == session => Some(1),
        Scope::Global => Some(2),
        _ => None,
    }
}

/// Winning rule for a request: narrower scope first (tab > session > global), then list order.
pub fn rule_for<'a>(
    rules: &'a [NetRule],
    tab: &str,
    session: &str,
    answer: bool,
    url: &str,
) -> Option<&'a NetRule> {
    rules
        .iter()
        .filter(|r| r.action.on_answer() == answer)
        .filter(|r| r.enabled && glob_match(&r.pattern, url))
        .filter_map(|r| scope_rank(&r.scope, tab, session).map(|k| (k, r)))
        .min_by_key(|(k, _)| *k) // min_by_key keeps the first of equals = list order
        .map(|(_, r)| r)
}

/// Whether an agent has a rule that is on for this tab.
pub fn agent_rules(rules: &[NetRule], tab: &str, session: &str) -> bool {
    rules
        .iter()
        .any(|r| r.by_agent && r.enabled && scope_rank(&r.scope, tab, session).is_some())
}

/// Fetch patterns needed for this tab; empty = Fetch stays disabled (no overhead).
/// `answers` = the ones that wait for the answer of the server.
pub fn patterns_for(rules: &[NetRule], tab: &str, session: &str, answers: bool) -> Vec<String> {
    let mut v: Vec<String> = vec![];
    for r in rules
        .iter()
        .filter(|r| r.enabled && r.action.on_answer() == answers)
        .filter(|r| scope_rank(&r.scope, tab, session).is_some())
    {
        if !v.contains(&r.pattern) {
            v.push(r.pattern.clone());
        }
    }
    v
}

/// Reject rules that could hit the chrome UI or are malformed.
pub fn validate(r: &NetRule) -> Result<(), String> {
    let p = r.pattern.to_ascii_lowercase();
    if p.trim().is_empty() || p.len() > 2000 {
        return Err("rule pattern must be 1-2000 characters".into());
    }
    if p.contains("flux.ui") || p.starts_with("flux:") {
        return Err("rules cannot target the Flux UI".into());
    }
    match &r.action {
        Action::Mock { status, body, .. }
            if !(100..=599).contains(status) || body.len() > BODY_CAP =>
        {
            Err("mock status must be 100-599 and body at most 5 MB".into())
        }
        Action::Delay { ms } if *ms > 30_000 => Err("delay is capped at 30000 ms".into()),
        Action::Redirect { url }
            if !(url.starts_with("http://") || url.starts_with("https://")) =>
        {
            Err("redirect url must be http(s)".into())
        }
        Action::ModifyHeaders { set, .. } | Action::ModifyResponse { set, .. }
            if set.iter().any(|(k, v)| !header_ok(k, v)) =>
        {
            Err("a header needs a name without spaces and a value on one line".into())
        }
        _ => Ok(()),
    }
}

fn header_ok(k: &str, v: &str) -> bool {
    !k.is_empty()
        && k.bytes()
            .all(|b| b.is_ascii_graphic() && !b"()<>@,;:\\\"/[]?={}".contains(&b))
        && !v.contains(['\r', '\n', '\0'])
}

// ---------------- conditions ----------------

/// (offline, down kbps, up kbps, latency ms) for a preset name.
pub fn preset(name: &str) -> Option<(bool, f64, f64, f64)> {
    Some(match name {
        "none" => (false, -1.0, -1.0, 0.0),
        "offline" => (true, 0.0, 0.0, 0.0),
        "slow3g" => (false, 400.0, 400.0, 2000.0),
        "fast3g" => (false, 1600.0, 750.0, 562.0),
        "4g" => (false, 9000.0, 9000.0, 170.0),
        _ => return None,
    })
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Conds {
    pub preset: String,
    pub down_kbps: Option<f64>,
    pub up_kbps: Option<f64>,
    pub latency_ms: Option<f64>,
    pub disable_cache: bool,
    pub user_agent: Option<String>,
}

impl Conds {
    pub fn active(&self) -> bool {
        (!self.preset.is_empty() && self.preset != "none")
            || self.disable_cache
            || self.user_agent.is_some()
    }

    pub fn to_json(&self) -> Value {
        json!({"preset": if self.preset.is_empty() { "none" } else { &self.preset },
               "down_kbps": self.down_kbps, "up_kbps": self.up_kbps, "latency_ms": self.latency_ms,
               "disable_cache": self.disable_cache, "user_agent": self.user_agent})
    }

    pub fn throttled(&self) -> bool {
        !self.preset.is_empty() && self.preset != "none"
    }

    /// Params for `Network.emulateNetworkConditions` (throughput in bytes/s, -1 = off).
    pub fn emulate_params(&self) -> Value {
        let (off, d, u, l) = if self.preset == "custom" {
            (
                false,
                self.down_kbps.unwrap_or(-1.0),
                self.up_kbps.unwrap_or(-1.0),
                self.latency_ms.unwrap_or(0.0),
            )
        } else {
            preset(&self.preset).unwrap_or((false, -1.0, -1.0, 0.0))
        };
        let bps = |k: f64| if k < 0.0 { -1.0 } else { k * 1000.0 / 8.0 };
        json!({"offline": off, "latency": l, "downloadThroughput": bps(d), "uploadThroughput": bps(u)})
    }
}

// ---------------- export / copy-as ----------------

pub fn is_secret(name: &str) -> bool {
    SECRET_HEADERS.contains(&name.to_ascii_lowercase().as_str())
}

/// For files that are saved without secrets: also any header whose name suggests a key.
pub fn is_secret_saved(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    is_secret(name)
        || ["token", "key", "secret", "auth", "session", "csrf"]
            .iter()
            .any(|w| n.contains(w))
}

pub fn redact(h: &Headers) -> Headers {
    redact_by(h, is_secret)
}

pub fn redact_saved(h: &Headers) -> Headers {
    redact_by(h, is_secret_saved)
}

fn redact_by(h: &Headers, secret: fn(&str) -> bool) -> Headers {
    h.iter()
        .map(|(k, v)| {
            (
                k.clone(),
                if secret(k) {
                    "[redacted]".into()
                } else {
                    v.clone()
                },
            )
        })
        .collect()
}

fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

pub fn iso8601(ms: f64) -> String {
    let t = ms as i64;
    let (days, rem) = (t.div_euclid(86_400_000), t.rem_euclid(86_400_000));
    let (y, m, d) = civil(days);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{:03}Z",
        rem / 3_600_000,
        rem / 60_000 % 60,
        rem / 1000 % 60,
        rem % 1000
    )
}

fn nv(h: &Headers) -> Value {
    Value::Array(
        h.iter()
            .map(|(k, v)| json!({"name": k, "value": v}))
            .collect(),
    )
}

/// HAR 1.2. Cookie / Set-Cookie / Authorization / Proxy-Authorization values are replaced with
/// "[redacted]" unless `secrets`.
pub fn har(recs: &[&Rec], secrets: bool, version: &str) -> Value {
    let entries: Vec<Value> = recs
        .iter()
        .map(|r| {
            let (rq, rs) = if secrets {
                (r.req_headers.clone(), r.res_headers.clone())
            } else {
                (redact(&r.req_headers), redact(&r.res_headers))
            };
            let total = r.e.total_ms.unwrap_or(0.0);
            let wait = r.e.ttfb_ms.unwrap_or(0.0).min(total);
            let query: Vec<Value> = r
                .e
                .url
                .split_once('?')
                .map(|x| x.1.split('#').next().unwrap_or(""))
                .unwrap_or("")
                .split('&')
                .filter(|s| !s.is_empty())
                .map(|kv| {
                    let (k, v) = kv.split_once('=').unwrap_or((kv, ""));
                    json!({"name": k, "value": v})
                })
                .collect();
            let mut req = json!({
                "method": r.e.method, "url": r.e.url, "httpVersion": "HTTP/1.1",
                "cookies": [], "headers": nv(&rq), "queryString": query,
                "headersSize": -1, "bodySize": r.post.as_ref().map_or(0, |p| p.len() as i64),
            });
            if let Some(p) = &r.post {
                req["postData"] = json!({"mimeType": rq.iter().find(|(k, _)| k.eq_ignore_ascii_case("content-type")).map_or("", |x| x.1.as_str()), "text": p});
            }
            let mut e = json!({
                "startedDateTime": iso8601(r.e.start_ms),
                "time": total,
                "request": req,
                "response": {
                    "status": r.e.status.unwrap_or(0), "statusText": "", "httpVersion": "HTTP/1.1",
                    "cookies": [], "headers": nv(&rs),
                    "content": {"size": r.e.size.map_or(-1, |s| s as i64), "mimeType": r.e.mime.clone().unwrap_or_default()},
                    "redirectURL": "", "headersSize": -1, "bodySize": r.e.size.map_or(-1, |s| s as i64),
                },
                "cache": {},
                "timings": {"send": 0, "wait": wait, "receive": total - wait},
            });
            if let Some(f) = &r.e.failed {
                e["response"]["_error"] = json!(f);
            }
            e
        })
        .collect();
    json!({"log": {
        "version": "1.2",
        "creator": {"name": "Flux Browser", "version": version},
        "entries": entries,
    }})
}

/// Standard base64 back to bytes; None if it is not that.
pub fn unb64(s: &str) -> Option<Vec<u8>> {
    let s = s.trim_end_matches('=');
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let (mut n, mut bits) = (0u32, 0);
    for c in s.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        n = (n << 6 | v as u32) & 0xff_ffff;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((n >> bits) as u8);
        }
    }
    Some(out)
}

pub fn b64(d: &[u8]) -> String {
    const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut o = String::with_capacity(d.len() * 4 / 3 + 4);
    for c in d.chunks(3) {
        let n = (c[0] as u32) << 16
            | (*c.get(1).unwrap_or(&0) as u32) << 8
            | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            o.push(if i <= c.len() {
                T[(n >> (18 - 6 * i) & 63) as usize] as char
            } else {
                '='
            });
        }
    }
    o
}

fn sq(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// `curl` command for a request (headers as captured; the UI shows it on explicit user action).
pub fn curl(r: &Rec) -> String {
    let mut s = format!("curl {}", sq(&r.e.url));
    if r.e.method != "GET" {
        s += &format!(" -X {}", r.e.method);
    }
    for (k, v) in r.req_headers.iter().filter(|(k, _)| !k.starts_with(':')) {
        s += &format!(" -H {}", sq(&format!("{k}: {v}")));
    }
    if let Some(p) = &r.post {
        s += &format!(" --data-raw {}", sq(p));
    }
    s
}

/// Headers a page's `fetch` may not set.
pub fn forbidden_header(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.starts_with(':')
        || n.starts_with("sec-")
        || n.starts_with("proxy-")
        || n.starts_with("access-control-request-")
        || matches!(
            n.as_str(),
            "accept-charset"
                | "accept-encoding"
                | "connection"
                | "content-length"
                | "cookie"
                | "date"
                | "dnt"
                | "expect"
                | "host"
                | "keep-alive"
                | "origin"
                | "referer"
                | "te"
                | "trailer"
                | "transfer-encoding"
                | "upgrade"
                | "via"
                | "user-agent"
        )
}

/// JS expression `fetch(url, init)` reproducing the request (forbidden headers skipped; cookies ride along
/// via credentials:'include'). Used for "copy as fetch" and replay.
pub fn fetch_js(r: &Rec) -> String {
    fetch_call(&r.e.url, &r.e.method, &r.req_headers, r.post.as_deref())
}

pub fn fetch_call(url: &str, method: &str, headers: &Headers, post: Option<&str>) -> String {
    let headers: serde_json::Map<String, Value> = headers
        .iter()
        .filter(|(k, _)| !forbidden_header(k))
        .map(|(k, v)| (k.clone(), json!(v)))
        .collect();
    let mut init = json!({"method": method, "headers": headers, "credentials": "include"});
    if let Some(p) = post.filter(|_| !matches!(method, "GET" | "HEAD")) {
        init["body"] = json!(p);
    }
    format!("fetch({}, {})", json!(url), init)
}

/// Clamp a response body to the 5 MB cap: (text or base64, truncated).
pub fn cap_body(body: &str, base64: bool) -> (String, bool) {
    if body.len() <= BODY_CAP {
        return (body.to_string(), false);
    }
    let mut n = BODY_CAP;
    if base64 {
        n -= n % 4;
    } else {
        while !body.is_char_boundary(n) {
            n -= 1;
        }
    }
    (body[..n].to_string(), true)
}

// ---------------- device emulation + User-Agent precedence ----------------

const UA_IPHONE: &str = "Mozilla/5.0 (iPhone; CPU iPhone OS 18_7 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/27.3 Mobile/15E148 Safari/604.1";
const UA_IPAD: &str = "Mozilla/5.0 (iPad; CPU OS 18_7 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/27.3 Mobile/15E148 Safari/604.1";
const UA_PIXEL: &str = "Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/159.0.0.0 Mobile Safari/537.36";
const UA_GALAXY: &str = "Mozilla/5.0 (Linux; Android 14; SM-S911B) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/159.0.0.0 Mobile Safari/537.36";

/// (id, width, height, device scale factor, mobile, UA) in portrait.
type Preset = (&'static str, u32, u32, f64, bool, Option<&'static str>);
pub const EMULATION_PRESETS: &[Preset] = &[
    ("iphone-15", 393, 852, 3.0, true, Some(UA_IPHONE)),
    ("iphone-se", 375, 667, 2.0, true, Some(UA_IPHONE)),
    ("pixel-8", 412, 915, 2.625, true, Some(UA_PIXEL)),
    ("galaxy-s23", 360, 780, 3.0, true, Some(UA_GALAXY)),
    ("ipad-air", 820, 1180, 2.0, true, Some(UA_IPAD)),
    ("ipad-pro", 1024, 1366, 2.0, true, Some(UA_IPAD)),
    ("laptop-1366", 1366, 768, 1.0, false, None),
    ("desktop-1920", 1920, 1080, 1.0, false, None),
    ("4k", 3840, 2160, 1.0, false, None),
];

/// Wire form of `set_emulation.emulation`. `preset` picks a device; without it the tab's current emulation is
/// the base (so `{rotate:true}` alone rotates); without either, width and height are required (custom).
#[derive(Deserialize, Debug, Clone, Default)]
#[serde(deny_unknown_fields)]
pub struct EmuReq {
    pub preset: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub device_scale_factor: Option<f64>,
    pub mobile: Option<bool>,
    pub user_agent: Option<String>,
    pub rotate: Option<bool>,
}

pub fn resolve_emulation(
    r: &EmuReq,
    current: Option<&crate::model::Emulation>,
) -> Result<crate::model::Emulation, String> {
    use crate::model::Emulation;
    let mut e = match (&r.preset, current) {
        (Some(p), _) => {
            let &(id, w, h, dpr, mobile, ua) = EMULATION_PRESETS
                .iter()
                .find(|x| x.0 == p)
                .ok_or_else(|| format!("unknown emulation preset '{p}'"))?;
            Emulation {
                name: id.into(),
                width: w,
                height: h,
                device_scale_factor: dpr,
                mobile,
                user_agent: ua.map(|x| crate::ua::renew(x, 0).unwrap_or_else(|| x.into())),
                landscape: false,
            }
        }
        (None, Some(c)) => c.clone(),
        (None, None) => Emulation {
            name: "custom".into(),
            width: r.width.ok_or("custom emulation needs width and height")?,
            height: r.height.ok_or("custom emulation needs width and height")?,
            device_scale_factor: 1.0,
            mobile: false,
            user_agent: None,
            landscape: false,
        },
    };
    if r.preset.is_none() && (r.width.is_some() || r.height.is_some()) {
        e.name = "custom".into();
    }
    e.width = r.width.unwrap_or(e.width);
    e.height = r.height.unwrap_or(e.height);
    e.device_scale_factor = r.device_scale_factor.unwrap_or(e.device_scale_factor);
    e.mobile = r.mobile.unwrap_or(e.mobile);
    if let Some(u) = &r.user_agent {
        e.user_agent = Some(u.trim().to_string()).filter(|u| !u.is_empty());
    }
    if let Some(u) = &e.user_agent {
        e.user_agent = Some(crate::model::valid_ua(u)?);
    }
    if r.rotate == Some(true) {
        std::mem::swap(&mut e.width, &mut e.height);
        e.landscape = !e.landscape;
    }
    if !(50..=10_000).contains(&e.width) || !(50..=10_000).contains(&e.height) {
        return Err("emulation width/height must be 50-10000".into());
    }
    if !(0.5..=8.0).contains(&e.device_scale_factor) {
        return Err("device_scale_factor must be 0.5-8".into());
    }
    Ok(e)
}

/// CDP calls that put a tab's viewport in line with its emulation (None = off; only sent when not `fresh`).
pub fn emulation_steps(e: Option<&crate::model::Emulation>, fresh: bool) -> Vec<(String, Value)> {
    let s = |m: &str, p: Value| (m.to_string(), p);
    match e {
        Some(e) => vec![
            s(
                "Emulation.setDeviceMetricsOverride",
                json!({"width": e.width, "height": e.height, "deviceScaleFactor": e.device_scale_factor,
                       "mobile": e.mobile, "screenWidth": e.width, "screenHeight": e.height}),
            ),
            s(
                "Emulation.setTouchEmulationEnabled",
                json!({"enabled": e.mobile, "maxTouchPoints": 5}),
            ),
            s(
                "Emulation.setEmitTouchEventsForMouse",
                json!({"enabled": e.mobile, "configuration": "mobile"}),
            ),
        ],
        None if !fresh => vec![
            s("Emulation.clearDeviceMetricsOverride", json!({})),
            // Belt and braces: an all-zero override also means "no override".
            s(
                "Emulation.setDeviceMetricsOverride",
                json!({"width": 0, "height": 0, "deviceScaleFactor": 0, "mobile": false}),
            ),
            s(
                "Emulation.setTouchEmulationEnabled",
                json!({"enabled": false}),
            ),
            s(
                "Emulation.setEmitTouchEventsForMouse",
                json!({"enabled": false}),
            ),
        ],
        None => vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn released_data_takes_no_room() {
        let mut t = TabNet::default();
        t.event(
            "Network.requestWillBeSent",
            &will("1", "https://a.test/", 1.0),
            0,
        );
        t.console_event(
            "Log.entryAdded",
            &json!({"entry": {"level": "info", "text": "x"}}),
            0,
        );
        t.release_requests();
        assert!(t.len() == 0 && t.recs.capacity() == 0 && !t.console.is_empty() && !t.idle());
        t.release_console();
        assert!(t.console.capacity() == 0 && t.console_out.capacity() == 0 && t.idle());
    }

    fn will(id: &str, url: &str, ts: f64) -> Value {
        json!({"requestId": id, "timestamp": ts, "wallTime": 1_700_000_000.5, "type": "XHR",
               "request": {"url": url, "method": "GET", "headers": {"Accept": "*/*"}}})
    }

    fn ex(t: &mut TabNet, m: &str, v: Value) {
        t.event(m, &v, 5);
    }

    #[test]
    fn lifecycle_and_ring() {
        let mut t = TabNet::default();
        ex(
            &mut t,
            "Network.requestWillBeSent",
            will("1", "http://a/x", 10.0),
        );
        ex(
            &mut t,
            "Network.responseReceived",
            json!({"requestId":"1","timestamp":10.1,"type":"Fetch",
            "response":{"status":200,"mimeType":"application/json","headers":{"A":"b"},"timing":{"receiveHeadersEnd":42.0}}}),
        );
        ex(
            &mut t,
            "Network.loadingFinished",
            json!({"requestId":"1","timestamp":10.25,"encodedDataLength":99}),
        );
        let e = &t.get("1").unwrap().e;
        assert_eq!(
            (e.status, e.size, e.rtype.as_str()),
            (Some(200), Some(99), "fetch")
        );
        assert_eq!(e.ttfb_ms, Some(42.0));
        assert!((e.total_ms.unwrap() - 250.0).abs() < 1e-6);
        assert_eq!(e.start_ms, 1_700_000_000_500.0);
        assert_eq!(t.take_dirty().len(), 1);
        assert!(t.take_dirty().is_empty());
        for i in 0..RING + 5 {
            ex(
                &mut t,
                "Network.requestWillBeSent",
                will(&format!("r{i}"), "http://a/", 1.0),
            );
        }
        assert_eq!(t.len(), RING);
        assert!(t.get("1").is_none() && t.get(&format!("r{}", RING + 4)).is_some());
        assert_eq!(t.take_dirty().len(), RING);
    }

    #[test]
    fn failures_redirects_extra_and_marks() {
        let mut t = TabNet::default();
        t.mark("b", false, "rule1"); // Fetch decision before the Network event
        ex(
            &mut t,
            "Network.requestWillBeSentExtraInfo",
            json!({"requestId":"b","headers":{"Cookie":"s=1"}}),
        );
        ex(
            &mut t,
            "Network.requestWillBeSent",
            will("b", "http://a/blocked", 1.0),
        );
        ex(
            &mut t,
            "Network.loadingFailed",
            json!({"requestId":"b","timestamp":1.01,"errorText":"net::ERR_FAILED","blockedReason":"inspector"}),
        );
        let r = t.get("b").unwrap();
        assert_eq!(r.e.blocked_by_rule.as_deref(), Some("rule1"));
        assert!(r.e.failed.as_deref().unwrap().contains("ERR_FAILED"));
        assert_eq!(
            r.req_headers,
            vec![("Cookie".to_string(), "s=1".to_string())]
        );
        t.mark("b", true, "m1"); // after
        assert_eq!(t.get("b").unwrap().e.mocked_by_rule.as_deref(), Some("m1"));

        ex(
            &mut t,
            "Network.requestWillBeSent",
            will("c", "http://a/old", 2.0),
        );
        let mut again = will("c", "http://a/new", 2.1);
        again["redirectResponse"] = json!({"status":302,"headers":{"Location":"/new"}});
        ex(&mut t, "Network.requestWillBeSent", again);
        assert_eq!(t.get("c").unwrap().e.url, "http://a/new");
        let hop = t
            .all()
            .into_iter()
            .find(|r| r.e.req_id.starts_with("c~"))
            .unwrap();
        assert_eq!(hop.e.status, Some(302));
    }

    #[test]
    fn filters() {
        let mut t = TabNet::default();
        ex(
            &mut t,
            "Network.requestWillBeSent",
            will("1", "http://a.test/api/json", 1.0),
        );
        ex(
            &mut t,
            "Network.responseReceived",
            json!({"requestId":"1","timestamp":1.1,"response":{"status":404,"mimeType":"x"}}),
        );
        ex(
            &mut t,
            "Network.requestWillBeSent",
            will("2", "http://b.test/img.png", 1.0),
        );
        ex(
            &mut t,
            "Network.loadingFailed",
            json!({"requestId":"2","timestamp":1.1,"errorText":"x"}),
        );
        let f = |s: &str| Filter {
            status: Some(s.into()),
            ..Default::default()
        };
        assert_eq!(t.list(&f("4xx"), 10).len(), 1);
        assert_eq!(t.list(&f("404"), 10).len(), 1);
        assert_eq!(t.list(&f("failed"), 10)[0].e.req_id, "2");
        assert_eq!(t.list(&f("2xx"), 10).len(), 0);
        let d = Filter {
            domain: Some("B.test".into()),
            method: Some("get".into()),
            ..Default::default()
        };
        assert_eq!(t.list(&d, 10).len(), 1);
        let x = Filter {
            text: Some("API".into()),
            rtype: Some("XHR".into()),
            ..Default::default()
        };
        assert_eq!(t.list(&x, 10).len(), 1);
        assert_eq!(t.list(&Filter::default(), 1)[0].e.req_id, "2"); // newest wins the limit
    }

    #[test]
    fn console_ring_and_levels() {
        let mut t = TabNet::default();
        t.console_event("Runtime.consoleAPICalled", &json!({"type":"log","args":[{"type":"string","value":"hi"},{"type":"number","value":3}]}), 1);
        t.console_event(
            "Runtime.consoleAPICalled",
            &json!({"type":"warning","args":[{"description":"w"}]}),
            2,
        );
        t.console_event(
            "Log.entryAdded",
            &json!({"entry":{"level":"error","text":"boom","url":"http://a"}}),
            3,
        );
        let v: Vec<_> = t
            .console
            .iter()
            .map(|m| (m.level.as_str(), m.text.as_str()))
            .collect();
        assert_eq!(v, [("log", "hi 3"), ("warn", "w"), ("error", "boom")]);
        for i in 0..CONSOLE_RING + 3 {
            t.push_console(ConsoleMsg {
                ts: i as i64,
                level: "log".into(),
                text: "x".into(),
                url: None,
            });
        }
        assert_eq!(t.console.len(), CONSOLE_RING);
    }

    #[test]
    fn uncaught_errors_and_objects_are_readable() {
        let mut t = TabNet::default();
        t.console_event("Runtime.exceptionThrown", &json!({"exceptionDetails":{"text":"Uncaught","url":"http://a/x.js","lineNumber":4,
            "exception":{"type":"object","subtype":"error","description":"Error: boom\n    at f (http://a/x.js:5:9)","preview":{"properties":[]}}}}), 1);
        assert_eq!(t.console[0].level, "error");
        assert_eq!(
            t.console[0].text,
            "Uncaught Error: boom\n    at f (http://a/x.js:5:9)"
        );
        assert_eq!(t.console[0].url.as_deref(), Some("http://a/x.js:5"));
        let from = t.pushed;
        t.console_event("Runtime.consoleAPICalled", &json!({"type":"log","args":[
            {"type":"object","description":"Object","preview":{"overflow":true,"properties":[
                {"name":"a","type":"number","value":"1"},{"name":"b","type":"string","value":"x"}]}},
            {"type":"object","subtype":"array","description":"Array(1)","preview":{"properties":[{"name":"0","type":"number","value":"7"}]}},
            {"type":"object","subtype":"map","description":"Map(1)","preview":{"properties":[],"entries":[
                {"key":{"type":"string","description":"k"},"value":{"type":"number","description":"2"}}]}},
        ]}), 2);
        assert_eq!(
            t.console_since(from),
            "log: {a: 1, b: \"x\", ...} [7] Map(1) {\"k\" => 2}"
        );
        assert_eq!(t.console_since(t.pushed), "");
        assert!(bounded("é".repeat(TEXT_CAP + 1)).ends_with("é...[truncated]"));
    }

    fn rule(id: &str, scope: Scope, pat: &str, on: bool) -> NetRule {
        NetRule {
            id: id.into(),
            scope,
            enabled: on,
            pattern: pat.into(),
            action: Action::Block,
            by_agent: false,
        }
    }

    #[test]
    fn glob() {
        assert!(glob_match("*", "http://x"));
        assert!(glob_match("http://*/api/*", "http://a.test/api/json"));
        assert!(glob_match("*.PNG", "http://a/b.png"));
        assert!(glob_match("http://a/?", "http://a/x"));
        assert!(!glob_match("http://a/?", "http://a/xy"));
        assert!(!glob_match("http://a/x", "http://a/xy"));
        assert!(glob_match("a*b*c", "aXXbYYc") && !glob_match("a*b*c", "aXXbYY"));
    }

    #[test]
    fn rule_precedence_and_scopes() {
        let rules = vec![
            rule("g", Scope::Global, "*/api/*", true),
            rule("s", Scope::Session { id: "S1".into() }, "*/api/*", true),
            rule("t", Scope::Tab { id: "T1".into() }, "*/api/*", true),
            rule("g2", Scope::Global, "*/api/*", true),
            rule("off", Scope::Tab { id: "T2".into() }, "*", false),
            rule("other", Scope::Session { id: "S9".into() }, "*", true),
        ];
        let u = "http://a/api/x";
        assert_eq!(rule_for(&rules, "T1", "S1", false, u).unwrap().id, "t");
        assert_eq!(rule_for(&rules, "T2", "S1", false, u).unwrap().id, "s");
        assert_eq!(rule_for(&rules, "T2", "S2", false, u).unwrap().id, "g"); // list order within a scope
        assert!(rule_for(&rules, "T2", "S2", false, "http://a/none").is_none());
        // Fetch stays off when nothing applies; patterns are de-duplicated.
        assert!(patterns_for(&rules[4..5], "T2", "S1", false).is_empty());
        assert!(patterns_for(&rules[5..], "T2", "S1", false).is_empty());
        assert_eq!(
            patterns_for(&rules, "T1", "S1", false),
            vec!["*/api/*".to_string()]
        );
    }

    #[test]
    fn a_redirect_can_keep_the_rest_of_the_address() {
        let to = |p, t| redirect_to(p, t, "https://api.a.com/v1/x?y=1");
        assert_eq!(
            to("*://api.a.com/*", "http://localhost:3000/*"),
            "http://localhost:3000/v1/x?y=1"
        );
        assert_eq!(
            to("https://api.a.com/v1/*", "http://localhost/v2/*"),
            "http://localhost/v2/x?y=1"
        );
        assert_eq!(
            to("*api.a.com*", "http://localhost/one"),
            "http://localhost/one"
        );
    }

    #[test]
    fn answer_rules_wait_for_the_answer() {
        let mut r = rule("a", Scope::Global, "*/x", true);
        r.action = Action::ModifyResponse {
            set: vec![("X-A".into(), "1".into())],
            remove: vec!["CSP".into()],
        };
        assert!(validate(&r).is_ok());
        let l = [r.clone()];
        assert!(patterns_for(&l, "t", "s", false).is_empty());
        assert_eq!(patterns_for(&l, "t", "s", true).len(), 1);
        assert!(rule_for(&l, "t", "s", false, "http://h/x").is_none());
        assert!(rule_for(&l, "t", "s", true, "http://h/x").is_some());
        let h = change_headers(
            vec![
                ("x-a".into(), "0".into()),
                ("csp".into(), "q".into()),
                ("B".into(), "2".into()),
            ],
            &vec![("X-A".into(), "1".into())],
            &["CSP".into()],
        );
        assert_eq!(
            h,
            vec![
                ("B".to_string(), "2".to_string()),
                ("X-A".into(), "1".into())
            ]
        );
        for (k, v) in [("a b", "1"), ("", "1"), ("a", "1\r\nb: 2"), ("a:", "1")] {
            r.action = Action::ModifyResponse {
                set: vec![(k.into(), v.into())],
                remove: vec![],
            };
            assert!(validate(&r).is_err(), "{k}");
        }
    }

    #[test]
    fn rule_validation() {
        let ok = rule("a", Scope::Global, "*/x", true);
        assert!(validate(&ok).is_ok());
        assert!(validate(&rule("a", Scope::Global, "http://flux.ui/*", true)).is_err());
        assert!(validate(&rule("a", Scope::Global, "", true)).is_err());
        let mut m = ok.clone();
        m.action = Action::Mock {
            status: 99,
            headers: vec![],
            body: String::new(),
        };
        assert!(validate(&m).is_err());
        m.action = Action::Delay { ms: 99_999 };
        assert!(validate(&m).is_err());
        let j = serde_json::to_string(&ok).unwrap();
        assert_eq!(serde_json::from_str::<NetRule>(&j).unwrap(), ok);
        let r: NetRule = serde_json::from_value(
            json!({"id":"1","scope":{"kind":"session","id":"s"},"enabled":true,"pattern":"*",
            "action":{"kind":"modify_headers","set":[["A","b"]],"remove":["C"]}}),
        )
        .unwrap();
        assert!(matches!(r.action, Action::ModifyHeaders { .. }));
    }

    #[test]
    fn presets_and_conditions() {
        assert_eq!(preset("offline"), Some((true, 0.0, 0.0, 0.0)));
        assert!(preset("slow3g").unwrap().3 > preset("fast3g").unwrap().3);
        assert!(preset("bogus").is_none());
        let c = Conds {
            preset: "custom".into(),
            down_kbps: Some(800.0),
            up_kbps: None,
            latency_ms: Some(50.0),
            ..Default::default()
        };
        let p = c.emulate_params();
        assert_eq!(p["downloadThroughput"], 100_000.0);
        assert_eq!(p["uploadThroughput"], -1.0);
        assert!(c.active() && !Conds::default().active());
        assert!(Conds {
            preset: "none".into(),
            disable_cache: true,
            ..Default::default()
        }
        .active());
        assert_eq!(
            Conds {
                preset: "offline".into(),
                ..Default::default()
            }
            .emulate_params()["offline"],
            true
        );
    }

    fn sample() -> Rec {
        let mut t = TabNet::default();
        let mut w = will("1", "http://a/p?x=1&y=2", 1.0);
        w["request"]["method"] = json!("POST");
        w["request"]["postData"] = json!("it's");
        w["request"]["headers"] = json!({"Cookie":"sid=SECRET","Authorization":"Bearer T","Content-Type":"text/plain","Host":"a"});
        ex(&mut t, "Network.requestWillBeSent", w);
        ex(
            &mut t,
            "Network.responseReceived",
            json!({"requestId":"1","timestamp":1.1,"response":{"status":200,"mimeType":"text/plain","headers":{"Set-Cookie":"sid=NEW","X":"y"}}}),
        );
        t.get("1").unwrap().clone()
    }

    #[test]
    fn har_redaction() {
        let r = sample();
        let red = har(&[&r], false, "0.1").to_string();
        assert!(!red.contains("SECRET") && !red.contains("Bearer T") && !red.contains("sid=NEW"));
        assert!(
            red.contains("[redacted]")
                && red.contains("\"version\":\"1.2\"")
                && red.contains("\"x\"")
        );
        assert!(red.contains("2023-11-14T22:13:20.500Z"));
        let full = har(&[&r], true, "0.1").to_string();
        assert!(full.contains("sid=SECRET") && full.contains("sid=NEW"));
    }

    #[test]
    fn curl_and_fetch() {
        let r = sample();
        let c = curl(&r);
        assert!(c.starts_with("curl 'http://a/p?x=1&y=2' -X POST"));
        assert!(c.contains("-H 'Content-Type: text/plain'") && c.contains("--data-raw 'it'\\''s'"));
        let f = fetch_js(&r);
        assert!(f.starts_with("fetch(\"http://a/p?x=1&y=2\"") && f.contains("\"body\":\"it's\""));
        assert!(!f.contains("Cookie") && !f.contains("Host") && f.contains("Authorization"));
    }

    #[test]
    fn body_cap_and_time() {
        assert_eq!(cap_body("abc", false), ("abc".into(), false));
        let big = "é".repeat(BODY_CAP);
        let (s, tr) = cap_body(&big, false);
        assert!(tr && s.len() <= BODY_CAP);
        let (s, tr) = cap_body(&"A".repeat(BODY_CAP + 10), true);
        assert!(tr && s.len() % 4 == 0);
        assert_eq!(b64(b"Ma"), "TWE=");
        let c = Cookie::from_cdp(
            &json!({"name":"a","value":"b","domain":"x","path":"/","expires":-1,"sameSite":"Lax"}),
        );
        assert!(c.expires.is_none() && c.to_cdp()["sameSite"] == "Lax");
        assert_eq!(iso8601(0.0), "1970-01-01T00:00:00.000Z");
        assert_eq!(host_of("http://u:p@h.test:80/x?y"), "h.test:80");
    }

    #[test]
    fn emulation_presets_and_ua_precedence() {
        let r = |p: &str| EmuReq {
            preset: Some(p.into()),
            ..Default::default()
        };
        for &(id, ..) in EMULATION_PRESETS {
            assert!(resolve_emulation(&r(id), None).is_ok(), "{id}");
        }
        let e = resolve_emulation(&r("iphone-15"), None).unwrap();
        assert_eq!((e.width, e.height, e.mobile), (393, 852, true));
        assert!(e.user_agent.unwrap().contains("iPhone"));
        assert!(resolve_emulation(&r("nokia"), None).is_err());
        // rotate alone swaps the current emulation; twice restores it
        let cur = resolve_emulation(&r("pixel-8"), None).unwrap();
        let rot = EmuReq {
            rotate: Some(true),
            ..Default::default()
        };
        let l = resolve_emulation(&rot, Some(&cur)).unwrap();
        assert_eq!((l.width, l.height, l.landscape), (915, 412, true));
        assert_eq!(resolve_emulation(&rot, Some(&l)).unwrap(), cur);
        // custom needs both sizes and sane numbers
        let c = |w, h| EmuReq {
            width: w,
            height: h,
            ..Default::default()
        };
        assert!(resolve_emulation(&c(Some(500), None), None).is_err());
        assert!(resolve_emulation(&c(Some(5), Some(500)), None).is_err());
        let e = resolve_emulation(&c(Some(500), Some(600)), None).unwrap();
        assert_eq!((e.name.as_str(), e.mobile), ("custom", false));
        // CDP steps
        assert_eq!(emulation_steps(Some(&cur), true)[0].1["width"], 412);
        assert!(emulation_steps(None, true).is_empty());
        assert!(emulation_steps(None, false)[0].0.contains("clear"));
    }
}
