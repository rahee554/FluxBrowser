//! Save points (docs/MCP.md, OD-033): the sign-in, the storage and the address of one site in one tab, to go back to
//! as often as needed. They hold live sign-ins, so they stay in memory, go with the program, and are never shown.
use super::guard::Who;
use super::netcmd::{reply, Reply};
use super::*;
use crate::cookie::Cookie;
use serde_json::{json, Value};

const KEEP: usize = 30;
const MAX_BYTES: usize = 10 << 20;
/// Of all of them together: the oldest go first.
const MAX_ALL: usize = 60 << 20;

const READ_JS: &str = "(() => { const all = (s) => { try { return Object.entries(s); } catch { return []; } }; return { origin: location.origin, local: all(localStorage), session: all(sessionStorage) }; })()";
/// Before the page's own scripts run, in a world of its own.
const WRITE_JS: &str = r#"((p) => {
  if (location.origin !== p.origin || top !== self) return;
  for (const [s, l] of [[localStorage, p.local], [sessionStorage, p.session]]) { try { s.clear(); for (const [k, v] of l) s.setItem(k, v); } catch {} }
})"#;

pub struct Point {
    id: u64,
    /// Whose it is: agents and the user do not see each other's.
    owner: String,
    name: String,
    /// Where it was taken: an agent that may no longer use that session may not use its sign-in either.
    session: String,
    url: String,
    at: i64,
    cookies: Vec<Cookie>,
    /// `{origin, local, session}` as the page gave it.
    storage: Value,
    bytes: usize,
}

impl Point {
    fn view(&self) -> Value {
        let n = |k: &str| self.storage[k].as_array().map_or(0, Vec::len);
        json!({"id": self.id, "name": self.name, "url": self.url, "at": self.at,
               "cookies": self.cookies.len(), "stored": n("local") + n("session")})
    }
}

#[derive(Default)]
pub struct Points {
    list: VecDeque<Point>,
    next: u64,
    /// tab -> the script that puts the storage back, until the page has loaded; true once that load has begun.
    writing: HashMap<String, (String, bool)>,
}

impl Points {
    fn keep(&mut self, p: Point) {
        self.list.push_back(p);
        while self.list.len() > KEEP || self.list.iter().map(|p| p.bytes).sum::<usize>() > MAX_ALL {
            self.list.pop_front();
        }
    }
}

type Then = Box<dyn FnOnce(&mut App, Result<Value, String>)>;

/// Does the browser send this cookie to the host? Any path.
fn belongs(c: &Cookie, host: &str) -> bool {
    let d = c.domain.trim_start_matches('.');
    host == d
        || (c.domain.starts_with('.') && host.strip_suffix(d).is_some_and(|x| x.ends_with('.')))
}

fn site(url: &str) -> Option<(String, String)> {
    let u = url::Url::parse(url).ok()?;
    let web = matches!(u.scheme(), "http" | "https");
    Some((
        u.origin().ascii_serialization(),
        u.host_str().filter(|_| web)?.to_string(),
    ))
}

impl App {
    fn point_tab(&self, id: &str) -> Result<(), String> {
        if self.b.tab_locked(id) || self.views.get(id).is_none() {
            return Err("open the tab first".into());
        }
        if self.is_secret(id) {
            return Err("not in this profile".into());
        }
        Ok(())
    }

    pub(super) fn point_save(&mut self, owner: String, id: &str, name: Option<String>, done: Then) {
        let url = self.b.tab(id).map(|t| t.url.clone()).unwrap_or_default();
        let (origin, host) = match (self.point_tab(id), site(&url)) {
            (Err(e), _) => return done(self, Err(e)),
            (_, None) => return done(self, Err("open a website first".into())),
            (_, Some(s)) => s,
        };
        if self.is_private_tab(id) {
            let e = "a private tab leaves nothing behind, so it cannot be saved";
            return done(self, Err(e.into()));
        }
        let session = self.b.tab(id).map(|t| t.session_id.clone());
        let session = session.unwrap_or_default();
        let t = id.to_string();
        self.eval_apart(
            id,
            READ_JS.into(),
            Some(vec![origin.clone()]),
            move |app, r| {
                let storage = match r.and_then(|v| platform::cdp_result(&v)) {
                    Ok(v) if v["origin"] == *origin => v,
                    Err(e) => return done(app, Err(e)),
                    _ => return done(app, Err("the page could not be read".into())),
                };
                let bytes = storage.to_string().len();
                if bytes > MAX_BYTES {
                    return done(
                        app,
                        Err(
                            "the site stores more than 10 MB, which is too much for a save point"
                                .into(),
                        ),
                    );
                }
                app.cdp(&t, "Network.getAllCookies", json!({}), move |app, r| {
                    let all = match r {
                        Ok(v) => v,
                        Err(e) => return done(app, Err(e)),
                    };
                    let l = all["cookies"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .map(Cookie::from_cdp);
                    let cookies: Vec<Cookie> = l.filter(|c| belongs(c, &host)).collect();
                    let p = &mut app.points;
                    p.next += 1;
                    let name = name
                        .map(|n| n.trim().chars().take(60).collect::<String>())
                        .filter(|n| !n.is_empty());
                    let point = Point {
                        id: p.next,
                        name: name.unwrap_or_else(|| host.clone()),
                        owner,
                        session,
                        url,
                        at: now_ms(),
                        cookies,
                        storage,
                        bytes,
                    };
                    let v = point.view();
                    p.keep(point);
                    done(app, Ok(v))
                });
            },
        );
    }

    /// Put a point back into a tab: this one's site is signed in as then, and opens where it was.
    pub(super) fn point_restore(&mut self, owner: &str, id: &str, point: u64, done: Then) {
        if let Err(e) = self.point_tab(id) {
            return done(self, Err(e));
        }
        let Some(p) = self
            .points
            .list
            .iter()
            .find(|p| p.id == point && p.owner == owner)
        else {
            return done(self, Err("no such save point".into()));
        };
        let Some((_, host)) = site(&p.url) else {
            return done(self, Err("no such save point".into()));
        };
        let (url, cookies) = (p.url.clone(), p.cookies.clone());
        // Written as JSON, which is JavaScript too; U+2028 and U+2029 are allowed in strings since ES2019.
        let js = format!("{WRITE_JS}({})", p.storage);
        let t = id.to_string();
        // Without it the script below is taken, but never run.
        self.cdp0(id, "Page.enable", json!({}));
        self.cdp(id, "Network.getAllCookies", json!({}), move |app, r| {
            let all = match r {
                Ok(v) => v,
                Err(e) => return done(app, Err(e)),
            };
            // What came later must go: being signed out is a state too.
            let l = all["cookies"]
                .as_array()
                .into_iter()
                .flatten()
                .map(Cookie::from_cdp);
            for c in l.filter(|c| belongs(c, &host)) {
                let p = json!({"name": c.name, "domain": c.domain, "path": c.path});
                app.cdp0(&t, "Network.deleteCookies", p);
            }
            let t2 = t.clone();
            app.set_seq(t, cookies.into(), 0, 0, move |app, r| {
                let (set, lost) = r.unwrap_or_default();
                let p = json!({"source": js, "worldName": "flux-point"});
                let t3 = t2.clone();
                app.cdp(
                    &t2,
                    "Page.addScriptToEvaluateOnNewDocument",
                    p,
                    move |app, r| {
                        let Some(n) = r
                            .ok()
                            .and_then(|v| v["identifier"].as_str().map(String::from))
                        else {
                            return done(app, Err("the page did not answer".into()));
                        };
                        app.point_written(&t3);
                        app.points.writing.insert(t3.clone(), (n, false));
                        let v = json!({"url": url, "cookies": set, "cookies_lost": lost});
                        app.point_open(&t3, url);
                        done(app, Ok(v))
                    },
                );
            });
        });
    }

    /// Open the address as a new document, also when the tab is there already.
    fn point_open(&mut self, tab: &str, url: String) {
        let page = |u: &str| u.split('#').next().map(String::from);
        let here = self.b.tab(tab).is_some_and(|t| page(&t.url) == page(&url));
        self.b.set_loading(tab, true);
        if !here {
            return self.cdp0(tab, "Page.navigate", json!({"url": url}));
        }
        let t = tab.to_string();
        let js = format!("history.replaceState(history.state, '', {})", json!(url));
        self.eval_apart(tab, js, None, move |app, _| {
            app.cdp0(&t, "Page.reload", json!({"ignoreCache": false}))
        });
    }

    /// The page is there: the script has done its work, and must not run again. The end of an earlier load says nothing.
    pub(super) fn point_loading(&mut self, tab: &str, started: bool) {
        match self.points.writing.get_mut(tab) {
            Some(w) if started => w.1 = true,
            Some(w) if w.1 => self.point_written(tab),
            _ => {}
        }
    }

    /// Its switch is off: forget what the user (or what agents) saved.
    pub(super) fn points_end(&mut self, agents: bool) {
        let user = Who::user().id;
        self.points.list.retain(|p| (p.owner == user) == agents);
    }

    fn point_written(&mut self, tab: &str) {
        if let Some((n, _)) = self.points.writing.remove(tab) {
            self.cdp0(
                tab,
                "Page.removeScriptToEvaluateOnNewDocument",
                json!({"identifier": n}),
            );
        }
    }

    pub(super) fn point_delete(&mut self, owner: &str, point: u64) -> bool {
        let n = self.points.list.len();
        self.points
            .list
            .retain(|p| p.id != point || p.owner != owner);
        self.points.list.len() != n
    }

    /// To the developer dock.
    pub(super) fn points_send(&self) {
        let user = Who::user().id;
        let l: Vec<Value> = self
            .points
            .list
            .iter()
            .rev()
            .filter(|p| p.owner == user)
            .map(Point::view)
            .collect();
        self.send_json(&json!({"type": "save_points", "items": l}));
    }

    pub(super) fn user_point_save(&mut self, id: &str, name: Option<String>) {
        self.point_save(
            Who::user().id,
            id,
            name,
            Box::new(|app, r| {
                if let Err(e) = r {
                    app.toast("error", &format!("Not saved: {e}"));
                }
                app.points_send();
            }),
        );
    }

    pub(super) fn user_point_restore(&mut self, id: &str, point: u64) {
        self.user_goes(id);
        self.point_restore(
            &Who::user().id,
            id,
            point,
            Box::new(|app, r| match r {
                Err(e) => app.toast("error", &format!("Not restored: {e}")),
                Ok(_) => app.toast("info", "The site is back as it was"),
            }),
        );
    }

    /// `save_point` of an agent.
    pub(super) fn point_tool(
        &mut self,
        who: &Who,
        action: &str,
        id: Option<String>,
        name: Option<String>,
        point: Option<u64>,
        tx: Reply,
    ) {
        let done = {
            let tx = tx.clone();
            Box::new(move |_: &mut App, r: Result<Value, String>| {
                reply(
                    &tx,
                    match r {
                        Ok(v) => json!({"ok": true, "point": v}),
                        Err(e) => json!({"ok": false, "error": e}),
                    },
                )
            })
        };
        let no = |e: &str| reply(&tx, json!({"ok": false, "error": e}));
        let id = id.unwrap_or_default();
        match (action, point) {
            ("save", _) => {
                self.agent_prepare(&id);
                self.point_save(who.id.clone(), &id, name, done)
            }
            ("restore", Some(p)) => {
                // Its site and its session too, not only what the tab has now.
                let mut mine = self.points.list.iter().filter(|x| x.owner == who.id);
                if mine.any(|x| x.id == p && !self.guard_sees_point(&x.session, &x.url)) {
                    return no("the user does not let agents use this site or session");
                }
                self.agent_prepare(&id);
                self.point_restore(&who.id, &id, p, done)
            }
            ("delete", Some(p)) => match self.point_delete(&who.id, p) {
                true => reply(&tx, json!({"ok": true})),
                false => no("no such save point"),
            },
            ("list", _) => {
                let l: Vec<Value> = self
                    .points
                    .list
                    .iter()
                    .filter(|p| p.owner == who.id && self.guard_sees_point(&p.session, &p.url))
                    .map(Point::view)
                    .collect();
                reply(&tx, json!({"ok": true, "points": l}))
            }
            ("restore" | "delete", None) => no("say which point"),
            _ => no("action is save, list, restore or delete"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_cookies_the_site_gets() {
        let c = |domain: &str| Cookie {
            name: "a".into(),
            value: "b".into(),
            domain: domain.into(),
            path: "/api".into(),
            expires: None,
            http_only: true,
            secure: true,
            same_site: None,
        };
        assert!(
            belongs(&c("shop.test"), "shop.test") && belongs(&c(".shop.test"), "www.shop.test")
        );
        assert!(belongs(&c(".shop.test"), "shop.test"));
        for (d, h) in [
            ("shop.test", "www.shop.test"),
            (".shop.test", "myshop.test"),
            ("www.shop.test", "shop.test"),
            (".test", "shop.testing"),
        ] {
            assert!(!belongs(&c(d), h), "{d} {h}");
        }
        assert_eq!(
            site("https://a.test:8/x?y").unwrap(),
            ("https://a.test:8".into(), "a.test".into())
        );
        assert!(site("file:///C:/x").is_none() && site("about:blank").is_none());
    }
}
