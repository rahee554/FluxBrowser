//! What just happened (docs/MCP.md, OD-033): the last seconds of a tab that is being recorded: clicks, loads, errors,
//! requests and small pictures. Off until somebody switches it on for a tab; in memory only, and never what was typed.
use super::netcmd::{reply, Reply};
use super::*;
use crate::net::Filter;
use serde_json::{json, Value};

const PAGE_JS: &str = include_str!("moment_page.js");
const WORLD: &str = "flux-moment";
/// How far back it goes.
pub const SPAN: i64 = 30_000;
/// Between two pictures.
const EVERY: Duration = Duration::from_millis(1000);
const MAX_FRAMES: usize = 30;
const MAX_EVENTS: usize = 300;

struct Did {
    at: i64,
    kind: String,
    text: String,
}

pub struct Rec {
    /// The agent that switched it on; `None` = the user.
    pub by: Option<String>,
    /// Its listener is told apart from the one of an earlier document by this.
    round: u64,
    events: VecDeque<Did>,
    /// (time, JPEG in base64)
    frames: VecDeque<(i64, String)>,
    last: Instant,
    /// The engine's number of the pictures that come in now, and the last one of those that no longer count.
    cast: i64,
    old_cast: i64,
    /// Pictures taken before this do not count either (`moment_forget`).
    from: i64,
    /// The requests were not recorded before, so they stop with this.
    net: bool,
}

#[derive(Default)]
pub struct Moments(HashMap<String, Rec>, u64);

impl Moments {
    pub fn on(&self, tab: &str) -> bool {
        self.0.contains_key(tab)
    }

    fn push(&mut self, tab: &str, kind: &str, text: String) {
        let Some(r) = self.0.get_mut(tab) else { return };
        let now = now_ms();
        while r.events.front().is_some_and(|e| e.at < now - SPAN * 2)
            || r.events.len() >= MAX_EVENTS
        {
            r.events.pop_front();
        }
        r.events.push_back(Did {
            at: now,
            kind: kind.into(),
            text: text.chars().filter(|c| !c.is_control()).take(300).collect(),
        });
    }
}

/// An address without what follows "?", which can hold a token.
fn bare(url: &str) -> &str {
    url.split(['?', '#']).next().unwrap_or(url)
}

impl App {
    /// A world of its own in the page, by name; the same one while the document stays.
    pub(super) fn world(
        &mut self,
        tab: &str,
        name: &'static str,
        k: impl FnOnce(&mut App, Result<i64, String>) + 'static,
    ) {
        let t = tab.to_string();
        self.cdp(tab, "Page.getFrameTree", json!({}), move |app, r| {
            let id = match r {
                Ok(v) => v["frameTree"]["frame"]["id"].clone(),
                Err(e) => return k(app, Err(e)),
            };
            let p = json!({"frameId": id, "worldName": name});
            app.cdp(&t, "Page.createIsolatedWorld", p, move |app, r| {
                let ctx =
                    r.and_then(|v| v["executionContextId"].as_i64().ok_or("no answer".into()));
                k(app, ctx)
            });
        });
    }

    /// Start or stop. `Err` = why not.
    pub(super) fn moment_record(
        &mut self,
        tab: &str,
        on: bool,
        by: Option<String>,
    ) -> Result<(), String> {
        if !on {
            self.moment_end(tab);
            return Ok(());
        }
        if self.moments.on(tab) {
            return Ok(());
        }
        if self.is_private_tab(tab) || self.is_secret(tab) {
            return Err("private tabs and the Secret profile are never recorded".into());
        }
        if self.b.tab_locked(tab) || self.views.get(tab).is_none() {
            return Err("open the tab first".into());
        }
        let net = self.moment_net(tab);
        self.moments.0.insert(
            tab.into(),
            Rec {
                by,
                round: 0,
                events: VecDeque::new(),
                frames: VecDeque::new(),
                last: Instant::now() - EVERY,
                cast: 0,
                old_cast: 0,
                from: 0,
                net,
            },
        );
        for m in ["Runtime.enable", "Log.enable", "Page.enable"] {
            self.cdp0(tab, m, json!({}));
        }
        self.moment_cast(tab);
        self.moment_arm(tab);
        tracing::info!("recording on tab={tab}");
        Ok(())
    }

    /// Go on recording, without what was there.
    pub(super) fn moment_forget(&mut self, tab: &str) {
        if let Some(r) = self.moments.0.get_mut(tab) {
            r.events.clear();
            r.frames.clear();
            // Pictures of before can still be on their way: they are known by their number and their time.
            (r.old_cast, r.from) = (r.cast, now_ms());
            if self.views.get(tab).is_some() {
                self.cdp0(tab, "Page.stopScreencast", json!({}));
                self.moment_cast(tab);
            }
        }
    }

    /// Its switch is off: end what the user (or what agents) had recorded.
    pub(super) fn moments_end(&mut self, agents: bool) {
        self.moments_end_if(|r| r.by.is_some() == agents);
    }

    pub(super) fn moments_end_if(&mut self, f: impl Fn(&Rec) -> bool) {
        let l = self.moments.0.iter().filter(|(_, r)| f(r));
        let l: Vec<String> = l.map(|(t, _)| t.clone()).collect();
        l.iter().for_each(|t| self.moment_end(t));
    }

    pub(super) fn moment_end(&mut self, tab: &str) {
        let Some(r) = self.moments.0.remove(tab) else {
            return;
        };
        tracing::info!("recording off tab={tab}");
        if self.views.get(tab).is_none() {
            return;
        }
        self.cdp0(tab, "Page.stopScreencast", json!({}));
        if r.net {
            self.net_capture(tab, false);
        }
        // Recording switched these on. Agents and a capture still need them; else nobody reads what they say.
        let agents = self.b.settings.effective().agent_control;
        let capture = self.net.tabs.get(tab).is_some_and(|t| t.capture);
        if !agents && !capture {
            for m in ["Runtime.disable", "Log.disable", "Page.disable"] {
                self.cdp0(tab, m, json!({}));
            }
            if let Some(t) = self.net.tabs.get_mut(tab) {
                t.release_console();
            }
        }
        let t = tab.to_string();
        self.world(tab, WORLD, move |app, r| {
            if let Ok(ctx) = r {
                let p = json!({"contextId": ctx, "expression": format!("({PAGE_JS})('stop')")});
                app.cdp(&t, "Runtime.evaluate", p, |_, _| {});
            }
        });
    }

    /// Record its requests too. True = they were not recorded before.
    fn moment_net(&mut self, tab: &str) -> bool {
        let was = self.net.tabs.get(tab).is_some_and(|t| t.capture);
        if !was && self.b.settings.effective().network_console_panels {
            self.net_capture(tab, true);
            return true;
        }
        false
    }

    fn moment_cast(&mut self, tab: &str) {
        let p = json!({"format": "jpeg", "quality": 45, "maxWidth": 640, "maxHeight": 480, "everyNthFrame": 1});
        self.cdp0(tab, "Page.startScreencast", p);
    }

    /// `Page.screencastFrame`. The next one comes only after this one was acknowledged, so waiting is what makes it slow.
    pub(super) fn moment_frame(&mut self, tab: &str, v: &mut Value) {
        let shy = self.login_shields(tab);
        let Some(r) = self.moments.0.get_mut(tab) else {
            return;
        };
        let now = now_ms();
        let cast = v["sessionId"].as_i64().unwrap_or(0);
        r.cast = r.cast.max(cast);
        let taken = v["metadata"]["timestamp"].as_f64();
        let taken = taken.map_or(now, |t| (t * 1000.0) as i64);
        // Not longer than a picture is kept: the clock of the computer can be set back.
        let late = taken < r.from && r.from - taken < SPAN;
        let old = r.old_cast > 0 && cast <= r.old_cast || late;
        if let (Value::String(s), false) = (v["data"].take(), shy || old) {
            while r.frames.len() >= MAX_FRAMES || r.frames.front().is_some_and(|f| f.0 < now - SPAN)
            {
                r.frames.pop_front();
            }
            // They come in twos and threes: the last one shows where it ended.
            if r.frames.back().is_some_and(|f| now - f.0 < 400) {
                r.frames.pop_back();
            }
            r.frames.push_back((now, s));
        }
        r.last = Instant::now();
        let (px, t, n) = (self.proxy.clone(), tab.to_string(), cast);
        std::thread::spawn(move || {
            std::thread::sleep(EVERY);
            let _ = px.send_event(Ev::CastNext(t, n));
        });
    }

    pub(super) fn moment_next(&mut self, tab: &str, n: i64) {
        if self.moments.on(tab) {
            self.cdp0(tab, "Page.screencastFrameAck", json!({"sessionId": n}));
        }
    }

    /// Listen in the document that is there now.
    pub(super) fn moment_arm(&mut self, tab: &str) {
        self.moments.1 += 1;
        let round = self.moments.1;
        let Some(r) = self.moments.0.get_mut(tab) else {
            return;
        };
        r.round = round;
        let t = tab.to_string();
        self.world(tab, WORLD, move |app, r| {
            if let Ok(ctx) = r {
                app.moment_listen(t, ctx, round);
            }
        });
    }

    fn moment_listen(&mut self, tab: String, ctx: i64, round: u64) {
        let p = json!({"contextId": ctx, "awaitPromise": true, "returnByValue": true,
                       "expression": format!("({PAGE_JS})('next')")});
        let t = tab.clone();
        self.cdp(&tab, "Runtime.evaluate", p, move |app, r| {
            let Some(l) = r.ok().and_then(|v| platform::cdp_result(&v).ok()) else {
                return; // the document is gone; the next one arms again
            };
            // Nothing is kept while the page holds a password that Flux filled in.
            let shy = app.login_shields(&t);
            for e in l.as_array().into_iter().flatten().filter(|_| !shy) {
                let kind = e["kind"]
                    .as_str()
                    .filter(|k| ["click", "typed", "sent", "key"].contains(k));
                if let Some(k) = kind {
                    app.moments
                        .push(&t, k, e["text"].as_str().unwrap_or("").into());
                }
            }
            if app.moments.0.get(&t).is_some_and(|r| r.round == round) {
                app.moment_listen(t, ctx, round);
            }
        });
    }

    /// The tab went somewhere, or finished loading.
    pub(super) fn moment_load(&mut self, tab: &str, started: bool, url: &str) {
        if self.moments.on(tab) && !self.is_secret(tab) {
            let kind = if started { "load" } else { "loaded" };
            self.moments.push(tab, kind, bare(url).into());
        }
    }

    /// Tabs that were closed, and recordings of agents that are gone. A tab that was put to sleep is recorded again
    /// when its page is back.
    pub(super) fn moments_sweep(&mut self) {
        if self.moments.0.is_empty() {
            return;
        }
        let b = &self.b;
        self.moments.0.retain(|t, _| b.tab(t).is_some());
        let here = self.guard_agents();
        self.moments_end_if(|r| r.by.as_ref().is_some_and(|a| !here.contains(a)));
    }

    pub(super) fn moment_view_made(&mut self, tab: &str) {
        if let Some(r) = self.moments.0.get_mut(tab) {
            (r.cast, r.old_cast) = (0, 0); // a new view counts from the beginning
            self.cdp0(tab, "Page.enable", json!({}));
            self.moment_cast(tab);
        }
    }

    /// Everything of the last `span` ms, in order.
    /// `agent`: of requests to sites agents may not use, only the host.
    fn moment_events(&self, tab: &str, span: i64, agent: bool) -> Vec<Value> {
        let from = now_ms() - span;
        let mut l: Vec<(i64, Value)> = vec![];
        let mut add = |at: i64, kind: &str, text: &str| {
            if at >= from {
                l.push((at, json!({"at": at, "kind": kind, "text": text})));
            }
        };
        if let Some(r) = self.moments.0.get(tab) {
            for e in &r.events {
                // Also the stops of a redirect, where the tab never was.
                let went = ["load", "loaded"].contains(&&*e.kind);
                match agent && went && !self.guard_sees_request(&e.text) {
                    true => add(e.at, &e.kind, super::guard::name_of(&e.text)),
                    false => add(e.at, &e.kind, &e.text),
                }
            }
        }
        if let Some(n) = self.net.tabs.get(tab) {
            for m in &n.console {
                let kind = match m.level.as_str() {
                    k @ ("error" | "warning" | "warn") => k.trim_end_matches("ing"),
                    _ => "log",
                };
                add(m.ts, kind, &m.text.chars().take(500).collect::<String>());
            }
            for r in n.list(&Filter::default(), 200) {
                let e = &r.e;
                let bad = e.status.is_none_or(|s| s >= 400) && e.total_ms.is_some();
                // Pictures and fonts that arrived are noise.
                let dull =
                    ["Image", "Font", "Stylesheet", "Media", "Script"].contains(&e.rtype.as_str());
                if dull && !bad {
                    continue;
                }
                let status = e.status.map_or("no answer".into(), |s| s.to_string());
                let ms = e
                    .total_ms
                    .map_or("still running".into(), |t| format!("{t:.0} ms"));
                let to = match agent && !self.guard_sees_request(&e.url) {
                    true => super::guard::name_of(&e.url),
                    false => bare(&e.url),
                };
                add(
                    e.start_ms as i64,
                    if bad { "failed" } else { "request" },
                    &format!("{} {to} → {status}, {ms}", e.method),
                );
            }
        }
        l.sort_by_key(|e| e.0);
        l.into_iter().map(|e| e.1).collect()
    }

    /// `since`: only pictures newer than this.
    fn moment_json(&self, tab: &str, span: i64, pictures: bool, since: i64, agent: bool) -> Value {
        let from = (now_ms() - span).max(since + 1);
        let r = self.moments.0.get(tab);
        let mut frames: Vec<Value> = vec![];
        if let Some(r) = r.filter(|_| pictures) {
            frames = r
                .frames
                .iter()
                .filter(|f| f.0 >= from)
                .map(|f| json!({"at": f.0, "jpeg": f.1}))
                .collect();
        }
        json!({"on": r.is_some(), "now": now_ms(), "events": self.moment_events(tab, span, agent), "frames": frames})
    }

    /// For a wish: what came just before it. Null when the tab is not recorded.
    pub(super) fn moment_text(&self, tab: &str) -> Value {
        match self.moments.on(tab) && !self.guard_foreign(tab) {
            true => json!(self.moment_events(tab, SPAN, true)),
            false => Value::Null,
        }
    }

    /// To the developer dock.
    pub(super) fn moment_send(&self, tab: &str, since: i64) {
        let mut v = self.moment_json(tab, SPAN, true, since.max(0), false);
        (v["type"], v["tab_id"]) = (json!("moment"), json!(tab));
        self.send_json(&v);
    }

    /// `moment` of an agent. A few pictures are enough: the last ones, evenly spread.
    pub(super) fn moment_tool(
        &mut self,
        tab: &str,
        seconds: Option<u32>,
        pictures: bool,
        tx: Reply,
    ) {
        let span = seconds.map_or(SPAN, |s| (s.clamp(1, 30) as i64) * 1000);
        let mut v = self.moment_json(tab, span, pictures, 0, true);
        if let Some(f) = v["frames"].as_array_mut().filter(|f| f.len() > 6) {
            let step = (f.len() - 1) as f64 / 5.0;
            let pick: Vec<Value> = (0..6)
                .map(|i| f[(i as f64 * step).round() as usize].take())
                .collect();
            *f = pick;
        }
        v["ok"] = json!(true);
        reply(&tx, v);
    }
}
