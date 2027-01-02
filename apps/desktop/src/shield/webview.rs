//! WebView2 side of Shields: request filtering, GPC header, navigation rewrites, cosmetic CSS and the
//! per-profile privacy settings. Everything runs on the UI thread. Pages get no bridge: scripts added
//! here only apply CSS or define `navigator.globalPrivacyControl`; Rust reads page state via ExecuteScript.
use super::{hide_css, request_type, Last, PageRules, PrivacySettings, Shield, ShieldEv};
use crate::Ev;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::{cell::RefCell, rc::Rc, sync::atomic::Ordering, sync::Arc};
use tao::event_loop::EventLoopProxy;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::*;
use windows::core::{w, HSTRING, PWSTR};
use windows::Win32::System::Com::IStream;
use windows_core::Interface;
use wry::{WebView, WebViewExtWindows};

/// Relay-only ICE: the page never gathers host or server-reflexive candidates (no local/public address).
const WEBRTC_JS: &str = "(function(){var P=window.RTCPeerConnection;if(!P||P.__dlShield)return;var W=function(){var a=Array.prototype.slice.call(arguments);a[0]=Object.assign({},a[0]||{},{iceTransportPolicy:'relay'});return Reflect.construct(P,a,new.target||W)};W.prototype=P.prototype;Object.setPrototypeOf(W,P);W.__dlShield=1;window.RTCPeerConnection=W;if(window.webkitRTCPeerConnection)window.webkitRTCPeerConnection=W})();";

const GPC_JS: &str = "Object.defineProperty(Navigator.prototype,'globalPrivacyControl',{get(){return true},configurable:true,enumerable:true});";

/// Handles kept per page view (script ids are needed to remove scripts again).
pub struct ShieldView {
    wv: ICoreWebView2,
    gpc: Rc<RefCell<Slot<()>>>,
    webrtc: Rc<RefCell<Slot<()>>>,
    cosmetic: Rc<RefCell<Cosmetic>>,
    seen: Rc<RefCell<Seen>>,
}

/// What was last worked out for this view.
#[derive(Default)]
struct Seen {
    rules: PageRules,
    /// Script of the generic pass, by (address, engine generation, hash of the classes and ids).
    generic: Last<(String, u64, u64), String>,
}

/// Cosmetic script, keyed by what it was built for: (host, engine generation).
type Cosmetic = Slot<(String, u64)>;

/// One document-start script. Registration is asynchronous, so each request gets a generation and a
/// completion that arrives for an older one hands its script id back for removal.
struct Slot<K> {
    epoch: u64,
    /// What is registered or being registered (None = nothing).
    key: Option<K>,
    id: Option<String>,
}

impl<K> Default for Slot<K> {
    fn default() -> Self {
        Self {
            epoch: 0,
            key: None,
            id: None,
        }
    }
}

impl<K: PartialEq> Slot<K> {
    /// Returns (script id to remove, generation to register a new script under).
    fn set(&mut self, want: Option<K>) -> (Option<String>, Option<u64>) {
        if self.key == want {
            return (None, None);
        }
        self.epoch += 1;
        self.key = want;
        (self.id.take(), self.key.is_some().then_some(self.epoch))
    }

    /// Result of the registration started as `epoch` (None = failed). Returns a stale id to remove.
    fn complete(&mut self, epoch: u64, id: Option<String>) -> Option<String> {
        if epoch != self.epoch {
            return id;
        }
        if id.is_none() {
            self.key = None; // so the next request registers again
        }
        self.id = id;
        None
    }
}

fn remove_script(wv: &ICoreWebView2, id: String) {
    // SAFETY: `wv` is a borrowed, live COM reference on the UI thread. The HSTRING is an owned copy for
    // the call. A stale id only yields an error, which is ignored.
    let _ = unsafe { wv.RemoveScriptToExecuteOnDocumentCreated(&HSTRING::from(id)) };
}

/// Register `js` for generation `epoch` of `slot`.
fn add_script<K: PartialEq + 'static>(
    wv: &ICoreWebView2,
    js: &str,
    slot: &Rc<RefCell<Slot<K>>>,
    epoch: u64,
) {
    let (w, s) = (wv.clone(), slot.clone());
    let done =
        AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(move |hr, id| {
            let stale = s.borrow_mut().complete(epoch, hr.is_ok().then_some(id));
            if let Some(id) = stale {
                remove_script(&w, id);
            }
            Ok(())
        }));
    // SAFETY: `wv` is a borrowed, live COM reference on the UI thread. The script text is copied into an
    // owned HSTRING for the call. The handler owns clones of the webview and the Rc slot; WebView2 invokes
    // it on this same UI thread, the only one that touches Rc state.
    let r = unsafe { wv.AddScriptToExecuteOnDocumentCreated(&HSTRING::from(js), &done) };
    if let Err(e) = r {
        tracing::warn!("document script not registered: {e}");
        slot.borrow_mut().complete(epoch, None);
    }
}

fn pwstr(f: impl FnOnce(*mut PWSTR) -> windows_core::Result<()>) -> windows_core::Result<String> {
    let mut s = PWSTR::null();
    f(&mut s)?;
    Ok(take_pwstr(s))
}

fn ctx_name(c: COREWEBVIEW2_WEB_RESOURCE_CONTEXT) -> &'static str {
    match c {
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT => "document",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_STYLESHEET => "stylesheet",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE => "image",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_MEDIA => "media",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FONT => "font",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT => "script",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_XML_HTTP_REQUEST => "xhr",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FETCH => "fetch",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_TEXT_TRACK => "texttrack",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_WEBSOCKET => "websocket",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_PING => "ping",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_CSP_VIOLATION_REPORT => "csp",
        _ => "other",
    }
}

/// Hook a page view. Call right after the view is created (before it loads anything).
pub fn hook(
    view: &WebView,
    tab: &str,
    sh: &Arc<Shield>,
    proxy: &EventLoopProxy<Ev>,
) -> windows_core::Result<ShieldView> {
    let wv = view.webview();
    let env = view.environment();
    let mut token = 0i64;
    // SAFETY: every WebView2 call in this block is a COM method on `wv` (an owned, ref-counted clone of
    // the webview that `view` keeps alive) or on `env`, made on the UI thread that created them (module
    // contract). `token` is a live local whose `&mut` is only written during the call. The handler
    // closures own only 'static values (Arc, proxy, String, env, filter strings are literals), so nothing
    // borrowed from this stack frame is used after the call returns.
    unsafe {
        // Every request of the page, including frames and workers (where supported).
        match wv.cast::<ICoreWebView2_22>() {
            Ok(w22) => w22.AddWebResourceRequestedFilterWithRequestSourceKinds(
                w!("*"),
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
            )?,
            Err(_) => {
                wv.AddWebResourceRequestedFilter(w!("*"), COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL)?
            }
        }
        let (s, p, t) = (sh.clone(), proxy.clone(), tab.to_string());
        wv.add_WebResourceRequested(
            &WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                let req = args.Request()?;
                let uri = pwstr(|o| req.Uri(o))?;
                // A drawing of the computer may show pictures beside it, and nothing else of the computer. One on a server
                // is never asked for: Windows would sign in there as the user.
                let mut what = COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL;
                args.ResourceContext(&mut what)?;
                let image = what == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE;
                if crate::links::shut(&uri, image) {
                    let resp = env.CreateWebResourceResponse(
                        None::<&IStream>,
                        403,
                        w!("Blocked"),
                        w!(""),
                    )?;
                    return args.SetResponse(&resp);
                }
                if !(uri.starts_with("http://")
                    || uri.starts_with("https://")
                    || uri.starts_with("ws://")
                    || uri.starts_with("wss://"))
                {
                    return Ok(());
                }
                if s.gpc() {
                    req.Headers()?.SetHeader(w!("Sec-GPC"), w!("1"))?;
                }
                if let Some(ua) = crate::ua::late(&t) {
                    req.Headers()?.SetHeader(w!("User-Agent"), &ua)?;
                }
                if crate::cachefree::wanted(&t, &uri) {
                    let h = req.Headers()?;
                    h.SetHeader(w!("Cache-Control"), w!("no-cache"))?;
                    h.SetHeader(w!("Pragma"), w!("no-cache"))?;
                }
                if !s.wait_engine() {
                    return Ok(());
                }
                let mut ctx = COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL;
                args.ResourceContext(&mut ctx)?;
                let top = s.top_of(&t);
                let rtype = request_type(
                    ctx_name(ctx),
                    uri.split('#').next() == top.split('#').next(),
                );
                if s.should_block(&t, &top, &uri, rtype) {
                    let resp = env.CreateWebResourceResponse(
                        None::<&IStream>,
                        403,
                        w!("Blocked by Flux Shields"),
                        w!("Content-Type: text/plain\r\nX-Flux-Shield: blocked"),
                    )?;
                    args.SetResponse(&resp)?;
                    let _ = p.send_event(Ev::Shield(ShieldEv::Blocked(t.clone(), uri)));
                }
                Ok(())
            })),
            &mut token,
        )?;
    }

    let cosmetic = Rc::new(RefCell::new(Cosmetic::default()));
    let seen = Rc::new(RefCell::new(Seen::default()));
    // SAFETY: same contract as above: `wv` and the `w2` cast are COM references owned by this frame or
    // the webview, used only on the UI thread. Each handler captures owned clones (`w`, `c`, `s`, `p`,
    // `t`), and `&mut token` is a live local valid for the duration of each registration call.
    unsafe {
        // Top-level navigations: rewrites (strip params, HTTPS upgrade) and host-specific cosmetic CSS.
        let (s, p, t, c, w, m) = (
            sh.clone(),
            proxy.clone(),
            tab.to_string(),
            cosmetic.clone(),
            wv.clone(),
            seen.clone(),
        );
        wv.add_NavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                let uri = pwstr(|o| args.Uri(o))?;
                if !(uri.starts_with("http://") || uri.starts_with("https://")) {
                    return Ok(());
                }
                let mut redirected = windows_core::BOOL(0);
                args.IsRedirected(&mut redirected)?;
                let (to, new_doc) = s.on_nav(&t, &uri, redirected.as_bool());
                if let Some(to) = to {
                    args.SetCancel(true)?;
                    let _ = p.send_event(Ev::Shield(ShieldEv::Redirect(t.clone(), to)));
                    return Ok(());
                }
                if new_doc {
                    let _ = p.send_event(Ev::Shield(ShieldEv::NewDoc(t.clone())));
                }
                register_cosmetic(&w, &s, &t, &uri, &c, &m);
                Ok(())
            })),
            &mut token,
        )?;

        // Generic class/id rules need the page's classes and ids: read them once the DOM exists.
        let (s, t, w, m) = (sh.clone(), tab.to_string(), wv.clone(), seen.clone());
        if let Ok(w2) = wv.cast::<ICoreWebView2_2>() {
            w2.add_DOMContentLoaded(
                &DOMContentLoadedEventHandler::create(Box::new(move |_, _| {
                    generic_pass(&w, &s, &t, &m);
                    Ok(())
                })),
                &mut token,
            )?;
        }
        let (s, p, t, w) = (sh.clone(), proxy.clone(), tab.to_string(), wv.clone());
        let m = seen.clone();
        wv.add_NavigationCompleted(
            &NavigationCompletedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                let mut ok = windows_core::BOOL(0);
                args.IsSuccess(&mut ok)?;
                let mut st = COREWEBVIEW2_WEB_ERROR_STATUS(0);
                args.WebErrorStatus(&mut st)?;
                let cancelled = st == COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED;
                if let Some(host) = s.nav_done(&t, ok.as_bool(), cancelled) {
                    let _ = p.send_event(Ev::Shield(ShieldEv::UpgradeFailed(t.clone(), host)));
                }
                if ok.as_bool() {
                    generic_pass(&w, &s, &t, &m); // late-added elements
                }
                Ok(())
            })),
            &mut token,
        )?;
    }
    Ok(ShieldView {
        wv,
        gpc: Default::default(),
        webrtc: Default::default(),
        cosmetic,
        seen,
    })
}

/// Register (or replace) the document-start script carrying this host's hide rules.
fn register_cosmetic(
    wv: &ICoreWebView2,
    sh: &Arc<Shield>,
    tab: &str,
    url: &str,
    state: &Rc<RefCell<Cosmetic>>,
    seen: &Rc<RefCell<Seen>>,
) {
    let host = super::host_of(url).unwrap_or_default();
    let key = (host, sh.epoch.load(Ordering::Relaxed));
    let mut seen = seen.borrow_mut();
    let rules = sh
        .cosmetic_for(tab, url, &mut seen.rules)
        .filter(|r| !r.hide_selectors.is_empty());
    let (old, new) = state.borrow_mut().set(rules.map(|_| key));
    if let Some(id) = old {
        remove_script(wv, id);
    }
    let (Some(epoch), Some(rules)) = (new, rules) else {
        return;
    };
    // Only now: most navigations keep the script they have.
    let css = hide_css(rules.hide_selectors.iter());
    let js = format!(
        "(function(){{if(window!==window.top)return;try{{var s=new CSSStyleSheet();s.replaceSync({});document.adoptedStyleSheets=[...document.adoptedStyleSheets,s];}}catch(e){{}}}})();",
        serde_json::to_string(&css).unwrap_or_default()
    );
    add_script(wv, &js, state, epoch);
}

/// Read class and id names of the loaded page, ask the engine for generic hide rules, apply them.
fn generic_pass(wv: &ICoreWebView2, sh: &Arc<Shield>, tab: &str, seen: &Rc<RefCell<Seen>>) {
    let url = sh.top_of(tab);
    if url.is_empty() || !sh.has_engine() || !sh.cosmetic_on(tab, &url) {
        return;
    }
    const COLLECT: &str = "JSON.stringify((function(){var c=new Set(),i=new Set(),n=0;for(var e of document.querySelectorAll('[class],[id]')){if(++n>20000)break;for(var k of e.classList)c.add(k);if(e.id)i.add(e.id)}return{c:[...c],i:[...i]}})())";
    let (wv2, sh2, tab2, seen) = (wv.clone(), sh.clone(), tab.to_string(), seen.clone());
    // SAFETY: `wv` is a borrowed, live COM reference on the UI thread. COLLECT is a 'static literal copied
    // into an owned HSTRING. The completion handler owns its own clones (`wv2`, `sh2`, `tab2`, `seen`) and runs
    // on the UI thread; it only reads the result and returns, so no pointer outlives this call.
    let _ = unsafe {
        wv.ExecuteScript(
            &HSTRING::from(COLLECT),
            &ExecuteScriptCompletedHandler::create(Box::new(move |hr, res| {
                if hr.is_err() {
                    return Ok(());
                }
                let url = sh2.top_of(&tab2);
                if !sh2.cosmetic_on(&tab2, &url) {
                    return Ok(());
                }
                let mut hash = DefaultHasher::new();
                res.hash(&mut hash);
                let key = (url.clone(), sh2.epoch.load(Ordering::Relaxed), hash.finish());
                let mut seen = seen.borrow_mut();
                let Seen { rules, generic } = &mut *seen;
                // The second pass usually finds the same names: no second lookup then. The script
                // still runs, as the page may have dropped the sheet meanwhile.
                let js = generic.get(key, || {
                    // The result is a JSON string literal that itself holds JSON.
                    let Ok(inner) = serde_json::from_str::<String>(&res) else {
                        return String::new();
                    };
                    let Ok(v) = serde_json::from_str::<serde_json::Value>(&inner) else {
                        return String::new();
                    };
                    let list = |k: &str| -> Vec<String> {
                        v[k].as_array()
                            .map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect())
                            .unwrap_or_default()
                    };
                    let css = sh2.generic_css(&tab2, &url, &list("c"), &list("i"), rules);
                    if css.is_empty() {
                        return String::new();
                    }
                    format!(
                        "(function(){{try{{var s=window.__dlShield||(window.__dlShield=new CSSStyleSheet());s.replaceSync({});if(!document.adoptedStyleSheets.includes(s))document.adoptedStyleSheets=[...document.adoptedStyleSheets,s];}}catch(e){{}}}})()",
                        serde_json::to_string(&css).unwrap_or_default()
                    )
                });
                if js.is_empty() {
                    return Ok(());
                }
                let _ = wv2.ExecuteScript(
                    &HSTRING::from(js.as_str()),
                    &ExecuteScriptCompletedHandler::create(Box::new(|_, _| Ok(()))),
                );
                Ok(())
            })),
        )
    };
}

impl ShieldView {
    /// Apply the settings that WebView2 exposes at runtime (all idempotent).
    pub fn apply(&self, p: &PrivacySettings) {
        // SAFETY: `self.wv` is an owned COM reference that lives as long as this ShieldView; all calls run
        // on the UI thread. Interfaces obtained via cast/Profile/Settings are owned and released on drop.
        // The only out-pointer is `&mut got`, a live local. Every result is checked or logged, and no
        // failure path dereferences a pointer.
        unsafe {
            if let Ok(w13) = self.wv.cast::<ICoreWebView2_13>()
                && let Ok(Ok(p3)) = w13.Profile().map(|x| x.cast::<ICoreWebView2Profile3>())
            {
                let level = if p.tracking_strict {
                    COREWEBVIEW2_TRACKING_PREVENTION_LEVEL_STRICT
                } else {
                    COREWEBVIEW2_TRACKING_PREVENTION_LEVEL_BALANCED
                };
                match p3.SetPreferredTrackingPreventionLevel(level) {
                    Ok(()) => {
                        let mut got = COREWEBVIEW2_TRACKING_PREVENTION_LEVEL(-1);
                        let _ = p3.PreferredTrackingPreventionLevel(&mut got);
                        tracing::info!(
                            "tracking prevention level set={} read back={}",
                            level.0,
                            got.0
                        );
                    }
                    Err(e) => tracing::warn!("tracking prevention level: {e}"),
                }
            }
            if let Ok(st) = self
                .wv
                .Settings()
                .and_then(|s| s.cast::<ICoreWebView2Settings4>())
            {
                let a = st.SetIsPasswordAutosaveEnabled(false);
                let b = st.SetIsGeneralAutofillEnabled(p.password_save);
                tracing::info!(
                    "password autosave off, general autofill set to {} (ok: {}, {})",
                    p.password_save,
                    a.is_ok(),
                    b.is_ok()
                );
            }
        }
        self.toggle_script(&self.gpc, GPC_JS, p.gpc);
        self.toggle_script(&self.webrtc, WEBRTC_JS, p.webrtc_protect);
    }

    /// Keep a document-start script registered exactly while `on`.
    fn toggle_script(&self, slot: &Rc<RefCell<Slot<()>>>, js: &str, on: bool) {
        let (old, new) = slot.borrow_mut().set(on.then_some(()));
        if let Some(id) = old {
            remove_script(&self.wv, id);
        }
        if let Some(epoch) = new {
            add_script(&self.wv, js, slot, epoch);
        }
    }

    /// Settings, site toggles or lists changed: rebuild the cosmetic script on the next navigation.
    pub fn reset_cosmetic(&self) {
        *self.seen.borrow_mut() = Seen::default();
        let (old, _) = self.cosmetic.borrow_mut().set(None);
        if let Some(id) = old {
            remove_script(&self.wv, id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Slot;

    #[test]
    fn overlapping_and_failed_script_registrations() {
        let mut s: Slot<u8> = Slot::default();
        let (_, a) = s.set(Some(1));
        let (_, b) = s.set(Some(2)); // before the first completed
        assert_eq!(s.complete(a.unwrap(), Some("a".into())), Some("a".into()));
        assert_eq!(s.complete(b.unwrap(), Some("b".into())), None);
        assert_eq!(s.set(Some(2)), (None, None));
        assert_eq!(s.set(None), (Some("b".into()), None));
        // Switched off while pending: the late id is removed.
        let (_, c) = s.set(Some(3));
        s.set(None);
        assert_eq!(s.complete(c.unwrap(), Some("c".into())), Some("c".into()));
        // A failure leaves the slot free to register again.
        let (_, d) = s.set(Some(4));
        s.complete(d.unwrap(), None);
        assert!(s.set(Some(4)).1.is_some());
    }
}
