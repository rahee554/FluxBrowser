//! Point and ask (docs/MCP.md, OD-033): the user points at a part of a page and writes a wish, and an agent reads and
//! answers it. The wish is written in Flux, never in the page. Everything is in memory only.
use super::guard::Who;
use super::netcmd::{reply, Reply};
use super::*;
use serde_json::{json, Value};

const PICK_JS: &str = include_str!("pick_page.js");
const WORLD: &str = "flux-pick";
const KEEP: usize = 50;
const MAX_NOTE: usize = 4000;

/// Where the element comes from in the source, if the page was built for development. Runs in the page, which can
/// answer what it likes: it is shown as what the page says.
const SOURCE_JS: &str = r#"function() {
  const cut = (f, l) => String(f).replace(/^.*?\/\/[^/]+\//, "/").replace(/\?.*?(?=:|$)/, "") + (l ? ":" + l : "");
  for (let e = this, n = 0; e && n < 30; e = e.parentElement, n++) {
    const a = e.getAttribute?.("data-v-inspector") || e.getAttribute?.("data-source") || e.getAttribute?.("data-inspector-relative-path");
    if (a) return cut(a);
    if (e.dataset?.astroSourceFile) return cut(e.dataset.astroSourceFile, e.dataset.astroSourceLoc);
    const s = e.__svelte_meta?.loc;
    if (s?.file) return cut(s.file, s.line);
    const v = e.__vueParentComponent?.type?.__file;
    if (v) return cut(v);
    const k = Object.keys(e).find((k) => k.startsWith("__reactFiber$"));
    for (let f = k && e[k], m = 0; f && m < 20; f = f.return, m++) {
      const name = typeof f.type === "function" ? f.type.displayName || f.type.name : "";
      if (f._debugSource?.fileName) return cut(f._debugSource.fileName, f._debugSource.lineNumber);
      const line = String(f._debugStack?.stack ?? "").split("\n").find((l) => /https?:\/\//.test(l) && !/node_modules|\/@|react/i.test(l));
      const at = line?.match(/(https?:\/\/[^\s)]+?):(\d+):\d+/);
      if (at) return cut(at[1], at[2]) + (name ? " (" + name + ")" : "");
    }
  }
  return "";
}"#;

#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize)]
#[serde(rename_all = "snake_case")]
enum Stage {
    Waiting,
    Taken,
    Done,
}

struct Ask {
    id: u64,
    tab: String,
    url: String,
    title: String,
    note: String,
    /// The answer of the pick script.
    info: Value,
    source: String,
    /// JPEG, base64.
    picture: Option<String>,
    /// What happened in the tab just before, if it was recorded.
    before: Value,
    stage: Stage,
    by: String,
    reply: String,
    at: i64,
}

impl Ask {
    fn view(&self) -> Value {
        json!({"id": self.id, "tab_id": self.tab, "url": self.url, "title": self.title, "note": self.note,
               "what": self.info["what"], "source": self.source, "state": self.stage, "by": self.by,
               "reply": self.reply, "at": self.at})
    }

    fn full(&self) -> Value {
        let mut v = self.view();
        for k in ["selector", "html", "text", "styles", "rect", "view"] {
            v[k] = self.info[k].clone();
        }
        v["picture"] = json!(self.picture);
        v["before"] = self.before.clone();
        v
    }
}

#[derive(Default)]
pub struct Asks {
    list: VecDeque<Ask>,
    next: u64,
    /// The tab the user is pointing in, and the round: an answer of an earlier one no longer counts.
    picking: Option<(String, u64)>,
    round: u64,
    /// Chosen, but without a wish yet.
    picked: Option<Ask>,
}

fn text<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("")
}

impl App {
    pub(super) fn ask_pick(&mut self, id: String) {
        self.ask_pick_end();
        let web = self
            .b
            .tab(&id)
            .is_some_and(|t| t.url.starts_with("http") || t.url.starts_with("file:"));
        if !web || self.b.tab_locked(&id) || self.views.get(&id).is_none() {
            return self.toast("error", "Open a page first");
        }
        if self.is_secret(&id) {
            return self.toast(
                "error",
                "Agents never see this profile, so there is nobody to ask",
            );
        }
        self.asks.round += 1;
        let round = self.asks.round;
        self.asks.picking = Some((id.clone(), round));
        if let Some(v) = self.views.get(&id) {
            let _ = v.focus();
        }
        let tab = id.clone();
        self.world(&tab, WORLD, move |app, r| {
            let r = r.map(|ctx| {
                let p = json!({"contextId": ctx, "expression": PICK_JS, "awaitPromise": true, "returnByValue": true});
                let t = id.clone();
                app.cdp(&id, "Runtime.evaluate", p, move |app, r| {
                    let v = r.and_then(|v| platform::cdp_result(&v)).unwrap_or_default();
                    app.ask_picked(&t, round, ctx, v)
                });
            });
            if r.is_err() {
                app.toast("error", "This page cannot be pointed at");
            }
        });
    }

    /// Stop pointing. The script answers `null`.
    pub(super) fn ask_pick_end(&mut self) {
        self.asks.picked = None;
        // What is still on its way no longer counts.
        self.asks.round += 1;
        let Some((id, _)) = self.asks.picking.take() else {
            return;
        };
        let tab = id.clone();
        self.world(&id, WORLD, move |app, r| {
            if let Ok(ctx) = r {
                let p = json!({"contextId": ctx, "expression": "globalThis.__fluxPick?.(null)"});
                app.cdp(&tab, "Runtime.evaluate", p, |_, _| {});
            }
        });
    }

    /// Page tools are off: stop pointing and let go of the wishes and their pictures.
    pub(super) fn ask_end(&mut self) {
        self.ask_pick_end();
        if !self.asks.list.is_empty() {
            self.asks.list = Default::default();
            self.asks_send();
        }
    }

    /// The wishes about these tabs go, and pointing in one of them ends.
    pub(super) fn ask_forget_tabs(&mut self, ids: &[String]) {
        let here = |t: &String| ids.contains(t);
        if self.asks.picking.as_ref().is_some_and(|p| here(&p.0))
            || self.asks.picked.as_ref().is_some_and(|a| here(&a.tab))
        {
            self.ask_pick_end();
        }
        let n = self.asks.list.len();
        self.asks.list.retain(|a| !here(&a.tab));
        if n != self.asks.list.len() {
            self.asks.list.shrink_to_fit();
            self.asks_send();
        }
    }

    fn ask_picked(&mut self, tab: &str, round: u64, ctx: i64, info: Value) {
        if self.asks.picking.as_ref().is_none_or(|p| p.1 != round) {
            return;
        }
        self.asks.picking = None;
        let gone = json!({"type": "ask_picked", "tab_id": tab, "picked": null});
        if !info["rect"].is_object() || self.b.tab(tab).is_none() {
            return self.send_json(&gone);
        }
        let r = |k: &str| info["rect"][k].as_f64().unwrap_or(0.0);
        // The element and a little of what is around it.
        let (x, y) = ((r("x") - 24.0).max(0.0), (r("y") - 24.0).max(0.0));
        let (w, h) = (
            (r("w") + 48.0).clamp(1.0, 1600.0),
            (r("h") + 48.0).clamp(1.0, 1200.0),
        );
        let p = json!({"format": "jpeg", "quality": 80, "optimizeForSpeed": true, "captureBeyondViewport": true,
                       "clip": {"x": x, "y": y, "width": w, "height": h, "scale": (1000.0 / w).min(1.0)}});
        let t = tab.to_string();
        // Password fields show dots, but a page with a saved password in it stays out of pictures altogether.
        let shy = self.login_shields(tab);
        let next = move |app: &mut App, r: Result<Value, String>| {
            let picture = r
                .ok()
                .and_then(|v| v["data"].as_str().map(String::from))
                .filter(|_| !shy);
            app.ask_source(&t, (ctx, round), info, picture)
        };
        self.cdp(tab, "Page.captureScreenshot", p, next);
    }

    /// Look for the file the element comes from, then show the user what they chose.
    fn ask_source(
        &mut self,
        tab: &str,
        (ctx, round): (i64, u64),
        info: Value,
        picture: Option<String>,
    ) {
        let t = tab.to_string();
        let done = move |app: &mut App, source: String| {
            if app.asks.round != round {
                return;
            }
            let v = json!({"what": info["what"], "source": source, "selector": info["selector"], "picture": picture});
            app.asks.picked = Some(Ask {
                id: 0,
                url: text(&info, "url").chars().take(2000).collect(),
                title: text(&info, "title").chars().take(200).collect(),
                tab: t.clone(),
                note: String::new(),
                info,
                source,
                picture,
                before: Value::Null,
                stage: Stage::Waiting,
                by: String::new(),
                reply: String::new(),
                at: 0,
            });
            let _ = app.chrome.focus();
            app.send_json(&json!({"type": "ask_picked", "tab_id": t, "picked": v}));
        };
        let p = json!({"contextId": ctx, "expression": "globalThis.__fluxPicked", "objectGroup": "flux-pick"});
        let t = tab.to_string();
        self.cdp(tab, "Runtime.evaluate", p, move |app, r| {
            let Some(o) = r.ok().and_then(|v| v["result"]["objectId"].as_str().map(String::from)) else {
                return done(app, String::new());
            };
            let t2 = t.clone();
            // The same element as the page's own scripts see it.
            app.cdp(&t, "DOM.describeNode", json!({"objectId": o}), move |app, r| {
                let n = r.map(|v| v["node"]["backendNodeId"].clone()).unwrap_or_default();
                let t3 = t2.clone();
                let p = json!({"backendNodeId": n, "objectGroup": "flux-pick"});
                app.cdp(&t2, "DOM.resolveNode", p, move |app, r| {
                    let Some(o) = r.ok().and_then(|v| v["object"]["objectId"].as_str().map(String::from)) else {
                        return done(app, String::new());
                    };
                    let p = json!({"objectId": o, "functionDeclaration": SOURCE_JS, "returnByValue": true});
                    let t4 = t3.clone();
                    app.cdp(&t3, "Runtime.callFunctionOn", p, move |app, r| {
                        app.cdp0(&t4, "Runtime.releaseObjectGroup", json!({"objectGroup": "flux-pick"}));
                        let s = r.and_then(|v| platform::cdp_result(&v)).unwrap_or_default();
                        let s = s.as_str().unwrap_or("").chars().filter(|c| !c.is_control());
                        done(app, s.take(300).collect())
                    });
                });
            });
        });
    }

    pub(super) fn ask_send(&mut self, note: String) {
        let note: String = note.trim().chars().take(MAX_NOTE).collect();
        let Some(mut a) = self.asks.picked.take().filter(|_| !note.is_empty()) else {
            return;
        };
        self.asks.next += 1;
        a.id = self.asks.next;
        a.at = now_ms();
        a.note = note;
        a.before = self.moment_text(&a.tab);
        if self.asks.list.len() >= KEEP {
            self.asks.list.pop_front();
        }
        self.asks.list.push_back(a);
        self.asks_send();
    }

    /// What was recorded before a wish: not for agents any more.
    pub(super) fn ask_drop_before(&mut self, tab: Option<&str>) {
        let l = self.asks.list.iter_mut();
        l.filter(|a| tab.is_none_or(|t| a.tab == t))
            .for_each(|a| a.before = Value::Null);
    }

    pub(super) fn ask_delete(&mut self, ask: u64) {
        self.asks.list.retain(|a| a.id != ask);
        self.asks_send();
    }

    pub(super) fn asks_send(&self) {
        let items: Vec<Value> = self.asks.list.iter().rev().map(Ask::view).collect();
        self.send_json(&json!({"type": "asks", "items": items}));
    }

    /// `user_requests` of an agent.
    pub(super) fn ask_tool(
        &mut self,
        who: &Who,
        action: &str,
        ask: Option<u64>,
        answer: Option<String>,
        tx: Reply,
    ) {
        let no = |e: &str| json!({"ok": false, "error": e});
        // Only wishes about pages this agent may use at all.
        let may = |app: &App, a: &Ask| match app.b.tab(&a.tab) {
            Some(t) => !app.is_secret(&a.tab) && app.guard_sees(t, &a.url),
            None => app.guard_sees_url(&a.url),
        };
        if action == "list" {
            let l: Vec<Value> = self
                .asks
                .list
                .iter()
                .filter(|a| a.stage != Stage::Done && may(self, a))
                .map(Ask::view)
                .collect();
            return reply(&tx, json!({"ok": true, "items": l}));
        }
        let Some(i) = self
            .asks
            .list
            .iter()
            .position(|a| Some(a.id) == ask && may(self, a))
        else {
            return reply(&tx, no("no such request. Use action \"list\""));
        };
        let a = &mut self.asks.list[i];
        let v = match action {
            "take" if a.stage == Stage::Taken && a.by != who.name => {
                return reply(&tx, no(&format!("{} is already at it", a.by)));
            }
            "take" => {
                if a.stage == Stage::Waiting {
                    a.stage = Stage::Taken;
                    a.by = who.name.clone();
                }
                json!({"ok": true, "request": a.full()})
            }
            "done" => {
                a.stage = Stage::Done;
                a.by = who.name.clone();
                a.reply = answer
                    .unwrap_or_default()
                    .trim()
                    .chars()
                    .take(MAX_NOTE)
                    .collect();
                a.picture = None;
                json!({"ok": true})
            }
            _ => return reply(&tx, no("action is list, take or done")),
        };
        reply(&tx, v);
        self.asks_send();
    }
}
