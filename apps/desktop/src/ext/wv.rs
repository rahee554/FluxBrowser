//! WebView2 side of extensions: per-profile install / enable / remove (ICoreWebView2Profile7) and the
//! popup view hooks. All calls run on the UI thread; completions arrive through the message pump.
use crate::{ext::ExtEv, Ev};
use std::{cell::RefCell, path::PathBuf, rc::Rc};
use tao::event_loop::EventLoopProxy;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::*;
use windows::core::{HSTRING, PCWSTR};
use windows_core::Interface;
use wry::{WebView, WebViewExtWindows};

/// In place of the version an account has: take that out first, with all it saved (`super::keeps_data`).
pub const AFRESH: &str = "afresh";

/// What one profile should have.
#[derive(Clone, Debug)]
pub struct Want {
    pub id: String,
    pub dir: PathBuf,
    pub version: String,
    pub enabled: bool,
    /// Kept to certain websites: a copy of it that reaches more must not run.
    pub limited: bool,
}

/// Result of a profile sync: (id, version) now installed, whether anything was newly added, and what was off or missing
/// before and is on now.
#[derive(Debug, Default)]
pub struct Synced {
    pub installed: Vec<(String, String)>,
    pub added: bool,
    pub started: Vec<String>,
    /// The engine did not take these. Of a limited one, the copy that was there is switched off.
    pub refused: Vec<String>,
}

type Op = Box<dyn FnOnce(Rc<dyn Fn()>)>;
/// Calls `done` exactly once: with the result, or with None if every path to a result was dropped.
struct Done(Option<Box<dyn FnOnce(Option<Synced>)>>);

impl Done {
    fn finish(mut self, s: Synced) {
        if let Some(d) = self.0.take() {
            d(Some(s));
        }
    }
}

impl Drop for Done {
    fn drop(&mut self) {
        if let Some(d) = self.0.take() {
            d(None);
        }
    }
}

/// Runs `then` after `n` calls of the returned closure (immediately for n = 0).
fn join(n: usize, then: impl FnOnce() + 'static) -> Rc<dyn Fn()> {
    let then = Rc::new(RefCell::new(Some(Box::new(then) as Box<dyn FnOnce()>)));
    let left = Rc::new(std::cell::Cell::new(n));
    let tick: Rc<dyn Fn()> = {
        let (then, left) = (then.clone(), left.clone());
        Rc::new(move || {
            left.set(left.get().saturating_sub(1));
            if left.get() == 0
                && let Some(t) = then.borrow_mut().take()
            {
                t();
            }
        })
    };
    if n == 0 {
        tick();
    }
    tick
}

fn profile7(view: &WebView) -> windows_core::Result<ICoreWebView2Profile7> {
    // SAFETY: `view` is a live wry WebView borrowed for this call, so its ICoreWebView2 is valid. The casts
    // and Profile() return owned, AddRef'd COM smart pointers; no raw pointer escapes this block.
    unsafe {
        view.webview()
            .cast::<ICoreWebView2_13>()?
            .Profile()?
            .cast::<ICoreWebView2Profile7>()
    }
}

fn plain(p: &std::path::Path) -> String {
    p.to_string_lossy().trim_start_matches(r"\\?\").to_string()
}

/// Bring this view's profile in line with `wants`: remove extensions that are unwanted, flip enabled state, add the
/// missing ones and those whose installed version differs from `applied` (id -> version).
/// `done` always runs, on the UI thread; None = the profile could not be synced.
pub fn sync_profile(
    view: &WebView,
    wants: Vec<Want>,
    applied: std::collections::BTreeMap<String, String>,
    done: impl FnOnce(Option<Synced>) + 'static,
) -> windows_core::Result<()> {
    let done = Done(Some(Box::new(done)));
    let p7 = profile7(view)?;
    let p7b = p7.clone();
    let handler = ProfileGetBrowserExtensionsCompletedHandler::create(Box::new(move |hr, list| {
        let Some(list) = hr.ok().and(list) else {
            tracing::warn!("GetBrowserExtensions failed");
            return Ok(());
        };
        let mut n = 0u32;
        // SAFETY: `list` is the owned collection handed to this completion handler on the UI thread and stays
        // alive for the callback. `n` is a local out-parameter that Count writes to.
        unsafe { list.Count(&mut n)? };
        let mut kept: Vec<(String, String)> = vec![];
        let mut over: Vec<(String, ICoreWebView2BrowserExtension)> = vec![];
        let mut found: Vec<String> = vec![];
        let mut ops: Vec<Op> = vec![];
        let mut started: Vec<String> = vec![];
        // Could not be removed: nothing is put over them, and the next sync tries again.
        let stuck = Rc::new(RefCell::new(Vec::<(String, String)>::new()));
        // SAFETY: each closure owns `ext` (AddRef'd) and runs once on the UI thread. Enable() takes the handler by
        // reference and WebView2 keeps its own reference until completion.
        let switch = |ext: ICoreWebView2BrowserExtension, en: bool| -> Op {
            Box::new(move |tick| unsafe {
                let t = tick.clone();
                let h = BrowserExtensionEnableCompletedHandler::create(Box::new(move |_| {
                    t();
                    Ok(())
                }));
                if ext.Enable(en, &h).is_err() {
                    tick();
                }
            })
        };
        for i in 0..n {
            // SAFETY: `i` is below the Count() result read above, so the index is in range. The returned
            // interface is owned (AddRef'd) and only used within this iteration.
            let Ok(ext) = (unsafe { list.GetValueAtIndex(i) }) else {
                continue;
            };
            let (mut id, mut on) = (windows::core::PWSTR::null(), windows_core::BOOL(0));
            // SAFETY: `ext` is a valid owned extension interface. Id() writes only to the local `id`
            // out-parameter; its CoTaskMem string is freed by take_pwstr right after a successful call.
            if unsafe { ext.Id(&mut id) }.is_err() {
                continue;
            }
            let id = take_pwstr(id);
            // SAFETY: same interface; IsEnabled() writes only to the local `on`.
            let on = unsafe { ext.IsEnabled(&mut on) }.ok().map(|_| on.as_bool());
            let want = wants.iter().find(|w| w.id == id);
            if want.is_some_and(|w| w.enabled) && on != Some(true) {
                started.push(id.clone());
            }
            found.push(id.clone());
            let ours = applied.get(&id);
            // Extensions we never installed (built-ins) are left alone; unknown-but-wanted ones are adopted.
            let same = want.is_some_and(|w| ours.is_none_or(|v| *v == w.version));
            if want.is_none() && ours.is_none() {
                continue;
            }
            if !same && want.is_some() && ours.is_none_or(|v| v != AFRESH) {
                // An update goes over the version that is there (phase 2). Removing that first would delete all that the
                // extension has saved: its settings and its sign-in.
                over.push((id, ext.clone()));
                // Off counts for the old version too, should the new one fail. One that is limited now is not started
                // before the new one is in: the old one may reach more.
                let now = |w: &&Want| on != Some(w.enabled) && !(w.enabled && w.limited);
                if let Some(w) = want.filter(now) {
                    ops.push(switch(ext, w.enabled));
                }
            } else if !same {
                // Should it not go away, it must not run on either.
                if want.is_some_and(|w| w.limited) {
                    ops.push(switch(ext.clone(), false));
                }
                let (stuck, was) = (stuck.clone(), (id, ours.cloned().unwrap_or_default()));
                // SAFETY: the closure owns `ext` (AddRef'd) and runs once on the UI thread. Remove() takes the
                // handler by reference and WebView2 holds its own reference to it until completion.
                ops.push(Box::new(move |tick| unsafe {
                    let (t, s, w) = (tick.clone(), stuck.clone(), was.clone());
                    let h = BrowserExtensionRemoveCompletedHandler::create(Box::new(move |r| {
                        if let Err(e) = r {
                            tracing::warn!("extension remove failed: {e}");
                            s.borrow_mut().push(w);
                        }
                        t();
                        Ok(())
                    }));
                    if let Err(e) = ext.Remove(&h) {
                        tracing::warn!("extension remove call failed: {e}");
                        stuck.borrow_mut().push(was);
                        tick();
                    }
                }));
            } else if let Some(w) = want {
                kept.push((id, w.version.clone()));
                if on != Some(w.enabled) {
                    ops.push(switch(ext, w.enabled));
                }
            }
        }
        let adds: Vec<Want> = wants
            .iter()
            .filter(|w| !kept.iter().any(|(id, _)| *id == w.id))
            .cloned()
            .collect();
        let new = adds.iter().filter(|w| w.enabled && !found.contains(&w.id));
        started.extend(new.map(|w| w.id.clone()));
        let p7 = p7b.clone();
        let after_adds = move |kept: Vec<(String, String)>, added: bool, refused: Vec<String>| {
            started.retain(|id| !refused.contains(id));
            done.finish(Synced {
                installed: kept,
                added,
                started,
                refused,
            });
        };
        let had_adds = !adds.is_empty();
        let result = Rc::new(RefCell::new(kept));
        let r2 = result.clone();
        // Phase 2: add what is missing, and new versions over old ones.
        let phase2 = move || {
            let mut adds = adds;
            adds.retain(|w| !stuck.borrow().iter().any(|(id, _)| *id == w.id));
            r2.borrow_mut().append(&mut stuck.borrow_mut());
            let r3 = r2.clone();
            let refused = Rc::new(RefCell::new(Vec::<String>::new()));
            let no = refused.clone();
            let fin = join(adds.len(), move || {
                after_adds(r3.take(), had_adds, no.take());
            });
            for w in adds {
                let (r4, fin, fin_err) = (result.clone(), fin.clone(), fin.clone());
                let (id, ver, en) = (w.id.clone(), w.version.clone(), w.enabled);
                let old = over.iter().find(|(id, _)| *id == w.id);
                let old = old.map(|(_, ext)| ext.clone());
                // The old version is still there: no version, so that the next sync tries again.
                let failed = {
                    let (result, refused, id) = (result.clone(), refused.clone(), w.id.clone());
                    let limited = w.limited;
                    move || {
                        refused.borrow_mut().push(id.clone());
                        let Some(old) = &old else { return };
                        result.borrow_mut().push((id.clone(), String::new()));
                        if limited {
                            let h = BrowserExtensionEnableCompletedHandler::create(Box::new(|r| {
                                if let Err(e) = r {
                                    tracing::warn!("extension off failed: {e}");
                                }
                                Ok(())
                            }));
                            // SAFETY: `old` is an owned extension interface on the UI thread. WebView2 keeps its own
                            // reference to `h` until completion.
                            if let Err(e) = unsafe { old.Enable(false, &h) } {
                                tracing::warn!("extension off failed: {e}");
                            }
                        }
                    }
                };
                let failed_now = failed.clone();
                let h =
                    ProfileAddBrowserExtensionCompletedHandler::create(Box::new(move |hr, ext| {
                        match (hr, ext) {
                            (Ok(()), Some(ext)) => {
                                let mut got = windows::core::PWSTR::null();
                                // SAFETY: `ext` is valid for the duration of this AddBrowserExtension callback.
                                // `got` is a local out-parameter; the string it receives is freed by take_pwstr.
                                let read = unsafe { ext.Id(&mut got) }.is_ok();
                                let got = if read { take_pwstr(got) } else { String::new() };
                                if got != id {
                                    tracing::warn!(
                                        "extension id mismatch: want {id}, WebView2 says {got}"
                                    );
                                }
                                r4.borrow_mut().push((id, ver));
                                // One that was off before an update may have stayed off.
                                let h = BrowserExtensionEnableCompletedHandler::create(Box::new(
                                    |_| Ok(()),
                                ));
                                // SAFETY: `ext` is valid within this callback. `h` is a local handler that
                                // WebView2 references for the duration of the call.
                                if let Err(e) = unsafe { ext.Enable(en, &h) } {
                                    tracing::warn!("extension on/off failed: {e}");
                                }
                            }
                            (hr, _) => {
                                tracing::warn!("AddBrowserExtension({id}) failed: {hr:?}");
                                failed();
                            }
                        }
                        fin();
                        Ok(())
                    }));
                // SAFETY: `p7` is an owned profile interface on the UI thread. The HSTRING is a temporary that lives
                // through the call, and `h` is referenced by WebView2 until the async completion fires.
                if let Err(e) = unsafe { p7.AddBrowserExtension(&HSTRING::from(plain(&w.dir)), &h) }
                {
                    tracing::warn!("AddBrowserExtension call failed: {e}");
                    failed_now();
                    fin_err();
                }
            }
        };
        let tick = join(ops.len(), phase2);
        for op in ops {
            op(tick.clone());
        }
        Ok(())
    }));
    // SAFETY: `p7` is an owned profile interface on the UI thread. `handler` is referenced by WebView2 until the
    // async completion runs, so the Rust closure it wraps outlives the call.
    unsafe { p7.GetBrowserExtensions(&handler) }
}

/// Major version of the installed WebView2 runtime (sent as `prodversion` to the Web Store).
pub fn runtime_major() -> Option<u32> {
    let mut p = windows::core::PWSTR::null();
    // SAFETY: a null PCWSTR selects the installed runtime. `p` is a local out-parameter; on success it receives
    // a CoTaskMem string that take_pwstr takes ownership of and frees.
    unsafe { GetAvailableCoreWebView2BrowserVersionString(PCWSTR::null(), &mut p).ok()? };
    take_pwstr(p).split('.').next()?.parse().ok()
}

/// Popup hooks: close on focus loss, Esc or `window.close()`. Never gives the popup an IPC bridge.
pub fn hook_popup(view: &WebView, n: u64, proxy: EventLoopProxy<Ev>) -> windows_core::Result<()> {
    let c = view.controller();
    let mut token = 0i64;
    let p = proxy.clone();
    crate::platform::hook_ext_pages(&view.webview(), move |url, size| {
        let _ = p.send_event(Ev::Ext(ExtEv::OwnPage(n, url, size)));
    });
    let p = proxy.clone();
    let blur = move || {
        let _ = p.send_event(Ev::Ext(ExtEv::PopupBlur(n)));
    };
    let close = move || {
        let _ = proxy.send_event(Ev::Ext(ExtEv::PopupClose(n)));
    };
    let quit = close.clone();
    // SAFETY: `c` is the live controller of `view` on the UI thread, and `webview()` is its live core view. Each
    // add_* call writes its event token to the local `token`, and WebView2 holds a reference to each handler.
    unsafe {
        c.add_LostFocus(
            &FocusChangedEventHandler::create(Box::new(move |_, _| {
                blur();
                Ok(())
            })),
            &mut token,
        )?;
        view.webview().add_WindowCloseRequested(
            &WindowCloseRequestedEventHandler::create(Box::new(move |_, _| {
                quit();
                Ok(())
            })),
            &mut token,
        )?;
        c.add_AcceleratorKeyPressed(
            &AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
                if let Some(a) = args {
                    let (mut k, mut vk) = (COREWEBVIEW2_KEY_EVENT_KIND(0), 0u32);
                    a.KeyEventKind(&mut k)?;
                    a.VirtualKey(&mut vk)?;
                    if vk == 0x1B && k == COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN {
                        close();
                    }
                }
                Ok(())
            })),
            &mut token,
        )?;
    }
    Ok(())
}

/// A side panel: closed by its page like a window, but the keys are those of the main window.
/// Gives back whether it has the keyboard, for as long as it lives.
pub fn hook_panel(
    view: &WebView,
    n: u64,
    proxy: EventLoopProxy<Ev>,
) -> windows_core::Result<Rc<std::cell::Cell<bool>>> {
    let c = view.controller();
    crate::platform::hook_keys(&c, proxy.clone(), false)?;
    hook_own(view, n, proxy)?;
    let has = Rc::new(std::cell::Cell::new(false));
    let (on, off) = (has.clone(), has.clone());
    let mut token = 0i64;
    let got = FocusChangedEventHandler::create(Box::new(move |_, _| {
        on.set(true);
        Ok(())
    }));
    let lost = FocusChangedEventHandler::create(Box::new(move |_, _| {
        off.set(false);
        Ok(())
    }));
    // SAFETY: the live controller of `view` on the UI thread, where both handlers run too; it keeps its own references
    // to them, and `token` is local.
    unsafe {
        c.add_GotFocus(&got, &mut token)?;
        c.add_LostFocus(&lost, &mut token)?;
    }
    Ok(has)
}

/// A window of its own.
pub fn hook_window(view: &WebView, n: u64, proxy: EventLoopProxy<Ev>) -> windows_core::Result<()> {
    let mut token = 0i64;
    hook_own(view, n, proxy.clone())?;
    let keys = AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
        let Some(a) = args else { return Ok(()) };
        let (mut k, mut vk) = (COREWEBVIEW2_KEY_EVENT_KIND(0), 0u32);
        // SAFETY: live arguments of this call and local out-parameters; GetKeyState only reads.
        let ctrl = unsafe {
            a.KeyEventKind(&mut k)?;
            a.VirtualKey(&mut vk)?;
            windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState(0x11) < 0
        };
        // Ctrl+W
        if ctrl && vk == 0x57 && k == COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN {
            // SAFETY: as above.
            unsafe { a.SetHandled(true)? };
            let _ = proxy.send_event(Ev::Ext(ExtEv::WindowClose(n)));
        }
        Ok(())
    }));
    // SAFETY: the live controller of `view` on the UI thread; it keeps its own reference to the handler, and `token` is
    // local.
    unsafe {
        view.controller()
            .add_AcceleratorKeyPressed(&keys, &mut token)
    }
}

/// `window.close()`, or the extension closing the window or its tab: the view would stay, empty.
fn hook_own(view: &WebView, n: u64, proxy: EventLoopProxy<Ev>) -> windows_core::Result<()> {
    let mut token = 0i64;
    let p = proxy.clone();
    crate::platform::hook_ext_pages(&view.webview(), move |url, size| {
        let _ = p.send_event(Ev::Ext(ExtEv::OwnPage(n, url, size)));
    });
    let h = WindowCloseRequestedEventHandler::create(Box::new(move |_, _| {
        let _ = proxy.send_event(Ev::Ext(ExtEv::WindowClose(n)));
        Ok(())
    }));
    // SAFETY: the live core view of `view` on the UI thread; it keeps its own reference to the handler, and `token` is local.
    unsafe { view.webview().add_WindowCloseRequested(&h, &mut token) }
}

/// Reports the page behind a popup getting the keyboard (the user clicked it), for as long as this lives.
pub struct FocusWatch(ICoreWebView2Controller, i64);

impl FocusWatch {
    pub fn new(page: &WebView, n: u64, proxy: EventLoopProxy<Ev>) -> Option<Self> {
        let c = page.controller();
        let mut token = 0i64;
        let h = FocusChangedEventHandler::create(Box::new(move |_, _| {
            let _ = proxy.send_event(Ev::Ext(ExtEv::PopupBlur(n)));
            Ok(())
        }));
        // SAFETY: `c` is the live controller of `page` on the UI thread; it keeps its own reference to `h`, and
        // `token` is a local out-parameter.
        unsafe { c.add_GotFocus(&h, &mut token).ok()? };
        Some(Self(c, token))
    }
}

impl Drop for FocusWatch {
    fn drop(&mut self) {
        // SAFETY: the controller is an owned COM reference on the UI thread. If its page was closed meanwhile
        // the call only returns an error.
        let _ = unsafe { self.0.remove_GotFocus(self.1) };
    }
}

/// Resolves with `[width, height, typing]` of the content once it differs from the last size we were told, so the
/// host waits for one pending call instead of polling. Shrink-to-fit like Chrome: the page's own width if it
/// sets one, else as wide as its content (up to the limit), then the height at that width. A smallest size of the
/// page itself counts, unless it only repeats the size the view has now (`100vh`): with the same number, its style
/// rules tell the two apart (Bitwarden asks for the full 600 px). A size counts once
/// it has held for a moment, so a page that builds itself in steps does not make its window jump.
const MEASURE: &str = r#"new Promise(done=>{const d=document.documentElement,W=__W__,H=__H__,[lw,lh]=[__LW__,__LH__];
let t=0,seen='',T0=performance.now();const size=()=>{const b=document.body;if(!b)return null;const s=d.style,o=d.getAttribute('style'),cs=getComputedStyle(d),rem=parseFloat(cs.fontSize)||16;
const says=(l,k,n)=>[...l].some(r=>{try{if(r.cssRules&&!r.selectorText)return(!r.media||matchMedia(r.media.mediaText).matches)&&says(r.cssRules,k,n);
const v=r.selectorText&&d.matches(r.selectorText)?r.style[k]:'',m=/^([\d.]+)(px|r?em)$/.exec(v);return!!m&&Math.abs(m[1]*(m[2]=='px'?1:rem)-n)<1}catch{return false}});
const own=(k,full)=>{const n=parseFloat(cs[k])||0;return n&&cs[k].endsWith('px')&&(Math.abs(n-full)>1||says(document.styleSheets,k,n))?n:0};
const mw=own('minWidth',innerWidth),mh=own('minHeight',innerHeight);
s.setProperty('width','max-content','important');s.setProperty('height','max-content','important');
s.setProperty('min-width',mw+'px','important');s.setProperty('min-height',mh+'px','important');
const w=Math.min(W,Math.ceil(Math.max(d.getBoundingClientRect().width,b.getBoundingClientRect().width)));
s.setProperty('width',w+'px','important');
const r=b.getBoundingClientRect(),h=Math.min(H,Math.ceil(Math.max(d.getBoundingClientRect().height,r.bottom+(parseFloat(getComputedStyle(b).marginBottom)||0))));
o===null?d.removeAttribute('style'):d.setAttribute('style',o);return [w,h]};
const check=()=>{t=0;const z=size();mo.takeRecords();if(!z||z[0]<2||z[1]<2||(Math.abs(z[0]-lw)<=1&&Math.abs(z[1]-lh)<=1)){seen='';return}
if(seen!==''+z&&performance.now()-T0<(lw?1e9:300)){seen=''+z;t=setTimeout(check,50);return}
mo.disconnect();ro.disconnect();const a=document.activeElement;
done([...z,!!a&&(a.isContentEditable||/^(TEXTAREA|INPUT)$/.test(a.tagName)&&!/^(checkbox|radio|button|submit|range|color|file)$/.test(a.type))])};
const later=()=>{t||=setTimeout(check,16)};
const mo=new MutationObserver(later),ro=new ResizeObserver(later);
mo.observe(d,{subtree:true,childList:true,characterData:true,attributes:true});ro.observe(d);
document.body&&ro.observe(document.body);lw?t=setTimeout(check,150):check()})"#;

/// Watch the popup's content size; `last` is the size already applied (0,0 = answer at once).
pub fn measure_popup(
    view: &WebView,
    max: (f64, f64),
    last: (f64, f64),
    done: impl FnOnce(Option<(f64, f64, bool)>) + 'static,
) {
    let js = MEASURE
        .replace("__W__", &max.0.to_string())
        .replace("__H__", &max.1.to_string())
        .replace("__LW__", &last.0.to_string())
        .replace("__LH__", &last.1.to_string());
    let params =
        serde_json::json!({ "expression": js, "awaitPromise": true, "returnByValue": true });
    let r = crate::platform::cdp_call(
        view,
        "",
        "Runtime.evaluate",
        &params.to_string(),
        move |r| done(r.ok().and_then(|j| parse_size(&j))),
    );
    if let Err(e) = r {
        tracing::warn!("popup measure failed: {e}");
    }
}

fn parse_size(json: &str) -> Option<(f64, f64, bool)> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let a = v.pointer("/result/value")?.as_array()?;
    let typing = a.get(2).and_then(|t| t.as_bool()).unwrap_or(false);
    Some((a.first()?.as_f64()?, a.get(1)?.as_f64()?, typing))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn popup_size_reply() {
        let ok = r#"{"result":{"type":"object","value":[320,451,true]}}"#;
        assert_eq!(parse_size(ok), Some((320.0, 451.0, true)));
        assert_eq!(parse_size(r#"{"result":{"type":"undefined"}}"#), None);
        assert_eq!(parse_size(r#"{"result":{"value":["a",1]}}"#), None);
        assert_eq!(parse_size("nope"), None);
    }

    #[test]
    fn done_always_runs_once() {
        let seen = Rc::new(RefCell::new(vec![]));
        let make = || {
            let s = seen.clone();
            Done(Some(Box::new(move |r: Option<Synced>| {
                s.borrow_mut().push(r.is_some())
            })))
        };
        drop(make());
        make().finish(Synced {
            ..Default::default()
        });
        assert_eq!(*seen.borrow(), [false, true]);
    }
}
