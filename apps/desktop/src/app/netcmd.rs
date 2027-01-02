//! Network tools wiring (docs/NETWORK.md): CDP plumbing, IPC commands and automation handlers.
//! Everything here runs on the UI thread; CDP completions come back as `Ev::CdpDone` and events as
//! `Ev::Cdp`. Bodies and cookie values are never logged.
use super::sessionio::UaScope;
use super::*;
use crate::automation::Net;
use crate::cookie::Cookie;
use crate::net::Filter;
use crate::net::{self, Action, Conds, NetRule, TabNet};
use serde_json::{json, Value};
use std::collections::{HashSet, VecDeque};

pub type Reply = std::sync::mpsc::Sender<String>;

#[derive(Default)]
pub struct NetState {
    /// Tabs told to load something over the automation API (agentcmd.rs), and whether that has begun.
    pub(super) asked: HashMap<String, (Instant, bool)>,
    pub tabs: HashMap<String, TabNet>,
    pub rules: Vec<NetRule>,
    pub conds: HashMap<String, Conds>,
    fetch_on: HashSet<String>,
    pub due: Option<Instant>,
    /// Views still applying CDP setup at about:blank (one entry per view generation).
    boot: HashMap<String, Boot>,
    next_gen: u64,
    /// `eval` requests that arrived while their tab was booting; replayed once its URL is loading.
    parked: Vec<(String, crate::automation::Req)>,
    /// Tabs whose open page got a user agent by override (`ua_step`).
    ua_live: HashSet<String>,
    pub icpt: super::intercept::Intercepts,
    /// Tabs agents work in (agentcmd.rs).
    pub agent: super::agentcmd::Agents,
}

/// Boot state of one view. `epoch` ties chain callbacks to the view they were started for, so a
/// destroyed/recreated view never gets driven by a stale chain.
struct Boot {
    epoch: u64,
    /// URL to load once setup is done (None: the tab itself is about:blank).
    url: Option<String>,
    deadline: Instant,
}

/// A hung CDP call must not keep a tab at about:blank forever.
const BOOT_DEADLINE: Duration = Duration::from_secs(10);

impl NetState {
    /// Has the load an agent asked for begun? True once: what it does next can start another one.
    pub(super) fn asked_began(&mut self, tab: &str) -> bool {
        let began = matches!(self.asked.get(tab), Some((_, true)));
        if began {
            self.asked.remove(tab);
        }
        began
    }

    pub fn booting(&self, tab: &str) -> bool {
        self.boot.get(tab).is_some_and(|b| b.url.is_some())
    }

    fn alive(&self, tab: &str, epoch: u64) -> bool {
        self.boot.get(tab).is_some_and(|b| b.epoch == epoch)
    }

    pub fn boot_due(&self) -> Option<Instant> {
        self.boot.values().map(|b| b.deadline).min()
    }

    pub fn park(&mut self, tab: String, r: crate::automation::Req) {
        self.parked.push((tab, r));
    }

    /// A navigation requested while the view boots just replaces the pending target.
    pub fn retarget(&mut self, tab: &str, url: &str) -> bool {
        self.boot
            .get_mut(tab)
            .and_then(|b| b.url.as_mut())
            .map(|u| *u = url.to_string())
            .is_some()
    }
}

fn forget_body(event: &mut Value) {
    if let Some(r) = event["request"].as_object_mut() {
        r.remove("postData");
        r.remove("postDataEntries");
    }
}

pub(super) fn reply(tx: &Reply, v: Value) {
    let _ = tx.send(v.to_string());
}

fn cookies_json(v: &Value) -> Value {
    json!(v["cookies"]
        .as_array()
        .map(|a| a.iter().map(Cookie::from_cdp).collect::<Vec<_>>())
        .unwrap_or_default())
}

/// CDP methods the automation `cdp` command may call (page control only).
fn cdp_allowed(m: &str) -> bool {
    ["DOM.", "Accessibility.", "Input."]
        .iter()
        .any(|p| m.starts_with(p))
        || matches!(
            m,
            // User agent and screen size have their own commands, each with its own switch.
            "Emulation.setEmulatedMedia"
                | "Emulation.setTimezoneOverride"
                | "Emulation.setLocaleOverride"
                | "Emulation.setGeolocationOverride"
                | "Emulation.clearGeolocationOverride"
                | "Overlay.enable"
                | "Overlay.highlightNode"
                | "Overlay.hideHighlight"
                | "Runtime.evaluate"
                | "Runtime.callFunctionOn"
                | "Runtime.getProperties"
                | "Runtime.releaseObjectGroup"
                | "Runtime.terminateExecution"
                | "Page.getLayoutMetrics"
                | "Page.captureScreenshot"
                | "Page.getFrameTree"
                | "Page.printToPDF"
        )
}

impl App {
    pub(super) fn send_json(&self, v: &Value) {
        let _ = self
            .chrome
            .evaluate_script(&format!("window.__flux&&window.__flux.receive({v})"));
    }

    pub(super) fn cdp0(&mut self, tab: &str, method: &str, params: Value) {
        let m = method.to_string();
        self.cdp(tab, method, params, move |_, r| {
            // Fixed message: the CDP error payload can carry page data.
            if r.is_err() {
                tracing::debug!("cdp {m} failed");
            }
        });
    }

    // ---------- per-tab setup ----------

    /// Run CDP calls one after another (each awaited, errors only logged); then finish the boot.
    /// Bails as soon as the view this chain was started for is gone or replaced.
    fn cdp_chain(&mut self, tab: String, epoch: u64, mut steps: VecDeque<(String, Value)>) {
        if !self.net.alive(&tab, epoch) {
            return;
        }
        let Some((m, p)) = steps.pop_front() else {
            return self.boot_finish(&tab, epoch);
        };
        let t = tab.clone();
        self.cdp(&tab, &m.clone(), p, move |app, r| {
            if r.is_err() {
                tracing::debug!("cdp {m} failed");
            }
            app.cdp_chain(t, epoch, steps);
        });
    }

    /// Setup done (or deadline hit): load the real URL and release parked evals.
    fn boot_finish(&mut self, tab: &str, epoch: u64) {
        if !self.net.alive(tab, epoch) {
            return;
        }
        match self.net.boot.remove(tab).and_then(|b| b.url) {
            Some(u) => {
                if let Some(v) = self.views.get(tab) {
                    let _ = v.load_url(&u);
                }
                let asked = (Instant::now(), false);
                self.net.asked.insert(tab.into(), asked);
            }
            // about:blank tab: no page load will follow, so it must not stay Loading.
            None => self.b.set_loading(tab, false),
        }
        self.release_parked();
    }

    /// Force-finish boots that exceeded their deadline.
    pub(super) fn boot_expire(&mut self) {
        let now = Instant::now();
        let late: Vec<_> = self
            .net
            .boot
            .iter()
            .filter(|(_, b)| b.deadline <= now)
            .map(|(t, b)| (t.clone(), b.epoch))
            .collect();
        for (t, g) in late {
            tracing::warn!("tab {t}: CDP setup timed out, loading anyway");
            self.boot_finish(&t, g);
        }
    }

    /// Replay parked evals whose tab finished booting; fail those whose view is gone.
    fn release_parked(&mut self) {
        for (t, r) in std::mem::take(&mut self.net.parked) {
            if self.views.get(&t).is_none() {
                let _ =
                    r.tx.send(json!({"ok": false, "error": "tab closed or suspended"}).to_string());
            } else if self.net.booting(&t) {
                self.net.parked.push((t, r));
            } else {
                self.auto(r);
            }
        }
    }

    /// New page views (created at about:blank): console, capture, conditions, UA and rules are applied and
    /// AWAITED, only then the real URL loads, so even the very first request obeys them.
    pub(super) fn net_views_created(&mut self, created: Vec<(String, String)>) {
        for (id, url) in created {
            self.net.fetch_on.remove(&id);
            self.net.agent.forget(&id);
            super::guard::view_made(&id);
            self.moment_view_made(&id);
            // The page of a controlled tab was made anew: closed to the user like the one before.
            if self.agent_marks.get(&id).is_some_and(|s| s == "working") {
                self.views.lock(&id, true);
            }
            let mut steps: VecDeque<(String, Value)> = VecDeque::new();
            // Page consoles are recorded for agents only; people have WebView2's own DevTools (OD-017).
            if self.b.settings.effective().agent_control {
                steps.extend(
                    [("Runtime.enable", json!({})), ("Log.enable", json!({}))]
                        .into_iter()
                        .map(|(m, p)| (m.to_string(), p)),
                );
            }
            steps.extend(self.net_steps(&id, true));
            if steps.is_empty() {
                // Public path (Developer Mode off, no global UA): nothing to apply, load straight away.
                if url != crate::browser::BLANK
                    && let Some(v) = self.views.get(&id)
                {
                    let _ = v.load_url(&url);
                }
                continue;
            }
            self.net.next_gen += 1;
            let epoch = self.net.next_gen;
            self.net.boot.insert(
                id.clone(),
                Boot {
                    epoch,
                    url: (url != crate::browser::BLANK).then_some(url),
                    deadline: Instant::now() + BOOT_DEADLINE,
                },
            );
            self.cdp_chain(id, epoch, steps);
        }
    }

    /// The session's UA, proxy or DNS server changed: UA is re-sent to its live tabs; a new proxy needs a new
    /// WebView2 environment, so the session's views are dropped and recreated (tab metadata kept).
    /// This session and the ones made from it for a DNS server, as they are now.
    pub(super) fn with_dns_sessions(&self, sid: &str) -> Vec<crate::model::Session> {
        let of = |s: &&crate::model::Session| s.id == sid || s.home.as_deref() == Some(sid);
        self.b.sessions.iter().filter(of).cloned().collect()
    }

    pub(super) fn sessions_net_changed(&mut self, old: Vec<crate::model::Session>) {
        for s in old {
            let id = s.id.clone();
            self.session_net_changed(&id, Some(s));
        }
    }

    /// Run `expr` in a world of its own in the page of `tab`: the page can neither see nor change what is done
    /// there. `only` = the origins the page may have; another page gets nothing.
    pub(super) fn eval_apart(
        &mut self,
        tab: &str,
        expr: String,
        only: Option<Vec<String>>,
        done: impl FnOnce(&mut App, Result<Value, String>) + 'static,
    ) {
        let t = tab.to_string();
        self.cdp(tab, "Page.getFrameTree", json!({}), move |app, r| {
            let f = r.unwrap_or_default();
            let f = &f["frameTree"]["frame"];
            let at = f["url"].as_str().and_then(crate::permissions::origin_of);
            if only.is_some_and(|o| at.is_none_or(|a| !o.contains(&a))) {
                return done(app, Err("the tab shows another site now: open the site of this request first".into()));
            }
            let p = json!({"frameId": f["id"], "worldName": "flux-resend"});
            let t2 = t.clone();
            app.cdp(&t, "Page.createIsolatedWorld", p, move |app, r| {
                let Some(ctx) = r.ok().and_then(|v| v["executionContextId"].as_i64()) else {
                    return done(app, Err("the page is not ready".into()));
                };
                let p = json!({"contextId": ctx, "expression": expr, "awaitPromise": true, "returnByValue": true});
                app.cdp(&t2, "Runtime.evaluate", p, move |app, r| {
                    done(app, r.map_err(|e| e.to_string()))
                });
            });
        });
    }

    pub(super) fn session_net_changed(&mut self, sid: &str, old: Option<crate::model::Session>) {
        let (Some(old), Some(s)) = (old, self.b.session(sid)) else {
            return;
        };
        let (ua, profile) = (old.user_agent.clone(), old.profile.clone());
        let (was, new) = (Env::saved(&old), Env::saved(s));
        if was != new {
            let new_env = new.dir();
            // The old environment's copy of this profile is orphaned: queue it for sweep (locked until
            // its views are gone). Switching back to an environment cancels its pending sweep.
            let cancel = crate::webviews::env_entry(&profile, &new_env);
            self.pending_profiles.retain(|e| *e != cancel);
            self.pending_profiles
                .push(crate::webviews::env_entry(&profile, &was.dir()));
            self.save_pending();
            self.views.drop_profile(&profile);
            self.xt.synced.remove(&profile);
            if was.proxy != new.proxy {
                self.toast(
                    "info",
                    "Proxy changed: this session's tabs were reloaded in a new browser environment",
                );
            }
        } else if s.user_agent != ua {
            let tabs: Vec<String> = self
                .b
                .tabs
                .iter()
                .filter(|t| t.session_id == sid && self.views.get(&t.id).is_some())
                .map(|t| t.id.clone())
                .collect();
            for t in tabs {
                if let Some((m, p)) = self.ua_step(&t, false) {
                    self.cdp0(&t, &m, p);
                }
            }
        }
    }

    /// Effective UA: tab condition > tab emulation device > rule for the site > session > global default.
    /// The first two are overrides over CDP; the rest is set on the view when a page is opened (ua.rs).
    /// Site rules and the global default apply to everyone; the other layers need their Developer Mode toggle.
    /// An open page hears of a change at once, by an override that ends with the next page (`ua_live_end`).
    fn ua_step(&mut self, tab: &str, fresh: bool) -> Option<(String, Value)> {
        let eff = self.b.settings.effective();
        let t = self.b.tab(tab);
        let sess = t.and_then(|t| self.b.session(&t.session_id));
        let of = t.and_then(|t| self.b.owner_profile(&t.session_id));
        // The user agent of a profile is public, and when it is fixed nothing else counts (OD-028).
        let (profile, strict) = of.map_or((false, false), |s| (true, s.ua_fixed()));
        let cond = self
            .net
            .conds
            .get(tab)
            .filter(|_| eff.per_tab_ua && !strict);
        let has_cond = cond.is_some();
        let ua = cond.and_then(|c| c.user_agent.as_deref()).or(t
            .and_then(|t| t.emulation.as_ref())
            .filter(|_| eff.responsive_toolbar && !strict)
            .and_then(|e| e.user_agent.as_deref()));
        let normal = sess
            .and_then(|s| s.user_agent.clone())
            .filter(|_| eff.per_tab_ua || profile)
            .or_else(|| self.b.settings.user_agent.clone().filter(|_| !strict));
        let live = (!fresh && ua.is_none())
            .then(|| crate::ua::now(t.map_or("", |t| t.url.as_str()), normal.as_deref(), strict))
            .flatten();
        let ua = ua.map(String::from);
        crate::ua::set_tab(tab, normal, ua.is_some(), strict);
        if live.is_some() {
            self.net.ua_live.insert(tab.into());
        } else {
            self.net.ua_live.remove(tab);
        }
        let ua = ua.or(live);
        (!fresh || has_cond || ua.is_some()).then(|| {
            (
                "Emulation.setUserAgentOverride".to_string(),
                json!({"userAgent": ua.unwrap_or_default()}),
            )
        })
    }

    /// Another page starts: from now on the setting of the view counts again (ua.rs).
    pub(super) fn ua_live_end(&mut self, tab: &str) {
        if self.net.ua_live.remove(tab) {
            let none = json!({"userAgent": ""});
            self.cdp0(tab, "Emulation.setUserAgentOverride", none);
        }
    }

    fn net_apply(&mut self, tab: &str, fresh: bool) {
        for (m, p) in self.net_steps(tab, fresh) {
            self.cdp0(tab, &m, p);
        }
    }

    /// CDP calls that bring a tab's network state in line (capture, conditions, UA, rules).
    fn net_steps(&mut self, tab: &str, fresh: bool) -> Vec<(String, Value)> {
        let eff = self.b.settings.effective();
        let net_on = eff.network_console_panels;
        let capture = net_on && self.net.tabs.get(tab).is_some_and(|t| t.capture);
        let c = self.net.conds.get(tab).cloned().filter(|_| net_on);
        let need = capture || c.as_ref().is_some_and(|c| c.throttled() || c.disable_cache);
        crate::cachefree::engine(
            tab,
            need.then(|| c.as_ref().is_some_and(|c| c.disable_cache)),
        );
        let mut v: Vec<(String, Value)> = vec![];
        let mut add = |m: &str, p: Value| v.push((m.to_string(), p));
        if need {
            add("Network.enable", json!({"maxPostDataSize": 65536}));
        } else if !fresh {
            add("Network.disable", json!({}));
        }
        if let Some(c) = &c {
            add(
                "Network.setCacheDisabled",
                json!({"cacheDisabled": c.disable_cache}),
            );
            add("Network.emulateNetworkConditions", c.emulate_params());
        }
        v.extend(self.ua_step(tab, fresh));
        let emu = self
            .b
            .tab(tab)
            .and_then(|t| t.emulation.clone())
            .filter(|_| eff.responsive_toolbar);
        v.extend(net::emulation_steps(emu.as_ref(), fresh));
        v.extend(self.fetch_step(tab));
        v
    }

    /// Developer Mode (or one of its toggles) or the global UA changed: bring every live tab in line.
    /// Turning Developer Mode off also drops per-tab conditions and capture, and the console/CDP domains.
    pub(super) fn dev_settings_changed(&mut self, old: &crate::model::DeveloperSettings) {
        let eff = self.b.settings.effective();
        platform::set_devtools_allowed(eff.devtools_shortcut);
        self.views.set_devtools_all(eff.devtools_shortcut);
        // A switch that decides about proxies or DNS servers: the pages it is about move to the right environment.
        let moved: Vec<String> = self
            .b
            .sessions
            .iter()
            .filter(|s| Env::of(s, old) != Env::of(s, &eff))
            .map(|s| s.profile.clone())
            .collect();
        for p in moved {
            self.views.drop_profile(&p);
            self.xt.synced.remove(&p);
        }
        if !eff.page_tools {
            self.ask_end();
            self.moments_end(false);
            self.points_end(false);
            crate::compare::retain(|_| false);
        }
        let dev = self.b.settings.developer_mode;
        if !dev {
            self.net.conds.clear();
        }
        // Without the network panels the Network domain goes off, so no capture goes on.
        if !eff.network_console_panels {
            for t in self.net.tabs.values_mut() {
                t.capture = false;
            }
        }
        if !eff.interceptor {
            self.intercept_off_all(true);
            self.net.icpt.forget_all();
        } else if !eff.dock {
            self.intercept_off_all(false);
        }
        if !eff.agent_control {
            self.agents_leave();
            self.agents_mark();
        }
        let tabs: Vec<String> = self
            .b
            .tabs
            .iter()
            .filter(|t| self.views.get(&t.id).is_some())
            .map(|t| t.id.clone())
            .collect();
        for t in tabs {
            if eff.agent_control && !old.agent_control {
                self.cdp0(&t, "Runtime.enable", json!({}));
                self.cdp0(&t, "Log.enable", json!({}));
            } else if !eff.agent_control && old.agent_control {
                self.cdp0(&t, "Runtime.disable", json!({}));
                self.cdp0(&t, "Log.disable", json!({}));
            }
            self.net_apply(&t, false);
        }
        self.net_release();
    }

    /// Let go of what was recorded and nothing can read any more. With the network panels on, all of it stays.
    fn net_release(&mut self) {
        let eff = self.b.settings.effective();
        if eff.network_console_panels {
            return;
        }
        let moments = &self.moments;
        self.net.tabs.retain(|id, t| {
            t.release_requests();
            // Agents and a recording still read the console.
            if !eff.agent_control && !moments.on(id) {
                t.release_console();
            }
            !t.idle()
        });
        self.net.tabs.shrink_to_fit();
    }

    /// Let go of everything recorded of these tabs, which still exist (the Secret profile is locked). Save points
    /// are not looked at: none is ever made in that profile (`point_tab`).
    pub(super) fn tools_forget_tabs(&mut self, ids: &[String]) {
        for id in ids {
            self.net_forget_tab(id);
            self.net.tabs.remove(id);
        }
        self.net.tabs.shrink_to_fit();
        crate::compare::retain(|t| !ids.iter().any(|i| i == t));
        self.ask_forget_tabs(ids);
    }

    /// The global default UA changed: re-send the effective UA to every live tab.
    pub(super) fn ua_refresh_all(&mut self) {
        let tabs: Vec<String> = self
            .b
            .tabs
            .iter()
            .filter(|t| self.views.get(&t.id).is_some())
            .map(|t| t.id.clone())
            .collect();
        for t in tabs {
            if let Some((m, p)) = self.ua_step(&t, false) {
                self.cdp0(&t, &m, p);
            }
        }
    }

    fn set_emulation(&mut self, ids: Vec<String>, req: Option<net::EmuReq>) {
        for id in ids {
            let Some(cur) = self.b.tab(&id).map(|t| t.emulation.clone()) else {
                return self.toast("error", "unknown tab");
            };
            let new = match &req {
                None => None,
                Some(r) => match net::resolve_emulation(r, cur.as_ref()) {
                    Ok(e) => Some(e),
                    Err(e) => return self.toast("error", &e),
                },
            };
            self.b.set_emulation(&id, new.clone());
            if self.views.get(&id).is_some() {
                let mut steps = net::emulation_steps(new.as_ref(), false);
                steps.extend(self.ua_step(&id, false));
                for (m, p) in steps {
                    self.cdp0(&id, &m, p);
                }
            }
        }
    }

    fn set_user_agent(
        &mut self,
        scope: UaScope,
        ids: Option<Vec<String>>,
        session_id: Option<String>,
        ua: Option<String>,
    ) {
        let ua = match ua.filter(|u| !u.trim().is_empty()).map(|u| valid_ua(&u)) {
            Some(Err(e)) => return self.toast("error", &e),
            Some(Ok(u)) => Some(u),
            None => None,
        };
        match scope {
            UaScope::All => {
                self.b.settings.user_agent = ua;
                self.b.dirty = true;
                self.ua_refresh_all();
            }
            UaScope::Tabs => {
                for id in ids.unwrap_or_default() {
                    if self.b.tab(&id).is_none() {
                        return self.toast("error", "unknown tab");
                    }
                    let mut c = self.net.conds.get(&id).cloned().unwrap_or(Conds {
                        preset: "none".into(),
                        down_kbps: None,
                        up_kbps: None,
                        latency_ms: None,
                        disable_cache: false,
                        user_agent: None,
                    });
                    c.user_agent = ua.clone();
                    self.net_conditions(c, &id);
                }
            }
            UaScope::Session => {
                let Some(sid) = session_id else {
                    return self.toast("error", "session_id is required for scope 'session'");
                };
                let old = self.with_dns_sessions(&sid);
                let r = self.b.update_session(&sid, None, None, Some(ua), None);
                if r.is_ok() {
                    self.sessions_net_changed(old);
                }
                self.report(r);
            }
        }
    }

    /// Fetch interception only while some rule applies to this tab (otherwise zero overhead).
    fn fetch_step(&mut self, tab: &str) -> Option<(String, Value)> {
        let sess = self
            .b
            .tab(tab)
            .map(|t| t.session_id.clone())
            .unwrap_or_default();
        let no_rules = Vec::new();
        let rules = if self.b.settings.effective().request_rules && !self.is_secret(tab) {
            &self.net.rules
        } else {
            &no_rules
        };
        let mut pats: Vec<Value> = vec![];
        for (stage, answers) in [("Request", false), ("Response", true)] {
            pats.extend(
                net::patterns_for(rules, tab, &sess, answers)
                    .iter()
                    .map(|p| json!({"urlPattern": p, "requestStage": stage})),
            );
        }
        if self.b.settings.effective().interceptor {
            pats.extend(self.net.icpt.patterns(tab));
        }
        if pats.is_empty() {
            return self
                .net
                .fetch_on
                .remove(tab)
                .then(|| ("Fetch.disable".to_string(), json!({})));
        }
        self.net.fetch_on.insert(tab.to_string());
        Some(("Fetch.enable".to_string(), json!({"patterns": pats})))
    }

    pub(super) fn net_fetch(&mut self, tab: &str) {
        if let Some((m, p)) = self.fetch_step(tab) {
            self.cdp0(tab, &m, p);
        }
    }

    fn net_refetch_all(&mut self) {
        let ids: Vec<String> = self
            .b
            .tabs
            .iter()
            .filter(|t| self.views.get(&t.id).is_some())
            .map(|t| t.id.clone())
            .collect();
        for id in ids {
            self.net_fetch(&id);
        }
    }

    pub(super) fn net_prune(&mut self) {
        let b = &self.b;
        self.net.tabs.retain(|id, _| b.tab(id).is_some());
        self.net.asked.retain(|id, _| b.tab(id).is_some());
        self.net.conds.retain(|id, _| b.tab(id).is_some());
        self.net.icpt.retain(|id| b.tab(id).is_some());
        crate::ua::retain(|id| b.tab(id).is_some());
        crate::cachefree::retain(|id| b.tab(id).is_some());
        crate::compare::retain(|id| b.tab(id).is_some());
        // A boot whose view is gone (closed, suspended, dropped) can never finish.
        let views = &self.views;
        self.net.boot.retain(|id, _| views.get(id).is_some());
        self.net.agent.retain(|id| views.get(id).is_some());
        self.net.ua_live.retain(|id| views.get(id).is_some());
        for t in self.net.icpt.drop_dead(|id| views.get(id).is_some()) {
            self.intercept_changed(&t);
        }
        self.release_parked();
    }

    pub(super) fn net_fill_state(&self, st: &mut State) {
        let ua = self.b.settings.effective().per_tab_ua;
        for t in &mut st.tabs {
            let c = self.net.conds.get(&t.id).filter(|_| ua);
            t.user_agent = c.and_then(|c| c.user_agent.clone());
            t.net_capture = self.net.tabs.get(&t.id).is_some_and(|n| n.capture);
            t.zoom = self.zoom.get(&t.id).copied();
            t.net_held = self.net.icpt.count(&t.id);
            t.net_conditions_active = self.net.conds.get(&t.id).is_some_and(Conds::active);
            t.net_conditions = self.net.conds.get(&t.id).map(Conds::to_json);
        }
        st.net_rules = self.net.rules.clone();
    }

    // ---------- events ----------

    pub(super) fn cdp_event(&mut self, tab: String, session: String, method: String, json: String) {
        let Ok(mut v) = serde_json::from_str::<Value>(&json) else {
            return;
        };
        // A request that may carry a password just filled in or typed: its body is not kept, for the request list,
        // a HAR file, a repeat or an agent.
        if matches!(
            method.as_str(),
            "Network.requestWillBeSent" | "Fetch.requestPaused"
        ) && self.login_shields(&tab)
        {
            forget_body(&mut v);
        }
        if method == "Page.screencastFrame" {
            return self.moment_frame(&tab, &mut v);
        }
        if self.agent_event(&tab, &session, &method, &v) || !session.is_empty() {
            return;
        }
        if method == "Fetch.requestPaused" {
            return self.fetch_paused(&tab, &v);
        }
        let now = now_ms();
        let network = method.starts_with("Network.");
        // Kept only while something reads it, and no entry is made for nothing.
        let capture = self.net.tabs.get(&tab).is_some_and(|t| t.capture);
        let read = capture
            || !network && (self.b.settings.effective().agent_control || self.moments.on(&tab));
        if !read {
            return;
        }
        let tn = self.net.tabs.entry(tab).or_default();
        if network {
            tn.event(&method, &v, now);
        } else {
            tn.console_event(&method, &v, now);
        }
        if tn.capture && (tn.has_dirty() || !tn.console_out.is_empty()) && self.net.due.is_none() {
            self.net.due = Some(Instant::now() + Duration::from_millis(250));
        }
    }

    /// Send `net_batch` for tabs with capture on (at most every 250 ms).
    pub(super) fn net_flush(&mut self) {
        self.net.due = None;
        let mut out = vec![];
        for (id, tn) in self.net.tabs.iter_mut() {
            let entries = tn.take_dirty();
            let logs = std::mem::take(&mut tn.console_out);
            if tn.capture && !entries.is_empty() {
                out.push(json!({"type": "net_batch", "tab_id": id, "entries": entries}));
            }
            if tn.capture && !logs.is_empty() {
                out.push(json!({"type": "console", "tab_id": id, "entries": logs}));
            }
        }
        for m in out {
            self.send_json(&m);
        }
    }

    /// An agent has a rule that is on for this tab, or may stop its requests.
    pub(super) fn agent_changes_requests(&self, tab: &str) -> bool {
        let sess = self.b.tab(tab).map_or("", |t| t.session_id.as_str());
        let on = self.b.settings.effective().request_rules;
        (on && net::agent_rules(&self.net.rules, tab, sess))
            || (self.agents.is_some() && self.net.icpt.watches(tab))
    }

    fn fetch_paused(&mut self, tab: &str, v: &Value) {
        let (Some(rid), Some(url)) = (v["requestId"].as_str(), v["request"]["url"].as_str()) else {
            return;
        };
        let nid = v["networkId"].as_str().unwrap_or(rid).to_string();
        let sess = self
            .b
            .tab(tab)
            .map(|t| t.session_id.clone())
            .unwrap_or_default();
        let answer = !v["responseStatusCode"].is_null() || !v["responseErrorReason"].is_null();
        let on = self.b.settings.effective().request_rules;
        let rule = net::rule_for(&self.net.rules, tab, &sess, answer, url)
            // A request that failed has no answer to change.
            .filter(|_| on && v["responseErrorReason"].is_null())
            // A page with a password in it is closed to agents, and so are the requests it makes.
            .filter(|r| !(r.by_agent && self.login_shields(tab)))
            .cloned();
        if rule.as_ref().is_some_and(|r| r.by_agent) {
            self.login_agent_made(tab, &nid);
        }
        let capture = self.net.tabs.get(tab).is_some_and(|t| t.capture);
        let Some(rule) = rule else {
            if self.intercept_hold(tab, v) {
                return;
            }
            return self.cdp0(tab, "Fetch.continueRequest", json!({"requestId": rid}));
        };
        match rule.action {
            Action::Block => {
                if capture {
                    self.net
                        .tabs
                        .entry(tab.into())
                        .or_default()
                        .mark(&nid, false, &rule.id);
                }
                self.cdp0(
                    tab,
                    "Fetch.failRequest",
                    json!({"requestId": rid, "errorReason": "BlockedByClient"}),
                );
            }
            Action::Mock {
                status,
                headers,
                body,
            } => {
                if capture {
                    self.net
                        .tabs
                        .entry(tab.into())
                        .or_default()
                        .mark(&nid, true, &rule.id);
                }
                let mut h: Vec<Value> = headers
                    .iter()
                    .map(|(k, v)| json!({"name": k, "value": v}))
                    .collect();
                if !headers
                    .iter()
                    .any(|(k, _)| k.eq_ignore_ascii_case("content-type"))
                {
                    let json_like = body.trim_start().starts_with(['{', '[']);
                    h.push(json!({"name": "Content-Type", "value": if json_like { "application/json" } else { "text/plain" }}));
                }
                self.cdp0(
                    tab,
                    "Fetch.fulfillRequest",
                    json!({"requestId": rid, "responseCode": status, "responseHeaders": h,
                           "body": net::b64(body.as_bytes())}),
                );
            }
            Action::ModifyHeaders { set, remove } => {
                let h: Vec<(String, String)> = v["request"]["headers"]
                    .as_object()
                    .map(|o| {
                        o.iter()
                            .map(|(k, v)| (k.clone(), v.as_str().unwrap_or("").to_string()))
                            .collect()
                    })
                    .unwrap_or_default();
                let h: Vec<Value> = net::change_headers(h, &set, &remove)
                    .iter()
                    .map(|(k, v)| json!({"name": k, "value": v}))
                    .collect();
                self.cdp0(
                    tab,
                    "Fetch.continueRequest",
                    json!({"requestId": rid, "headers": h}),
                );
            }
            Action::ModifyResponse { set, remove } => {
                let h = net::change_headers(super::intercept::answer_headers(v), &set, &remove);
                let h: Vec<Value> = h
                    .iter()
                    .map(|(k, v)| json!({"name": k, "value": v}))
                    .collect();
                self.cdp0(
                    tab,
                    "Fetch.continueResponse",
                    json!({"requestId": rid, "responseCode": v["responseStatusCode"], "responseHeaders": h}),
                );
            }
            Action::Redirect { url: to } => {
                let url = net::redirect_to(&rule.pattern, &to, url);
                self.cdp0(
                    tab,
                    "Fetch.continueRequest",
                    json!({"requestId": rid, "url": url}),
                );
            }
            Action::Delay { ms } => {
                let (px, t, r) = (self.proxy.clone(), tab.to_string(), rid.to_string());
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(ms.min(30_000)));
                    let _ = px.send_event(Ev::FetchGo(t, r));
                });
            }
        }
    }

    pub(super) fn fetch_go(&mut self, tab: &str, rid: &str) {
        self.cdp0(tab, "Fetch.continueRequest", json!({"requestId": rid}));
    }

    // ---------- shared operations ----------

    /// Tabs of private sessions and of the secret profile are never captured, replayed or exported.
    pub(super) fn is_private_tab(&self, tab: &str) -> bool {
        self.b
            .tab(tab)
            .and_then(|t| self.b.session(&t.session_id))
            .is_some_and(|s| s.discreet())
    }

    pub(super) fn is_secret(&self, tab: &str) -> bool {
        self.b.tab(tab).is_some_and(|t| self.b.is_secret_tab(t))
    }

    /// The user takes a tab over or hands it back: nothing they do in between is kept where an agent can read it.
    pub(super) fn net_forget_tab(&mut self, tab: &str) {
        self.moment_end(tab);
        self.intercept_off(tab);
        if self.net.tabs.get(tab).is_some_and(|t| t.capture) {
            self.net_capture(tab, false);
        }
        if let Some(t) = self.net.tabs.get_mut(tab) {
            t.clear();
            t.console.clear();
        }
        self.net.icpt.forget(tab);
    }

    pub(super) fn net_capture(&mut self, tab: &str, on: bool) {
        if on && self.is_private_tab(tab) {
            return self.toast("error", "Network capture is unavailable in private windows");
        }
        let t = self.net.tabs.entry(tab.into()).or_default();
        t.capture = on;
        if on {
            t.again();
            self.net.due = Some(Instant::now());
        }
        if self.views.get(tab).is_some() {
            self.net_apply(tab, false);
        }
    }

    /// Request detail (headers, curl, fetch, optional body). Secrets in headers/curl/fetch only if `secrets`.
    fn net_detail(
        &mut self,
        tab: &str,
        req_id: &str,
        body: bool,
        secrets: bool,
        k: impl FnOnce(&mut App, Result<Value, String>) + 'static,
    ) {
        let Some(mut rec) = self.net.tabs.get(tab).and_then(|t| t.get(req_id)).cloned() else {
            return k(
                self,
                Err("no such request (cleared, evicted, or capture was off)".into()),
            );
        };
        if !secrets {
            rec.req_headers = net::redact(&rec.req_headers);
            rec.res_headers = net::redact(&rec.res_headers);
        }
        let mut v = json!({"entry": rec.e, "req_headers": rec.req_headers, "res_headers": rec.res_headers,
                           "curl": net::curl(&rec), "fetch": net::fetch_js(&rec)});
        if let Some(p) = &rec.post {
            let n = p.char_indices().nth(1_000_000).map_or(p.len(), |x| x.0);
            v["req_body"] = json!({"text": &p[..n], "truncated": n < p.len()});
        }
        if !body || rec.e.failed.is_some() || rec.e.status.is_none() {
            return k(self, Ok(v));
        }
        self.cdp(
            tab,
            "Network.getResponseBody",
            json!({"requestId": req_id}),
            move |app, r| {
                match r {
                    Ok(b) => {
                        let b64 = b["base64Encoded"].as_bool().unwrap_or(false);
                        let (s, truncated) = net::cap_body(b["body"].as_str().unwrap_or(""), b64);
                        v["body"] = if b64 {
                            json!({"base64": s, "truncated": truncated})
                        } else {
                            json!({"text": s, "truncated": truncated})
                        };
                    }
                    Err(e) => v["body_error"] = json!(e),
                }
                k(app, Ok(v));
            },
        );
    }

    /// `agent`: without what the page asked of sites agents may not use.
    fn net_har(
        &mut self,
        tab: &str,
        secrets: bool,
        agent: bool,
    ) -> Result<std::path::PathBuf, String> {
        // Nothing of the secret workspace goes to disk; looking at it live stays possible.
        if self.is_private_tab(tab) || self.is_secret(tab) {
            return Err(
                "Network data of private windows and the Secret profile can't be exported".into(),
            );
        }
        let tn = self
            .net
            .tabs
            .get(tab)
            .ok_or("no network data for this tab")?;
        let mut all = tn.all();
        all.retain(|r| !agent || self.guard_sees_request(&r.e.url));
        let h = net::har(&all, secrets, env!("CARGO_PKG_VERSION"));
        let dir = self.views.data_dir.with_file_name("exports");
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let short: String = tab.chars().take(8).collect();
        let path = dir.join(format!("har-{short}-{}.har", now_ms()));
        let text = serde_json::to_string_pretty(&h).map_err(|e| e.to_string())?;
        std::fs::write(&path, text).map_err(|e| e.to_string())?;
        Ok(path)
    }

    fn net_conditions(&mut self, c: Conds, tab: &str) {
        if c.preset != "custom" && net::preset(&c.preset).is_none() {
            return self.toast("error", "unknown throttling preset");
        }
        let keep = c.active();
        self.net.conds.insert(tab.to_string(), c);
        if self.views.get(tab).is_some() {
            self.net_apply(tab, false);
        }
        if !keep {
            self.net.conds.remove(tab); // the reset was just sent
        }
    }

    fn net_rule_upsert(&mut self, rule: NetRule) -> Result<(), String> {
        net::validate(&rule)?;
        // Rules are persisted: never scope one to a private window.
        let private = match &rule.scope {
            net::Scope::Global => false,
            net::Scope::Tab { id } => self.is_private_tab(id),
            net::Scope::Session { id } => self.b.session(id).is_some_and(|s| s.discreet()),
        };
        if private {
            return Err("Request rules can't target private tabs or the secret profile".into());
        }
        self.store.rule_upsert(&rule).map_err(|e| e.to_string())?;
        match self.net.rules.iter_mut().find(|r| r.id == rule.id) {
            Some(r) => *r = rule,
            None => self.net.rules.push(rule),
        }
        self.net_refetch_all();
        Ok(())
    }

    fn net_rule_delete(&mut self, id: &str) {
        let _ = self.store.rule_delete(id);
        self.net.rules.retain(|r| r.id != id);
        self.net_refetch_all();
    }

    fn cookie_tab(&self, sid: &str) -> Result<String, String> {
        let p = self
            .b
            .session(sid)
            .ok_or("unknown session")?
            .profile
            .clone();
        self.views
            .tab_of_profile(&p)
            .ok_or_else(|| "Open a tab in this session first".to_string())
    }

    pub(super) fn cookies_list(
        &mut self,
        sid: &str,
        url: Option<String>,
        k: impl FnOnce(&mut App, Result<Value, String>) + 'static,
    ) {
        let tab = match self.cookie_tab(sid) {
            Ok(t) => t,
            Err(e) => return k(self, Err(e)),
        };
        let (m, p) = match url {
            Some(u) => ("Network.getCookies", json!({"urls": [u]})),
            None => ("Network.getAllCookies", json!({})),
        };
        self.cdp(&tab, m, p, move |app, r| {
            k(app, r.map(|v| cookies_json(&v)))
        });
    }

    /// set (Some) or delete (None) a cookie, then reply with the refreshed list.
    fn cookie_edit(
        &mut self,
        sid: &str,
        edit: Result<Cookie, (String, String, String)>,
        k: impl FnOnce(&mut App, Result<Value, String>) + 'static,
    ) {
        let tab = match self.cookie_tab(sid) {
            Ok(t) => t,
            Err(e) => return k(self, Err(e)),
        };
        let (m, p) = match edit {
            Ok(c) => ("Network.setCookie", c.to_cdp()),
            Err((name, domain, path)) => (
                "Network.deleteCookies",
                json!({"name": name, "domain": domain, "path": path}),
            ),
        };
        let sid = sid.to_string();
        self.cdp(&tab, m, p, move |app, r| match r {
            Err(e) => k(app, Err(e)),
            Ok(_) => app.cookies_list(&sid, None, k),
        });
    }

    // ---------- UI commands ----------

    pub(super) fn net_cmd(&mut self, cmd: Cmd) {
        match cmd {
            Cmd::NetCapture { id, on } => self.net_capture(&id, on),
            Cmd::NetIntercept { id, req } => self.intercept(id, req, None),
            Cmd::NetClear { id } => {
                if let Some(t) = self.net.tabs.get_mut(&id) {
                    t.clear();
                }
            }
            Cmd::NetGet { id, req_id, body } => {
                let tab = id.clone();
                self.net_detail(&id, &req_id, body, true, move |app, r| match r {
                    Ok(mut v) => {
                        v["type"] = json!("net_detail");
                        v["tab_id"] = json!(tab);
                        app.send_json(&v);
                    }
                    Err(e) => app.toast("error", &e),
                });
            }
            Cmd::NetExportHar {
                id,
                include_secrets,
                confirm,
            } => match if include_secrets && !confirm {
                Err("Including secrets in a HAR needs confirmation".to_string())
            } else {
                self.net_har(&id, include_secrets, false)
            } {
                Ok(p) => self.toast("info", &format!("HAR saved: {}", p.display())),
                Err(e) => self.toast("error", &e),
            },
            Cmd::NetExport {
                id,
                req_ids,
                format,
                bodies,
                secrets,
            } => self.net_export(&id, &req_ids, format, bodies, secrets),
            Cmd::NetReplay { id, req_id } => {
                if self.is_private_tab(&id) {
                    return self.toast("error", "Replay is unavailable in private windows");
                }
                let Some(rec) = self.net.tabs.get(&id).and_then(|t| t.get(&req_id)).cloned() else {
                    return self.toast("error", "no such request");
                };
                let expr = format!("{}.then(r=>r.status)", net::fetch_js(&rec));
                self.eval_apart(&id, expr, None, |app, r| match r {
                    Ok(v) if v.get("exceptionDetails").is_none() => {
                        app.toast("info", "Request replayed")
                    }
                    _ => app.toast("error", "Replay failed"),
                });
            }
            Cmd::NetConditions {
                id,
                preset,
                down_kbps,
                up_kbps,
                latency_ms,
                disable_cache,
                user_agent,
            } => self.net_conditions(
                Conds {
                    preset,
                    down_kbps,
                    up_kbps,
                    latency_ms,
                    disable_cache: disable_cache.unwrap_or(false),
                    user_agent: user_agent.filter(|u| !u.trim().is_empty()),
                },
                &id,
            ),
            Cmd::NetRuleUpsert { rule } => {
                if let Err(e) = self.net_rule_upsert(rule) {
                    self.toast("error", &e);
                }
            }
            Cmd::NetRuleDelete { rule_id } => self.net_rule_delete(&rule_id),
            Cmd::NetRuleMove { rule_id, index } => {
                if let Some(i) = self.net.rules.iter().position(|r| r.id == rule_id) {
                    let r = self.net.rules.remove(i);
                    self.net.rules.insert(index.min(self.net.rules.len()), r);
                    let ids: Vec<String> = self.net.rules.iter().map(|r| r.id.clone()).collect();
                    let _ = self.store.rules_reorder(&ids);
                }
            }
            Cmd::SetEmulation { ids, emulation } => self.set_emulation(ids, emulation),
            Cmd::SetUserAgent {
                scope,
                ids,
                session_id,
                user_agent,
            } => self.set_user_agent(scope, ids, session_id, user_agent),
            Cmd::CookiesList { session_id, url } => {
                let sid = session_id.clone();
                self.cookies_list(&session_id, url, move |app, r| app.cookies_msg(&sid, r));
            }
            Cmd::CookieSet { session_id, cookie } => {
                let sid = session_id.clone();
                self.cookie_edit(&session_id, Ok(cookie), move |app, r| {
                    app.cookies_msg(&sid, r)
                });
            }
            Cmd::CookieDelete {
                session_id,
                name,
                domain,
                path,
            } => {
                let sid = session_id.clone();
                self.cookie_edit(&session_id, Err((name, domain, path)), move |app, r| {
                    app.cookies_msg(&sid, r)
                });
            }
            _ => {}
        }
    }

    pub(super) fn cookies_msg(&self, sid: &str, r: Result<Value, String>) {
        match r {
            Ok(c) => self.send_json(&json!({"type": "cookies", "session_id": sid, "cookies": c})),
            Err(e) => self.toast("error", &e),
        }
    }

    // ---------- automation ----------

    /// One step of a page tool the user started. Only what those need, and without the lock an agent puts on a tab.
    pub(super) fn user_step(&mut self, r: crate::automation::Req) {
        let no = |e: &str| json!({"ok": false, "error": e});
        let Kind::Net(n) = r.kind else {
            return reply(&r.tx, no("not a step of a page tool"));
        };
        let tab = r.tabs.first().cloned().unwrap_or_default();
        if self.b.tab_locked(&tab) || self.views.get(&tab).is_none() {
            return reply(&r.tx, no("the tab was closed"));
        }
        match *n {
            Net::Info { id } => {
                let Some(b) = self.b.tab(&id) else {
                    return reply(&r.tx, no("the tab was closed"));
                };
                let v = json!({"loading": b.state == TabState::Loading, "booting": self.net.booting(&id),
                               "url": b.url, "title": b.title, "error": self.b.errors.get(&id)});
                reply(&r.tx, json!({"ok": true, "result": v}))
            }
            Net::Look { id, method, params } => self.look(&id, &method, params, r.tx),
            Net::Cdp {
                id, method, params, ..
            } if [
                "Page.captureScreenshot",
                "Runtime.evaluate",
                "Runtime.releaseObjectGroup",
            ]
            .contains(&method.as_str()) =>
            {
                let tx = r.tx;
                self.cdp(&id, &method, params, move |_, r| {
                    reply(
                        &tx,
                        match r {
                            Ok(v) => json!({"ok": true, "result": v}),
                            Err(e) => no(&e),
                        },
                    )
                })
            }
            _ => reply(&r.tx, no("not a step of a page tool")),
        }
    }

    /// `Net::Look`: load again, read the page in a world of its own, or list its errors.
    fn look(&mut self, id: &str, method: &str, p: Value, tx: Reply) {
        use crate::compare::{ERRORS, LOOK};
        let ok = |v: Value| json!({"ok": true, "result": v});
        if method == LOOK {
            let js = p["js"].as_str().unwrap_or("").to_string();
            return self.eval_apart(id, js, None, move |_, r| {
                let v = match r.and_then(|v| platform::cdp_result(&v)) {
                    Ok(v) => ok(v),
                    Err(e) => json!({"ok": false, "error": e}),
                };
                reply(&tx, v)
            });
        }
        if method == ERRORS {
            let from = p["from"].as_i64().unwrap_or(0);
            let l: Vec<&str> = self
                .net
                .tabs
                .get(id)
                .into_iter()
                .flat_map(|t| &t.console)
                .filter(|m| m.level == "error" && m.ts >= from)
                .map(|m| m.text.as_str())
                .collect();
            return reply(&tx, ok(json!(l)));
        }
        self.net
            .asked
            .insert(id.to_string(), (Instant::now(), false));
        // Without the cache: both times the page is loaded the same way.
        self.cdp(
            id,
            "Page.reload",
            json!({"ignoreCache": true}),
            move |_, r| {
                reply(
                    &tx,
                    match r {
                        Ok(_) => ok(Value::Null),
                        Err(e) => json!({"ok": false, "error": e}),
                    },
                )
            },
        );
    }

    pub(super) fn auto_net(&mut self, n: Net, tx: Reply) {
        let known = |app: &App, id: &str| app.b.tab(id).is_some();
        // The switches in Settings hold for agents too.
        let d = self.b.settings.effective();
        let off = match &n {
            Net::CookiesList { .. } | Net::CookieSet { .. } | Net::CookieDelete { .. } => {
                (!d.cookie_tools).then_some("Cookie tools")
            }
            Net::RuleList {} | Net::RuleAdd { .. } => (!d.request_rules).then_some("Request rules"),
            Net::Intercept { .. } => (!d.interceptor).then_some("Interceptor and requests"),
            Net::List { .. } | Net::Get { .. } | Net::ExportHar { .. } => {
                (!d.network_console_panels && !d.interceptor).then_some("Network tools")
            }
            _ => None,
        };
        if let Some(name) = off {
            return reply(
                &tx,
                json!({"ok": false, "error": format!("{name} are off. The user can turn them on in Flux: Settings > Developer")}),
            );
        }
        match n {
            Net::List {
                id,
                text,
                rtype,
                status,
                domain,
                method,
                limit,
            } => {
                if !known(self, &id) {
                    return reply(&tx, json!({"ok": false, "error": "unknown tab"}));
                }
                let f = Filter {
                    text,
                    rtype,
                    status,
                    domain,
                    method,
                };
                let tn = self.net.tabs.get(&id);
                // Of a request to a site agents may not use: that there was one, not for what. Before the filter,
                // or its text would find out the rest letter by letter.
                let all = tn.map(|t| t.all()).unwrap_or_default().into_iter();
                let mut rows: Vec<net::NetEntry> = all.map(|r| r.e.clone()).collect();
                for e in &mut rows {
                    if !self.guard_sees_request(&e.url) {
                        e.url = format!("https://{}/", super::guard::name_of(&e.url));
                    }
                }
                rows.retain(|e| f.matches(e));
                rows.drain(..rows.len().saturating_sub(limit.unwrap_or(50).clamp(1, 500)));
                reply(
                    &tx,
                    json!({"ok": true, "capture": tn.is_some_and(|t| t.capture),
                           "total": tn.map_or(0, |t| t.len()), "entries": rows}),
                );
            }
            Net::Get {
                id,
                req_id,
                body,
                include_secrets,
            } => {
                let rec = self.net.tabs.get(&id).and_then(|t| t.get(&req_id));
                if rec.is_some_and(|r| !self.guard_sees_request(&r.e.url)) {
                    let e = super::guard::OTHER_SITE;
                    return reply(&tx, json!({"ok": false, "error": e}));
                }
                self.net_detail(&id, &req_id, body, include_secrets, move |_, r| match r {
                    Ok(mut v) => {
                        v["ok"] = json!(true);
                        reply(&tx, v)
                    }
                    Err(e) => reply(&tx, json!({"ok": false, "error": e})),
                });
            }
            Net::ExportHar {
                id,
                include_secrets,
            } => reply(
                &tx,
                match self.net_har(&id, include_secrets, true) {
                    Ok(p) => json!({"ok": true, "path": p}),
                    Err(e) => json!({"ok": false, "error": e}),
                },
            ),
            Net::Intercept { id, req } => self.intercept(id, req, Some(tx)),
            Net::RuleList {} => reply(&tx, json!({"ok": true, "rules": self.net.rules})),
            Net::RuleAdd { mut rule } => {
                if rule.get("id").is_none() {
                    rule["id"] = json!(new_id());
                }
                if rule.get("enabled").is_none() {
                    rule["enabled"] = json!(true);
                }
                let r = serde_json::from_value::<NetRule>(rule)
                    .map_err(|e| e.to_string())
                    .and_then(|mut r| {
                        r.by_agent = true;
                        self.net_rule_upsert(r.clone()).map(|_| r.id)
                    });
                self.touch();
                reply(
                    &tx,
                    match r {
                        Ok(id) => json!({"ok": true, "rule_id": id}),
                        Err(e) => json!({"ok": false, "error": e}),
                    },
                );
            }
            Net::Console { id, level, limit } => {
                if !known(self, &id) {
                    return reply(&tx, json!({"ok": false, "error": "unknown tab"}));
                }
                let all: Vec<_> = self
                    .net
                    .tabs
                    .get(&id)
                    .map(|t| t.console.iter().cloned().collect())
                    .unwrap_or_default();
                let mut v: Vec<_> = all
                    .into_iter()
                    .filter(|m| level.as_deref().is_none_or(|l| l == m.level))
                    .collect();
                let n = limit.unwrap_or(50).clamp(1, 500);
                v.drain(..v.len().saturating_sub(n));
                reply(&tx, json!({"ok": true, "logs": v}));
            }
            Net::CookiesList { session_id, url } => {
                self.cookies_list(&session_id, url, move |_, r| {
                    reply(
                        &tx,
                        match r {
                            Ok(c) => json!({"ok": true, "cookies": c}),
                            Err(e) => json!({"ok": false, "error": e}),
                        },
                    )
                });
            }
            Net::CookieSet { session_id, cookie } => {
                self.cookie_edit(&session_id, Ok(cookie), move |_, r| {
                    reply(
                        &tx,
                        r.map_or_else(
                            |e| json!({"ok": false, "error": e}),
                            |_| json!({"ok": true}),
                        ),
                    )
                });
            }
            Net::CookieDelete {
                session_id,
                name,
                domain,
                path,
            } => {
                self.cookie_edit(&session_id, Err((name, domain, path)), move |_, r| {
                    reply(
                        &tx,
                        r.map_or_else(
                            |e| json!({"ok": false, "error": e}),
                            |_| json!({"ok": true}),
                        ),
                    )
                });
            }
            Net::Info { id } => self.agent_info(&id, tx),
            Net::Look { id, method, params } => {
                self.agent_prepare(&id);
                self.look(&id, &method, params, tx)
            }
            Net::Refs { id, doc } => self.agent_refs(&id, doc, &tx),
            Net::Dialog { id, action, text } => self.agent_dialog(&id, &action, text, tx),
            Net::Cdp {
                id,
                session,
                method,
                params,
            } => {
                if !cdp_allowed(&method) {
                    return reply(&tx, json!({"ok": false, "error": "cdp method not allowed"}));
                }
                if !self.ensure_live(&id) {
                    return reply(&tx, json!({"ok": false, "error": "unknown tab"}));
                }
                // Input reaches a tab behind the one in front (tests/e2e_agent.rs), which only has to be drawn:
                // every `page_info` sees to that, also in a tab whose last command is a while ago.
                if method.starts_with("Input.") {
                    let (quiet, _) = std::sync::mpsc::channel();
                    self.agent_info(&id, quiet);
                } else {
                    self.agent_prepare(&id);
                }
                if let Some(why) = self.net.agent.block(&id, &tx) {
                    return reply(&tx, json!({"ok": false, "error": why}));
                }
                self.cdp_in(&id, &session, &method, params, move |_, r| {
                    reply(
                        &tx,
                        match r {
                            Ok(v) => json!({"ok": true, "result": v}),
                            Err(e) => json!({"ok": false, "error": e}),
                        },
                    )
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stale_generation_is_not_alive() {
        let mut n = NetState::default();
        let boot = |epoch, url: Option<&str>| Boot {
            epoch,
            url: url.map(String::from),
            deadline: Instant::now(),
        };
        n.boot.insert("t".into(), boot(1, Some("http://x/")));
        assert!(n.alive("t", 1) && n.booting("t"));
        n.boot.insert("t".into(), boot(2, None)); // view recreated
        assert!(!n.alive("t", 1) && n.alive("t", 2) && !n.booting("t"));
        n.boot.remove("t"); // view destroyed / finished
        assert!(!n.alive("t", 2) && n.boot_due().is_none());
    }
}
