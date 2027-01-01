//! Step aside (OD-050): while a game or another program fills the screen, the tabs rest. Sound, calls, downloads, sites that
//! bring messages, and what the user set to stay awake go on. The tab in front rests too, unless Flux is still in view on
//! another screen.
use super::*;
use crate::perf::{self, Facts, Stage};
use std::collections::HashSet;

/// How long the other program must fill the screen first.
const AFTER: Duration = Duration::from_secs(8);
/// How often Flux looks whether it may come back.
const LOOK: Duration = Duration::from_millis(500);

#[derive(Default)]
pub struct Aside {
    /// Since when another program fills a screen.
    since: Option<Instant>,
    on: bool,
    /// Tabs paused here. The one in front may be among them.
    paused: HashSet<String>,
    /// Asked whether a call runs in them, or answered that one does.
    asked: HashSet<String>,
    /// Flux itself is not in view.
    covered: bool,
}

impl Aside {
    /// The answer about a call is for this module.
    pub fn waits(&self, id: &str) -> bool {
        self.on && self.asked.contains(id)
    }

    /// This tab was paused here and has to stay so, whatever else would wake it.
    pub fn rests(&self, id: &str) -> bool {
        self.on && self.paused.contains(id)
    }
}

impl App {
    pub(super) fn aside_tick(&mut self, playing: &[String]) {
        let on = self.b.settings.memory_saver.step_aside
            && self.b.settings.memory_saver.timers().is_some()
            && self.headless != Some(true);
        let over = on
            .then(|| platform::full_screen_over(self.win_handle()))
            .flatten();
        let Some(same_screen) = over else {
            return self.aside_end();
        };
        let since = *self.aside.since.get_or_insert_with(Instant::now);
        if since.elapsed() < AFTER {
            return;
        }
        let covered = same_screen || self.win.is_minimized();
        if !self.aside.on {
            self.aside.on = true;
            tracing::info!("another program fills the screen: tabs rest");
            self.aside_wait();
        } else if self.aside.covered && !covered {
            // Flux is in view again beside it.
            return self.aside_end();
        }
        self.aside.covered = covered;
        for id in self.views.ids() {
            if self.aside.asked.contains(&id) || !self.may_rest(&id, playing) {
                continue;
            }
            if self.ask_call(&id) {
                self.aside.asked.insert(id);
            }
        }
    }

    fn win_handle(&self) -> isize {
        tao::platform::windows::WindowExtWindows::hwnd(&self.win)
    }

    /// As `hold`, but pinned tabs rest as well, and the one in front if nobody can see it.
    fn may_rest(&self, id: &str, playing: &[String]) -> bool {
        let front = self.b.is_on_screen(id);
        let Some(t) = self.b.tab(id).filter(|_| !self.b.tab_locked(id)) else {
            return false;
        };
        // Of tabs side by side all or none would have to rest; they go on.
        if front && (!self.aside.covered || self.b.on_screen().len() > 1) {
            return false;
        }
        let state = match t.state {
            TabState::Active => TabState::Background,
            s => s,
        };
        let stage = self.perf.tabs.get(id).map(|t| t.1);
        stage != Some(Stage::Suspended)
            && !self.perf.pending.contains_key(id)
            && !self.perf.refused.contains_key(id)
            && t.sleep_after.is_none()
            && !self.brings_messages(id)
            && !self.net.agent.recent(id)
            && perf::block_reason(&Facts {
                state,
                active: false,
                pinned: false,
                keep_awake: t.keep_awake,
                never_host: perf::is_never(&t.url, &self.b.settings.memory_saver.never_freeze),
                playing: playing.contains(&id.to_string()),
                capturing: self.capturing(id),
                downloading: self.perf.downloads.get(id).is_some_and(|n| *n > 0),
            })
            .is_none()
    }

    /// No call runs in this page. It may all be over by now, or music may have begun.
    pub(super) fn aside_rest(&mut self, id: &str, playing: &[String]) {
        if !self.may_rest(id, playing) {
            return;
        }
        self.aside.paused.insert(id.to_string());
        if self.b.is_on_screen(id) {
            // The engine only pauses a page that is hidden.
            self.views.held = true;
            self.finish();
        }
        self.freeze_now(id, false);
    }

    /// Look often while the tabs rest: the page has to be there when the user is.
    fn aside_wait(&self) {
        let px = self.proxy.clone();
        std::thread::spawn(move || {
            std::thread::sleep(LOOK);
            let _ = px.send_event(Ev::AsideLook);
        });
    }

    pub(super) fn aside_check(&mut self) {
        if !self.aside.on {
            return;
        }
        let over = platform::full_screen_over(self.win_handle());
        if over.is_none() || (over == Some(false) && !self.win.is_minimized() && self.aside.covered)
        {
            self.aside_end();
        }
    }

    pub(super) fn aside_look(&mut self) {
        self.aside_check();
        if self.aside.on {
            self.aside_wait();
        }
    }

    /// The page in front goes on at once. The others stay paused until they are opened or `saver_tick` wakes them.
    pub(super) fn aside_end(&mut self) {
        let was = std::mem::take(&mut self.aside);
        if !was.on {
            return;
        }
        tracing::info!("the screen is free: {} tab(s) had rested", was.paused.len());
        if was.covered && self.ui_ready {
            self.views.held = false;
        }
        self.finish();
    }
}
