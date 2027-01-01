//! "Copy from Main" (OD-049): what an extension saved in Main goes into its copy in one other session, such as a
//! password manager that is signed in only once. Main only, one way, only when the user asks, and only while
//! `Settings::ext_share` is on.
//! The data passes through memory. It is never logged, and neither is what the engine says about a failed script.
use super::*;
use crate::ext::{Ext, ExtEv};
use serde_json::{json, Value};
use std::{cell::RefCell, rc::Rc};

/// How long reading, and then writing, may take. The extension may have to be added to the account first.
const STEP: Duration = Duration::from_secs(20);
/// How long the page stays after writing.
const RESTART: Duration = Duration::from_secs(1);
const TICK: Duration = Duration::from_millis(250);
/// The engine keeps 10 MB for an extension, more only for those that ask.
const MOST: usize = 32 * 1024 * 1024;

/// Both run in a page of the extension itself. "" = not there yet.
const READ: &str = "(async()=>{const s=globalThis.chrome&&chrome.storage;if(location.origin!==__O__||!s||!s.local)return '';\
const local=await s.local.get(null),sync=s.sync?await s.sync.get(null):{};\
return Object.keys(local).length+Object.keys(sync).length?JSON.stringify({local,sync}):'none'})()";
/// The new values go in before the old ones go out: if it stops halfway, nothing that was there is missing.
/// Only a new start of the extension makes it read them.
const WRITE: &str = "(async()=>{const s=globalThis.chrome&&chrome.storage;if(location.origin!==__O__||!s||!s.local)return '';\
const d=JSON.parse(__D__);try{for(const k of['local','sync']){const a=s[k];if(!a)continue;const old=Object.keys(await a.get(null));\
await a.set(d[k]);const gone=old.filter(x=>!Object.hasOwn(d[k],x));if(gone.length)await a.remove(gone)}}catch{return 'failed'}\
setTimeout(()=>chrome.runtime.reload(),100);return 'done'})()";

pub(super) struct Copy {
    /// Counts up with every step, so that a late answer of the one before is ignored.
    n: u64,
    id: String,
    session: String,
    /// Where it reads or writes now: session, profile and environment.
    at: String,
    profile: String,
    env: Env,
    pub(super) view: WebView,
    /// None while it reads.
    data: Option<String>,
    loaded: bool,
    asked: bool,
    /// Written. The page stays a moment, until it has started the extension again.
    done: bool,
    until: Instant,
}

impl Copy {
    /// The view that can add the extension to this account, if no page of it is open.
    pub(super) fn view_of(&self, profile: &str) -> Option<&WebView> {
        (self.profile == profile).then_some(&self.view)
    }
}

/// Whether the data of Main may go into `to`, and if not, why.
fn allowed(on: bool, main: &str, to: Option<&Session>) -> Result<(), &'static str> {
    match to {
        _ if !on => Err("Copying from Main is off. Turn it on in Settings, Extensions."),
        None => Err("This session is gone."),
        Some(s) if s.temporary => Err("Extensions do not run in private tabs."),
        Some(s) if s.locked() => Err("This profile is locked. Unlock it first."),
        Some(s) if s.id == main => Err("This is Main already."),
        Some(_) => Ok(()),
    }
}

fn script(js: &str, id: &str, data: &str) -> String {
    let text = |s: &str| Value::from(s).to_string();
    // The data last: what stands in it must not be taken for a mark.
    js.replace("__O__", &text(&format!("chrome-extension://{id}")))
        .replace("__D__", &text(data))
}

impl App {
    pub(super) fn ext_copy(&mut self, id: &str, session: &str) {
        let session = self.b.account(session);
        if self.xt.copy.is_some() {
            return self.toast(
                "info",
                "Another copy is still running. Try again in a moment.",
            );
        }
        let Some((main, profile)) = self
            .b
            .main_session()
            .map(|s| (s.id.clone(), s.profile.clone()))
        else {
            return;
        };
        if let Err(e) = self.ext_copy_ok(id, &session) {
            return self.toast("error", &e);
        }
        if !self.ext_may_run(id, &main) {
            let say = format!(
                "{} does not run in Main now. Start it there first.",
                self.ext_name(id)
            );
            return self.toast("error", &say);
        }
        if let Err(e) = self.ext_copy_step(id, &session, main, profile, None) {
            self.ext_copy_failed(id, &e);
        }
    }

    fn ext_name(&self, id: &str) -> String {
        let e = self.xt.list.iter().find(|e| e.id == id);
        e.map_or_else(|| "The extension".into(), |e| e.name.clone())
    }

    fn ext_copy_ok(&self, id: &str, session: &str) -> Result<(), String> {
        let main = self.b.main_session().map(|s| s.id.as_str());
        allowed(
            self.b.settings.ext_share,
            main.unwrap_or_default(),
            self.b.session(session),
        )?;
        let here = |e: &Ext| e.id == id && e.enabled && !e.removed;
        match self.xt.list.iter().any(here) {
            true => Ok(()),
            false => Err("This extension is off.".into()),
        }
    }

    /// The account it reads or writes now is still the one it opened: a new proxy or DNS server gives it another copy
    /// of the extension.
    fn ext_copy_there(&self) -> bool {
        self.xt.copy.as_ref().is_some_and(|c| {
            let now = self.b.session(&c.at).filter(|s| s.profile == c.profile);
            now.is_some_and(|s| Env::of(s, &self.b.settings.effective()) == c.env)
        })
    }

    /// The data of this session is being cleared.
    pub(super) fn ext_copy_stop(&mut self, session: &str) {
        let main = self.b.main_session().map(|s| s.id.clone());
        let touched = |c: &mut Copy| c.session == session || main.as_deref() == Some(session);
        self.xt.copy.take_if(touched);
    }

    fn ext_copy_half(&mut self, id: &str) {
        tracing::warn!("copying the data of extension {id} stopped while writing");
        let say = format!(
            "{} may be copied only in part. Copy it again.",
            self.ext_name(id)
        );
        self.toast("error", &say);
    }

    fn ext_copy_failed(&mut self, id: &str, why: &str) {
        tracing::warn!("copying the data of extension {id} failed");
        let say = format!("{} was not copied. {why}", self.ext_name(id));
        self.toast("error", &say);
    }

    /// Open a hidden page of the extension in account `at`: to read, or with `data` to write.
    fn ext_copy_step(
        &mut self,
        id: &str,
        session: &str,
        at: String,
        profile: String,
        data: Option<String>,
    ) -> Result<(), String> {
        let s = self.b.session(&at).ok_or("The session is gone.")?;
        let env = Env::of(s, &self.b.settings.effective());
        let origin = Rc::new(RefCell::new(format!("chrome-extension://{id}/")));
        let rect = super::extcmd::hidden_rect((100.0, 100.0));
        let view = self
            .views
            .build_popup(&self.win, &profile, (&env, false), origin, rect, 0)
            .map_err(|e| {
                tracing::warn!("view to copy extension data failed: {e}");
                "Try again."
            })?;
        self.xt.pop_n += 1;
        let n = self.xt.pop_n;
        self.xt.copy = Some(Copy {
            n,
            id: id.into(),
            session: session.into(),
            at,
            profile: profile.clone(),
            env,
            view,
            data,
            loaded: false,
            asked: false,
            done: false,
            until: Instant::now() + STEP,
        });
        self.ext_sync_profile(&profile);
        self.ext_after(TICK, ExtEv::CopyTick(n));
        Ok(())
    }

    /// Goes on until the page has answered, or the time is up.
    pub(super) fn ext_copy_tick(&mut self, n: u64) {
        let Some((id, session, until)) = (self.xt.copy.as_ref().filter(|c| c.n == n))
            .map(|c| (c.id.clone(), c.session.clone(), c.until))
        else {
            return;
        };
        if self.xt.copy.take_if(|c| c.done).is_some() {
            return;
        }
        if !self.ext_copy_there() {
            self.xt.copy = None;
            return self.ext_copy_failed(&id, "The session has changed. Try again.");
        }
        // Everything may have changed since the last look, the lock too.
        let late = (Instant::now() > until).then(|| "It took too long. Try again.".to_string());
        if let Some(e) = self.ext_copy_ok(&id, &session).err().or(late) {
            let wrote = self
                .xt
                .copy
                .take()
                .is_some_and(|c| c.data.is_some() && c.asked);
            return match wrote {
                true => self.ext_copy_half(&id),
                false => self.ext_copy_failed(&id, &e),
            };
        }
        self.ext_after(TICK, ExtEv::CopyTick(n));
        let (px, xt) = (self.proxy.clone(), &mut self.xt);
        let Some(c) = xt.copy.as_mut().filter(|c| !c.asked) else {
            return;
        };
        let there = |e: &Ext| e.id == id && e.applied.contains_key(&c.profile);
        if xt.busy.contains(&c.profile) || !xt.list.iter().any(there) {
            return;
        }
        if !c.loaded {
            let page = format!("chrome-extension://{id}/manifest.json#flux-copy");
            c.loaded = c.view.load_url(&page).is_ok();
            return;
        }
        let js = match &c.data {
            None => script(READ, &id, ""),
            Some(d) => script(WRITE, &id, d),
        };
        let p = json!({"expression": js, "awaitPromise": true, "returnByValue": true});
        let r =
            crate::platform::cdp_call(&c.view, "", "Runtime.evaluate", &p.to_string(), move |r| {
                let v = r.ok().and_then(|j| serde_json::from_str(&j).ok());
                let said =
                    v.and_then(|v: Value| Some(v.pointer("/result/value")?.as_str()?.into()));
                let _ = px.send_event(Ev::Ext(ExtEv::CopySaid(n, said.unwrap_or_default())));
            });
        c.asked = r.is_ok();
    }

    pub(super) fn ext_copy_said(&mut self, n: u64, said: String) {
        // The next look says why it ends.
        if !self.ext_copy_there() {
            return;
        }
        let Some(c) = self.xt.copy.as_mut().filter(|c| c.n == n) else {
            return;
        };
        if said == "failed" {
            let id = c.id.clone();
            self.xt.copy = None;
            return self.ext_copy_half(&id);
        }
        if said.is_empty() {
            // The page came up before the extension did.
            (c.asked, c.loaded) = (false, false);
            return;
        }
        if c.data.take().is_some() {
            // Its next look is the last one.
            c.done = true;
            self.xt.pop_n += 1;
            c.n = self.xt.pop_n;
            let (n, id, session) = (c.n, c.id.clone(), c.session.clone());
            self.ext_after(RESTART, ExtEv::CopyTick(n));
            tracing::info!("extension {id} copied from Main");
            let to = self.b.session(&session).map(|s| s.name.clone());
            let say = format!(
                "{} in {} has the settings and sign-in of Main now. Reload pages that are open there.",
                self.ext_name(&id),
                to.unwrap_or_default()
            );
            return self.toast("info", &say);
        }
        let Some(c) = self.xt.copy.take() else { return };
        let name = self.ext_name(&c.id);
        if said == "none" {
            let say = format!("{name} has nothing saved in Main yet.");
            return self.toast("info", &say);
        }
        if said.len() > MOST {
            return self.ext_copy_failed(&c.id, "It has saved too much in Main.");
        }
        if let Err(e) = self.ext_copy_ok(&c.id, &c.session) {
            return self.ext_copy_failed(&c.id, &e);
        }
        if !self.ext_may_run(&c.id, &c.session) {
            self.ext_cmd(&Cmd::ExtSetSession {
                id: c.id.clone(),
                session_id: c.session.clone(),
                enabled: true,
            });
        }
        if !self.ext_may_run(&c.id, &c.session) {
            return self.ext_copy_failed(&c.id, "Open one of its websites there first.");
        }
        let profile = self.b.session(&c.session).map(|s| s.profile.clone());
        let to = (c.session.clone(), profile.unwrap_or_default());
        if let Err(e) = self.ext_copy_step(&c.id, &c.session, to.0, to.1, Some(said)) {
            self.ext_copy_failed(&c.id, &e);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_into_an_open_session_that_is_not_main() {
        let mut b = Browser::default();
        b.create_session("Two", None, false, 0).unwrap();
        let main = b.main_session().unwrap().clone();
        let mut other = main.clone();
        other.id = "other".into();
        assert!(allowed(true, &main.id, Some(&other)).is_ok());
        assert!(allowed(false, &main.id, Some(&other)).is_err(), "off");
        assert!(allowed(true, &main.id, Some(&main)).is_err(), "Main");
        assert!(allowed(true, &main.id, None).is_err(), "gone");
        other.temporary = true;
        assert!(allowed(true, &main.id, Some(&other)).is_err(), "private");
        assert!(!b.settings.ext_share, "off by default");
    }

    #[test]
    fn data_cannot_become_script() {
        let d = r#"{"local":{"a":"'\"`__O__ __D__ </script>\\"},"sync":{}}"#;
        let js = script(WRITE, "abc", d);
        let lit = Value::from(d).to_string();
        assert!(js.contains(&format!("JSON.parse({lit})")));
        assert!(js.contains(r#"location.origin!=="chrome-extension://abc""#));
    }
}
