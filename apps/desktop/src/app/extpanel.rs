//! Side panels of extensions (OD-038): the extension's own page, docked beside a tab or beside all tabs of an account.
//! Like its windows it has no IPC and can go nowhere else. The UI keeps the room for it and draws its title and cross.
use super::*;
use crate::{webviews::ExtPanel, Panel};

/// Kept at the same time, over all tabs. The oldest one out of sight goes first.
const MOST: usize = 6;
/// A press of its button or shortcut lets the panel take the keyboard for this long.
const PRESSED: Duration = Duration::from_secs(5);
/// The user closed it: for this long only a press brings it back.
const SHUT: Duration = Duration::from_secs(30);

/// The same page, whatever comes after `#`.
fn page(url: &str) -> &str {
    url.split('#').next().unwrap_or("")
}

impl App {
    /// Its button, shortcut or popup was used just now. Each use counts once.
    fn ext_pressed(&mut self, id: &str) -> bool {
        let p = self.xt.pressed.take_if(|(e, _)| e == id);
        p.is_some_and(|(_, at)| at.elapsed() < PRESSED)
    }

    /// The caller has checked who asks.
    pub(super) fn ext_panel_ask(&mut self, sid: &str, url: &str, what: Panel) {
        let id = super::extwin::ext_of(url).to_string();
        // Beside the tab in front only: nothing opens where the user is not.
        let tab = self.b.active_tab_id.clone().filter(|t| {
            let here = self.b.tab(t).is_some_and(|t| t.session_id == sid);
            here && !self.b.tab_locked(t)
        });
        let private = self.b.session(sid).is_none_or(|s| s.temporary);
        let Some(tab) = tab.filter(|_| !private && self.ext_may_run(&id, sid)) else {
            tracing::info!("side panel not opened: its account is not in front");
            return;
        };
        let on = self.views.panel_on;
        if matches!(what, Panel::Close | Panel::CloseTab) {
            let all = what == Panel::Close;
            let goes = |p: &ExtPanel| Some(p.n) == on && p.ext_id == id;
            let ends = |p: &ExtPanel| goes(p) && (all || p.tab.is_some());
            let panels = &mut self.views.panels;
            let typing = panels.iter().any(|p| ends(p) && p.has_keys.get());
            panels.retain(|p| !ends(p));
            self.finish();
            if typing {
                self.views.focus_page(self.b.active_tab_id.as_deref());
            }
            return;
        }
        let pressed = self.ext_pressed(&id);
        self.xt.panel_shut.retain(|_, at| at.elapsed() < SHUT);
        let shut = self.xt.panel_shut.contains_key(&id);
        let tab = (what == Panel::Tab).then_some(tab);
        let same = |p: &ExtPanel| p.session == sid && p.tab == tab;
        // By itself it opens where there is room: never over the panel of another extension, nor in the place of one that is
        // out of sight now.
        let other = self.ext_panel_shown().is_some_and(|p| p != id)
            || self.views.panels.iter().any(|p| same(p) && p.ext_id != id);
        if !pressed && (shut || other) {
            tracing::info!("side panel not opened: nobody asked for it");
            return;
        }
        let focus = pressed.then(|| Instant::now() + PRESSED);
        if let Some(p) = self
            .views
            .panels
            .iter_mut()
            .find(|p| same(p) && p.ext_id == id)
        {
            if page(&p.url) != page(url) {
                p.url = url.to_string();
                let _ = p.view.load_url(url);
            }
            p.focus = focus;
        } else {
            self.views.panels.retain(|p| !same(p));
            if let Err(e) = self.ext_panel_build(sid, &id, url, tab, focus) {
                tracing::warn!("side panel failed: {e}");
                self.toast("error", "Could not open the side panel of the extension");
            }
        }
        self.finish();
    }

    fn ext_panel_build(
        &mut self,
        sid: &str,
        id: &str,
        url: &str,
        tab: Option<String>,
        focus: Option<Instant>,
    ) -> Result<(), String> {
        let s = self.b.session(sid).ok_or("no session")?;
        let (profile, env) = (s.profile.clone(), Env::of(s, &self.b.settings.effective()));
        self.xt.pop_n += 1;
        let n = self.xt.pop_n;
        let view = self
            .views
            .build_panel(&self.win, &profile, &env, id, n)
            .map_err(|e| e.to_string())?;
        let has_keys =
            crate::ext::wv::hook_panel(&view, n, self.proxy.clone()).map_err(|e| e.to_string())?;
        view.load_url(url).map_err(|e| e.to_string())?;
        if self.views.panels.len() >= MOST {
            let on = self.views.panel_on;
            if let Some(old) = self.views.panels.iter().position(|p| Some(p.n) != on) {
                self.views.panels.remove(old);
            }
        }
        self.views.panels.push(ExtPanel {
            n,
            ext_id: id.to_string(),
            session: sid.to_string(),
            profile,
            env,
            tab,
            url: url.to_string(),
            focus,
            has_keys,
            view,
            at: None,
        });
        Ok(())
    }

    /// The user closed the one on screen.
    pub(super) fn ext_panel_close(&mut self) {
        let on = self.views.panel_on;
        if let Some(i) = self.views.panels.iter().position(|p| Some(p.n) == on) {
            let p = self.views.panels.remove(i);
            self.xt.pressed = None;
            self.xt.panel_shut.insert(p.ext_id, Instant::now());
            self.views.focus_page(self.b.active_tab_id.as_deref());
        }
        self.finish();
    }

    /// The button of an extension whose panel is on screen closes it.
    pub(super) fn ext_panel_toggle(&mut self, id: &str) -> bool {
        let shown = self.ext_panel_shown().as_deref() == Some(id);
        if shown {
            self.ext_panel_close();
        }
        shown
    }

    /// The extension whose panel belongs beside the tab in front.
    pub(super) fn ext_panel_shown(&self) -> Option<String> {
        let on = self.views.panel_on?;
        let p = self.views.panels.iter().find(|p| p.n == on)?;
        Some(p.ext_id.clone())
    }

    /// A panel ends with its tab, its extension and its account, and when the account gets another connection.
    pub(super) fn ext_panels_check(&mut self) {
        self.ext_keys_check();
        if self.views.panels.is_empty() {
            self.views.panel_on = None;
            return;
        }
        let eff = self.b.settings.effective();
        let all = std::mem::take(&mut self.views.panels);
        let keep = |p: &ExtPanel| {
            let s = self.b.session(&p.session);
            let tab = p.tab.as_ref();
            s.is_some_and(|s| s.profile == p.profile && Env::of(s, &eff) == p.env)
                && self.ext_may_run(&p.ext_id, &p.session)
                && tab.is_none_or(|t| self.b.tab(t).is_some_and(|t| t.session_id == p.session))
        };
        let keep: Vec<_> = all.into_iter().filter(keep).collect();
        let front = self.b.active_tab_id.as_deref();
        let front = front.filter(|t| !self.b.tab_locked(t));
        let sid = front.and_then(|t| self.b.tab(t)).map(|t| &t.session_id);
        let all = keep.iter().map(|p| (p.tab.as_deref(), p.session.as_str()));
        let on = pick(all, front, sid.map(String::as_str));
        self.views.panel_on = on.map(|i| keep[i].n);
        self.views.panels = keep;
    }

    /// Shortcuts are those of the extensions that run in the tab in front.
    fn ext_keys_check(&self) {
        let front = self.b.active_tab_id.as_deref();
        let sid = front
            .filter(|t| !self.b.tab_locked(t))
            .and_then(|t| self.b.tab(t))
            .map(|t| t.session_id.as_str())
            .filter(|s| self.b.session(s).is_some_and(|s| !s.temporary));
        let runs = |e: &&crate::ext::Ext| sid.is_some_and(|s| self.ext_may_run(&e.id, s));
        // Another tab is in front, or the interface has just started: nobody waits for keys.
        if front.is_none_or(|t| self.b.tab(t).is_none_or(|t| t.url != "about:settings")) {
            crate::ext::keys::ASKING.store(false, std::sync::atomic::Ordering::Relaxed);
        }
        crate::ext::keys::set(self.xt.list.iter().filter(runs));
    }
}

/// Which of the panels (tab, account) belongs beside tab `front` of account `sid`: its own goes before one for all tabs.
fn pick<'a>(
    all: impl Iterator<Item = (Option<&'a str>, &'a str)> + Clone,
    front: Option<&str>,
    sid: Option<&str>,
) -> Option<usize> {
    let sid = sid.filter(|_| front.is_some())?;
    let here = |(tab, s): (Option<&str>, &str)| s == sid && (tab.is_none() || tab == front);
    all.clone()
        .position(|p| p.0.is_some() && here(p))
        .or_else(|| all.clone().position(here))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_panel_stays_with_its_tab_and_its_account() {
        let all = [(None, "a"), (Some("1"), "a"), (Some("2"), "b")];
        let on = |tab, sid| pick(all.iter().copied(), tab, sid);
        assert_eq!(on(Some("1"), Some("a")), Some(1), "its own first");
        assert_eq!(on(Some("3"), Some("a")), Some(0), "the one for all tabs");
        assert_eq!(on(Some("2"), Some("b")), Some(2));
        assert_eq!(on(Some("4"), Some("b")), None, "not from another account");
        // A tab that moved to another account does not take a panel with it.
        assert_eq!(on(Some("1"), Some("b")), None);
        // Nothing in front, or a locked tab.
        assert_eq!(on(None, None), None);
        assert_eq!(on(None, Some("a")), None);
    }
}
