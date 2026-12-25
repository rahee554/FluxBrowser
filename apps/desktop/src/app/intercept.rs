//! Request interceptor (docs/NETWORK.md): requests of one tab wait until the user or an agent lets them go, changed or
//! not. Built on CDP Fetch, like the request rules. Nothing of it is written to disk.
use super::netcmd::{reply, Reply};
use super::*;
use crate::net::{self, Headers};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;

/// More than this do not wait: they pass.
const MAX_HELD: usize = 200;
/// What an agent stopped goes on by itself after this, so that an agent that left does not leave a dead page.
const AGENT_HOLD: Duration = Duration::from_secs(60);

#[derive(Deserialize, Debug, Clone)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum InterceptReq {
    On {
        /// Glob over the address; default: every address.
        #[serde(default)]
        pattern: Option<String>,
        /// Also stop at the answer of the server.
        #[serde(default)]
        responses: bool,
        /// Also images, styles, scripts and fonts; otherwise only pages and data (XHR, fetch).
        #[serde(default)]
        all: bool,
    },
    Off {},
    List {},
    /// Headers and body of one of them.
    Get {
        request_id: String,
        #[serde(default)]
        include_secrets: bool,
    },
    /// Let it go, with changes if there are any. Without `request_id`: all that wait.
    Continue {
        #[serde(default)]
        request_id: Option<String>,
        #[serde(default)]
        edit: Edit,
    },
    Abort {
        #[serde(default)]
        request_id: Option<String>,
    },
    /// Answer in place of the server.
    Respond {
        request_id: String,
        #[serde(default = "ok_status")]
        status: u16,
        #[serde(default)]
        headers: Headers,
        #[serde(default)]
        body: String,
    },
}

fn ok_status() -> u16 {
    200
}

#[derive(Deserialize, Debug, Clone, Default)]
#[serde(default, deny_unknown_fields)]
pub struct Edit {
    pub url: Option<String>,
    pub method: Option<String>,
    pub headers: Option<Headers>,
    pub body: Option<String>,
    pub status: Option<u16>,
}

#[derive(Debug, Clone)]
struct Watch {
    pattern: String,
    responses: bool,
    all: bool,
    agent: bool,
}

#[derive(Debug, Clone, Default)]
struct Held {
    rid: String,
    url: String,
    method: String,
    rtype: String,
    headers: Headers,
    /// Body of the request.
    post: Option<String>,
    /// Some = the answer of the server is what waits.
    status: Option<u16>,
    since: i64,
}

#[derive(Default)]
pub struct Intercepts {
    watch: HashMap<String, Watch>,
    held: HashMap<String, Vec<Held>>,
    /// A thread sleeps until the first of `late` is due.
    timer: bool,
}

impl Intercepts {
    /// Fetch patterns this tab needs besides the ones of its rules.
    pub fn patterns(&self, tab: &str) -> Vec<Value> {
        let Some(w) = self.watch.get(tab) else {
            return vec![];
        };
        let kinds: &[Option<&str>] = if w.all {
            &[None]
        } else {
            &[Some("Document"), Some("XHR"), Some("Fetch")]
        };
        let mut v = vec![];
        for stage in ["Request", "Response"] {
            if stage == "Response" && !w.responses {
                continue;
            }
            for k in kinds {
                let mut p = json!({"urlPattern": w.pattern, "requestStage": stage});
                if let Some(k) = k {
                    p["resourceType"] = json!(k);
                }
                v.push(p);
            }
        }
        v
    }

    pub fn retain(&mut self, alive: impl Fn(&str) -> bool) {
        self.watch.retain(|t, _| alive(t));
        self.held.retain(|t, _| alive(t));
    }

    /// What agents stopped too long ago (tab, request), and in how many ms the next one is due.
    fn late(&self, now: i64) -> (Vec<(String, String)>, Option<u64>) {
        let max = AGENT_HOLD.as_millis() as i64;
        let (mut late, mut next) = (vec![], None::<i64>);
        for (tab, l) in &self.held {
            if !self.watch.get(tab).is_some_and(|w| w.agent) {
                continue;
            }
            for h in l {
                match max - (now - h.since) {
                    left if left <= 0 => late.push((tab.clone(), h.rid.clone())),
                    left => next = Some(next.map_or(left, |n| n.min(left))),
                }
            }
        }
        (late, next.map(|n| n.clamp(50, max) as u64))
    }

    /// Tabs without a page have nothing that waits. Returns the tabs this changed.
    pub fn drop_dead(&mut self, live: impl Fn(&str) -> bool) -> Vec<String> {
        let dead: Vec<String> = self.held.keys().filter(|t| !live(t)).cloned().collect();
        dead.iter().for_each(|t| _ = self.held.remove(t));
        dead
    }

    /// How many wait in this tab; None = the interceptor is off there.
    pub fn count(&self, tab: &str) -> Option<u32> {
        let n = self.held.get(tab).map_or(0, Vec::len) as u32;
        self.watch.contains_key(tab).then_some(n)
    }

    fn take(&mut self, tab: &str, rid: &str) -> Option<Held> {
        let l = self.held.get_mut(tab)?;
        let i = l.iter().position(|h| h.rid == rid)?;
        Some(l.remove(i))
    }

    fn list(&self, tab: &str) -> Value {
        let w = self.watch.get(tab);
        let items: Vec<Value> = self
            .held
            .get(tab)
            .into_iter()
            .flatten()
            .map(|h| {
                json!({"request_id": h.rid, "url": h.url, "method": h.method, "type": h.rtype,
                       "stage": if h.status.is_some() { "response" } else { "request" }, "status": h.status, "since": h.since})
            })
            .collect();
        json!({"on": w.is_some(), "pattern": w.map(|w| &w.pattern), "responses": w.is_some_and(|w| w.responses),
               "all": w.is_some_and(|w| w.all), "items": items})
    }
}

fn pairs(h: &Headers) -> Value {
    h.iter()
        .map(|(k, v)| json!({"name": k, "value": v}))
        .collect()
}

/// Headers that described the body the server sent; wrong once the body is another one.
fn for_new_body(h: &Headers) -> Headers {
    const OF_BODY: [&str; 3] = ["content-length", "content-encoding", "transfer-encoding"];
    h.iter()
        .filter(|(k, _)| !OF_BODY.iter().any(|b| b.eq_ignore_ascii_case(k)))
        .cloned()
        .collect()
}

fn respond(rid: &str, status: u16, headers: &Headers, body: &str) -> (&'static str, Value) {
    (
        "Fetch.fulfillRequest",
        json!({"requestId": rid, "responseCode": status, "responseHeaders": pairs(headers), "body": net::b64(body.as_bytes())}),
    )
}

/// The CDP call that lets `h` go with these changes.
fn go(h: &Held, e: &Edit) -> Result<(&'static str, Value), String> {
    if e.status.is_some_and(|s| !(100..=599).contains(&s)) {
        return Err("status must be 100-599".into());
    }
    if e.body.as_ref().is_some_and(|b| b.len() > net::BODY_CAP) {
        return Err("the body may have at most 5 MB".into());
    }
    let mut p = json!({"requestId": h.rid});
    if let Some(was) = h.status {
        if e.url.is_some() || e.method.is_some() {
            return Err(
                "the request is already sent: only status, headers and body can change".into(),
            );
        }
        let head = e.headers.as_ref().unwrap_or(&h.headers);
        let status = e.status.unwrap_or(was);
        if let Some(b) = &e.body {
            return Ok(respond(&h.rid, status, &for_new_body(head), b));
        }
        if e.status.is_some() || e.headers.is_some() {
            p["responseCode"] = json!(status);
            p["responseHeaders"] = pairs(head);
        }
        return Ok(("Fetch.continueResponse", p));
    }
    if e.status.is_some() {
        return Err("a request has no status; use respond to answer it".into());
    }
    if let Some(u) = &e.url {
        let l = u.to_ascii_lowercase();
        if !(l.starts_with("http://") || l.starts_with("https://")) || l.contains("flux.ui") {
            return Err("the address must be http(s)".into());
        }
        p["url"] = json!(u);
    }
    if let Some(m) = &e.method {
        if m.is_empty() || m.len() > 20 || !m.bytes().all(|b| b.is_ascii_alphabetic()) {
            return Err("invalid method".into());
        }
        p["method"] = json!(m.to_ascii_uppercase());
    }
    if let Some(x) = &e.headers {
        p["headers"] = pairs(x);
    }
    if let Some(b) = &e.body {
        p["postData"] = json!(net::b64(b.as_bytes()));
    }
    Ok(("Fetch.continueRequest", p))
}

impl App {
    /// A paused request no rule took. True = it waits now.
    pub(super) fn intercept_hold(&mut self, tab: &str, v: &Value) -> bool {
        let (Some(rid), Some(url)) = (v["requestId"].as_str(), v["request"]["url"].as_str()) else {
            return false;
        };
        let Some(w) = self.net.icpt.watch.get(tab).cloned() else {
            return false;
        };
        let rtype = v["resourceType"].as_str().unwrap_or("");
        let status = v["responseStatusCode"].as_u64().map(|s| s as u16);
        // A failed request has no answer to show.
        if !v["responseErrorReason"].is_null()
            || (status.is_some() && !w.responses)
            || !net::glob_match(&w.pattern, url)
            || !(w.all || ["Document", "XHR", "Fetch"].contains(&rtype))
        {
            return false;
        }
        let list = self.net.icpt.held.entry(tab.to_string()).or_default();
        if list.len() >= MAX_HELD {
            return false;
        }
        let headers = if status.is_some() {
            v["responseHeaders"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|h| Some((h["name"].as_str()?.into(), h["value"].as_str()?.into())))
                .collect()
        } else {
            v["request"]["headers"]
                .as_object()
                .into_iter()
                .flatten()
                .map(|(k, x)| (k.clone(), x.as_str().unwrap_or("").to_string()))
                .collect()
        };
        list.push(Held {
            rid: rid.into(),
            url: url.into(),
            method: v["request"]["method"].as_str().unwrap_or("GET").into(),
            rtype: rtype.to_ascii_lowercase(),
            headers,
            post: v["request"]["postData"].as_str().map(String::from),
            status,
            since: now_ms(),
        });
        if w.agent {
            self.intercept_timer(AGENT_HOLD);
        }
        self.intercept_changed(tab);
        true
    }

    pub(super) fn intercept_changed(&mut self, tab: &str) {
        let mut m = self.net.icpt.list(tab);
        m["type"] = json!("net_held");
        m["tab_id"] = json!(tab);
        self.send_json(&m);
        self.touch_tab(Some(tab));
    }

    /// One timer for all: it looks again as long as something an agent stopped waits.
    fn intercept_timer(&mut self, after: Duration) {
        if !std::mem::replace(&mut self.net.icpt.timer, true) {
            let px = self.proxy.clone();
            std::thread::spawn(move || {
                std::thread::sleep(after);
                let _ = px.send_event(Ev::HeldLate);
            });
        }
    }

    pub(super) fn intercept_late(&mut self) {
        self.net.icpt.timer = false;
        let (late, next) = self.net.icpt.late(now_ms());
        for (tab, rid) in late {
            self.net.icpt.take(&tab, &rid);
            self.cdp0(&tab, "Fetch.continueRequest", json!({"requestId": rid}));
            self.intercept_changed(&tab);
        }
        if let Some(ms) = next {
            self.intercept_timer(Duration::from_millis(ms));
        }
    }

    /// Everything that waits in this tab goes on unchanged.
    pub(super) fn intercept_release(&mut self, tab: &str) {
        let l = self.net.icpt.held.remove(tab).unwrap_or_default();
        if l.is_empty() {
            return;
        }
        for h in l {
            self.cdp0(tab, "Fetch.continueRequest", json!({"requestId": h.rid}));
        }
        self.intercept_changed(tab);
    }

    pub(super) fn intercept_off(&mut self, tab: &str) {
        self.intercept_release(tab);
        if self.net.icpt.watch.remove(tab).is_some() {
            self.net_fetch(tab);
            self.intercept_changed(tab);
        }
    }

    /// `agents` = also where an agent set it. The user's need the developer dock, or nobody could let a request go.
    pub(super) fn intercept_off_all(&mut self, agents: bool) {
        let w = self.net.icpt.watch.iter();
        let tabs: Vec<String> = w
            .filter(|(_, w)| agents || !w.agent)
            .map(|(t, _)| t.clone())
            .collect();
        for t in tabs {
            self.intercept_off(&t);
        }
    }

    /// `agent` = where the answer goes; None = the UI asked and hears of it by message.
    pub(super) fn intercept(&mut self, tab: String, req: InterceptReq, agent: Option<Reply>) {
        let done = |app: &mut App, r: Result<Value, String>| match (&agent, r) {
            (Some(tx), Ok(mut v)) => {
                v["ok"] = json!(true);
                reply(tx, v)
            }
            (Some(tx), Err(e)) => reply(tx, json!({"ok": false, "error": e})),
            (None, Ok(_)) => {}
            (None, Err(e)) => app.toast("error", &e),
        };
        if self.b.tab(&tab).is_none() {
            return done(self, Err("unknown tab".into()));
        }
        const GONE: &str = "this request no longer waits";
        let r = match req {
            InterceptReq::On {
                pattern,
                responses,
                all,
            } => {
                let pattern = pattern
                    .map(|p| p.trim().to_string())
                    .filter(|p| !p.is_empty())
                    .unwrap_or("*".into());
                if self.is_private_tab(&tab) {
                    Err("The request interceptor is unavailable in private windows".into())
                } else if pattern.len() > 2000 || pattern.to_ascii_lowercase().contains("flux.ui") {
                    Err("invalid address pattern".into())
                } else {
                    self.net.icpt.watch.insert(
                        tab.clone(),
                        Watch {
                            pattern,
                            responses,
                            all,
                            agent: agent.is_some(),
                        },
                    );
                    // A tab that sleeps gets the setting with its view.
                    if self.views.get(&tab).is_some() {
                        self.net_fetch(&tab);
                    }
                    self.intercept_changed(&tab);
                    Ok(json!({}))
                }
            }
            InterceptReq::Off {} => {
                self.intercept_off(&tab);
                Ok(json!({}))
            }
            InterceptReq::List {} => {
                if agent.is_none() {
                    self.intercept_changed(&tab);
                }
                Ok(self.net.icpt.list(&tab))
            }
            InterceptReq::Get {
                request_id,
                include_secrets,
            } => {
                let found = self.net.icpt.held.get(&tab);
                let Some(h) = found
                    .and_then(|l| l.iter().find(|h| h.rid == request_id))
                    .cloned()
                else {
                    return done(self, Err(GONE.into()));
                };
                let headers = if agent.is_some() && !include_secrets {
                    net::redact(&h.headers)
                } else {
                    h.headers.clone()
                };
                let v = json!({"type": "net_held_detail", "tab_id": tab, "request_id": h.rid, "headers": headers,
                               "body": h.post.filter(|_| h.status.is_none())});
                let give = move |app: &mut App, mut v: Value| match &agent {
                    Some(tx) => {
                        v["ok"] = json!(true);
                        reply(tx, v)
                    }
                    None => app.send_json(&v),
                };
                if h.status.is_none() {
                    return give(self, v);
                }
                return self.cdp(
                    &tab,
                    "Fetch.getResponseBody",
                    json!({"requestId": h.rid}),
                    move |app, r| {
                        let mut v = v;
                        match r {
                            Ok(b) => {
                                let b64 = b["base64Encoded"].as_bool().unwrap_or(false);
                                let raw = b["body"].as_str().unwrap_or("");
                                // WebView2 sends every body encoded: only what is not text stays so.
                                let text = if b64 {
                                    net::unb64(raw).and_then(|x| String::from_utf8(x).ok())
                                } else {
                                    Some(raw.to_string())
                                };
                                match text {
                                    Some(t) => {
                                        let (t, cut) = net::cap_body(&t, false);
                                        v["body"] = json!(t);
                                        v["truncated"] = json!(cut);
                                    }
                                    None => v["binary"] = json!(true),
                                }
                            }
                            Err(_) => v["no_body"] = json!(true),
                        }
                        give(app, v)
                    },
                );
            }
            InterceptReq::Continue {
                request_id: None, ..
            } => {
                self.intercept_release(&tab);
                Ok(json!({}))
            }
            InterceptReq::Abort { request_id: None } => {
                for h in self.net.icpt.held.remove(&tab).unwrap_or_default() {
                    self.intercept_fail(&tab, &h.rid);
                }
                self.intercept_changed(&tab);
                Ok(json!({}))
            }
            InterceptReq::Abort {
                request_id: Some(r),
            } => match self.net.icpt.take(&tab, &r) {
                Some(_) => {
                    self.intercept_fail(&tab, &r);
                    self.intercept_changed(&tab);
                    Ok(json!({}))
                }
                None => Err(GONE.into()),
            },
            InterceptReq::Continue {
                request_id: Some(r),
                edit,
            } => self.intercept_answer(&tab, &r, |h| go(h, &edit)),
            InterceptReq::Respond {
                request_id,
                status,
                headers,
                body,
            } => self.intercept_answer(&tab, &request_id, |h| {
                if !(100..=599).contains(&status) || body.len() > net::BODY_CAP {
                    return Err("status must be 100-599 and the body at most 5 MB".into());
                }
                Ok(respond(&h.rid, status, &for_new_body(&headers), &body))
            }),
        };
        done(self, r)
    }

    fn intercept_fail(&mut self, tab: &str, rid: &str) {
        self.cdp0(
            tab,
            "Fetch.failRequest",
            json!({"requestId": rid, "errorReason": "BlockedByClient"}),
        );
    }

    /// An invalid change leaves the request waiting.
    fn intercept_answer(
        &mut self,
        tab: &str,
        rid: &str,
        call: impl FnOnce(&Held) -> Result<(&'static str, Value), String>,
    ) -> Result<Value, String> {
        let l = self.net.icpt.held.get(tab);
        let h = l
            .and_then(|l| l.iter().find(|h| h.rid == rid))
            .ok_or("this request no longer waits")?;
        let (method, params) = call(h)?;
        self.net.icpt.take(tab, rid);
        let (t, r) = (tab.to_string(), rid.to_string());
        self.cdp(tab, method, params, move |app, x| {
            // The engine refused the change (a header it does not allow, for example): the page must not hang.
            if let Err(e) = x {
                tracing::warn!("intercepted request: change refused");
                app.toast(
                    "error",
                    &format!("The change was not possible: {}", why(&e)),
                );
                app.cdp0(&t, "Fetch.continueRequest", json!({"requestId": r}));
            }
        });
        self.intercept_changed(tab);
        Ok(json!({}))
    }
}

/// The message inside a CDP error.
fn why(e: &str) -> String {
    serde_json::from_str::<Value>(e)
        .ok()
        .and_then(|v| v["message"].as_str().map(String::from))
        .unwrap_or_else(|| e.chars().take(200).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn held(status: Option<u16>) -> Held {
        Held {
            rid: "r1".into(),
            url: "https://a.test/x".into(),
            method: "GET".into(),
            headers: vec![
                ("Content-Length".into(), "9".into()),
                ("X-A".into(), "1".into()),
            ],
            status,
            ..Default::default()
        }
    }

    #[test]
    fn a_request_goes_on_with_only_what_changed() {
        let (m, p) = go(&held(None), &Edit::default()).unwrap();
        assert_eq!(
            (m, p),
            ("Fetch.continueRequest", json!({"requestId": "r1"}))
        );
        let e = Edit {
            method: Some("post".into()),
            body: Some("hi".into()),
            headers: Some(vec![("A".into(), "b".into())]),
            ..Default::default()
        };
        let (_, p) = go(&held(None), &e).unwrap();
        assert_eq!(p["method"], "POST");
        assert_eq!(p["postData"], "aGk=");
        assert_eq!(p["headers"], json!([{"name": "A", "value": "b"}]));
        for bad in ["file:///c:/x", "javascript:1", "https://flux.ui/"] {
            let e = Edit {
                url: Some(bad.into()),
                ..Default::default()
            };
            assert!(go(&held(None), &e).is_err(), "{bad}");
        }
    }

    #[test]
    fn an_answer_keeps_what_was_not_changed() {
        let h = held(Some(200));
        let (m, p) = go(&h, &Edit::default()).unwrap();
        assert_eq!(
            (m, p),
            ("Fetch.continueResponse", json!({"requestId": "r1"}))
        );
        let e = Edit {
            body: Some("new".into()),
            ..Default::default()
        };
        let (m, p) = go(&h, &e).unwrap();
        assert_eq!(
            (m, &p["responseCode"]),
            ("Fetch.fulfillRequest", &json!(200))
        );
        // The old length would cut the new body.
        assert_eq!(p["responseHeaders"], json!([{"name": "X-A", "value": "1"}]));
        let e = Edit {
            url: Some("https://b.test/".into()),
            ..Default::default()
        };
        assert!(go(&h, &e).is_err());
    }

    #[test]
    fn base64_there_and_back() {
        for t in ["", "a", "ab", "abc", "žluť 1"] {
            assert_eq!(net::unb64(&net::b64(t.as_bytes())).unwrap(), t.as_bytes());
        }
        assert!(net::unb64("a*b").is_none());
    }

    #[test]
    fn patterns_follow_the_switches() {
        let mut i = Intercepts::default();
        assert!(i.patterns("t").is_empty());
        let w = Watch {
            pattern: "*".into(),
            responses: false,
            all: false,
            agent: false,
        };
        i.watch.insert("t".into(), w.clone());
        assert_eq!(i.patterns("t").len(), 3);
        i.watch.insert(
            "t".into(),
            Watch {
                responses: true,
                all: true,
                ..w
            },
        );
        assert_eq!(i.patterns("t").len(), 2);
        assert_eq!(i.count("t"), Some(0));
        i.retain(|_| false);
        assert_eq!(i.count("t"), None);
    }
}
