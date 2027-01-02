//! Shields wiring (docs/PRIVACY.md): settings -> shared `Shield`, per-view hooks, events, IPC commands.
use super::*;
use crate::shield::{self, webview::ShieldView, Job, Shield, ShieldEv, LISTS};
use std::sync::Arc;

pub struct ShieldState {
    pub sh: Arc<Shield>,
    views: HashMap<String, ShieldView>,
    /// Blocked requests of the page currently in each tab.
    blocked: HashMap<String, u32>,
    total: u64,
    sites_off: Vec<String>,
    /// Switched off from a private tab or one of the secret profile: until Flux ends, and never written down.
    sites_off_secret: Vec<String>,
}

const SITES_KEY: &str = "shield_sites_off";

impl ShieldState {
    pub fn new(
        root: &std::path::Path,
        proxy: EventLoopProxy<Ev>,
        b: &Browser,
        store: &Store,
    ) -> Self {
        let st = &b.settings;
        let on = st.shields.enabled || b.sessions.iter().any(|s| s.shields == Some(true));
        let sh = Shield::start(root, proxy, on, st.shields.enabled_ids());
        Self {
            sh,
            views: HashMap::new(),
            blocked: HashMap::new(),
            total: 0,
            sites_off: super::extcmd::stored_json(store, SITES_KEY),
            sites_off_secret: vec![],
        }
    }
}

/// Lowercase ASCII host name or IP literal; anything else is rejected.
fn clean_host(h: &str) -> Option<String> {
    let h = h.trim().trim_end_matches('.').to_ascii_lowercase();
    let ok = !h.is_empty()
        && h.len() <= 253
        && h.chars()
            .all(|c| c.is_ascii_alphanumeric() || "-._:[]".contains(c));
    ok.then_some(h)
}

impl App {
    /// A site that is cleared is protected again.
    pub(super) fn shield_forget_site(&mut self, site: &crate::site::Site) {
        let s = &mut self.shield;
        let n = s.sites_off.len() + s.sites_off_secret.len();
        s.sites_off.retain(|h| !site.has_host(h));
        s.sites_off_secret.retain(|h| !site.has_host(h));
        if n == s.sites_off.len() + s.sites_off_secret.len() {
            return;
        }
        let v = serde_json::to_string(&self.shield.sites_off).unwrap_or_default();
        let _ = self.store.kv_set(SITES_KEY, &v);
        self.shield_sync();
        for v in self.shield.views.values() {
            v.reset_cosmetic();
        }
    }

    /// Push settings, site toggles and per-session overrides into the shared engine state.
    pub(super) fn shield_sync(&self) {
        let st = &self.b.settings;
        {
            let mut c = self.shield.sh.cfg.write().unwrap();
            c.enabled = st.shields.enabled;
            c.cosmetic = st.shields.cosmetic;
            c.gpc = st.privacy.gpc;
            c.https_upgrade = st.privacy.https_upgrade;
            c.strip_params = st.privacy.strip_params;
            c.lists = st.shields.enabled_ids();
            let off = self.shield.sites_off.iter();
            c.sites_off = off.chain(&self.shield.sites_off_secret).cloned().collect();
        }
        let ov = self
            .b
            .tabs
            .iter()
            .filter_map(|t| Some((t.id.clone(), self.b.session(&t.session_id)?.shields?)))
            .collect();
        *self.shield.sh.tab_ov.write().unwrap() = ov;
        let some = self.b.sessions.iter().any(|s| s.shields == Some(true));
        self.shield.sh.want(st.shields.enabled || some);
    }

    /// New page views: hook requests/navigations and apply the privacy settings. Runs before they load.
    pub(super) fn shield_views_created(&mut self, created: &[(String, String)]) {
        self.shield_sync();
        for (id, _) in created {
            self.shield.sh.forget_tab(id);
            self.shield.blocked.remove(id);
            self.shield_tab_count(id, 0);
            let Some(v) = self.views.get(id) else {
                continue;
            };
            match shield::webview::hook(v, id, &self.shield.sh, &self.proxy) {
                Ok(sv) => {
                    sv.apply(&self.b.settings.privacy);
                    self.shield.views.insert(id.clone(), sv);
                }
                Err(e) => {
                    // Fail visible: a view without the hook would load unfiltered.
                    tracing::error!("shield hook failed for tab {id}: {e}");
                    self.shield.views.remove(id);
                    // A file of the computer could then ask for others (OD-052): it does not open at all.
                    if let Some(t) = self.b.tabs.iter().find(|t| &t.id == id) {
                        crate::links::close_file(&t.url);
                    }
                    let _ = self.proxy.send_event(Ev::Toast(
                        "error",
                        "Shields could not attach to a tab; it is not protected.".into(),
                    ));
                }
            }
        }
        let live: Vec<String> = self.shield.views.keys().cloned().collect();
        for id in live {
            if self.views.get(&id).is_none() {
                self.shield.views.remove(&id);
                self.shield.sh.forget_tab(&id);
            }
        }
        self.shield.blocked.retain(|id, _| self.b.tab(id).is_some());
    }

    /// `tab_patch` is built from the browser's tab, so the count has to be on it.
    fn shield_tab_count(&mut self, tab: &str, n: u32) {
        if let Some(t) = self.b.tabs.iter_mut().find(|t| t.id == tab) {
            t.shield_blocked = n;
        }
    }

    pub(super) fn shield_fill_state(&self, st: &mut State, agent: bool) {
        for t in &mut st.tabs {
            t.shield_blocked = self.shield.blocked.get(&t.id).copied().unwrap_or(0);
        }
        st.shield_stats = shield::ShieldStats {
            total_blocked: self.shield.total,
            per_tab: self
                .shield
                .blocked
                .clone()
                .into_iter()
                .filter(|(_, n)| *n > 0)
                .collect(),
        };
        st.shield_sites_disabled = self.shield.sites_off.clone();
        if !agent && !self.b.secret_locked() {
            let more = self.shield.sites_off_secret.iter().cloned();
            st.shield_sites_disabled.extend(more);
        }
        let status = self.shield.sh.status.lock().unwrap();
        st.settings.shields.lists = if self.shield.sh.is_custom() {
            let s = status.get("custom").cloned().unwrap_or_default();
            vec![shield::ListCfg {
                id: "custom".into(),
                enabled: true,
                name: "Local test lists (FLUX_SHIELD_LISTS)".into(),
                last_updated: s.last_updated,
                rules: s.rules,
                error: s.error,
            }]
        } else {
            LISTS
                .iter()
                .map(|l| {
                    let s = status.get(l.id).cloned().unwrap_or_default();
                    shield::ListCfg {
                        id: l.id.into(),
                        enabled: self
                            .b
                            .settings
                            .shields
                            .enabled_ids()
                            .iter()
                            .any(|i| i == l.id),
                        name: l.name.into(),
                        last_updated: s.last_updated,
                        rules: s.rules,
                        error: s.error,
                    }
                })
                .collect()
        };
    }

    /// After `set_settings`: re-sync, rebuild the engine if the list set changed, re-apply per-view settings.
    pub(super) fn shield_settings_changed(
        &mut self,
        old: (shield::ShieldSettings, shield::PrivacySettings),
    ) {
        let (s, p) = (&self.b.settings.shields, &self.b.settings.privacy);
        // A theme or any other setting leaves the pages alone.
        if (s, p) == (&old.0, &old.1) {
            return;
        }
        self.shield_sync();
        let (s, p) = (&self.b.settings.shields, &self.b.settings.privacy);
        if s.enabled_ids() != old.0.enabled_ids() {
            self.shield.sh.job(Job::Rebuild);
        }
        for v in self.shield.views.values() {
            v.apply(p);
            v.reset_cosmetic();
        }
        if p.webrtc_protect != old.1.webrtc_protect {
            self.toast("info", "Reload open pages to apply this privacy setting.");
        }
    }

    pub(super) fn shield_ev(&mut self, ev: ShieldEv) {
        match ev {
            ShieldEv::Blocked(tab, url) => {
                let n = self.shield.blocked.entry(tab.clone()).or_default();
                *n += 1;
                let n = *n;
                self.shield_tab_count(&tab, n);
                self.shield.total += 1;
                if let Some(tn) = self.net.tabs.get_mut(&tab).filter(|t| t.capture) {
                    tn.shield_mark(&url);
                    self.net
                        .due
                        .get_or_insert_with(|| Instant::now() + Duration::from_millis(250));
                }
                // The total is refreshed by the next full push.
                self.touch_tab(Some(&tab));
            }
            ShieldEv::NewDoc(tab) => {
                self.shield_tab_count(&tab, 0);
                self.touch_tab(Some(&tab));
                self.shield.blocked.insert(tab, 0);
            }
            ShieldEv::Redirect(tab, url) => {
                super::guard::goes_again(&tab);
                if let Some(v) = self.views.get(&tab) {
                    let _ = v.load_url(&url);
                }
            }
            ShieldEv::UpgradeFailed(tab, host) => {
                let quiet = self.b.tab_locked(&tab);
                self.shield
                    .sh
                    .cfg
                    .write()
                    .unwrap()
                    .http_ok
                    .insert(host.clone());
                if quiet {
                    return;
                }
                self.toast(
                    "error",
                    &format!(
                        "Could not connect to {host} over HTTPS. Go to http://{host} again to continue without encryption."
                    ),
                );
            }
            ShieldEv::Lists => self.touch(),
        }
    }

    /// Shield commands. Returns true when handled (the caller then runs `finish`).
    pub(super) fn shield_cmd(&mut self, cmd: &Cmd) -> bool {
        match cmd {
            Cmd::ShieldSite { host, enabled } => {
                let Some(h) = clean_host(host) else {
                    self.toast("error", "Invalid host name");
                    return true;
                };
                let front = self.b.active_tab_id.as_deref();
                let secret = front.is_some_and(|t| self.is_private_tab(t));
                self.shield.sites_off_secret.retain(|x| *x != h);
                if !enabled && secret {
                    self.shield.sites_off_secret.push(h);
                } else {
                    self.shield.sites_off.retain(|x| *x != h);
                    if !enabled {
                        self.shield.sites_off.push(h);
                        self.shield.sites_off.sort();
                    }
                }
                let _ = self.store.kv_set(
                    SITES_KEY,
                    &serde_json::to_string(&self.shield.sites_off).unwrap_or_default(),
                );
                self.shield_sync();
                for v in self.shield.views.values() {
                    v.reset_cosmetic();
                }
            }
            Cmd::ShieldUpdateLists {} => {
                if self.shield.sh.is_custom() {
                    self.toast("info", "Using local test lists; nothing to download");
                } else if !self.b.settings.shields.enabled
                    && !self.b.sessions.iter().any(|s| s.shields == Some(true))
                {
                    self.toast(
                        "info",
                        "Ad blocking is off. Its lists are updated when you turn it on.",
                    );
                } else {
                    self.shield.sh.job(Job::Update);
                    self.toast("info", "Updating filter lists in the background");
                }
            }
            Cmd::ShieldSession {
                session_id,
                enabled,
            } => match self.b.session(session_id) {
                Some(_) => {
                    let of = |s: &&mut crate::model::Session| {
                        s.id == *session_id || s.home.as_ref() == Some(session_id)
                    };
                    for s in self.b.sessions.iter_mut().filter(of) {
                        s.shields = *enabled;
                    }
                    self.b.dirty = true;
                    self.shield_sync();
                }
                None => self.toast("error", "Unknown session"),
            },
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn hosts() {
        use super::clean_host;
        assert_eq!(clean_host(" Example.COM. ").as_deref(), Some("example.com"));
        assert_eq!(clean_host("127.0.0.1").as_deref(), Some("127.0.0.1"));
        assert_eq!(clean_host(""), None);
        assert_eq!(clean_host("a b"), None);
        assert_eq!(clean_host("http://x/"), None);
    }
}
