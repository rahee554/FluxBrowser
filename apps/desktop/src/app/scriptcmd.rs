//! The hidden helpers in which scripts of agents run (docs/decisions/OD-032). A helper has an InPrivate profile, no
//! network, no IPC and no address to go to. It cannot call Flux: the MCP server asks it for its next steps and does
//! them as ordinary agent commands (crates/flux-mcp/src/run.rs).
use super::netcmd::{reply, Reply};
use super::App;
use crate::platform;
use serde::Deserialize;
use serde_json::{json, Value};
use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

const MOST: usize = 4;
/// The MCP server asks at least once a second. One that stopped asking is gone.
const IDLE: Duration = Duration::from_secs(20);
/// Longer than any script may keep its helper busy.
const LONGEST: Duration = Duration::from_secs(320);
/// How long one is kept ready.
const SPARE: Duration = Duration::from_secs(60);
/// `webrtc 'block'` as well: a peer connection is not covered by default-src.
const PAGE: &str = "<!doctype html><meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; \
    script-src 'unsafe-eval'; webrtc 'block'; base-uri 'none'; form-action 'none'\"><title>flux-script</title>";

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Host {
    Open {},
    Eval {
        host: u64,
        script: String,
        /// Stop the script when it keeps the helper busy for longer.
        timeout_ms: u64,
    },
    Close {
        host: u64,
    },
}

/// The request without its command name.
pub fn parse(mut v: Value) -> Result<Host, String> {
    if let Some(o) = v.as_object_mut() {
        o.remove("cmd");
    }
    serde_json::from_value(v).map_err(|e| e.to_string())
}

#[derive(Default)]
pub struct Hosts {
    open: HashMap<u64, (wry::WebView, Used)>,
    /// One that no script has run in, so that the next script starts at once. Only after a first one.
    spare: Option<(wry::WebView, Instant)>,
    last: u64,
}

/// Since when, and whether it is at work (true) or waits for its program.
type Used = Rc<Cell<(Instant, bool)>>;

fn gone((at, busy): (Instant, bool)) -> bool {
    at.elapsed() > if busy { LONGEST } else { IDLE }
}

impl App {
    pub(super) fn script_host(&mut self, r: Host, tx: Reply) {
        let ended = || json!({"ok": false, "error": "the script was stopped: the user took a tab over or agent control was switched off"});
        match r {
            Host::Open {} => {
                self.script_hosts_tick();
                if self.scripts.open.len() >= MOST {
                    let e = "4 scripts are running already; wait for one of them";
                    return reply(&tx, json!({"ok": false, "error": e}));
                }
                let ready = self.scripts.spare.take().map(|s| Ok(s.0));
                match ready.unwrap_or_else(|| self.script_host_new()) {
                    Ok(view) => {
                        self.scripts.last += 1;
                        let id = self.scripts.last;
                        self.scripts
                            .open
                            .insert(id, (view, Rc::new(Cell::new((Instant::now(), false)))));
                        reply(&tx, json!({"ok": true, "host": id}));
                    }
                    Err(e) => {
                        tracing::error!("script helper: {e}");
                        reply(
                            &tx,
                            json!({"ok": false, "error": "the script helper could not start"}),
                        );
                    }
                }
            }
            Host::Eval {
                host,
                script,
                timeout_ms,
            } => {
                let Some((view, used)) = self.scripts.open.get_mut(&host) else {
                    return reply(&tx, ended());
                };
                used.set((Instant::now(), true));
                let used = used.clone();
                let p = json!({"expression": script, "awaitPromise": true, "returnByValue": true,
                               "timeout": timeout_ms.clamp(1, 300_000)});
                let tx2 = tx.clone();
                let r =
                    platform::cdp_call(view, "", "Runtime.evaluate", &p.to_string(), move |r| {
                        used.set((Instant::now(), false));
                        let r = r
                            .and_then(|j| {
                                serde_json::from_str::<Value>(&j).map_err(|e| e.to_string())
                            })
                            .and_then(|v| platform::cdp_result(&v));
                        let v = match r {
                            Ok(v) => json!({"ok": true, "result": v}),
                            Err(e) => json!({"ok": false, "error": e}),
                        };
                        reply(&tx2, v);
                    });
                if let Err(e) = r {
                    reply(&tx, json!({"ok": false, "error": e}));
                }
            }
            Host::Close { host } => {
                let was = self.scripts.open.remove(&host).is_some();
                reply(&tx, json!({"ok": true}));
                if was && self.scripts.spare.is_none() {
                    self.scripts.spare = self.script_host_new().ok().map(|v| (v, Instant::now()));
                }
            }
        }
    }

    fn script_host_new(&mut self) -> wry::Result<wry::WebView> {
        let view = self.views.build_script_host(&self.win, PAGE)?;
        platform::no_messages(&view);
        // A second lock: the policy of the page and the refused navigation are the first.
        let off =
            json!({"offline": true, "latency": 0, "downloadThroughput": 0, "uploadThroughput": 0});
        for (method, p) in [
            ("Network.enable", json!({})),
            ("Network.emulateNetworkConditions", off),
            ("Network.setBlockedURLs", json!({"urls": ["*"]})),
        ] {
            let _ = platform::cdp_call(&view, "", method, &p.to_string(), |_| {});
        }
        Ok(view)
    }

    /// Close helpers whose program is gone, and the spare one when no script came.
    pub(super) fn script_hosts_tick(&mut self) {
        self.scripts.spare.take_if(|s| s.1.elapsed() > SPARE);
        self.scripts.open.retain(|_, (_, used)| !gone(used.get()));
    }

    /// Agent control was switched off, or the user took a tab over.
    pub(super) fn script_hosts_end(&mut self) {
        self.scripts.open.clear();
        self.scripts.spare = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn helper_requests_are_strict_and_the_page_is_closed() {
        let p = |v: Value| parse(v).is_ok();
        assert!(p(json!({"cmd":"script_host","op":"open"})));
        assert!(p(
            json!({"cmd":"script_host","op":"eval","host":1,"script":"1","timeout_ms":5})
        ));
        assert!(p(json!({"cmd":"script_host","op":"close","host":1})));
        assert!(!p(
            json!({"cmd":"script_host","op":"open","url":"https://a.com"})
        ));
        assert!(!p(json!({"cmd":"script_host","op":"eval","script":"1"})));
        assert!(!p(json!({"cmd":"script_host","op":"go","host":1})));
        for need in ["default-src 'none'", "webrtc 'block'", "form-action 'none'"] {
            assert!(PAGE.contains(need));
        }
        assert!(!PAGE.contains("http:") && !PAGE.contains("https:"));
    }
}
