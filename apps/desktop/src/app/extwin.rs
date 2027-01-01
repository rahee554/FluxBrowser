//! Small windows that extensions ask for with `windows.create` or a sized `window.open` (OD-036). Only for pages of the
//! extension itself: there is no address bar, so a website never gets one.
use super::*;
use tao::{
    event_loop::EventLoopWindowTarget,
    platform::windows::WindowExtWindows,
    window::{WindowBuilder, WindowId},
};

/// What Chrome allows an extension window to be at least, and what fits on a small screen (logical px).
const MIN: (f64, f64) = (240.0, 160.0);
const MAX: (f64, f64) = (1600.0, 1000.0);
/// Open at the same time, over all accounts. More become tabs.
const MOST: usize = 5;

/// Before the id of who asks, in the list of limits: changes to a window count apart from new pages.
pub(super) const CHANGE: &str = "change ";

/// Asked for; the event loop builds it (only there can a window be made).
pub(super) struct Wanted {
    id: String,
    name: String,
    session: String,
    url: String,
    ask: crate::Ask,
}

pub(super) struct ExtWin {
    pub n: u64,
    pub ext_id: String,
    pub session: String,
    profile: String,
    env: Env,
    /// Before `win`: the view goes first.
    view: WebView,
    win: Window,
}

fn clamp(size: (f64, f64)) -> (f64, f64) {
    (size.0.clamp(MIN.0, MAX.0), size.1.clamp(MIN.1, MAX.1))
}

/// The extension a page belongs to.
pub(super) fn ext_of(url: &str) -> &str {
    url.strip_prefix("chrome-extension://")
        .and_then(|u| u.split('/').next())
        .unwrap_or("")
}

impl App {
    /// The caller has checked who asks. False: open it as a tab.
    pub(super) fn ext_want_window(&mut self, sid: &str, url: &str, ask: crate::Ask) -> bool {
        let room = self.xt.windows.len() + self.xt.wanted.len() < MOST;
        // A run without a window on screen must not put one there.
        if !room || self.headless.is_some() || self.b.session(sid).is_none_or(|s| s.temporary) {
            return false;
        }
        let id = ext_of(url);
        let Some(e) = self.xt.list.iter().find(|e| e.id == id) else {
            return false;
        };
        self.xt.wanted.push(Wanted {
            id: id.to_string(),
            name: e.name.clone(),
            session: sid.to_string(),
            url: url.to_string(),
            ask,
        });
        true
    }

    pub(super) fn ext_windows_hide(&self) {
        for w in &self.xt.windows {
            w.win.set_visible(false);
        }
    }

    pub fn ext_windows_open(&mut self, target: &EventLoopWindowTarget<Ev>) {
        for w in std::mem::take(&mut self.xt.wanted) {
            if !self.ext_may_run(&w.id, &w.session) {
                continue;
            }
            if let Err(e) = self.ext_build_window(target, w) {
                tracing::warn!("extension window failed: {e}");
                self.toast("error", "Could not open the window of the extension");
            }
        }
    }

    fn ext_build_window(
        &mut self,
        target: &EventLoopWindowTarget<Ev>,
        w: Wanted,
    ) -> Result<(), String> {
        let s = self.b.session(&w.session).ok_or("no session")?;
        let (profile, env) = (s.profile.clone(), Env::of(s, &self.b.settings.effective()));
        let size = (w.ask.width.unwrap_or(480.0), w.ask.height.unwrap_or(640.0));
        let (width, height) = clamp(size);
        // Where it asks to be, if its title bar can be reached there. Else in the middle of our window.
        let at = w.ask.at.and_then(|p| self.on_screen(p, width));
        let at = at.unwrap_or_else(|| {
            let (at, own) = (
                self.win.outer_position().unwrap_or_default(),
                self.win.outer_size(),
            );
            let scale = self.win.scale_factor();
            let mid = |p: i32, whole: u32, part: f64| {
                f64::from(p) + (f64::from(whole) - part * scale) / 2.0
            };
            let top = self.win.current_monitor().map_or(0, |m| m.position().y);
            let y = mid(at.y, own.height, height).max(f64::from(top));
            tao::dpi::PhysicalPosition::new(mid(at.x, own.width, width), y)
        });
        // As in Chrome a window like any other, with a button in the taskbar.
        let win = WindowBuilder::new()
            .with_title(&w.name)
            .with_theme(Some(self.win.theme()))
            .with_window_icon(crate::brand::window(self.b.settings.colour()))
            .with_inner_size(tao::dpi::LogicalSize::new(width, height))
            .with_position(at)
            .with_focused(!w.ask.quiet)
            .build(target)
            .map_err(|e| e.to_string())?;
        self.xt.pop_n += 1;
        let n = self.xt.pop_n;
        let origin = format!("chrome-extension://{}/", w.id);
        let view = self
            .views
            .build_ext_window(&win, &profile, &env, origin, n)
            .map_err(|e| e.to_string())?;
        crate::ext::wv::hook_window(&view, n, self.proxy.clone()).map_err(|e| e.to_string())?;
        view.load_url(&w.url).map_err(|e| e.to_string())?;
        if !w.ask.quiet {
            let _ = view.focus();
        }
        self.xt.windows.push(ExtWin {
            n,
            ext_id: w.id,
            session: w.session,
            profile,
            env,
            view,
            win,
        });
        Ok(())
    }

    /// `windows.update`: the window that shows this page, if there is one.
    fn ext_change_window(&mut self, sid: &str, url: &str, ask: Option<crate::Ask>) {
        let page = |u: &str| u.split('#').next().unwrap_or("").to_string();
        let same =
            |w: &&ExtWin| w.session == sid && w.view.url().is_ok_and(|u| page(&u) == page(url));
        let (Some(ask), Some(w)) = (ask, self.xt.windows.iter().find(same)) else {
            return;
        };
        let scale = w.win.scale_factor();
        if ask.width.or(ask.height).is_some() {
            let now: tao::dpi::LogicalSize<f64> = w.win.inner_size().to_logical(scale);
            let size = (
                ask.width.unwrap_or(now.width),
                ask.height.unwrap_or(now.height),
            );
            let (width, height) = clamp(size);
            w.win
                .set_inner_size(tao::dpi::LogicalSize::new(width, height));
        }
        if let Some(at) = ask.at.and_then(|p| self.on_screen(p, 200.0)) {
            w.win.set_outer_position(at);
        }
        if ask.change == Some(true) {
            w.win.set_minimized(false);
            w.win.set_focus();
        }
    }

    /// Where a place that an extension gave is, if the title bar of a window there can be reached. Each screen counts in
    /// its own scale.
    fn on_screen(&self, at: (f64, f64), width: f64) -> Option<tao::dpi::PhysicalPosition<f64>> {
        self.win.available_monitors().find_map(|m| {
            let (o, s, k) = (m.position(), m.size(), m.scale_factor());
            let (x, y) = (at.0 - f64::from(o.x) / k, at.1 - f64::from(o.y) / k);
            let (w, h) = (f64::from(s.width) / k, f64::from(s.height) / k);
            (x > 60.0 - width && x < w - 60.0 && y >= 0.0 && y < h - 60.0)
                .then(|| tao::dpi::PhysicalPosition::new(at.0 * k, at.1 * k))
        })
    }

    /// The user is in a window of this account.
    pub(super) fn ext_window_in_front(&self, sid: &str) -> bool {
        let mut own = self.xt.windows.iter().filter(|w| w.session == sid);
        own.any(|w| platform::in_front(w.win.hwnd()))
    }

    /// The user closed it with the cross.
    pub fn ext_window_closed(&mut self, id: WindowId) {
        self.xt.windows.retain(|w| w.win.id() != id);
    }

    pub(super) fn ext_window_close(&mut self, n: u64) {
        self.xt.windows.retain(|w| w.n != n);
        if let Some(i) = self.views.panels.iter().position(|p| p.n == n) {
            let p = self.views.panels.remove(i);
            self.finish();
            // Nothing the user types elsewhere may land in the page.
            if p.has_keys.get() {
                self.views.focus_page(self.b.active_tab_id.as_deref());
            }
        }
    }

    /// The limit for new pages, and a wider one for changes to a window that is there.
    pub(super) fn may_ask(&mut self, from: &str, ask: &Option<crate::Ask>) -> bool {
        if !crate::Ask::changes(ask) {
            return self.may_open(from);
        }
        self.may_ask_ext(from)
    }

    /// The wider limit, also for pages an extension opens with its key: no website can.
    pub(super) fn may_ask_ext(&mut self, from: &str) -> bool {
        self.popups
            .entry(format!("{CHANGE}{from}"))
            .or_insert_with(|| RateLimiter::new(10, Duration::from_secs(5)))
            .allow(Instant::now())
    }

    /// Whether an extension is on for this account.
    pub(super) fn ext_may_run(&self, id: &str, sid: &str) -> bool {
        // Nothing of a locked profile is on the screen.
        let open = self.b.session(sid).is_some_and(|s| !s.locked());
        let sid = self.b.account(sid);
        let isolated = self.b.isolated(&sid);
        let mut list = self.xt.list.iter();
        open && list.any(|e| e.id == id && e.runs_in(&sid, isolated))
    }

    /// A window ends with its extension and its account, and when the account gets another connection.
    pub(super) fn ext_windows_check(&mut self) {
        if self.xt.windows.is_empty() {
            return;
        }
        let eff = self.b.settings.effective();
        let all = std::mem::take(&mut self.xt.windows);
        let keep = |w: &ExtWin| {
            let s = self.b.session(&w.session);
            s.is_some_and(|s| s.profile == w.profile && Env::of(s, &eff) == w.env)
                && self.ext_may_run(&w.ext_id, &w.session)
        };
        self.xt.windows = all.into_iter().filter(keep).collect();
    }

    /// Something in window `n` asks for another page. `None`: there is no such window.
    pub(super) fn ext_window_asks(
        &mut self,
        n: u64,
        url: &str,
        size: Option<crate::Ask>,
        own_page: bool,
    ) -> Option<()> {
        // The side panels are asked the same way.
        let win = self.xt.windows.iter().find(|w| w.n == n);
        let win = win.map(|w| (&w.session, &w.ext_id, &w.profile));
        let panel = self.views.panels.iter().find(|p| p.n == n);
        let of = win.or(panel.map(|p| (&p.session, &p.ext_id, &p.profile)));
        let (sid, id, profile) = of.map(|(s, i, p)| (s.clone(), i.clone(), p.clone()))?;
        let (clean, worker) = crate::ext::worker::from_worker(url);
        // Reported twice: by the view, and once more when its own document asks (`hook_window`). Only that one counts.
        let bare = clean.starts_with("chrome-extension://") && !worker;
        if bare && !own_page {
            return Some(());
        }
        if (worker && self.ext_quiet(&profile)) || !self.may_ask(&profile, &size) {
            return Some(());
        }
        // A worker is reported as the page in front, so this may be another extension: that one needs its key.
        let keyed = crate::ext::worker::own_page(clean, |id| self.xt.page_key(id));
        let (page, own) = match keyed {
            Some((id, page)) => {
                let on = self.ext_may_run(&id, &sid);
                (page, on)
            }
            None => (clean.to_string(), own_page && ext_of(clean) == id),
        };
        self.ext_open_for(&sid, &page, own, size);
        Some(())
    }

    /// Open `url` for an account: a page of an extension (`own`, checked by the caller) or a website.
    pub(super) fn ext_open_for(
        &mut self,
        sid: &str,
        url: &str,
        own: bool,
        size: Option<crate::Ask>,
    ) {
        let (url, _) = crate::ext::worker::split_web_key(url);
        let (url, behind) = crate::ext::worker::split_behind(url);
        let web = url.starts_with("http");
        if !allowed_nav(url) || !(web || own || url == crate::browser::BLANK) {
            return;
        }
        if let Some(what) = size.and_then(|s| s.panel) {
            if own {
                self.ext_panel_ask(sid, url, what);
            }
            return;
        }
        if own && crate::Ask::changes(&size) {
            return self.ext_change_window(sid, url, size);
        }
        if own && size.is_some_and(|s| self.ext_want_window(sid, url, s)) {
            return;
        }
        let mode = Some(SessionMode::Existing);
        let to = web.then_some(url);
        let r = if behind {
            self.b.open_behind(to, mode, Some(sid), None, now_ms())
        } else {
            self.b.new_tab(to, mode, Some(sid), None, now_ms())
        };
        if let (crate::browser::BLANK, Ok(tab)) = (url, &r) {
            self.views.real.insert(tab.clone());
        }
        if let (false, Ok(tab)) = (own, &r) {
            self.ext_made(tab);
        }
        if let (true, Ok(tab)) = (own, &r) {
            self.b.set_url(tab, url);
        }
        self.report(r);
        self.finish();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_has_a_sane_size() {
        assert_eq!(clamp((480.0, 630.0)), (480.0, 630.0));
        assert_eq!(clamp((1.0, 0.0)), MIN);
        assert_eq!(clamp((99_999.0, 99_999.0)), MAX);
    }

    #[test]
    fn only_an_extension_page_names_an_extension() {
        let id = "a".repeat(32);
        assert_eq!(ext_of(&format!("chrome-extension://{id}/p.html?x#y")), id);
        assert_eq!(ext_of("https://site.example/chrome-extension://a/"), "");
    }
}
