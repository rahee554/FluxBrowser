//! Clear or reset one website (OD-044). Stored data only in the session of the tab: the same site in another session stays
//! signed in.
use super::App;
use crate::{
    permissions::{Item, PermissionChange},
    platform,
    site::Site,
};
use serde_json::{json, Value};
use std::{cell::Cell, rc::Rc};

impl App {
    pub(super) fn site_clear(&mut self, id: String, history: bool, data: bool, answers: bool) {
        let url = self.b.tab(&id).map(|t| t.url.clone()).unwrap_or_default();
        let Some(site) = Site::of(&url).filter(|_| !self.b.tab_locked(&id)) else {
            return self.toast("error", "Open the website first");
        };
        // The addresses it was seen at, before they are forgotten.
        let seen: Vec<String> = self
            .b
            .history
            .iter()
            .map(|h| &h.url)
            .chain(self.b.tabs.iter().map(|t| &t.url))
            .filter(|u| site.has_url(u))
            .filter_map(|u| url::Url::parse(u).ok()?.host_str().map(str::to_string))
            .collect();
        if history {
            self.b.clear_site_history(&site);
        }
        if answers {
            self.site_answers(&site);
        }
        if data {
            self.site_data(id, url, site, seen);
        } else {
            self.toast("info", &format!("Cleared for {}", site.name));
        }
        self.finish();
    }

    /// Permissions, zoom and exceptions of the blocker. They hold in every session, so they go in every session.
    fn site_answers(&mut self, site: &Site) {
        self.b.site_zoom.retain(|h, _| !site.has_host(h));
        self.b.dirty = true;
        self.shield_forget_site(site);
        let proxy = self.proxy.clone();
        for v in self.permission_views(true) {
            let (px, site) = (proxy.clone(), site.clone());
            crate::permissions::list(v, move |mut items| {
                items.retain(|i| site.has_url(&i.origin));
                if !items.is_empty() {
                    let _ = px.send_event(crate::Ev::ForgetAnswers(items));
                }
            });
        }
    }

    pub(super) fn forget_answers(&mut self, items: Vec<Item>) {
        for i in items {
            self.permission_set(&i.origin, i.kind, PermissionChange::Ask);
        }
    }

    fn site_data(&mut self, tab: String, url: String, site: Site, mut seen: Vec<String>) {
        let t = tab.clone();
        self.cdp(&tab, "Network.getAllCookies", json!({}), move |app, r| {
            let Ok(v) = r else {
                return app.toast("error", "The data of this site could not be deleted");
            };
            let mut calls: Vec<(&str, Value)> = vec![];
            for c in v["cookies"].as_array().into_iter().flatten() {
                let domain = c["domain"].as_str().unwrap_or_default();
                if !site.has_host(domain) {
                    continue;
                }
                seen.push(domain.to_string());
                let mut p = json!({"name": c["name"], "domain": domain, "path": c["path"]});
                if !c["partitionKey"].is_null() {
                    p["partitionKey"] = c["partitionKey"].clone();
                }
                calls.push(("Network.deleteCookies", p));
            }
            for origin in site.origins(&url, seen.iter().map(String::as_str)) {
                let p = json!({"origin": origin, "storageTypes": "all"});
                calls.push(("Storage.clearDataForOrigin", p));
            }
            let left = Rc::new(Cell::new((calls.len(), true)));
            for (method, p) in calls {
                let (left, site, t2) = (left.clone(), site.clone(), t.clone());
                app.cdp(&t, method, p, move |app, r| {
                    let (n, ok) = left.get();
                    left.set((n - 1, ok && r.is_ok()));
                    if n == 1 {
                        app.site_cleared(&t2, &site, ok && r.is_ok());
                    }
                });
            }
        });
    }

    /// A page came back from memory that is older than the clearing of its site: load it anew.
    pub(super) fn drop_cleared(&self, tab: &str, url: &str) {
        let Some(sid) = self.b.tab(tab).map(|t| t.session_id.as_str()) else {
            return;
        };
        let at = |(s, x, _): &&(String, Site, i64)| s == sid && x.has_url(url);
        if let (Some((_, _, ms)), Some(v)) = (self.cleared.iter().find(at), self.views.get(tab)) {
            let _ = v.evaluate_script(&format!("performance.timeOrigin<{ms}&&location.reload()"));
        }
    }

    /// Every open page of the site in that session starts afresh, or it would go on as before.
    fn site_cleared(&mut self, tab: &str, site: &Site, ok: bool) {
        let Some(sid) = self.b.tab(tab).map(|t| t.session_id.clone()) else {
            return;
        };
        let pages: Vec<String> = self
            .b
            .tabs
            .iter()
            .filter(|t| t.session_id == sid && site.has_url(&t.url))
            .map(|t| t.id.clone())
            .collect();
        // A page that a tab keeps for Back still shows what was deleted.
        self.cleared.retain(|(s, x, _)| (s, x) != (&sid, site));
        self.cleared
            .push((sid, site.clone(), crate::model::now_ms()));
        for id in pages {
            if let Some(v) = self.views.get(&id) {
                platform::resume(v);
                self.cdp0(&id, "Page.reload", json!({"ignoreCache": true}));
            }
        }
        tracing::info!("one site cleared, complete={ok}");
        match ok {
            true => self.toast("info", &format!("Cleared for {}", site.name)),
            false => self.toast("error", "Some data of this site could not be deleted"),
        }
    }
}
