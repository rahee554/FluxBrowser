//! What the chrome shows about a page: docked DevTools, permission questions, the hover card, the install button
//! of the Web Store, and how long a tab stays awake.
use super::*;
use crate::{devdock, permissions, procs};
use serde_json::json;

const SLEEP_KEY: &str = "tab_sleep";

impl App {
    /// The engine found no address for a site: does the network block it? Not for tabs with a proxy or a DNS server of
    /// their own: what the computer would ask says nothing about them, and would tell the network which site it was.
    pub(super) fn ask_network(&self, id: &str, url: String) {
        let own = self.b.tab(id).and_then(|t| self.b.session(&t.session_id));
        let set = &self.b.settings;
        if own.is_none_or(|s| s.proxy.is_some() || s.dns_server.is_some())
            || self.start_net != (false, false) // what this run uses, whatever the settings say by now
            || set.proxy.is_some()
            || set.dns_server.is_some()
        {
            return;
        }
        let Some(host) = crate::shield::host_of(&url).filter(|h| !crate::shield::local_host(h))
        else {
            return;
        };
        let (px, id) = (self.proxy.clone(), id.to_string());
        std::thread::spawn(move || {
            if platform::sinkholed(&host) {
                let _ = px.send_event(Ev::NetworkBlocked(id, url));
            }
        });
    }

    // ---------- DevTools ----------

    /// Open the DevTools of a tab, or close them when they are docked beside it.
    pub(super) fn devtools(&mut self, id: &str) {
        if let Some(d) = self.views.docks.iter().find(|d| d.tab == id && d.docked()) {
            return d.close();
        }
        self.devtools_watch();
        // One in its own window only comes to the front.
        let own = |d: &&devdock::DevWin| d.tab == id && d.alive();
        if let Some(d) = self.views.docks.iter().find(own) {
            return d.front();
        }
        if self.b.tab_locked(id) {
            return;
        }
        if let Some(v) = self.views.get(id) {
            self.devtools_for = Some((id.to_string(), Instant::now()));
            return platform::open_devtools(v);
        }
        if !self.b.tab(id).is_some_and(|t| t.url.starts_with("http")) {
            return self.toast("info", "Open a website first, then its DevTools");
        }
        // A sleeping tab wakes up; `Ev::Ready` comes back here.
        self.devtools_wait = Some(id.to_string());
        self.b.activate(id, now_ms());
        self.finish();
    }

    pub(super) fn devtools_close(&mut self, id: &str) {
        for d in self.views.docks.iter().filter(|d| d.tab == id) {
            d.close();
        }
    }

    /// Hear about DevTools windows, also those opened with "Inspect" in the page menu. Nothing while they are off.
    pub(super) fn devtools_watch(&mut self) {
        if self.b.settings.effective().devtools_shortcut {
            use tao::platform::windows::WindowExtWindows;
            let main = (self.b.settings.devtools_side != "window").then(|| self.win.hwnd());
            devdock::watch(self.views.browser_pids(), main, &self.proxy);
            devdock::esc(self.b.settings.devtools_esc);
        }
    }

    pub(super) fn devtools_event(&mut self, win: isize, open: bool) {
        if !open {
            self.views.docks.retain(|d| !d.is(win));
            return self.finish();
        }
        if self.views.docks.iter().any(|d| d.is(win)) {
            return;
        }
        let asked = self
            .devtools_for
            .take()
            .filter(|(_, at)| at.elapsed() < Duration::from_secs(10))
            .map(|(id, _)| id);
        let Some(tab) = asked.or_else(|| self.b.active_tab_id.clone()) else {
            return;
        };
        let d = devdock::claim(tab, win);
        self.views.docks.push(d);
        self.devtools_side();
        if let Some(d) = self.views.docks.last().filter(|d| !d.docked()) {
            d.front();
        }
        self.finish();
    }

    /// Bring every DevTools window in line with the setting.
    pub(super) fn devtools_side(&mut self) {
        use tao::platform::windows::WindowExtWindows;
        let main = self.win.hwnd();
        self.views.docks.retain(devdock::DevWin::alive);
        if !self.b.settings.effective().devtools_shortcut {
            for d in &self.views.docks {
                d.close();
            }
            devdock::unwatch();
            self.views.docks.clear();
            return;
        }
        let window = self.b.settings.devtools_side == "window";
        for d in &mut self.views.docks {
            if window {
                d.undock(main);
            } else {
                d.dock(main);
            }
        }
    }

    /// Shortcuts and notifications show the mark in the colour of the user too.
    pub fn brand_files(&self, wait: Duration) {
        if self.headless.is_none() {
            let dir = self.views.data_dir.with_file_name("icon");
            crate::brand::shortcuts_later(dir, self.b.settings.colour().into(), wait);
        }
    }

    // ---------- permission questions ----------

    pub(super) fn send_permission_asks(&self) {
        let mut items = permissions::asks();
        // Behind the lock a question waits; it would name the site.
        items.retain(|a| !self.b.tab_locked(&a.tab));
        self.send(&Msg::PermissionAsks { items: &items });
    }

    /// Answers "until I close this site" and open questions end with the page they belong to.
    pub(super) fn permissions_moved(&self, tab: &str, url: &str) {
        if permissions::moved(tab, Some(url)) {
            self.send_permission_asks();
        }
    }

    pub(super) fn permissions_sweep(&self) {
        let mut gone = false;
        for t in permissions::tabs() {
            if self.views.get(&t).is_none() {
                gone |= permissions::moved(&t, None);
            }
        }
        if gone {
            self.send_permission_asks();
        }
    }

    // ---------- hover card ----------

    pub(super) fn tab_shot(&self) {
        let Some(id) = self.b.active_tab_id.clone().filter(|i| self.shows_page(i)) else {
            return;
        };
        if self.no_picture(&id) {
            return;
        }
        if self.win.is_minimized() {
            return; // nothing is drawn: the picture would never be finished
        }
        if let Some(v) = self.views.get(&id) {
            let (px, tab) = (self.proxy.clone(), id.clone());
            let _ = platform::picture(v, move |jpeg| {
                let _ = px.send_event(Ev::Shot(tab, jpeg));
            });
        }
    }

    /// No picture of this tab is made or handed out.
    pub(super) fn no_picture(&self, id: &str) -> bool {
        self.b
            .tab(id)
            .is_none_or(|t| self.b.picture_of(t) == crate::model::TabPicture::Hide)
    }

    pub(super) fn shot_event(&self, id: &str, jpeg: Option<Vec<u8>>) {
        // Another tab may be on screen by now; the picture was still taken of this one.
        use crate::model::TabPicture::*;
        let rule = self.b.tab(id).map_or(Hide, |t| self.b.picture_of(t));
        let jpeg = jpeg.filter(|_| !self.b.tab_locked(id));
        let jpeg = match rule {
            Show => jpeg,
            // The interface never has the sharp one.
            Blur => jpeg.and_then(|j| crate::perf::jpeg_thumb(&j, super::perfcmd::BLUR_W).ok()),
            Hide => None,
        };
        if let Some(j) = jpeg {
            let rev = crate::assets::set_shot(j);
            self.send(&Msg::TabShot { id, rev });
        }
    }

    pub(super) fn tab_mem(&mut self, id: String) {
        self.send_tab_mem(&id);
        self.perf.card = Some(id);
        procs::once(self.proxy.clone());
    }

    /// The memory of the process that runs this tab; tabs of one site may share it.
    pub(super) fn send_tab_mem(&self, id: &str) {
        let row = self
            .perf
            .rows
            .iter()
            .find(|r| r.kind == "tab" && r.tab_ids.iter().flatten().any(|t| t == id));
        if let Some(r) = row {
            self.send(&Msg::TabMem {
                id,
                mb: r.mem_mb.round(),
                tabs: r.tab_ids.as_ref().map_or(1, Vec::len),
            });
        }
    }

    // ---------- Chrome Web Store ----------

    /// Give the store page in front Flux's own install button, and wait for a click on it. The script lives in a
    /// world of its own that the page cannot reach; it answers this one call and can do nothing else (OD-025).
    pub(super) fn store_refresh(&mut self) {
        let now = self.b.active_tab_id.as_ref().and_then(|id| {
            if self.b.tab_locked(id) {
                return None;
            }
            let t = self.b.tab(id)?;
            let ext = crate::ext::parse_store_input(&t.url)
                .filter(|_| crate::ext::is_store_page(&t.url))?;
            self.views.get(id)?;
            Some((id.clone(), t.url.clone(), self.ext_store_mode(&ext)))
        });
        if now == self.store_page {
            return;
        }
        self.store_page = now.clone();
        let Some((tab, url, mode)) = now else { return };
        let t = tab.clone();
        self.cdp(&tab, "Page.getFrameTree", json!({}), move |app, r| {
            // The tab has its new address before the new page is there, so the page itself must be the store.
            let Some(frame) = r.ok().and_then(|v| {
                let f = v.pointer("/frameTree/frame")?;
                let at = f["url"].as_str()?;
                (crate::ext::is_store_page(at)
                    && crate::ext::parse_store_input(at) == crate::ext::parse_store_input(&url))
                .then(|| f["id"].as_str().map(String::from))?
            }) else {
                app.store_page = None; // tried again when the page is there
                return;
            };
            let p = json!({"frameId": frame, "worldName": "flux-store"});
            let t2 = t.clone();
            app.cdp(&t, "Page.createIsolatedWorld", p, move |app, r| {
                let Some(ctx) = r.ok().and_then(|v| v["executionContextId"].as_i64()) else {
                    return;
                };
                let p = json!({
                    "contextId": ctx, "awaitPromise": true, "returnByValue": true,
                    "expression": format!("({})({})", crate::ext::STORE_BUTTON_JS, json!(mode)),
                });
                let t3 = t2.clone();
                app.cdp(&t2, "Runtime.evaluate", p, move |app, r| {
                    let v = r.ok().and_then(|v| platform::cdp_result(&v).ok());
                    app.store_answer(&t3, &url, v.as_ref().and_then(|v| v.as_str()));
                });
            });
        });
    }

    fn store_answer(&mut self, tab: &str, url: &str, what: Option<&str>) {
        // Only for the page the button was made for, and only while the user looks at it. The review dialog
        // still comes before anything is installed.
        let here = self.b.active_tab_id.as_deref() == Some(tab)
            && self.b.tab(tab).is_some_and(|t| t.url == url);
        match what {
            Some("theme") if here => self.send(&Msg::StoreTheme { id: tab, url }),
            Some("add") => {
                self.store_page = None;
                if here {
                    self.ext_cmd(&Cmd::ExtInstallStore { input: url.into() });
                    self.finish();
                }
            }
            // The page was loaded again: its next address or load event makes a new button.
            _ => {}
        }
    }

    // ---------- sleep time of a tab ----------

    /// `minutes`: 0 = stays awake, `None` = as the memory saver says.
    pub(super) fn tab_sleep(&mut self, ids: &[String], minutes: Option<u32>) {
        for id in ids {
            self.b.set_sleep_after(id, minutes);
            if self.perf.tabs.contains_key(id) && minutes.is_some() {
                self.wake_one(id);
            }
        }
        let secret = |id: &String| self.b.tab(id).is_some_and(|t| self.b.is_secret_tab(t));
        if minutes == Some(0) && ids.iter().any(secret) {
            self.toast("info", "This tab also keeps running while the profile is locked. Until it closes, the profile's files are not encrypted on this computer.");
        }
        let map: HashMap<&str, u32> = self
            .b
            .tabs
            .iter()
            // Nothing of a private tab is written to disk.
            .filter(|t| !self.b.session(&t.session_id).is_some_and(|s| s.discreet()))
            .filter_map(|t| {
                let min = if t.keep_awake { Some(0) } else { t.sleep_after };
                Some((t.id.as_str(), min?))
            })
            .collect();
        let j = serde_json::to_string(&map).unwrap_or_default();
        if let Err(e) = self.store.kv_set(SLEEP_KEY, &j) {
            tracing::warn!("sleep times not saved: {e}");
        }
    }

    pub(super) fn load_tab_sleep(&mut self) {
        let map: HashMap<String, u32> = self
            .store
            .kv_get(SLEEP_KEY)
            .ok()
            .flatten()
            .and_then(|j| serde_json::from_str(&j).ok())
            .unwrap_or_default();
        for (id, m) in map {
            self.b.set_sleep_after(&id, Some(m));
        }
    }
}
