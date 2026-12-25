//! Async CDP calls on a tab's view; the continuation runs on the UI thread (`Ev::CdpDone`).
//! Used by encrypted session backup (cookies) and by the developer tools.
use super::*;
use serde_json::Value;

type Cont = Box<dyn FnOnce(&mut App, Result<Value, String>)>;

#[derive(Default)]
pub struct CdpState {
    /// id -> (tab, continuation)
    pending: HashMap<u64, (String, Cont)>,
    next: u64,
}

impl App {
    pub(super) fn cdp(
        &mut self,
        tab: &str,
        method: &str,
        params: Value,
        k: impl FnOnce(&mut App, Result<Value, String>) + 'static,
    ) {
        self.cdp_in(tab, "", method, params, k);
    }

    /// The same in an attached iframe `session` ("" = the page itself).
    pub(super) fn cdp_in(
        &mut self,
        tab: &str,
        session: &str,
        method: &str,
        params: Value,
        k: impl FnOnce(&mut App, Result<Value, String>) + 'static,
    ) {
        let id = self.cdp.next;
        self.cdp.next += 1;
        let px = self.proxy.clone();
        let r = match self.views.get(tab) {
            None => Err("tab is not loaded".to_string()),
            Some(v) => platform::cdp_call(v, session, method, &params.to_string(), move |res| {
                let _ = px.send_event(Ev::CdpDone(id, res));
            }),
        };
        match r {
            Ok(()) => {
                self.cdp.pending.insert(id, (tab.to_string(), Box::new(k)));
            }
            Err(e) => k(self, Err(e)),
        }
    }

    pub(super) fn cdp_done(&mut self, id: u64, res: Result<String, String>) {
        if let Some((_, k)) = self.cdp.pending.remove(&id) {
            k(
                self,
                res.map(|j| serde_json::from_str(&j).unwrap_or(Value::Null)),
            );
        }
    }

    /// Fail calls whose view was destroyed: WebView2 may never complete them.
    pub(super) fn cdp_sweep(&mut self) {
        let gone: Vec<u64> = self
            .cdp
            .pending
            .iter()
            .filter(|(_, (tab, _))| self.views.get(tab).is_none())
            .map(|(id, _)| *id)
            .collect();
        for id in gone {
            if let Some((_, k)) = self.cdp.pending.remove(&id) {
                k(self, Err("tab was closed".to_string()));
            }
        }
    }
}
