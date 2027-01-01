//! Smart cache cleaning, memory saver, idle-with-snapshot and the task manager (docs/EDITIONS.md,
//! docs/MEMORY.md). Everything runs on the UI thread from `tick` (every ~5 s) and from events; only the
//! folder-size scans and the process sampler use background threads.
use super::*;
use crate::habits::LEFT_S;
use crate::ipc::LifeAction;
use crate::perf::{self, Facts, Pend, Stage};
use crate::procs;
use std::{cell::Cell, rc::Rc};

const THUMB_W: u32 = 240;
/// Too few points to read or recognise anything (also `SOFT_W` in ui/src/lib/shots.svelte.ts).
pub(super) const BLUR_W: u32 = 24;

/// The first walk over the cache folder waits, so that it does not compete with the first pages.
const FIRST_SCAN: Duration = Duration::from_secs(60);
/// How long the process map is good enough while nobody looks at it.
const MAP_FRESH: Duration = Duration::from_secs(60);

thread_local! {
    /// When the process map last arrived (UI thread only).
    static MAPPED: Cell<Option<Instant>> = const { Cell::new(None) };
}

/// Ask WebView2 again which process runs what? `age` is that of the map, None = there is none.
fn map_needed(looked_at: bool, pressed: bool, age: Option<Duration>) -> bool {
    looked_at || pressed || age.is_none_or(|a| a >= MAP_FRESH)
}

/// Tabs whose website may show notifications (ids only).
const NOTIFIES_KEY: &str = "notifies";
/// What habits.rs knows of each website.
const HABITS_KEY: &str = "habits";

/// Stops what plays in a page and takes its small windows away.
const QUIET_JS: &str = "try{document.querySelectorAll('video,audio').forEach(m=>m.pause());\
document.pictureInPictureElement&&document.exitPictureInPicture();\
window.documentPictureInPicture?.window?.close();navigator.mediaSession.metadata=null}catch{}";

impl App {
    pub(super) fn in_front(&self) -> bool {
        use tao::platform::windows::WindowExtWindows;
        platform::in_front(self.win.hwnd())
    }

    /// Called from `tick`.
    pub(super) fn perf_tick(&mut self, playing: &[String]) {
        let now = Instant::now();
        if self.perf.ask_again > 0 {
            self.perf.ask_again -= 1;
            self.recheck_notifies();
        }
        let due = match self.perf.last_scan {
            None => self.perf.born.elapsed() >= FIRST_SCAN,
            Some(t) => now - t >= perf::SCAN_EVERY,
        };
        if due {
            self.perf.last_scan = Some(now);
            if let Some(root) = self.perf.root.clone() {
                let px = self.proxy.clone();
                std::thread::spawn(move || {
                    let _ = px.send_event(Ev::CacheSize(perf::cache_size_mb(&root), None));
                });
            }
        }
        let c = &self.b.settings.cache;
        if c.smart_clean && now - self.perf.last_trim >= perf::TRIM_EVERY {
            let keep = c.keep_minutes;
            self.cache_trim(keep);
        }
        // Abandon idles whose page never answered; forget state of closed tabs.
        let stuck: Vec<String> = self
            .perf
            .pending
            .iter()
            .filter(|(_, p)| now - p.since >= perf::SNAP_TIMEOUT)
            .map(|(id, _)| id.clone())
            .collect();
        for id in stuck {
            self.idle_abort(&id);
        }
        self.perf.restore.retain(|_, (_, until)| now < *until);
        let tabs: Vec<String> = self.b.tabs.iter().map(|t| t.id.clone()).collect();
        self.perf.saved.retain(|id, _| tabs.contains(id));
        self.snap_purge();
        self.cdp_sweep();
        self.perf.tab_mem.retain(|id, _| tabs.contains(id));
        self.perf.manual.retain(|id| tabs.contains(id));
        self.perf.notifies.retain(|id| tabs.contains(id));
        self.perf.records.retain(|id| tabs.contains(id));
        self.perf.unread.retain(|id, _| tabs.contains(id));
        self.wake_messengers();
        self.perf.downloads.retain(|id, _| tabs.contains(id));
        self.perf.retry_after.retain(|_, t| now < *t);
        // Memory sample for the saver (the task manager runs its own 2 s sampler while open).
        let every = match self.quiet() {
            true => perf::QUIET_EVERY,
            false => perf::PRESSURE_EVERY,
        };
        if !self.perf.tm_on && self.perf.last_sample.is_none_or(|t| now - t >= every) {
            self.perf.last_sample = Some(now);
            procs::once(self.proxy.clone());
        }
        self.saver_tick(playing);
    }

    /// Drop cached files older than `keep_min` minutes from every live profile. Returns how many
    /// profiles were asked. Only DISK_CACHE (and optionally CACHE_STORAGE) are ever cleared.
    pub(super) fn cache_trim(&mut self, keep_min: u32) -> usize {
        let cs = self.b.settings.cache.trim_cachestorage;
        self.cache_clear(keep_min, cs, false)
    }

    /// `full` = "Clear cache (keep logins)": everything cached, also for profiles without a live
    /// view, and a toast with the freed size.
    fn cache_clear(&mut self, keep_min: u32, cs: bool, full: bool) -> usize {
        self.perf.last_trim = Instant::now();
        let end = now_ms() as f64 / 1000.0 - keep_min as f64 * 60.0;
        // Last known size: walking the cache tree here would block the UI thread.
        let before = self.perf.cache_mb;
        let mut live: Vec<String> = self.views.live().map(|(_, p, _)| p.to_string()).collect();
        live.sort();
        live.dedup();
        let views = self.views.one_view_per_profile();
        let left = Rc::new(Cell::new(views.len()));
        let finish = {
            let (px, root) = (self.proxy.clone(), self.perf.root.clone());
            Rc::new(move || {
                // Chromium deletes the files shortly after the call completes.
                let (px, root, live) = (px.clone(), root.clone(), live.clone());
                std::thread::spawn(move || {
                    let Some(root) = root else { return };
                    if full {
                        perf::clear_dead_caches(&root, &live);
                    }
                    std::thread::sleep(Duration::from_secs(2));
                    let after = perf::cache_size_mb(&root);
                    let _ = px.send_event(Ev::CacheSize(after, before));
                    if full {
                        let msg = match before {
                            Some(b) => format!(
                                "Cache cleared: freed {:.0} MB. Logins are kept.",
                                (b - after).max(0.0)
                            ),
                            None => "Cache cleared. Logins are kept.".to_string(),
                        };
                        let _ = px.send_event(Ev::Toast("info", msg));
                    }
                });
            })
        };
        let mut n = 0;
        for v in views {
            let (done, fin) = (left.clone(), finish.clone());
            let r = platform::clear_cache(v, cs, end, move |res| {
                if let Err(e) = res {
                    tracing::warn!("cache clear failed: {e}");
                }
                done.set(done.get() - 1);
                if done.get() == 0 {
                    fin();
                }
            });
            match r {
                Ok(()) => n += 1,
                Err(e) => {
                    tracing::warn!("cache clear not started: {e}");
                    left.set(left.get() - 1);
                }
            }
        }
        if left.get() == 0 {
            finish();
        }
        tracing::info!("cache clear: {n} profile(s), keep {keep_min} min, full={full}");
        n
    }

    pub(super) fn cache_clear_keep_logins(&mut self) {
        self.cache_clear(0, true, true);
    }

    pub(super) fn cache_size_event(&mut self, mb: f64, before: Option<f64>) {
        if let Some(b) = before {
            self.perf.freed_mb += (b - mb).max(0.0);
        }
        self.perf.cache_mb = Some(mb);
    }

    fn set_stage(&mut self, id: &str, to: Stage) {
        self.perf.refused.remove(id);
        if to == Stage::Suspended {
            self.agent_still(id);
        }
        let Some(v) = self.views.get(id) else { return };
        let from = self.perf.tabs.get(id).map_or(Stage::Normal, |t| t.1);
        if from == Stage::Suspended && to != Stage::Suspended {
            platform::resume(v);
        }
        match to {
            Stage::Normal => platform::set_memory_low(v, false),
            Stage::Low => platform::set_memory_low(v, true),
            Stage::Suspended => {
                platform::set_memory_low(v, true);
                let (px, tid) = (self.proxy.clone(), id.to_string());
                platform::try_suspend(v, move || {
                    let _ = px.send_event(Ev::PauseRefused(tid.clone()));
                });
            }
        }
        if let Some(t) = self.perf.tabs.get_mut(id) {
            t.1 = to;
        }
        if from == Stage::Suspended && to != Stage::Suspended {
            self.ask_notifies(id); // its site may have got the permission meanwhile
        }
        self.b.set_saver_state(
            id,
            match to {
                Stage::Normal => TabState::Background,
                Stage::Low => TabState::Trimmed,
                Stage::Suspended => TabState::Frozen,
            },
        );
    }

    /// The page goes on, so it is not shown as paused. `saver_tick` tries again.
    pub(super) fn pause_refused(&mut self, id: &str) {
        let paused = (self.perf.tabs.get(id)).is_some_and(|t| t.1 == Stage::Suspended);
        if !paused || self.perf.pending.contains_key(id) {
            return; // the user came back to it, or it is being put to sleep
        }
        tracing::info!("the engine did not pause tab {id}; trying again later");
        self.set_stage(id, Stage::Low);
        let at = Instant::now() + perf::PAUSE_AGAIN;
        self.perf.refused.insert(id.to_string(), at);
        self.finish();
    }

    /// Ask the page whether a call runs in it: only it knows, and a silent call plays no sound.
    pub(super) fn ask_call(&self, id: &str) -> bool {
        let (px, t) = (self.proxy.clone(), id.to_string());
        let js = "typeof window.__dlRtc==='function'?window.__dlRtc():0";
        self.views.get(id).is_some_and(|v| {
            v.evaluate_script_with_callback(js, move |r| {
                let _ = px.send_event(Ev::NoCall(t.clone(), r.trim() == "0"));
            })
            .is_ok()
        })
    }

    pub(super) fn pause_answer(&mut self, id: &str, no_call: bool) {
        let playing = self.views.playing();
        if no_call && self.aside.waits(id) {
            return self.aside_rest(id, &playing);
        }
        // The user may have come back to it, or it is being put to sleep.
        let rests = (self.perf.tabs.get(id)).is_some_and(|t| t.1 != Stage::Suspended);
        if !rests || self.perf.pending.contains_key(id) || self.block(id, &playing).is_some() {
            return;
        }
        if no_call {
            self.set_stage(id, Stage::Suspended);
            self.finish();
        } else {
            let at = Instant::now() + perf::PAUSE_AGAIN;
            self.perf.refused.insert(id.to_string(), at);
        }
    }

    pub(super) fn capturing(&self, id: &str) -> bool {
        self.net.tabs.get(id).is_some_and(|n| n.capture) || self.perf.records.contains(id)
    }

    /// Why this tab must stay as it is (None = may be frozen / put to sleep). `hold`, or it waits for messages.
    fn block(&self, id: &str, playing: &[String]) -> Option<&'static str> {
        let talks = || self.waits_for_messages(id).then_some("waits for messages");
        self.hold(id, playing).or_else(talks)
    }

    /// Its site sends messages, which a paused page does not receive (OD-041).
    fn waits_for_messages(&self, id: &str) -> bool {
        // In the secret profile "Notifications while it is locked" asks for it too: only a loaded page can bring any.
        let behind = || {
            let s = self.b.secret().and_then(crate::model::Session::secret);
            s.is_some_and(|s| s.notify_locked)
                && self.b.tab(id).is_some_and(|t| self.b.is_secret_tab(t))
        };
        (self.b.settings.memory_saver.messengers || behind()) && self.brings_messages(id)
    }

    pub(super) fn brings_messages(&self, id: &str) -> bool {
        self.b.tab(id).is_some_and(|t| {
            self.perf.notifies.contains(id) || perf::is_never(&t.url, &perf::messengers())
        })
    }

    /// Something new arrived in this tab. No dot while the user looks at it.
    pub(super) fn news(&mut self, id: &str) {
        let Some(t) = self.b.tab(id) else { return };
        let looks = self.in_front() && self.b.page_on_screen(id);
        if !looks
            && t.workspace_id != crate::browser::AGENT_SPACE
            && crate::notify::may_tell(&t.session_id)
            && self.b.set_news(id, true)
        {
            self.finish();
        }
    }

    /// The same from the title: notifications of a service worker never reach Flux.
    pub(super) fn title_news(&mut self, id: &str, title: &str) {
        if !self.brings_messages(id) {
            return;
        }
        let before = self.perf.unread.entry(id.to_string()).or_default();
        match crate::notify::title_says(before, title) {
            Some(true) => self.news(id),
            Some(false) => {
                self.b.set_news(id, false);
            }
            None => {}
        }
    }

    /// The user is back at the window: what is on screen is seen.
    pub(super) fn seen(&mut self) {
        let ids: Vec<String> = self
            .b
            .tabs
            .iter()
            .filter(|t| t.news)
            .map(|t| t.id.clone())
            .collect();
        for id in ids {
            if self.in_front() && self.b.page_on_screen(&id) {
                self.b.set_news(&id, false);
            }
        }
    }

    /// These run on behind the lock, with as little memory as the engine can do with.
    pub(super) fn rest_behind_lock(&mut self, ids: &[String]) {
        for id in ids {
            if self.views.get(id).is_none() {
                continue;
            }
            let new = (Instant::now(), Stage::Normal);
            self.perf.tabs.insert(id.clone(), new);
            self.set_stage(id, Stage::Low);
            // Nothing of it stays in the media keys, on the lock screen of Windows or in a window over the others.
            if let Some(v) = self.views.get(id) {
                let _ = v.evaluate_script(QUIET_JS);
            }
        }
    }

    /// After the start such a tab is only a name in the bar. Load those few, out of sight.
    fn wake_messengers(&mut self) {
        if self.perf.woke || !self.ui_ready || self.perf.born.elapsed() < perf::WAKE_AFTER {
            return;
        }
        self.perf.woke = true;
        let ids: Vec<String> = self
            .b
            .tabs
            .iter()
            .filter(|t| t.state == crate::model::TabState::Unloaded)
            .filter(|t| t.workspace_id != crate::browser::AGENT_SPACE)
            .filter(|t| !self.b.tab_locked(&t.id) && self.waits_for_messages(&t.id))
            .map(|t| t.id.clone())
            .take(perf::WAKE_MAX)
            .collect();
        if !self.b.wake(&ids).is_empty() {
            tracing::info!("{} messaging tab(s) loaded after the start", ids.len());
            self.finish();
        }
    }

    /// Ask the page whether the user lets it show notifications. The answer only keeps the tab running.
    pub(super) fn ask_notifies(&mut self, id: &str) {
        let Some(v) = self.views.get(id) else { return };
        let (px, tab) = (self.proxy.clone(), id.to_string());
        // An error page or an empty one (offline at the start) says nothing about the website.
        let js = "/^http/.test(location.protocol)&&window.Notification?Notification.permission:''";
        let _ = v.evaluate_script_with_callback(js, move |r| {
            if r.len() > 2 && r.starts_with('"') {
                let _ = px.send_event(Ev::Notifies(tab.clone(), r == "\"granted\""));
            }
        });
    }

    pub(super) fn notifies(&mut self, id: String, yes: bool) {
        let changed = match yes {
            true => self.perf.notifies.insert(id.clone()),
            false => self.perf.notifies.remove(&id),
        };
        // What its title said before Flux knew that the site brings messages.
        if yes
            && changed
            && let Some(title) = self.b.tab(&id).map(|t| t.title.clone())
        {
            self.title_news(&id, &title);
        }
        if changed {
            // For the next start: only which tabs, and none of a private or secret session.
            let kept = |id: &&String| {
                let s = self.b.tab(id).and_then(|t| self.b.session(&t.session_id));
                s.is_some_and(|s| !s.discreet())
            };
            let ids: Vec<&String> = self.perf.notifies.iter().filter(kept).collect();
            let v = serde_json::to_string(&ids).unwrap_or_default();
            if let Err(e) = self.store.kv_set(NOTIFIES_KEY, &v) {
                tracing::warn!("messaging tabs not saved: {e}");
            }
        }
    }

    /// A permission was changed: a site may have got it, or lost it. A paused page is asked when it goes on (`set_stage`).
    pub(super) fn recheck_notifies(&mut self) {
        let paused = |t: &&crate::model::Tab| matches!(t.state, TabState::Frozen);
        let awake = self.b.tabs.iter().filter(|t| !paused(t));
        let ids: Vec<String> = awake.map(|t| t.id.clone()).collect();
        for id in ids {
            self.ask_notifies(&id);
        }
    }

    pub(super) fn load_notifies(&mut self) {
        if let Ok(Some(v)) = self.store.kv_get(NOTIFIES_KEY) {
            self.perf.notifies = serde_json::from_str(&v).unwrap_or_default();
        }
    }

    fn hold(&self, id: &str, playing: &[String]) -> Option<&'static str> {
        let t = self.b.tab(id)?;
        let r = perf::block_reason(&Facts {
            state: t.state,
            active: self.is_active(id),
            pinned: t.pinned,
            keep_awake: t.keep_awake,
            never_host: perf::is_never(&t.url, &self.b.settings.memory_saver.never_freeze),
            playing: playing.contains(&id.to_string()),
            capturing: self.capturing(id),
            downloading: self.perf.downloads.get(id).is_some_and(|n| *n > 0),
        });
        let used = self.net.agent.recent(id) || self.ext_works(id);
        r.or_else(|| used.then_some("an agent uses it"))
    }

    /// What decides with `--process-per-site` which tabs run in one process.
    fn process_of(&self, id: &str) -> Option<(String, String)> {
        let t = self.b.tab(id)?;
        Some((crate::site::Site::of(&t.url)?.name, t.session_id.clone()))
    }

    pub(super) fn load_habits(&mut self) {
        if let Ok(Some(v)) = self.store.kv_get(HABITS_KEY) {
            self.b.habits = crate::habits::Habits::load(&v);
        }
        let front = self.b.active_tab_id.as_ref();
        let tabs = self.b.tabs.iter().filter(|t| Some(&t.id) != front);
        self.b.habits.start(tabs.map(|t| t.id.as_str()));
    }

    pub(super) fn save_habits(&mut self) {
        if std::mem::take(&mut self.b.habits.dirty)
            && let Err(e) = self.store.kv_set(HABITS_KEY, &self.b.habits.json())
        {
            tracing::warn!("habits not saved: {e}");
            self.b.habits.dirty = true;
        }
    }

    /// Background tabs: LOW after 15 s, TrySuspend after 2 min, idle after 30 min (balanced; max is
    /// 10 s / 60 s / 10 min). Audio-playing, loading, pinned, keep-awake, downloading and (dev)
    /// capturing tabs are exempt.
    fn saver_tick(&mut self, playing: &[String]) {
        let now = Instant::now();
        let st = self.b.settings.memory_saver.clone();
        let timers = st.timers();
        let idle_s = st.idle_timer();
        let mut want: Vec<(String, Stage)> = vec![];
        let mut sleep: Vec<String> = vec![];
        let live = self.views.ids();
        let clock = now_ms();
        // Websites whose process a page on screen shares.
        let sharing = webviews::SHARE_PROCESS.load(Ordering::Relaxed)
            && st.mode != crate::model::SaverMode::Custom;
        let front: Vec<Option<(String, String)>> = match sharing {
            true => self
                .b
                .on_screen()
                .iter()
                .map(|t| self.process_of(t))
                .collect(),
            false => vec![],
        };
        let front: Vec<_> = front.into_iter().filter(Option::is_some).collect();
        for id in &live {
            if self.perf.pending.contains_key(id) {
                continue;
            }
            // Only these two are awake by rule; all others may go on to be unloaded.
            let awake = self.is_active(id) || self.b.tab(id).is_some_and(|t| t.pinned);
            if awake && self.aside.rests(id) {
                continue;
            }
            // A tab with a time of its own runs until then, and sleeps after it, whatever the saver is set to.
            if let Some(min) = self.b.tab(id).and_then(|t| t.sleep_after) {
                if self.hold(id, playing).is_some() {
                    self.perf.tabs.remove(id);
                    continue;
                }
                let since = self
                    .perf
                    .tabs
                    .entry(id.clone())
                    .or_insert((now, Stage::Normal))
                    .0;
                if now - since >= Duration::from_secs(min as u64 * 60)
                    && self.perf.retry_after.get(id).is_none_or(|t| now >= *t)
                {
                    sleep.push(id.clone());
                } else if self.perf.refused.get(id).is_some_and(|at| now >= *at) {
                    want.push((id.clone(), Stage::Suspended)); // it was asked for by hand
                }
                continue;
            }
            // Kept for its messages, or because the user said so: it neither rests more nor less.
            if self.b.tab_locked(id) {
                continue;
            }
            let manual = self.perf.manual.contains(id);
            let exempt = (timers.is_none() && !manual) || self.hold(id, playing).is_some();
            if exempt {
                if self.perf.tabs.contains_key(id) {
                    want.push((id.clone(), Stage::Normal));
                }
                continue;
            }
            let (since, cur) = *self
                .perf
                .tabs
                .entry(id.clone())
                .or_insert((now, Stage::Normal));
            let bg = now - since;
            let mut times = timers.unwrap_or((u32::MAX, u32::MAX));
            if timers.is_some() && front.contains(&self.process_of(id)) {
                times = perf::SHARED_TIMERS;
            }
            let mut to = perf::target_stage(bg, times);
            if let Some(at) = self.perf.refused.get(id) {
                to = perf::after_refusal(to, now >= *at);
            }
            // Less memory, but it runs. Paused by the user's own hand it stays paused.
            let talks = !manual && self.waits_for_messages(id);
            if talks && to == Stage::Suspended {
                to = Stage::Low;
            }
            if (to as u8) > (cur as u8) {
                want.push((id.clone(), to));
            }
            let after = idle_s.and_then(|s| match bg.as_secs() >= LEFT_S.min(s).into() {
                true => self.b.unload_after(id, s, clock),
                false => Some(s),
            });
            if !talks
                && after.is_some_and(|s| bg >= Duration::from_secs(s as u64))
                && self.perf.retry_after.get(id).is_none_or(|t| now >= *t)
            {
                sleep.push(id.clone());
            }
        }
        for (id, to) in want {
            if to == Stage::Suspended && !self.perf.manual.contains(&id) {
                self.ask_call(&id); // goes on in `pause_answer`
                continue;
            }
            self.set_stage(&id, to);
            if to == Stage::Normal {
                self.perf.tabs.remove(&id);
                self.perf.manual.remove(&id);
            }
        }
        // Not all at once: each one draws its picture first.
        for id in sleep.into_iter().take(3) {
            let _ = self.idle_begin(&id, playing, true);
        }
        self.perf.tabs.retain(|id, _| live.contains(id));
        self.perf.refused.retain(|id, _| live.contains(id));
    }

    /// After every state change: the active tab must never stay throttled/suspended.
    pub(super) fn perf_restore_active(&mut self) {
        self.snap_purge();
        let front = self.b.on_screen().into_iter();
        let front = front.filter(|id| !self.aside.rests(id));
        let front: Vec<String> = front.map(String::from).collect();
        for id in front {
            // A sleep in progress is dropped. No hide: the view is the one on screen now, and late
            // snapshot/thumbnail events are ignored without a pending entry.
            self.perf.pending.remove(&id);
            if self.perf.tabs.contains_key(&id) {
                self.set_stage(&id, Stage::Normal);
                self.perf.tabs.remove(&id);
                self.perf.manual.remove(&id);
            }
        }
    }

    /// The memory saver was changed. Tabs that rest go on resting: waking them all would take up the memory again. The
    /// next tick wakes those that the new choice leaves alone; one that brings messages now has to run at once.
    pub(super) fn perf_apply_all(&mut self) {
        let paused = self
            .perf
            .tabs
            .iter()
            .filter(|(_, t)| t.1 == Stage::Suspended);
        let paused: Vec<String> = paused.map(|(id, _)| id.clone()).collect();
        for id in paused {
            if !self.perf.manual.contains(&id) && self.waits_for_messages(&id) {
                self.set_stage(&id, Stage::Low);
            }
        }
    }

    // ---------- idle with snapshot ----------

    /// Start putting a hidden tab to sleep: snapshot script -> thumbnail -> destroy the view.
    /// `by_time`: nobody asked for it, and the memory is not needed either.
    pub(super) fn idle_begin(
        &mut self,
        id: &str,
        playing: &[String],
        by_time: bool,
    ) -> Result<(), String> {
        if self.perf.pending.contains_key(id) {
            return Ok(());
        }
        if let Some(r) = self.hold(id, playing) {
            return Err(r.to_string());
        }
        let Some(v) = self.views.get(id) else {
            return Err("tab is not loaded".into());
        };
        let (since, prev) = match self.perf.tabs.get(id) {
            Some(t) => (t.0.elapsed(), t.1),
            None => (Duration::ZERO, Stage::Normal),
        };
        let usual = self.b.settings.memory_saver.idle_timer();
        let own = self.b.tab(id).is_some_and(|t| t.sleep_after.is_some());
        let early = by_time && !own && usual.is_some_and(|s| since.as_secs() < s.into());
        if prev == Stage::Suspended {
            platform::resume(v); // a frozen page cannot run the snapshot script
        }
        let (px, tid) = (self.proxy.clone(), id.to_string());
        v.evaluate_script_with_callback(perf::SNAP_JS, move |r| {
            let _ = px.send_event(Ev::Snap(tid.clone(), r));
        })
        .map_err(|e| e.to_string())?;
        self.perf.pending.insert(
            id.to_string(),
            Pend {
                since: Instant::now(),
                prev,
                snap: None,
                early,
            },
        );
        Ok(())
    }

    fn snap_purge(&mut self) {
        let tabs: Vec<&str> = self.b.tabs.iter().map(|t| t.id.as_str()).collect();
        self.perf.snaps.purge(&self.store, &tabs);
    }

    /// Visible now, also as a tile beside the one in front.
    fn is_active(&self, id: &str) -> bool {
        self.b.is_on_screen(id)
    }

    /// Let a background tab render: full page size, but far outside the window (clipped, never visible).
    pub(super) fn show_offscreen(&self, id: &str) {
        let Some(v) = self.views.get(id).filter(|_| !self.is_active(id)) else {
            return;
        };
        let (w, h) = self.views.size;
        let l = self.views.layout;
        let _ = v.set_bounds(wry::Rect {
            position: wry::dpi::LogicalPosition::new(-30000.0, -30000.0).into(),
            size: wry::dpi::LogicalSize::new(
                (w - l.left - l.right).max(1.0),
                (h - l.top - l.bottom).max(1.0),
            )
            .into(),
        });
        let _ = v.set_visible(true);
    }

    /// Hide a view that was shown off-screen (thumbnail, agent). Never the active tab's.
    pub(super) fn hide_offscreen(&self, id: &str) {
        if let Some(v) = self.views.get(id).filter(|_| !self.is_active(id)) {
            let _ = v.set_visible(false);
        }
    }

    /// Back to where the tab was before an idle attempt; no retry for a while.
    fn idle_abort(&mut self, id: &str) {
        if let Some(p) = self.perf.pending.remove(id) {
            self.hide_offscreen(id);
            if p.prev == Stage::Suspended && !self.is_active(id) {
                self.set_stage(id, Stage::Suspended);
            }
        }
        self.perf
            .retry_after
            .insert(id.to_string(), Instant::now() + perf::RETRY_AFTER);
    }

    /// The page answered the snapshot script.
    pub(super) fn snap_event(&mut self, id: String, raw: String) {
        if !self.perf.pending.contains_key(&id) {
            return;
        }
        tracing::debug!("snapshot for {id}: {} bytes", raw.len());
        match perf::snap_parse(&raw) {
            Err(true) => {
                tracing::info!("idle skipped for {id}: WebRTC call");
                self.idle_abort(&id);
            }
            Err(false) => {
                // No usable snapshot: never destroy the page, freeze it at most.
                tracing::info!("idle snapshot failed for {id}; freezing instead");
                self.perf.pending.remove(&id);
                self.freeze_now(&id, false);
                self.perf
                    .retry_after
                    .insert(id.clone(), Instant::now() + perf::RETRY_AFTER);
            }
            Ok(snap) if perf::snap_typed(&snap) && self.perf.pending[&id].early => {
                // It stays until the time the user has set.
                self.idle_abort(&id);
                let s = self.b.settings.memory_saver.idle_timer().unwrap_or(3600);
                let at = Instant::now() + Duration::from_secs(s.into());
                self.perf.retry_after.insert(id, at);
            }
            Ok(snap) => {
                if let Some(p) = self.perf.pending.get_mut(&id) {
                    p.snap = Some(snap);
                }
                self.capture_thumb(&id);
            }
        }
    }

    fn capture_thumb(&mut self, id: &str) {
        let Some(v) = self.views.get(id).filter(|_| !self.no_picture(id)) else {
            return self.thumb_event(id.to_string(), None);
        };
        // A hidden view renders nothing, so CapturePreview would never finish. Hidden again in `thumb_event`.
        self.show_offscreen(id);
        let (px, tid) = (self.proxy.clone(), id.to_string());
        let r = platform::picture(v, move |jpeg| {
            let _ = px.send_event(Ev::Thumb(tid, jpeg));
        });
        if r.is_err() {
            self.thumb_event(id.to_string(), None);
        }
    }

    pub(super) fn thumb_jpeg_event(&mut self, id: String, jpeg: Option<Vec<u8>>) {
        // Asked again: the choice may have changed while the picture was taken.
        let width = match self.b.tab(&id).map(|t| self.b.picture_of(t)) {
            Some(crate::model::TabPicture::Show) => THUMB_W,
            Some(crate::model::TabPicture::Blur) => BLUR_W,
            _ => 0,
        };
        let img = jpeg
            .filter(|_| width > 0)
            .and_then(|j| perf::thumb_data_url(&j, width));
        self.thumb_event(id, img);
    }

    /// Thumbnail done (or failed: a sleeping tab without picture is still fine). Persist and destroy.
    pub(super) fn thumb_event(&mut self, id: String, thumb: Option<String>) {
        let Some(p) = self.perf.pending.remove(&id) else {
            return;
        };
        self.hide_offscreen(&id);
        let Some(snap) = p.snap else { return };
        let hidden =
            !self.is_active(&id) && self.b.tab(&id).is_some_and(|t| t.state.is_background());
        if !hidden {
            return; // the user came back meanwhile
        }
        // Unknown session counts as private: never write what might be private.
        let private = self
            .b
            .tab(&id)
            .and_then(|t| self.b.session(&t.session_id))
            .is_none_or(|s| s.discreet());
        self.perf.snaps.put(&self.store, &id, &snap, private);
        let mem = self.perf.tab_mem.get(&id).copied().unwrap_or(0.0);
        self.perf.saved.insert(id.clone(), mem);
        self.perf.tabs.remove(&id);
        self.perf.manual.remove(&id);
        self.b.set_idle(&id, thumb);
        tracing::info!(
            "tab {id} idle (snapshot {} bytes, ~{mem:.0} MB freed)",
            snap.len()
        );
        self.finish();
    }

    /// Manual or fallback freeze: stays frozen even with the saver off.
    pub(super) fn freeze_now(&mut self, id: &str, manual: bool) {
        // Just refused: not again on every tick.
        let soon = |at: &Instant| Instant::now() < *at;
        if !manual && self.perf.refused.get(id).is_some_and(soon) {
            return;
        }
        self.perf
            .tabs
            .entry(id.to_string())
            .or_insert((Instant::now(), Stage::Normal));
        if manual {
            self.perf.manual.insert(id.to_string());
        }
        self.set_stage(id, Stage::Suspended);
    }

    /// Freeze by time: once the page has said that no call runs in it. A paused one is not asked, that would wake it.
    fn freeze_later(&mut self, id: &str) {
        let now = Instant::now();
        if self.perf.refused.get(id).is_some_and(|at| now < *at) {
            return;
        }
        let new = (now, Stage::Normal);
        let stage = self.perf.tabs.entry(id.to_string()).or_insert(new).1;
        if stage != Stage::Suspended {
            self.ask_call(id);
        }
    }

    /// Tick and settings path. Idle tabs go to sleep through the snapshot path (`idle_begin`). Tabs over
    /// `max_live_webviews` are only frozen (TrySuspend keeps the page), so returning to them never reloads.
    pub(super) fn sleep_and_freeze(&mut self, playing: &[String]) {
        let now = now_ms();
        let idle: Vec<String> = self
            .b
            .idle_due(now, playing)
            .into_iter()
            .filter(|id| {
                self.perf
                    .retry_after
                    .get(id)
                    .is_none_or(|t| Instant::now() >= *t)
            })
            .collect();
        // Time-based idle only freezes (the page is kept): destroying it would reload it on return.
        // Destroying is left to the Max policy's manual free and to a RAM cap.
        for id in idle {
            if self.block(&id, playing).is_none() {
                self.freeze_later(&id);
            }
        }
        // Same exemptions as `saver_tick`, or the two would fight: resume, freeze, resume every tick.
        let saver_on = self.b.settings.memory_saver.timers().is_some();
        for id in self.b.lru_overflow(now, playing) {
            if self.block(&id, playing).is_some() {
                continue;
            }
            if !saver_on && !self.perf.manual.contains(&id) {
                continue;
            }
            if self
                .perf
                .tabs
                .get(&id)
                .is_none_or(|t| t.1 != Stage::Suspended)
            {
                self.freeze_later(&id);
            }
        }
    }

    /// New views: install the WebRTC/download hooks and queue a stored snapshot for restore.
    pub(super) fn perf_views_created(&mut self, created: &[(String, String)]) {
        for (id, _) in created {
            if let Some(v) = self.views.get(id) {
                let tab = self.b.tab(id);
                let sid = tab.map_or("", |t| &t.session_id);
                let sess = self.b.session(sid);
                let private = sess.is_none_or(|s| s.temporary);
                procs::hook_view(v, id, sess.is_none_or(|s| s.discreet()), &self.proxy);
                if tab.is_some_and(|t| t.muted) {
                    let _ = platform::set_muted(v, true); // a new view starts with sound
                }
                crate::permissions::hook(v, id, private, self.proxy.clone());
                if !private {
                    let icon = self.views.data_dir.with_file_name("notify.ico");
                    let icon = (icon, self.b.settings.colour().to_string());
                    let profile = sess.is_some_and(|s| s.space.is_some());
                    crate::notify::hook(v, (id, sid, profile), icon, self.proxy.clone());
                }
            }
            if let Some(s) = self.perf.snaps.get(&self.store, id) {
                self.perf
                    .restore
                    .insert(id.clone(), (s, Instant::now() + Duration::from_secs(90)));
            }
            self.perf.saved.remove(id);
        }
    }

    /// A page finished loading: put its scroll/form snapshot back if it is the same document.
    pub(super) fn perf_loaded(&mut self, id: &str, started: bool, url: &str) {
        if started {
            self.perf.records.remove(id);
        }
        if started || url == crate::browser::BLANK || !self.perf.restore.contains_key(id) {
            return;
        }
        let (snap, _) = self.perf.restore.remove(id).expect("checked");
        self.perf.snaps.remove(&self.store, id);
        if !perf::same_page(url, &perf::snap_url(&snap)) {
            return; // redirected somewhere else: do not paste old values into it
        }
        if let Some(v) = self.views.get(id) {
            let _ = v.evaluate_script(&perf::restore_js(&snap));
        }
    }

    pub(super) fn download_event(&mut self, id: String, d: i32) {
        let n = self.perf.downloads.entry(id).or_insert(0);
        *n = (*n as i32 + d).max(0) as u32;
    }

    // ---------- commands ----------

    pub(super) fn tab_lifecycle(&mut self, ids: &[String], action: LifeAction) {
        let playing = self.views.playing();
        let mut why = None;
        for id in ids {
            let Some(t) = self.b.tab(id) else { continue };
            let title = if t.title.is_empty() {
                t.url.clone()
            } else {
                t.title.clone()
            };
            if action != LifeAction::Wake {
                self.net.agent.let_go(id); // asked for by name: more than the guess that it is still needed
            }
            match action {
                LifeAction::Wake => self.wake_one(id),
                LifeAction::Idle => {
                    if let Err(e) = self.idle_begin(id, &playing, false) {
                        why.get_or_insert(format!("Not put to sleep ({title}): {e}"));
                    }
                }
                LifeAction::Freeze | LifeAction::Trim => match self.hold(id, &playing) {
                    Some(r) => {
                        why.get_or_insert(format!("Not changed ({title}): {r}"));
                    }
                    None if action == LifeAction::Freeze => self.freeze_now(id, true),
                    None => {
                        self.perf
                            .tabs
                            .entry(id.clone())
                            .or_insert((Instant::now(), Stage::Normal));
                        self.perf.manual.insert(id.clone());
                        if self.perf.tabs[id].1 == Stage::Normal {
                            self.set_stage(id, Stage::Low);
                        }
                    }
                },
            }
        }
        if let Some(w) = why {
            tracing::info!("{w}");
            self.toast("info", &w);
        }
    }

    pub(super) fn wake_one(&mut self, id: &str) {
        if self.perf.pending.contains_key(id) {
            self.idle_abort(id);
        }
        if self.perf.tabs.contains_key(id) {
            self.set_stage(id, Stage::Normal);
            self.perf.tabs.remove(id);
            self.perf.manual.remove(id);
        }
        self.b.wake(&[id.to_string()]);
    }

    /// Apply the Max policy once: trim + freeze every eligible hidden tab, sleep those idle > 2 min.
    pub(super) fn free_memory_now(&mut self) {
        let playing = self.views.playing();
        let now = now_ms();
        let mut n = (0, 0);
        for id in self.views.ids() {
            if self.block(&id, &playing).is_some() {
                continue;
            }
            let old = self
                .b
                .tab(&id)
                .is_some_and(|t| now - t.last_active_at > 120_000);
            if old && self.idle_begin(&id, &playing, false).is_ok() {
                n.1 += 1;
            } else {
                self.freeze_now(&id, true);
                n.0 += 1;
            }
        }
        tracing::info!("free memory now: froze {}, sleeping {}", n.0, n.1);
    }

    // ---------- task manager ----------

    pub(super) fn task_manager(&mut self, on: bool) {
        if on == self.perf.tm_on {
            return;
        }
        self.perf.tm_on = on;
        if on {
            let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
            procs::start(self.proxy.clone(), stop.clone());
            self.perf.tm_stop = Some(stop);
        } else if let Some(s) = self.perf.tm_stop.take() {
            s.store(true, Ordering::Relaxed);
        }
    }

    /// A native sample arrived: remember it and, if needed, ask WebView2 which process runs which tab.
    pub(super) fn sample_event(&mut self, s: procs::Sample) {
        self.perf.sample = Some(s);
        if self
            .perf
            .map_busy
            .is_some_and(|t| t.elapsed() < Duration::from_secs(5))
        {
            return;
        }
        let looked_at = self.perf.tm_on || self.perf.card.is_some();
        let pressed = self.perf.sample.as_ref().is_some_and(|s| {
            let app_mb: f64 = s.procs.iter().map(|p| p.mem_mb).sum();
            self.need_mb(app_mb, s.avail_mb, s.total_mb) > 0.0
        });
        if !map_needed(looked_at, pressed, MAPPED.get().map(|t| t.elapsed())) {
            return self.rows_update();
        }
        self.perf.map_busy = Some(Instant::now());
        let mut seen = std::collections::HashSet::new();
        let mut views: Vec<&WebView> = vec![];
        for v in std::iter::once(&self.chrome).chain(self.views.live().map(|(_, _, v)| v)) {
            if platform::browser_pid(v).is_some_and(|p| seen.insert(p)) {
                views.push(v);
            }
        }
        let frames: Vec<(String, u32)> = self
            .views
            .live()
            .filter_map(|(id, _, v)| Some((id.to_string(), procs::main_frame_id(v)?)))
            .collect();
        let px = self.proxy.clone();
        procs::query(&views, frames, move |m| {
            let _ = px.send_event(Ev::ProcMap(m));
        });
    }

    pub(super) fn procmap_event(&mut self, map: Vec<procs::ProcInfo>) {
        self.perf.map = map;
        self.perf.map_busy = None;
        MAPPED.set(Some(Instant::now()));
        self.rows_update();
    }

    /// Rows from the last sample and the last process map, and what follows from them.
    fn rows_update(&mut self) {
        let Some(s) = self.perf.sample.clone() else {
            return;
        };
        let tabs: Vec<procs::TabInfo> = self
            .b
            .tabs
            .iter()
            .map(|t| procs::TabInfo {
                id: t.id.clone(),
                title: if self.b.tab_locked(&t.id) {
                    "Locked tab".into()
                } else {
                    t.custom_title.clone().unwrap_or_else(|| t.title.clone())
                },
                state: serde_json::to_value(t.state)
                    .ok()
                    .and_then(|v| v.as_str().map(String::from))
                    .unwrap_or_default(),
            })
            .collect();
        let (rows, protected) = procs::build_rows(&s, &self.perf.map, &tabs);
        self.perf.protected = protected;
        self.perf.rows = rows.clone();
        for r in rows.iter().filter(|r| r.kind == "tab") {
            if let Some(ids) = &r.tab_ids {
                // A shared renderer's total is split evenly: only used for the saved-memory estimate.
                for id in ids {
                    self.perf
                        .tab_mem
                        .insert(id.clone(), r.mem_mb / ids.len() as f64);
                }
            }
        }
        if let Some(id) = self.perf.card.take() {
            self.send_tab_mem(&id);
        }
        if self.perf.tm_on {
            self.send(&Msg::Processes {
                sampled_at: s.at_ms,
                system: procs::Sys {
                    total_mb: s.total_mb.round(),
                    avail_mb: s.avail_mb.round(),
                },
                rows: &rows,
                saved_mb_est: self.perf.saved.values().sum::<f64>().round(),
            });
        }
        let app_mb: f64 = rows.iter().map(|r| r.mem_mb).sum();
        self.pressure_check(app_mb, s.avail_mb, s.total_mb);
    }

    /// MB to free (0 = no memory pressure).
    fn need_mb(&self, app_mb: f64, avail_mb: f64, total_mb: f64) -> f64 {
        let st = &self.b.settings.memory_saver;
        // The 15% rule belongs to the saver; the user's cap always applies.
        let (avail, total) = if st.mode == SaverMode::Off {
            (f64::MAX, 0.0)
        } else {
            (avail_mb, total_mb)
        };
        perf::need_mb(app_mb, st.ram_cap_mb, avail, total)
    }

    /// Over the RAM cap or system RAM under 15% free: sleep least recently used eligible tabs (max every 10 s).
    fn pressure_check(&mut self, app_mb: f64, avail_mb: f64, total_mb: f64) {
        let now = Instant::now();
        if self.perf.pressure_after.is_some_and(|t| now < t) {
            return;
        }
        let st = self.b.settings.memory_saver.clone();
        let need = self.need_mb(app_mb, avail_mb, total_mb);
        if need <= 0.0 {
            return;
        }
        let playing = self.views.playing();
        let (talk, cands): (Vec<_>, Vec<_>) = self
            .views
            .ids()
            .into_iter()
            .filter(|id| {
                // What runs behind the lock is there for its messages, and rests already.
                self.hold(id, &playing).is_none()
                    && !self.b.tab_locked(id)
                    && !self
                        .perf
                        .tabs
                        .get(id)
                        .is_some_and(|t| t.1 == Stage::Suspended)
                    && !self.perf.refused.contains_key(id)
                    && !self.perf.pending.contains_key(id)
                    && self.perf.retry_after.get(id).is_none_or(|t| now >= *t)
            })
            .filter_map(|id| {
                let t = self.b.tab(&id)?;
                let mb = self.perf.tab_mem.get(&id).copied().unwrap_or(0.0).max(50.0);
                Some((id, t.last_active_at, mb))
            })
            .partition(|(id, _, _)| self.waits_for_messages(id));
        let mut victims = perf::pick_lru(&cands, need);
        // The user's own limit also counts for messaging tabs, after all others.
        let freed: f64 = cands.iter().map(|c| c.2).sum();
        let over = st.ram_cap_mb.map_or(0.0, |c| app_mb - f64::from(c)) - freed;
        if over > 0.0 {
            victims.extend(perf::pick_lru(&talk, over));
        }
        self.perf.pressure_after = Some(now + perf::pressure_wait(victims.len()));
        if !victims.is_empty() {
            tracing::info!(
                "memory pressure: need ~{need:.0} MB, freezing {} tab(s)",
                victims.len()
            );
        }
        // Freeze (TrySuspend keeps the page); destroying frees little and never clears the condition.
        for id in victims {
            self.freeze_now(&id, false);
        }
    }

    /// For agents: nothing of the secret profile. A tab closed since the sample may have been one of it.
    pub(super) fn hidden_row(&self, r: &procs::Row) -> bool {
        let mut tabs = r.tab_ids.iter().flatten();
        self.b.secret().is_some() && tabs.any(|t| self.is_secret(t) || self.b.tab(t).is_none())
    }

    /// Automation `processes`: the last sample's rows (empty until the first sample arrives).
    pub(super) fn procs_json(&self) -> serde_json::Value {
        let shown = |r: &&procs::Row| !self.hidden_row(r);
        let rows: Vec<&procs::Row> = self.perf.rows.iter().filter(shown).collect();
        serde_json::json!({
            "ok": true,
            "rows": rows,
            "saved_mb_est": self.perf.saved.values().sum::<f64>(),
            "sampled_at": self.perf.sample.as_ref().map(|s| s.at_ms),
            "system": self.perf.sample.as_ref().map(|s| procs::Sys { total_mb: s.total_mb, avail_mb: s.avail_mb }),
        })
    }

    pub(super) fn end_process(&mut self, pid: u32) {
        let known = self
            .perf
            .sample
            .as_ref()
            .is_some_and(|s| s.procs.iter().any(|p| p.pid == pid));
        if !known || !procs::pid_allowed(pid, &procs::tree_pids(), &self.perf.protected) {
            return self.toast("error", "That process cannot be ended from here");
        }
        match procs::terminate(pid) {
            Ok(()) => tracing::info!("ended process {pid}"),
            Err(e) => self.toast("error", &format!("Could not end the process: {e}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn process_map_is_asked_only_when_needed() {
        let young = Some(Duration::from_secs(10));
        assert!(!map_needed(false, false, young));
        assert!(map_needed(true, false, young));
        assert!(map_needed(false, true, young));
        assert!(map_needed(false, false, Some(MAP_FRESH)));
        assert!(map_needed(false, false, None));
    }
}
