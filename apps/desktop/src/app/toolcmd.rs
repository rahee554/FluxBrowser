//! Page tools of the developer dock (docs/IPC.md, "Page tools"): run a kept script, check a page, start a site
//! afresh, and list what listens on this computer. Nothing here gives a page a way to call Flux.
use super::App;
use crate::ipc::Msg;
use crate::platform;
use serde_json::{json, Value};
use std::sync::LazyLock;

const MAX_OUT: usize = 200_000;
const MAX_CODE: usize = 256 * 1024;
const CHECK_JS: &str = include_str!("page_check.js");
/// The viewer of the API panel, for a page that is nothing but JSON. It is left alone on every other page.
static JSON_JS: LazyLock<String> = LazyLock::new(|| {
    let view =
        include_str!("../../../../ui/src/lib/jsonview.js").replace("export function", "function");
    format!("(() => {{ if (!/[/+]json$/i.test(document.contentType)) return;\n{view}\njsonPage(); }})()")
});

/// Turns any value into text to read: elements, maps, errors and circles included.
const SHOW_JS: &str = r#"function(max) {
  const above = []; // the objects around the value, so that a circle ends
  const el = (e) => { const s = e.cloneNode(false).outerHTML ?? e.nodeName; return s.length > 300 ? s.slice(0, 300) + "…" : s; };
  const f = function (k, v) {
    if (typeof v === "bigint") return v + "n";
    if (typeof v === "function") return "ƒ " + (v.name || "anonymous");
    if (typeof v === "symbol") return String(v);
    if (v instanceof Error) return v.stack || String(v);
    if (v && typeof v === "object") {
      while (above.length && above.at(-1)[1] !== this) above.pop();
      if (above.some((a) => a[0] === v)) return "(circle)";
      if (v instanceof Node) return el(v);
      const as = v instanceof Map ? Object.fromEntries(v) : v instanceof Set || v instanceof NodeList || v instanceof HTMLCollection ? [...v] : v;
      above.push([v, as]);
      return as;
    }
    return v;
  };
  let s;
  if (typeof this === "string" || this instanceof String) s = String(this);
  else { try { s = JSON.stringify(this, f, 2) ?? String(this); } catch (e) { s = String(e); } }
  return s.length > max ? s.slice(0, max) + "\n… (cut)" : s;
}"#;

/// The console of the page is listened to while the script runs, and put back afterwards.
const LISTEN_JS: &str = r#"(() => {
  const key = Symbol.for("flux.console"), old = {}, logs = [];
  window[key]?.();
  const text = (v) => { if (typeof v === "string") return v; if (v instanceof Error) return v.stack || String(v); try { return JSON.stringify(v) ?? String(v); } catch { return String(v); } };
  for (const k of ["log", "info", "warn", "error", "debug"]) {
    old[k] = console[k];
    console[k] = function (...a) { if (logs.length < 200) logs.push({ level: k, text: a.map(text).join(" ").slice(0, 2000) }); return old[k].apply(this, a); };
  }
  window[key] = () => { Object.assign(console, old); delete window[key]; return logs; };
})()"#;
const HEARD_JS: &str = r#"window[Symbol.for("flux.console")]?.() ?? []"#;

/// A kept script on its way through the page.
struct Run {
    tab: String,
    from: std::time::Instant,
}

impl Run {
    /// Turn the value into text.
    fn show(self, app: &mut App, r: Result<Value, String>) {
        match r {
            Ok(v) if v["objectId"].is_string() => {
                let p = json!({
                    "objectId": v["objectId"], "functionDeclaration": SHOW_JS,
                    "arguments": [{"value": MAX_OUT}], "returnByValue": true,
                });
                let tab = self.tab.clone();
                app.cdp(&tab, "Runtime.callFunctionOn", p, move |app, r| {
                    let r = r.and_then(|v| platform::cdp_result(&v));
                    self.end(app, r.map(|v| v.as_str().unwrap_or_default().to_string()));
                });
            }
            r => self.end(app, r.map(|v| plain(&v))),
        }
    }

    /// Fetch what the console got, and give the page its console back.
    fn end(self, app: &mut App, r: Result<String, String>) {
        let p = json!({"expression": HEARD_JS, "returnByValue": true});
        let tab = self.tab.clone();
        app.cdp(&tab, "Runtime.evaluate", p, move |app, l| {
            let logs = l
                .ok()
                .and_then(|v| platform::cdp_result(&v).ok())
                .filter(Value::is_array)
                .unwrap_or(json!([]));
            self.answer(app, r, logs);
            let p = json!({"objectGroup": "flux-snippet"});
            app.cdp(&self.tab, "Runtime.releaseObjectGroup", p, |_, _| {});
        });
    }

    fn answer(&self, app: &App, r: Result<String, String>, logs: Value) {
        let ok = r.is_ok();
        app.send(&Msg::SnippetResult {
            tab_id: &self.tab,
            ok,
            value: &r.unwrap_or_else(|e| e),
            logs,
            ms: (self.from.elapsed().as_secs_f64() * 10_000.0).round() / 10.0,
        });
    }
}

/// The value of a call, or what it threw.
fn result(r: Result<Value, String>) -> Result<Value, String> {
    r.and_then(|v| match v.get("exceptionDetails") {
        Some(e) => Err(thrown(e)),
        None => Ok(v["result"].clone()),
    })
}

impl App {
    /// The tab may be read and changed by its user now.
    fn tool_tab(&self, id: &str) -> bool {
        !self.b.tab_locked(id) && self.views.get(id).is_some()
    }

    pub(super) fn snippet_run(&mut self, id: String, code: String) {
        let run = Run {
            tab: id,
            from: std::time::Instant::now(),
        };
        if !self.tool_tab(&run.tab) {
            return run.answer(self, Err("Open a page first".into()), json!([]));
        }
        if code.len() > MAX_CODE {
            let e = "The script is longer than 256 KB";
            return run.answer(self, Err(e.into()), json!([]));
        }
        let tab = run.tab.clone();
        let p = json!({"expression": LISTEN_JS});
        self.cdp(&tab, "Runtime.evaluate", p, move |app, _| {
            let p = json!({
                "expression": code, "awaitPromise": true, "replMode": true, "userGesture": true,
                "objectGroup": "flux-snippet", "timeout": 30_000,
            });
            let tab = run.tab.clone();
            app.cdp(&tab, "Runtime.evaluate", p, move |app, r| {
                // replMode waits for `await`, not for a promise that is the last value.
                let r = result(r);
                match &r {
                    Ok(v) if v["subtype"] == "promise" => {
                        let p = json!({"promiseObjectId": v["objectId"]});
                        let tab = run.tab.clone();
                        app.cdp(&tab, "Runtime.awaitPromise", p, move |app, r| {
                            run.show(app, result(r))
                        });
                    }
                    _ => run.show(app, r),
                }
            });
        });
    }

    pub(super) fn page_check(&mut self, id: String) {
        self.tools_check = None;
        let url = self.b.tab(&id).map(|t| t.url.clone()).unwrap_or_default();
        let fail = |app: &mut App, id: &str, url: &str, e: &str| {
            app.send(&Msg::PageCheck {
                tab_id: id,
                url,
                error: Some(e),
                facts: json!([]),
                items: json!([]),
            });
        };
        if !self.tool_tab(&id) || !url.starts_with("http") {
            return fail(self, &id, &url, "This page cannot be checked");
        }
        let t = id.clone();
        self.cdp(&id, "Page.getFrameTree", json!({}), move |app, r| {
            let Some(frame) = r
                .ok()
                .and_then(|v| v.pointer("/frameTree/frame/id")?.as_str().map(String::from))
            else {
                return fail(app, &t, &url, "The page did not answer");
            };
            let p = json!({"frameId": frame, "worldName": "flux-check"});
            let t2 = t.clone();
            app.cdp(&t, "Page.createIsolatedWorld", p, move |app, r| {
                let Some(ctx) = r.ok().and_then(|v| v["executionContextId"].as_i64()) else {
                    return fail(app, &t2, &url, "The page did not answer");
                };
                let p = json!({"contextId": ctx, "expression": CHECK_JS, "awaitPromise": true, "returnByValue": true, "timeout": 10_000});
                let t3 = t2.clone();
                app.cdp(&t2, "Runtime.evaluate", p, move |app, r| {
                    match r.and_then(|v| platform::cdp_result(&v)) {
                        Ok(v) if v["items"].is_array() => {
                            app.tools_check = Some((t3.clone(), ctx));
                            app.send(&Msg::PageCheck {
                                tab_id: &t3,
                                url: &url,
                                error: None,
                                facts: v["facts"].clone(),
                                items: v["items"].clone(),
                            });
                        }
                        _ => fail(app, &t3, &url, "The page could not be read"),
                    }
                });
            });
        });
    }

    /// Scroll to an element of the last check. The world it ran in is gone with the document, and then this does nothing.
    pub(super) fn page_check_show(&mut self, id: String, at: u32) {
        let Some((tab, ctx)) = self.tools_check.clone().filter(|(t, _)| *t == id) else {
            return;
        };
        if self.tool_tab(&tab) {
            let p = json!({"contextId": ctx, "expression": format!("show({at})")});
            self.cdp(&tab, "Runtime.evaluate", p, |_, _| {});
        }
    }

    pub(super) fn site_reset(&mut self, id: String) {
        let origin = self
            .b
            .tab(&id)
            .and_then(|t| url::Url::parse(&t.url).ok())
            .filter(|u| matches!(u.scheme(), "http" | "https"))
            .map(|u| u.origin().ascii_serialization());
        let Some(origin) = origin.filter(|_| self.tool_tab(&id)) else {
            return self.toast("error", "Open a website first");
        };
        let p = json!({"origin": origin, "storageTypes": "all"});
        let t = id.clone();
        self.cdp(&id, "Storage.clearDataForOrigin", p, move |app, r| {
            if r.is_err() {
                return app.toast("error", "The data of this site could not be deleted");
            }
            let t2 = t.clone();
            app.cdp(
                &t,
                "Page.reload",
                json!({"ignoreCache": true}),
                move |app, _| {
                    tracing::info!("site data cleared tab={t2}");
                    app.toast("info", "The site starts afresh. You are signed out of it.");
                },
            );
        });
    }

    /// Before and after, and the speed report, for the user: the same steps as for an agent, on a thread of their own.
    pub(super) fn page_flow(&mut self, id: String, f: crate::automation::Flow) {
        let kind = match f {
            crate::automation::Flow::Speed { .. } => "page_speed",
            _ => "page_compare",
        };
        if !self.tool_tab(&id) || !self.b.tab(&id).is_some_and(|t| t.url.starts_with("http")) {
            let e = "Open a website first";
            return self
                .send_json(&json!({"type": kind, "tab_id": id, "error": e, "result": null}));
        }
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            let v = crate::automation::by_user(&proxy, f, &id);
            let e = v["error"].as_str();
            let _ = proxy.send_event(crate::Ev::Say(
                json!({"type": kind, "tab_id": id, "error": e, "result": v}),
            ));
        });
    }

    pub(super) fn local_servers(&self) {
        let items = listeners();
        self.send(&Msg::LocalServers { items: &items });
    }

    /// A request from the API panel. The answer goes to the panel only; neither is logged or kept.
    pub(super) fn api_send(&mut self, id: u64, tab: Option<String>, r: crate::api::Send) {
        let of = tab.clone();
        let fail = move |app: &App, e: &str| {
            app.send_json(&api_message(id, &of, json!({"error": e, "ms": 0})));
        };
        let url = match crate::api::check(&r) {
            Ok(u) => u.to_string(),
            Err(e) => return fail(self, &e),
        };
        // Only no tab at all means "no session": an unknown one must not leave by another way.
        let session = match &tab {
            None => None,
            Some(t) => match self.b.tab(t).and_then(|t| self.b.session(&t.session_id)) {
                Some(s) => Some(s),
                None => return fail(self, GONE),
            },
        };
        if tab.as_ref().is_some_and(|t| self.b.tab_locked(t)) {
            return fail(self, "This tab is locked");
        }
        let eff = self.b.settings.effective();
        let env = session.map(|s| crate::webviews::Env::of(s, &eff));
        let (own_dns, proxy) = env.map_or((false, None), |e| (e.dns.is_some(), e.proxy));
        // Global proxy and DNS server count from the start of Flux; a new one already counts here.
        let (start_proxy, start_dns) = self.start_net;
        if (proxy.is_some() || start_proxy)
            && let Err(e) = crate::api::check_proxied(&r)
        {
            return fail(self, &e);
        }
        let dns = own_dns || start_dns || self.b.settings.dns_server.is_some();
        let no_dns = dns_refuses(dns, proxy.is_some() || start_proxy);
        let (px, with_cookies, of) = (self.proxy.clone(), r.cookies, tab.clone());
        let go = move |cookies: Option<String>| {
            std::thread::spawn(move || {
                let answer = crate::api::run(r, cookies, proxy, no_dns);
                let _ = px.send_event(crate::Ev::Say(api_message(id, &of, answer)));
            });
        };
        if !with_cookies {
            return go(None);
        }
        let Some(t) = tab.filter(|t| self.views.get(t).is_some()) else {
            return fail(
                self,
                "Open the website in this tab first, so that its cookies are there",
            );
        };
        let p = json!({"urls": [url]});
        let at = t.clone();
        self.cdp(&at, "Network.getCookies", p, move |app, r| match r {
            _ if !app.api_open(&t) => fail(app, GONE),
            Ok(v) => go(Some(cookie_line(&v))),
            Err(_) => fail(app, "The cookies of this tab cannot be read"),
        });
    }

    fn api_open(&self, tab: &str) -> bool {
        self.b.tab(tab).is_some() && !self.b.tab_locked(tab)
    }

    /// An answer back from its thread. The tab may have been closed or locked meanwhile.
    pub(super) fn api_answer(&self, v: Value) {
        let open = v["tab_id"].as_str().is_none_or(|t| self.api_open(t));
        self.send_json(&gate_answer(v, open));
    }

    /// Show an answer of an API as a tree that can be read, searched and folded. The page keeps its text.
    /// It runs in a world of its own: the page cannot change it, and its buttons work where the page may run no script.
    pub(super) fn json_page(&mut self, id: &str) {
        let off = !self.b.settings.effective().json_view
            || self.headless.is_some()
            || self.net.agent.taken(id)
            || self.net.agent.recent(id)
            || self.net.agent.made(id)
            || self
                .b
                .tab(id)
                .is_some_and(|t| t.workspace_id == crate::browser::AGENT_SPACE)
            || self.b.tab_locked(id);
        if off {
            return;
        }
        let t = id.to_string();
        self.cdp(id, "Page.getFrameTree", json!({}), move |app, r| {
            let main = r.ok().and_then(|v| {
                let f = v.pointer("/frameTree/frame")?;
                let json = f["mimeType"].as_str().is_some_and(|m| m.ends_with("json"));
                f["id"].as_str().filter(|_| json).map(String::from)
            });
            let Some(frame) = main else { return };
            let p = json!({"frameId": frame, "worldName": "flux-json"});
            let t2 = t.clone();
            app.cdp(&t, "Page.createIsolatedWorld", p, move |app, r| {
                if let Some(ctx) = r.ok().and_then(|v| v["executionContextId"].as_i64()) {
                    let p = json!({"contextId": ctx, "expression": *JSON_JS});
                    app.cdp(&t2, "Runtime.evaluate", p, |_, _| {});
                }
            });
        });
    }
}

const GONE: &str = "The tab was closed or locked";

fn api_message(id: u64, tab: &Option<String>, answer: Value) -> Value {
    json!({"type": "api_answer", "id": id, "tab_id": tab, "answer": answer})
}

/// Without its tab the answer does not reach the panel.
fn gate_answer(mut v: Value, open: bool) -> Value {
    if !open {
        v["answer"] = json!({"error": GONE, "ms": 0});
    }
    v
}

/// The panel's requests can use a proxy but no DNS server of the user's (docs/SECURITY.md: no fall-back).
fn dns_refuses(dns_server: bool, proxy: bool) -> bool {
    dns_server && !proxy
}

/// The `Cookie` header for the answer of `Network.getCookies`. Those of a frame inside another site stay out.
fn cookie_line(v: &Value) -> String {
    let all = v["cookies"].as_array().into_iter().flatten();
    let one = |c: &Value| Some(format!("{}={}", c["name"].as_str()?, c["value"].as_str()?));
    let own = all.filter(|c| c["partitionKey"].is_null());
    own.filter_map(one).collect::<Vec<_>>().join("; ")
}

/// What a script threw, with where, as the console shows it.
fn thrown(e: &Value) -> String {
    let of = |p: &str| e.pointer(p).and_then(Value::as_str).map(String::from);
    of("/exception/description")
        .or_else(|| e.pointer("/exception/value").map(|v| v.to_string()))
        .or_else(|| of("/text"))
        .unwrap_or_else(|| "The script failed".into())
}

/// A value that is not an object.
fn plain(v: &Value) -> String {
    if let Some(u) = v["unserializableValue"].as_str() {
        return u.into();
    }
    match (&v["value"], v["type"].as_str()) {
        (Value::String(s), _) => s.chars().take(MAX_OUT).collect(),
        (Value::Null, Some("undefined")) => "undefined".into(),
        (x, _) => x.to_string(),
    }
}

#[derive(serde::Serialize, Clone, Debug, PartialEq)]
pub struct Server {
    port: u16,
    process: String,
    pid: u32,
    /// Bound to more than this computer.
    open: bool,
}

/// One line for each port and program: a server often listens on IPv4 and IPv6, or on several addresses.
fn merge(rows: Vec<(u16, u32, bool)>, name: impl Fn(u32) -> String) -> Vec<Server> {
    let mut out: std::collections::BTreeMap<(u16, u32), bool> = Default::default();
    for (port, pid, open) in rows {
        *out.entry((port, pid)).or_default() |= open;
    }
    out.into_iter()
        .map(|((port, pid), open)| Server {
            port,
            process: name(pid),
            pid,
            open,
        })
        .collect()
}

/// Listening TCP ports as Windows knows them. No connection is made to any of them.
fn listeners() -> Vec<Server> {
    use windows::Win32::NetworkManagement::IpHelper::{
        MIB_TCP6ROW_OWNER_PID, MIB_TCPROW_OWNER_PID,
    };
    let mut rows = vec![];
    // SAFETY: the row type of IPv4.
    for r in unsafe { table::<MIB_TCPROW_OWNER_PID>(2) } {
        let ip = std::net::Ipv4Addr::from(r.dwLocalAddr.to_ne_bytes());
        rows.push((port(r.dwLocalPort), r.dwOwningPid, !ip.is_loopback()));
    }
    // SAFETY: the row type of IPv6.
    for r in unsafe { table::<MIB_TCP6ROW_OWNER_PID>(23) } {
        let ip = std::net::Ipv6Addr::from(r.ucLocalAddr);
        rows.push((port(r.dwLocalPort), r.dwOwningPid, !ip.is_loopback()));
    }
    let names = crate::procs::names();
    merge(rows, |pid| names.get(&pid).cloned().unwrap_or_default())
}

/// Windows keeps the port in network order in the low half.
fn port(v: u32) -> u16 {
    u16::from_be(v as u16)
}

/// The rows of the table of listening sockets for an address family (2 = IPv4, 23 = IPv6).
///
/// # Safety
/// `T` must be the row type of that family for TCP_TABLE_OWNER_PID_LISTENER.
unsafe fn table<T: Copy>(family: u32) -> Vec<T> {
    use windows::Win32::NetworkManagement::IpHelper::{
        GetExtendedTcpTable, TCP_TABLE_OWNER_PID_LISTENER,
    };
    // u64: more than the alignment of every row type. The table begins with a u32 count, then the rows (align 4).
    let mut buf: Vec<u64> = vec![0; 2048];
    for _ in 0..4 {
        let mut size = (buf.len() * 8) as u32;
        // SAFETY: `buf` is writable for `size` bytes, and Windows writes at most that much; otherwise it returns
        // ERROR_INSUFFICIENT_BUFFER (122) and the size it needs.
        let r = unsafe {
            GetExtendedTcpTable(
                Some(buf.as_mut_ptr().cast()),
                &mut size,
                false,
                family,
                TCP_TABLE_OWNER_PID_LISTENER,
                0,
            )
        };
        if r == 122 {
            buf = vec![0; size as usize / 8 + 64];
            continue;
        }
        if r != 0 {
            tracing::warn!("no list of listening ports: {r}");
            return vec![];
        }
        let have = (buf.len() * 8 - 4) / std::mem::size_of::<T>();
        // SAFETY: the call succeeded, so the first u32 is the number of rows, which follow it directly. Both row types
        // are plain integers with an alignment of 4. The count is limited to what fits into the buffer.
        return unsafe {
            let n = (*buf.as_ptr().cast::<u32>() as usize).min(have);
            let first = buf.as_ptr().cast::<u8>().add(4).cast::<T>();
            (0..n).map(|i| first.add(i).read_unaligned()).collect()
        };
    }
    vec![]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_server_is_listed_once_with_its_program() {
        let s = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let p = s.local_addr().unwrap().port();
        let me = listeners().into_iter().find(|x| x.port == p).unwrap();
        assert_eq!((me.pid, me.open), (std::process::id(), false));
        assert!(me.process.to_lowercase().ends_with(".exe"));
        let all = std::net::TcpListener::bind("[::]:0").unwrap();
        let p = all.local_addr().unwrap().port();
        assert!(listeners().iter().any(|x| x.port == p && x.open));
        let m = merge(vec![(80, 1, false), (80, 1, true), (80, 2, false)], |p| {
            p.to_string()
        });
        assert_eq!(
            m.iter().map(|x| (x.pid, x.open)).collect::<Vec<_>>(),
            [(1, true), (2, false)]
        );
    }

    #[test]
    fn an_api_answer_needs_its_tab_and_its_dns_server() {
        let m = api_message(7, &Some("t".into()), json!({"status": 200}));
        assert_eq!(gate_answer(m.clone(), true), m);
        let shut = gate_answer(m, false);
        assert_eq!((&shut["id"], &shut["tab_id"]), (&json!(7), &json!("t")));
        assert_eq!(shut["answer"], json!({"error": GONE, "ms": 0}));
        assert!(api_message(1, &None, json!({}))["tab_id"].is_null());
        assert!(dns_refuses(true, false));
        assert!(!dns_refuses(true, true) && !dns_refuses(false, false));
    }

    #[test]
    fn answers_are_readable() {
        assert_eq!(plain(&json!({"type": "undefined"})), "undefined");
        assert_eq!(
            plain(&json!({"type": "number", "unserializableValue": "NaN"})),
            "NaN"
        );
        assert_eq!(plain(&json!({"type": "string", "value": "a\"b"})), "a\"b");
        assert_eq!(plain(&json!({"type": "boolean", "value": true})), "true");
        assert_eq!(
            thrown(&json!({"text": "Uncaught", "exception": {"description": "Error: x\n at y"}})),
            "Error: x\n at y"
        );
        assert_eq!(
            thrown(&json!({"text": "Uncaught", "exception": {"value": 5}})),
            "5"
        );
    }
}
