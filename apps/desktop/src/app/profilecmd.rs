//! Profiles, and the lock of the secret one (OD-028, OD-030). What is stored of the password is a key pair that only it
//! opens (vault.rs), in `app_state`, never in the state the interface or an agent gets. Checking it takes 64 MiB and a
//! moment, so that happens on a thread of its own. While the profile is locked and nothing of it runs, its folder and
//! the addresses of its tabs are encrypted.
use super::sessionio::Secret;
use super::*;
use crate::vault::{self, Private, Public, Record};
use crate::webviews::own_dir;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::{atomic::AtomicBool, Arc};
use tao::platform::windows::WindowExtWindows;

const AUTH: &str = "secret_auth";
const FAILS: &str = "secret_fails";
/// Folder of a deleted secret profile that could not be removed yet.
const TRASH: &str = "secret_trash";
const MIN: usize = 4;
const MAX: usize = 128;
/// Wrong answers before the first pause.
const FREE_TRIES: u32 = 5;

/// `profile_create`: what makes the new profile the secret one.
#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct NewSecret {
    password: Secret,
    #[serde(default)]
    notify_locked: bool,
    #[serde(default)]
    lock_after_min: u32,
}

#[derive(Serialize, Deserialize, Clone, Copy, Default, Debug, PartialEq)]
struct Fails {
    n: u32,
    /// No answer is looked at before this time (ms).
    until: i64,
}

/// Pause after `n` wrong answers in a row: none for the first ones, then 30 s, doubling up to an hour.
fn pause_ms(n: u32) -> i64 {
    match n.checked_sub(FREE_TRIES) {
        None => 0,
        Some(k) => (30_000i64 << k.min(7)).min(3_600_000),
    }
}

fn valid(p: &Secret) -> Result<(), String> {
    match p.text().chars().count() {
        MIN..=MAX => Ok(()),
        _ => Err(format!(
            "Use a PIN or password of {MIN} to {MAX} characters"
        )),
    }
}

/// The private texts of a tab, as one sealed text in place of its address.
#[derive(Serialize, Deserialize)]
struct Texts {
    url: String,
    title: String,
    custom_title: Option<String>,
    favicon: Option<String>,
    emulation: Option<Emulation>,
}

/// Seals what the secret profile has in the database. The sealed form of a text is kept, so that saving again does not
/// write every tab anew.
#[derive(Default)]
pub(super) struct Sealer {
    to: Option<Public>,
    done: HashMap<String, (String, String)>,
}

impl Sealer {
    /// Without a key nothing readable is saved either: the text is lost, not shown.
    fn text(&mut self, about: String, plain: &str) -> String {
        if plain.starts_with(vault::SEALED) {
            return plain.into(); // still closed since the start
        }
        if let Some((_, sealed)) = self.done.get(&about).filter(|(p, _)| p == plain) {
            return sealed.clone();
        }
        let sealed = self
            .to
            .and_then(|to| vault::seal_text(&to, &about, plain).ok())
            .unwrap_or_default();
        self.done.insert(about, (plain.into(), sealed.clone()));
        sealed
    }

    fn state(&mut self, b: &Browser, st: &mut State) {
        let Some(p) = b.secret().and_then(|s| s.space.as_ref()) else {
            self.done.clear();
            return;
        };
        let mut used = std::collections::HashSet::new();
        for t in st.tabs.iter_mut().filter(|t| b.is_secret_tab(t)) {
            let about = format!("tab:{}", t.id);
            used.insert(about.clone());
            if !t.url.starts_with(vault::SEALED) {
                let plain = Texts {
                    url: std::mem::take(&mut t.url),
                    title: std::mem::take(&mut t.title),
                    custom_title: t.custom_title.take(),
                    favicon: t.favicon.take(),
                    emulation: t.emulation.take(),
                };
                let plain = serde_json::to_string(&plain).unwrap_or_default();
                t.url = self.text(about, &plain);
            }
            t.thumb = None;
        }
        let own = |g: &&mut Group| g.workspace_id == p.workspace_id;
        for g in st.groups.iter_mut().filter(own) {
            let about = format!("group:{}", g.id);
            used.insert(about.clone());
            g.name = self.text(about, &g.name);
        }
        self.done.retain(|k, _| used.contains(k));
    }
}

/// The other way, after the right password. What cannot be read becomes an empty page.
fn open_texts(b: &mut Browser, key: &Private) {
    for t in &mut b.tabs {
        if !t.url.starts_with(vault::SEALED) {
            continue;
        }
        let plain = vault::open_text(key, &format!("tab:{}", t.id), &t.url);
        let plain = plain.and_then(|j| serde_json::from_str::<Texts>(&j).ok());
        match plain {
            Some(x) => {
                (t.url, t.title, t.custom_title) = (x.url, x.title, x.custom_title);
                (t.favicon, t.emulation) = (x.favicon, x.emulation);
            }
            None => (t.url, t.title) = (crate::browser::BLANK.into(), "New tab".into()),
        }
    }
    for g in &mut b.groups {
        if g.name.starts_with(vault::SEALED) {
            let plain = vault::open_text(key, &format!("group:{}", g.id), &g.name);
            g.name = plain.unwrap_or_else(|| "Group".into());
        }
    }
}

/// What waits for the password.
#[derive(Debug)]
pub enum Then {
    Create {
        name: String,
        color: Option<String>,
        user_agent: Option<String>,
        space: Box<ProfileSpace>,
    },
    /// Also switches a disabled profile on. `open` = go to its tabs.
    Unlock {
        open: bool,
    },
    Disable,
    Change,
}

/// The thread is done.
pub struct Checked {
    then: Then,
    answer: Answer,
}

enum Answer {
    Wrong,
    /// Not a matter of the password. The text is for the user.
    Failed(String),
    /// The key it opened, and the record to store when there is a new password.
    Right(Private, Option<Record>),
}

#[derive(Default)]
pub struct Lock {
    busy: bool,
    /// When the secret profile was last in use.
    used: Option<Instant>,
    /// Tabs muted by the lock, not by the user.
    muted: std::collections::HashSet<String>,
    pub(super) sealer: Sealer,
    /// A thread that encrypts the folder; set to stop it.
    sealing: Option<Arc<AtomicBool>>,
    /// Nothing is left to encrypt until the profile is unlocked again.
    sealed: bool,
    /// Encrypting failed: not again before this.
    retry: Option<Instant>,
    /// Threads that decrypt the folder. The profile is unlocked meanwhile, and its pages wait.
    opening: u8,
}

/// What is left to do when all browser processes have ended.
pub struct LastSeal(PathBuf, Public);

impl LastSeal {
    pub fn run(self) {
        let t = Instant::now();
        vault::closing();
        match vault::seal_soon(&self.0, &self.1, &AtomicBool::new(false), 10) {
            Ok(true) => tracing::info!("secret profile encrypted in {:?}", t.elapsed()),
            Ok(false) => {
                tracing::warn!("the secret profile is still in use; encrypted at the next start")
            }
            Err(e) => tracing::error!("the secret profile could not be encrypted: {e}"),
        }
    }
}

/// The one gate of the lock: a command that names something of the locked profile is refused, unless it is one
/// of the few that work on a locked tab. Commands are looked at as a whole, so a new one is refused by itself.
fn behind_lock(b: &Browser, cmd: &Cmd) -> bool {
    if !b.secret_locked() {
        return false;
    }
    if matches!(
        cmd,
        Cmd::ActivateTab { .. }
            | Cmd::CloseTabs { .. }
            | Cmd::MoveTab { .. }
            | Cmd::PinTabs { .. }
            | Cmd::IconTabs { .. }
            | Cmd::DeleteSession { .. }
            // Refused further on, with an answer the open dialog waits for.
            | Cmd::ProfileUpdate { .. }
            // Only what the toolbar shows.
            | Cmd::ProfileIcon { .. }
            | Cmd::TabsToMain { main: false, .. }
    ) {
        return false;
    }
    let said = format!("{cmd:?}");
    let secret = b.secret();
    let of = secret.into_iter().flat_map(|s| {
        let ws = s.space.as_ref().map(|p| p.workspace_id.as_str());
        [Some(s.id.as_str()), ws]
    });
    let tabs = b.tabs.iter().filter(|t| b.is_secret_tab(t));
    of.flatten()
        .chain(tabs.map(|t| t.id.as_str()))
        .any(|id| !id.is_empty() && said.contains(id))
}

impl App {
    pub(super) fn lock_gate(&self, cmd: &Cmd) -> bool {
        behind_lock(&self.b, cmd)
    }

    /// Something of a private tab that is closed now: whose it was cannot be told any more.
    pub(super) fn not_for_agents(&self, tab: &str, private: bool) -> bool {
        self.is_secret(tab) || (private && self.b.tab(tab).is_none())
    }

    /// An agent never sees the secret profile and never does anything in it, locked or not.
    pub(super) fn secret_barred(&self, r: &Req) -> bool {
        let Some(s) = self.b.secret() else {
            return false;
        };
        let ws = s.space.as_ref().map_or("", |p| p.workspace_id.as_str());
        let named = |x: &String| {
            *x == s.id
                || x == ws
                || self.b.tab(x).is_some_and(|t| self.b.is_secret_tab(t))
                || self
                    .b
                    .groups
                    .iter()
                    .any(|g| g.id == *x && g.workspace_id == ws)
        };
        // A new tab goes to the tabs in front, and those are the user's own now.
        let joins = matches!(
            &r.kind,
            Kind::Cmd(Cmd::NewTab { hidden: false, .. } | Cmd::CreateGroup { .. })
        ) && self.b.active_workspace_id == ws;
        // These name no tab, and work in the one in front or on what a number stands for.
        let front = self.b.active_tab_id.as_deref();
        let other = match &r.kind {
            Kind::Cmd(
                Cmd::ExtOptions { .. }
                | Cmd::ExtPopup { .. }
                | Cmd::ExtPopupWarm { .. }
                | Cmd::ExtPanelClose {},
            ) => front.is_some_and(|t| self.is_secret(t)),
            Kind::Cmd(Cmd::DownloadAction { id, .. }) => crate::downloads::of(*id)
                .is_some_and(|(t, private)| self.not_for_agents(&t, private)),
            Kind::Cmd(Cmd::EndProcess { pid }) => {
                let row = self.perf.rows.iter().find(|p| p.pid == *pid);
                row.is_some_and(|p| self.hidden_row(p))
            }
            _ => false,
        };
        joins || other || r.tabs.iter().any(named)
    }

    pub(super) fn profile_cmd(&mut self, cmd: Cmd) {
        let now = now_ms();
        match cmd {
            Cmd::ProfileCreate {
                name,
                color,
                user_agent,
                ua_fixed,
                notify,
                avatar,
                secret,
            } => {
                let space = ProfileSpace {
                    workspace_id: String::new(),
                    ua_fixed,
                    notify,
                    avatar,
                    icon: None,
                    secret: secret.as_ref().map(|s| SecretSpace {
                        notify_locked: s.notify_locked,
                        lock_after_min: s.lock_after_min,
                        disabled: false,
                        locked: false,
                    }),
                };
                let Some(secret) = secret else {
                    let r = self.b.create_profile(&name, color, user_agent, space, now);
                    let r = r.and_then(|id| self.b.switch_profile(Some(&id), now));
                    return self.profile_result(r);
                };
                if self.b.secret().is_some() {
                    let e = "There is a secret profile already".to_string();
                    return self.profile_result(Err(e));
                }
                let then = Then::Create {
                    name,
                    color,
                    user_agent,
                    space: Box::new(space),
                };
                self.password(then, None, Some(secret.password));
            }
            Cmd::ProfileUpdate {
                id,
                name,
                color,
                user_agent,
                ua_fixed,
                notify,
                notify_locked,
                lock_after_min,
                avatar,
            } => {
                let old = self.with_dns_sessions(&id);
                let u = ProfileUpdate {
                    name,
                    color,
                    user_agent,
                    ua_fixed,
                    notify,
                    notify_locked,
                    lock_after_min,
                    avatar,
                };
                let r = self.b.update_profile(&id, u);
                if r.is_ok() {
                    self.sessions_net_changed(old);
                }
                self.profile_result(r);
            }
            Cmd::ProfileIcon { id, show } => {
                if let Err(e) = self.b.set_profile_icon(id.as_deref(), show) {
                    self.toast("error", &e);
                }
                self.finish();
            }
            Cmd::ProfileSwitch { id } => {
                let r = self.b.switch_profile(id.as_deref(), now);
                self.report(r);
            }
            Cmd::TabsToMain { ids, main } => {
                let r = self.b.move_to_main(&ids, main, now);
                self.report(r);
            }
            Cmd::ProfileLock {} => self.secret_lock(),
            Cmd::ProfileUnlock { password, open } => {
                self.password(Then::Unlock { open }, Some(password), None)
            }
            Cmd::ProfileDisable { password } => self.password(Then::Disable, Some(password), None),
            Cmd::ProfilePassword { old, new } => self.password(Then::Change, Some(old), Some(new)),
            _ => {}
        }
    }

    /// The dialog that asked stays open until it hears this.
    fn profile_result(&mut self, r: Result<(), String>) {
        self.send(&Msg::ProfileResult {
            ok: r.is_ok(),
            error: r.as_ref().err().map(String::as_str),
        });
    }

    fn fails(&self) -> Fails {
        let j = self.store.kv_get(FAILS).ok().flatten();
        j.and_then(|j| serde_json::from_str(&j).ok())
            .unwrap_or_default()
    }

    fn record(&self) -> Option<Record> {
        let j = self.store.kv_get(AUTH).ok().flatten()?;
        serde_json::from_str(&j).ok()
    }

    fn own_folder(&self, id: &str) -> PathBuf {
        self.views.data_dir.join(own_dir(id))
    }

    /// Check `old` against the stored record and make one for `new`, off the UI thread. To unlock, the thread also
    /// decrypts the folder.
    fn password(&mut self, then: Then, old: Option<Secret>, new: Option<Secret>) {
        if self.lock.busy {
            return; // the answer to the first question is on its way
        }
        if let Some(Err(e)) = new.as_ref().map(valid) {
            return self.profile_result(Err(e));
        }
        let mut auth = None;
        if old.is_some() {
            let now = now_ms();
            let mut f = self.fails();
            if f.until > now {
                let s = (f.until - now + 999) / 1000;
                let wait = match s {
                    0..=90 => format!("{s} seconds"),
                    _ => format!("{} minutes", (s + 59) / 60),
                };
                return self.profile_result(Err(format!("Too many tries. Wait {wait}")));
            }
            auth = self.record();
            if auth.is_none() {
                let e = "The password cannot be checked: its record is missing or damaged";
                return self.profile_result(Err(e.into()));
            }
            // Counted before the check: ending Flux in between must not give another free try.
            f.n = f.n.saturating_add(1);
            f.until = now + pause_ms(f.n);
            let saved = serde_json::to_string(&f).unwrap_or_default();
            if self.store.kv_set(FAILS, &saved).is_err() {
                let e = "The password cannot be checked now: Flux could not write its data";
                return self.profile_result(Err(e.into()));
            }
        }
        self.lock.busy = true;
        let px = self.proxy.clone();
        // Unlocking also decrypts the folder. A thread that encrypts it right now has to give way.
        let folder = match then {
            Then::Unlock { .. } => self.b.secret().map(|s| self.own_folder(&s.id)),
            _ => None,
        };
        let sealing = self.lock.sealing.clone();
        // A copy that is carried between computers cannot use the keys of Windows.
        let root = self.views.data_dir.parent();
        let windows = !root.is_some_and(crate::is_portable_data);
        std::thread::spawn(move || {
            let answer = check(auth, old, new, windows);
            let open = match (&answer, folder) {
                (Answer::Right(key, _), Some(dir)) => Some((key.clone(), dir)),
                _ => None,
            };
            if let (Some(s), true) = (&sealing, open.is_some()) {
                s.store(true, Ordering::SeqCst);
            }
            // The answer first: only the pages have to wait for the files.
            let _ = px.send_event(Ev::Password(Box::new(Checked { then, answer })));
            if let Some((key, dir)) = open {
                let t = Instant::now();
                let r = vault::open_dir(&dir, &key).map_err(|e| e.to_string());
                tracing::info!("secret profile decrypted: {}, {:?}", r.is_ok(), t.elapsed());
                let _ = px.send_event(Ev::Vault(VaultDone::Opened(r)));
            }
        });
    }

    pub(super) fn password_checked(&mut self, c: Checked) {
        self.lock.busy = false;
        let now = now_ms();
        // Decrypting stopped the thread that encrypts, and that one does not answer any more. What it left is looked
        // at again: after a failure by the next `vault_tick`.
        if matches!(c.then, Then::Unlock { .. }) && !matches!(c.answer, Answer::Wrong) {
            if let Some(s) = self.lock.sealing.take() {
                s.store(true, Ordering::SeqCst);
            }
            self.lock.sealed = false;
            self.lock.retry = None;
        }
        let (key, new) = match c.answer {
            Answer::Right(key, new) => (key, new),
            Answer::Failed(e) => {
                // The password was not the problem: the try does not count.
                if !matches!(c.then, Then::Create { .. }) {
                    self.store.kv_del(FAILS);
                }
                return self.profile_result(Err(e));
            }
            Answer::Wrong => {
                let n = self.fails().n;
                let e = match FREE_TRIES.saturating_sub(n) {
                    0 => format!("Wrong PIN or password. Wait {} seconds", pause_ms(n) / 1000),
                    _ => "Wrong PIN or password".to_string(),
                };
                return self.profile_result(Err(e));
            }
        };
        if !matches!(c.then, Then::Create { .. }) {
            self.store.kv_del(FAILS);
        }
        let store_new = |app: &mut Self| -> Result<(), String> {
            let j = new.as_ref().and_then(|r| serde_json::to_string(r).ok());
            let saved = j.is_some_and(|j| app.store.kv_set(AUTH, &j).is_ok());
            app.lock.sealer.to = new.as_ref().and_then(Record::public);
            saved
                .then_some(())
                .ok_or_else(|| "The password could not be saved".into())
        };
        let r = match c.then {
            Then::Create {
                name,
                color,
                user_agent,
                space,
            } => {
                // The profile first (it can be refused); without a stored password it must not stay.
                match self.b.create_profile(&name, color, user_agent, *space, now) {
                    Ok(id) => match store_new(self) {
                        Ok(()) => {
                            self.store.kv_del(FAILS);
                            self.lock.used = Some(Instant::now());
                            self.lock.sealed = false;
                            self.login_secret_opened(key);
                            self.b.switch_profile(Some(&id), now)
                        }
                        Err(e) => {
                            let _ = self.b.delete_session(&id, now);
                            Err(e)
                        }
                    },
                    Err(e) => Err(e),
                }
            }
            Then::Unlock { open } => {
                self.lock.opening += 1; // until `VaultDone::Opened`
                self.views.opening = true;
                open_texts(&mut self.b, &key);
                self.login_secret_opened(key);
                self.b.unlock_secret(now);
                self.perf.woke = false; // its messaging tabs load now, so that they can go on behind the next lock
                self.lock.used = Some(Instant::now());
                for id in std::mem::take(&mut self.lock.muted) {
                    if let Some(v) = self.views.get(&id) {
                        let _ = platform::set_muted(v, false);
                    }
                }
                self.send_downloads();
                self.send_permission_asks();
                let id = self.b.secret().map(|s| s.id.clone());
                match id.filter(|_| open) {
                    Some(id) => self.b.switch_profile(Some(&id), now),
                    None => Ok(()),
                }
            }
            Then::Disable => {
                self.secret_lock();
                self.b.disable_secret(now)
            }
            Then::Change => store_new(self),
        };
        self.profile_result(r);
        self.finish();
    }

    /// Lock now. Everything of the profile that is on screen or in the interface goes.
    pub(super) fn secret_lock(&mut self) {
        let ids: Vec<String> = self
            .b
            .tabs
            .iter()
            .filter(|t| self.b.is_secret_tab(t))
            .map(|t| t.id.clone())
            .collect();
        // Everything stops, but for tabs with "Stay active" and, if the user wants that, those that bring messages.
        let notify = self.b.secret().and_then(Session::secret);
        let notify = notify.is_some_and(|s| s.notify_locked);
        let stays = |id: &&String| {
            self.b.tab(id).is_some_and(|t| t.keep_awake) || (notify && self.brings_messages(id))
        };
        let stay: Vec<String> = ids.iter().filter(stays).cloned().collect();
        if !self.b.lock_secret_but(now_ms(), &stay) {
            return;
        }
        self.rest_behind_lock(&stay);
        tracing::info!("secret profile locked");
        // A tab of it among the main tabs stays in front and asks for the PIN: that is where typing goes.
        let front = self.b.active_tab_id.as_deref();
        if front.is_some_and(|t| self.b.tab_locked(t)) && platform::in_front(self.win.hwnd()) {
            let _ = self.chrome.focus();
        }
        for id in &ids {
            self.devtools_close(id);
            self.net_forget_tab(id);
            let live = self.b.tab(id).filter(|t| t.state.is_live());
            if let (Some(t), Some(v)) = (live, self.views.get(id))
                && !t.muted
                && platform::set_muted(v, true).is_ok()
            {
                self.lock.muted.insert(id.clone());
            }
        }
        self.tools_forget_tabs(&ids);
        self.find.take_if(|f| ids.contains(&f.0));
        let profile = self.b.secret().map(|s| s.profile.clone());
        self.perm_views.retain(|v| Some(&v.0) != profile.as_ref());
        self.ext_views_lost();
        crate::assets::set_behind(vec![]);
        crate::assets::set_shot(vec![]);
        if let Some(s) = self.b.secret().map(|s| s.id.clone()) {
            crate::notify::close_session(&s);
        }
        // Finished ones are not tied to a tab for ever, so all private ones leave the list. The files stay.
        crate::downloads::forget_private();
        self.send_downloads();
        self.send_permission_asks();
    }

    /// From `tick`: lock when nobody has used the profile for as long as the user said.
    pub(super) fn secret_tick(&mut self) {
        let after = self.b.secret().and_then(Session::secret);
        let Some(min) = after
            .filter(|s| !s.locked && s.lock_after_min > 0)
            .map(|s| s.lock_after_min)
        else {
            return;
        };
        let front = self.b.active_tab_id.as_deref();
        // Not `self.focused`: tao calls the window unfocused while a page in it has the keyboard.
        let main = platform::in_front(self.win.hwnd()) && front.is_some_and(|t| self.is_secret(t));
        let secret = self.b.secret().map(|s| s.id.as_str());
        let in_front = main || secret.is_some_and(|s| self.ext_window_in_front(s));
        let limit = Duration::from_secs(u64::from(min) * 60);
        let since = self.lock.used.map_or(limit, |t| t.elapsed());
        if in_front && platform::idle_time() < Duration::from_secs(10) {
            self.lock.used = Some(Instant::now());
        } else if since >= limit {
            self.secret_lock();
        }
    }

    /// The secret profile `id` was deleted: its password and all its files go with it.
    pub(super) fn secret_gone(&mut self, id: &str) {
        self.store.kv_del(AUTH);
        self.store.kv_del(FAILS);
        if let Some(s) = self.lock.sealing.take() {
            s.store(true, Ordering::SeqCst);
        }
        self.lock = Lock::default();
        let _ = self.store.kv_set(TRASH, &own_dir(id));
        self.views.close_own(id, "");
        self.take_out_trash();
    }

    /// Delete the folder of a secret profile that is gone; again at every start until it worked.
    fn take_out_trash(&self) {
        let Some(name) = self.store.kv_get(TRASH).ok().flatten() else {
            return;
        };
        let used = self.b.secret().is_some_and(|s| own_dir(&s.id) == name);
        if used || !name.starts_with("secret-") || name.contains(['/', '\\', '.']) {
            return self.store.kv_del(TRASH);
        }
        let (dir, px) = (self.views.data_dir.join(name), self.proxy.clone());
        std::thread::spawn(move || {
            for _ in 0..60 {
                if vault::remove(&dir).is_ok() {
                    let _ = px.send_event(Ev::Vault(VaultDone::Removed));
                    return;
                }
                std::thread::sleep(Duration::from_millis(500));
            }
            tracing::warn!(
                "a deleted profile still has files in use; tried again at the next start"
            );
        });
    }

    /// Once, before anything is saved.
    pub(super) fn vault_start(&mut self) {
        self.lock.sealer.to = self.record().and_then(|r| r.public());
        self.take_out_trash();
    }

    /// Encrypt what lies open although the profile is locked and nothing of it runs: after locking, after the last
    /// page that was kept for its notifications, and after a crash. From `finish` and `tick`.
    pub(super) fn vault_tick(&mut self) {
        let busy = self.lock.busy || self.lock.opening > 0;
        if self.lock.sealed || busy || self.lock.sealing.is_some() {
            return;
        }
        if self.lock.retry.is_some_and(|t| Instant::now() < t) {
            return;
        }
        let Some(s) = self.b.secret().filter(|s| s.locked()) else {
            return;
        };
        let (id, profile) = (s.id.clone(), s.profile.clone());
        let dir = self.own_folder(&id);
        if !self.views.close_own(&id, &profile) {
            return; // a page still runs behind the lock
        }
        self.ext_rest(Some(&id));
        if !vault::exposed(&dir) {
            self.lock.sealed = true;
            return;
        }
        let Some(to) = self.lock.sealer.to else {
            self.lock.sealed = true; // said once is enough
            tracing::error!("the secret profile cannot be encrypted: its record is missing");
            return;
        };
        let (stop, px) = (Arc::new(AtomicBool::new(false)), self.proxy.clone());
        self.lock.sealing = Some(stop.clone());
        std::thread::spawn(move || {
            let t = Instant::now();
            let r = vault::seal_soon(&dir, &to, &stop, 120);
            if !stop.load(Ordering::SeqCst) {
                let ok = match r {
                    Ok(ok) => ok,
                    Err(e) => {
                        tracing::error!("the secret profile could not be encrypted: {e}");
                        false
                    }
                };
                tracing::info!("secret profile encrypted: {ok}, {:?}", t.elapsed());
                let _ = px.send_event(Ev::Vault(VaultDone::Sealed(ok)));
            }
        });
    }

    pub(super) fn vault_done(&mut self, d: VaultDone) {
        match d {
            VaultDone::Removed => self.store.kv_del(TRASH),
            VaultDone::Opened(r) => {
                self.lock.opening = self.lock.opening.saturating_sub(1);
                self.views.opening = self.lock.opening > 0;
                if let Err(e) = r {
                    tracing::error!("the secret profile could not be decrypted: {e}");
                    self.secret_lock();
                    self.toast(
                        "error",
                        &format!("The secret profile is locked again: its files could not be decrypted ({e})"),
                    );
                }
                self.finish();
            }
            // From a thread that was stopped just as it finished.
            VaultDone::Sealed(_) if self.lock.sealing.is_none() => {}
            VaultDone::Sealed(ok) => {
                self.lock.sealing = None;
                self.lock.sealed = ok;
                let again = (!ok).then(|| Instant::now() + Duration::from_secs(180));
                let first = self.lock.retry.is_none();
                self.lock.retry = again;
                if !ok && first {
                    self.toast(
                        "error",
                        "The secret profile is locked, but its files could not be encrypted yet. Flux keeps trying.",
                    );
                }
            }
        }
    }

    /// For the end of the program, when its browser processes are gone. Locked or not: it starts locked.
    pub fn last_seal(&self) -> Option<LastSeal> {
        let dir = self.own_folder(&self.b.secret()?.id);
        Some(LastSeal(dir, self.lock.sealer.to?))
    }

    /// What is written to the database.
    pub(super) fn saved_state(&mut self) -> State {
        let mut st = self.b.state(Metrics::default());
        st.tabs
            .retain(|t| t.workspace_id != crate::browser::AGENT_SPACE);
        // Ids only, but whoever reads them would know that there was a private tab.
        let b = &self.b;
        st.splits.retain_mut(|s| saved_split(b, s));
        self.lock.sealer.state(&self.b, &mut st);
        st
    }
}

/// The split as it is saved: without its private tabs. None of it with the secret profile, or with less than two left.
fn saved_split(b: &Browser, s: &mut crate::split::Split) -> bool {
    let tabs: Vec<String> = s.tabs().into_iter().map(String::from).collect();
    let secret = |t: &String| b.tab(t).is_some_and(|t| b.is_secret_tab(t));
    let private = |t: &String| {
        let session = b.tab(t).and_then(|t| b.session(&t.session_id));
        session.is_none_or(|s| s.temporary)
    };
    !tabs.iter().any(secret) && tabs.iter().filter(|t| private(t)).all(|t| s.take_out(t))
}

/// What a thread of the vault has to say.
pub enum VaultDone {
    Sealed(bool),
    Opened(Result<(), String>),
    Removed,
}

fn check(auth: Option<Record>, old: Option<Secret>, new: Option<Secret>, windows: bool) -> Answer {
    const SAVE: &str = "The password could not be saved";
    let key = match (&auth, &old) {
        (Some(a), Some(p)) => match a.open(p.text()) {
            Ok(Some(key)) => key,
            Ok(None) => return Answer::Wrong,
            Err(e) => return Answer::Failed(format!("The password cannot be checked: {e}")),
        },
        // A new secret profile.
        (None, None) => Private::new(),
        _ => return Answer::Wrong,
    };
    let made = new.map(|p| Record::wrap(&key, p.text(), windows));
    match made.transpose() {
        Ok(new) => Answer::Right(key, new),
        Err(e) => {
            tracing::error!("no record for the password: {e}");
            Answer::Failed(SAVE.into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn secret(s: &str) -> Secret {
        serde_json::from_value(serde_json::json!(s)).unwrap()
    }

    #[test]
    fn only_the_right_password_opens() {
        let Answer::Right(key, Some(a)) = check(None, None, Some(secret("2580")), true) else {
            panic!("no record");
        };
        // The key of a new one is the key that its password opens.
        let text = vault::seal_text(&a.public().unwrap(), "t", "x").unwrap();
        assert_eq!(vault::open_text(&key, "t", &text).as_deref(), Some("x"));
        let ask = |a: &Record, p, new| check(Some(a.clone()), Some(secret(p)), new, true);
        assert!(matches!(ask(&a, "2580", None), Answer::Right(_, None)));
        assert!(matches!(ask(&a, "2581", None), Answer::Wrong));
        assert!(matches!(ask(&a, "", None), Answer::Wrong));
        assert!(matches!(
            check(Some(a.clone()), None, None, true),
            Answer::Wrong
        ));
        assert!(!serde_json::to_string(&a).unwrap().contains("2580"));
        // A new password opens the same key, so nothing has to be encrypted again; the old one opens nothing.
        let Answer::Right(_, Some(b)) = ask(&a, "2580", Some(secret("hunter22"))) else {
            panic!("no new record");
        };
        assert_eq!(a.public(), b.public());
        assert!(matches!(ask(&b, "2580", None), Answer::Wrong));
        assert!(matches!(ask(&b, "hunter22", None), Answer::Right(_, None)));
        // Wrong old password: no new record either.
        let r = ask(&a, "2581", Some(secret("hunter22")));
        assert!(matches!(r, Answer::Wrong));
    }

    /// A browser with a secret profile that has one tab, with another one brought to the main tabs, and a group.
    fn with_secret() -> (Browser, Record, Private) {
        let a = Record::create("2580", false).unwrap();
        let key = a.open("2580").unwrap().unwrap();
        let mut b = Browser::default();
        let space = ProfileSpace {
            secret: ProfileSpace::unreadable().secret,
            ..ProfileSpace::unreadable()
        };
        let id = b.create_profile("S", None, None, space, 1).unwrap();
        b.switch_profile(Some(&id), 2).unwrap();
        for (n, u) in [
            (3, "https://one.example/secret"),
            (4, "https://two.example/secret"),
        ] {
            b.new_tab(Some(u), None, None, None, n).unwrap();
        }
        let two = b.tabs.last().unwrap().id.clone();
        b.move_to_main(&[two], true, 5).unwrap();
        (b, a, key)
    }

    #[test]
    fn a_locked_profile_answers_to_nothing_that_names_it() {
        let (mut b, ..) = with_secret();
        let id = b.secret().unwrap().id.clone();
        let tabs: Vec<String> = b.tabs.iter().map(|t| t.id.clone()).collect();
        let c = |v: serde_json::Value| serde_json::from_value::<Cmd>(v).unwrap();
        use serde_json::json;
        let named = |t: &str| {
            [
                json!({"cmd":"navigate","id":t,"url":"https://a.example"}),
                json!({"cmd":"reload","id":t}),
                json!({"cmd":"back","id":t}),
                json!({"cmd":"save_page","id":t}),
                json!({"cmd":"mute_tabs","ids":["other",t],"muted":true}),
                json!({"cmd":"login_fill","tab_id":t,"scope":"","login_id":"x"}),
                json!({"cmd":"logins_export","scope":id}),
                json!({"cmd":"login_reveal","scope":id,"login_id":"x"}),
                json!({"cmd":"new_tab","mode":"existing","session_id":id}),
            ]
        };
        for t in &tabs {
            assert!(
                named(t).into_iter().all(|v| !behind_lock(&b, &c(v))),
                "open"
            );
        }
        b.lock_secret(9);
        for t in &tabs {
            for v in named(t) {
                assert!(behind_lock(&b, &c(v.clone())), "{v}");
            }
            // The tab itself can still be moved out of the way.
            for v in [
                json!({"cmd":"activate_tab","id":t}),
                json!({"cmd":"close_tabs","ids":[t]}),
            ] {
                assert!(!behind_lock(&b, &c(v)));
            }
        }
        // Nothing else is held up, and locked options cannot be changed.
        assert!(!behind_lock(&b, &c(json!({"cmd":"reload","id":"another"}))));
        let u = crate::model::ProfileUpdate {
            lock_after_min: Some(0),
            ..Default::default()
        };
        assert!(b.update_profile(&id, u).is_err());
    }

    #[test]
    fn what_was_made_from_a_profile_follows_it() {
        let mut b = Browser::default();
        let mut space = ProfileSpace::unreadable();
        (space.secret, space.ua_fixed, space.notify) = (None, true, false);
        let id = b.create_profile("Work", None, None, space, 1).unwrap();
        b.switch_profile(Some(&id), 2).unwrap();
        b.new_tab(Some("https://one.example"), None, None, None, 3)
            .unwrap();
        let tab = b.tabs.last().unwrap().id.clone();
        let dns = Some("https://dns.google/dns-query");
        b.set_tab_dns(&tab, dns, 4).unwrap();
        let made = b.tab(&tab).unwrap().session_id.clone();
        assert_ne!(made, id);
        assert_eq!(b.owner_profile(&made).map(|p| p.id.as_str()), Some(&*id));
        let ua = Some(Some("Other/1".to_string()));
        assert!(b.update_session(&made, None, None, ua, None).is_err());
        assert_eq!(
            crate::notify::show_of(&b.sessions, &made),
            crate::notify::Show::Off
        );
        // Signed in there as well: it goes with the profile, and so does its tab.
        b.delete_session(&id, 5).unwrap();
        assert!(b.session(&made).is_none() && b.tab(&tab).is_none());
    }

    #[test]
    fn the_picture_in_the_toolbar_can_be_chosen_behind_the_lock() {
        let mut b = Browser::default();
        let mut space = ProfileSpace::unreadable();
        space.secret = ProfileSpace::unreadable().secret;
        let id = b.create_profile("S", None, None, space, 1).unwrap();
        b.lock_secret(2);
        let cmd = |id: &str| Cmd::ProfileIcon {
            id: Some(id.into()),
            show: "news".into(),
        };
        assert!(!behind_lock(&b, &cmd(&id)));
        b.set_profile_icon(Some(&id), "news".into()).unwrap();
        b.set_profile_icon(None, "never".into()).unwrap();
        assert!(b.set_profile_icon(Some(&id), "x".into()).is_err());
        assert!(b.set_profile_icon(Some("none"), "news".into()).is_err());
        let icon = |b: &Browser| b.session(&id).unwrap().space.clone().unwrap().icon;
        assert_eq!(icon(&b).as_deref(), Some("news"));
        assert_eq!(b.settings.interface.main_icon.as_deref(), Some("never"));
        assert!(b.secret_locked());
        // A profile saved by an earlier version has no choice yet.
        let old: ProfileSpace = serde_json::from_str(r#"{"workspace_id":"w"}"#).unwrap();
        assert_eq!(old.icon, None);
    }

    #[test]
    fn a_refused_change_of_a_profile_changes_nothing() {
        let mut b = Browser::default();
        let mut space = ProfileSpace::unreadable();
        space.secret = None;
        b.create_profile("Home", None, None, space.clone(), 1)
            .unwrap();
        let id = b.create_profile("Work", None, None, space, 2).unwrap();
        for name in ["home", " ", &"n".repeat(41)] {
            let u = crate::model::ProfileUpdate {
                name: Some(name.into()),
                notify: Some(true),
                ..Default::default()
            };
            assert!(b.update_profile(&id, u).is_err());
        }
        let p = b.session(&id).unwrap();
        assert_eq!(p.name, "Work");
        assert!(!p.space.as_ref().unwrap().notify);
        let same = crate::model::ProfileUpdate {
            name: Some("Work".into()),
            ..Default::default()
        };
        b.update_profile(&id, same).unwrap();
    }

    #[test]
    fn agents_get_no_trace_of_the_secret_profile() {
        let (mut b, ..) = with_secret();
        let sid = b.secret().unwrap().id.clone();
        let tab = b.tabs.last().unwrap().id.clone();
        let mut st = b.state(Metrics::default());
        st.shield_stats.per_tab.insert(tab.clone(), 3);
        let mut masked = st.clone();
        b.without_secret(&mut st);
        let said = serde_json::to_string(&st).unwrap();
        assert!(!said.contains(&tab) && !said.contains(&sid), "{said}");
        // Locked, the interface gets no count for it either.
        b.lock_secret(9);
        b.mask(&mut masked);
        assert!(masked.shield_stats.per_tab.is_empty());
    }

    #[test]
    fn saved_tabs_of_the_secret_profile_are_unreadable() {
        let (mut b, a, key) = with_secret();
        for t in &mut b.tabs {
            t.title = "MARKER title".into();
            t.custom_title = Some("MARKER name".into());
            t.favicon = Some("data:MARKER".into());
        }
        let ws = b.secret().unwrap().space.clone().unwrap().workspace_id;
        b.groups.push(Group {
            id: "g".into(),
            workspace_id: ws,
            name: "MARKER group".into(),
            color: "#fff".into(),
            collapsed: false,
        });
        let mut sealer = Sealer {
            to: a.public(),
            ..Default::default()
        };
        let mut st = b.state(Metrics::default());
        sealer.state(&b, &mut st);
        let mine: Vec<&Tab> = st.tabs.iter().filter(|t| b.is_secret_tab(t)).collect();
        assert!(mine.len() >= 2);
        let raw = serde_json::to_string(&(&mine, &st.groups)).unwrap();
        assert!(!raw.contains("MARKER") && !raw.contains("example"));
        // Saving again gives the same text; a locked start gives it back as it is.
        let mut again = b.state(Metrics::default());
        sealer.state(&b, &mut again);
        assert_eq!(st.tabs, again.tabs);
        let mut c = Browser::from_state(st.clone());
        assert!(c.secret_locked());
        let mut third = c.state(Metrics::default());
        Sealer::default().state(&c, &mut third);
        let urls = |s: &State| s.tabs.iter().map(|t| t.url.clone()).collect::<Vec<_>>();
        assert_eq!(urls(&st), urls(&third));
        // The right key brings all of it back, another one only empty pages.
        open_texts(&mut c, &key);
        assert!(c.tabs.iter().any(|t| t.url == "https://two.example/secret"));
        assert!(c.groups.iter().any(|g| g.name == "MARKER group"));
        let mut d = Browser::from_state(st);
        let other = Record::create("2580", false).unwrap();
        open_texts(&mut d, &other.open("2580").unwrap().unwrap());
        assert!(d
            .tabs
            .iter()
            .all(|t| !t.url.contains("example") && !t.url.starts_with("sealed:")));
    }

    #[test]
    fn without_a_key_nothing_readable_is_saved() {
        let (b, ..) = with_secret();
        let mut st = b.state(Metrics::default());
        Sealer::default().state(&b, &mut st);
        assert!(!serde_json::to_string(&st.tabs).unwrap().contains("example"));
    }

    #[test]
    fn a_saved_split_leaves_private_tabs_out() {
        use crate::{model::SessionMode, split::Layout};
        let mut b = Browser::default();
        let mut open = |m| {
            b.new_tab(Some("https://a.example"), m, None, None, 1)
                .unwrap()
        };
        let (x, y) = (open(None), open(None));
        let private = open(Some(SessionMode::Temporary));
        b.split_make(&[x.clone(), private.clone(), y.clone()], Layout::Columns, 2)
            .unwrap();
        let mut s = b.splits[0].clone();
        assert!(saved_split(&b, &mut s));
        assert_eq!(s.tabs(), [&x, &y]);
        assert!(s.valid());
        b.split_make(&[x, private], Layout::Columns, 3).unwrap();
        let mut s = b.splits.last().unwrap().clone();
        assert!(!saved_split(&b, &mut s), "one tab is no split");
    }

    #[test]
    fn wrong_answers_cost_time() {
        assert_eq!((pause_ms(0), pause_ms(4)), (0, 0));
        assert_eq!((pause_ms(5), pause_ms(6)), (30_000, 60_000));
        assert_eq!((pause_ms(40), pause_ms(u32::MAX)), (3_600_000, 3_600_000));
    }

    #[test]
    fn password_length() {
        assert!(valid(&secret("123")).is_err() && valid(&secret("1234")).is_ok());
        assert!(valid(&secret(&"x".repeat(129))).is_err());
        assert_eq!(format!("{:?}", secret("2580")), "[redacted]");
    }
}
