//! Site permissions. WebView2 keeps the lasting answers in each profile (no second store); this lists and changes
//! them. The question itself is Flux's own (OD-025), because WebView2's has no "until I close this site". Such an
//! answer is kept in memory only. Private profiles are neither saved nor listed.
use crate::Ev;
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use tao::event_loop::EventLoopProxy;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::*;
use windows::core::{HSTRING, PWSTR};
use windows_core::Interface;
use wry::{WebView, WebViewExtWindows};

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum PermissionKind {
    Notifications,
    Camera,
    Microphone,
    Location,
    Clipboard,
    /// Several files one after the other.
    Downloads,
    /// Change files on this computer.
    Files,
    Fonts,
    /// Where the screens are, and windows on them.
    Windows,
    Midi,
    Sensors,
    Autoplay,
    /// A kind that a newer WebView2 has and Flux does not know.
    Other,
}

impl PermissionKind {
    /// Sites have these without a question, as in other browsers. The user can still say never.
    fn quiet(self) -> bool {
        matches!(self, Self::Sensors | Self::Autoplay)
    }
}

/// A requested change; `Ask` forgets the stored answer.
#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PermissionChange {
    Allow,
    Block,
    Ask,
}

/// One stored answer (`state` is "allow" or "block").
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub origin: String,
    pub kind: PermissionKind,
    pub state: &'static str,
}

const NAMED: [(PermissionKind, COREWEBVIEW2_PERMISSION_KIND); 12] = [
    (
        PermissionKind::Notifications,
        COREWEBVIEW2_PERMISSION_KIND_NOTIFICATIONS,
    ),
    (PermissionKind::Camera, COREWEBVIEW2_PERMISSION_KIND_CAMERA),
    (
        PermissionKind::Microphone,
        COREWEBVIEW2_PERMISSION_KIND_MICROPHONE,
    ),
    (
        PermissionKind::Location,
        COREWEBVIEW2_PERMISSION_KIND_GEOLOCATION,
    ),
    (
        PermissionKind::Clipboard,
        COREWEBVIEW2_PERMISSION_KIND_CLIPBOARD_READ,
    ),
    (
        PermissionKind::Downloads,
        COREWEBVIEW2_PERMISSION_KIND_MULTIPLE_AUTOMATIC_DOWNLOADS,
    ),
    (
        PermissionKind::Files,
        COREWEBVIEW2_PERMISSION_KIND_FILE_READ_WRITE,
    ),
    (
        PermissionKind::Fonts,
        COREWEBVIEW2_PERMISSION_KIND_LOCAL_FONTS,
    ),
    (
        PermissionKind::Windows,
        COREWEBVIEW2_PERMISSION_KIND_WINDOW_MANAGEMENT,
    ),
    (
        PermissionKind::Midi,
        COREWEBVIEW2_PERMISSION_KIND_MIDI_SYSTEM_EXCLUSIVE_MESSAGES,
    ),
    (
        PermissionKind::Sensors,
        COREWEBVIEW2_PERMISSION_KIND_OTHER_SENSORS,
    ),
    (
        PermissionKind::Autoplay,
        COREWEBVIEW2_PERMISSION_KIND_AUTOPLAY,
    ),
];

/// Only a bare web origin (`http(s)://host[:port]`) may be handed to the profile.
pub fn valid_origin(o: &str) -> Option<String> {
    let o = o.strip_suffix('/').unwrap_or(o);
    let host = o
        .strip_prefix("https://")
        .or_else(|| o.strip_prefix("http://"))?;
    let ok = !host.is_empty()
        && o.len() <= 512
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-._:[]".contains(c));
    ok.then(|| o.to_ascii_lowercase())
}

/// One entry per origin and kind across profiles; where profiles disagree, "block" is shown.
pub fn merge(mut items: Vec<Item>) -> Vec<Item> {
    // "block" < "allow" is false alphabetically, so order it explicitly.
    items.sort_by(|a, b| {
        (&a.origin, a.kind, a.state != "block").cmp(&(&b.origin, b.kind, b.state != "block"))
    });
    items.dedup_by(|b, a| a.origin == b.origin && a.kind == b.kind);
    items
}

fn profile4(view: &WebView) -> windows_core::Result<ICoreWebView2Profile4> {
    // SAFETY: `webview()` is the live ICoreWebView2 of the borrowed `view`; the casts are checked
    // QueryInterface calls returning owned references. UI thread.
    unsafe { view.webview().cast::<ICoreWebView2_13>()?.Profile()?.cast() }
}

/// The user's answer to a question.
#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Answer {
    /// Always on this site: kept in the profile.
    Always,
    /// Until the tab leaves the site or closes.
    Visit,
    /// Never on this site: kept in the profile (a private tab: until it leaves the site).
    Block,
    /// Closed without an answer: not now, and the site may ask again.
    Dismiss,
}

/// A question for the UI.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct AskView {
    pub id: u64,
    pub tab: String,
    pub origin: String,
    pub kind: PermissionKind,
    /// Nothing is kept: there is no "always".
    pub private: bool,
}

struct Ask {
    view: AskView,
    /// Site of the tab when it asked.
    top: String,
    args: ICoreWebView2PermissionRequestedEventArgs,
    wait: ICoreWebView2Deferral,
}

/// An answer for as long as the tab stays on the site.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Grant {
    tab: String,
    top: String,
    origin: String,
    kind: PermissionKind,
    allow: bool,
}

#[derive(Default)]
struct Open {
    next: u64,
    asks: Vec<Ask>,
    grants: Vec<Grant>,
    /// What no site may ask for (Settings).
    never: Vec<PermissionKind>,
}

thread_local! {
    static OPEN: RefCell<Open> = RefCell::default();
}

/// `Settings::never_ask`. A site that the user allowed before keeps it: WebView2 answers that one itself.
pub fn set_never(l: &[PermissionKind]) {
    OPEN.with_borrow_mut(|o| o.never = l.to_vec());
}

/// A site cannot pile up questions.
const MAX_ASKS: usize = 8;

pub fn origin_of(url: &str) -> Option<String> {
    let start = url.find("://")? + 3;
    let end = url[start..]
        .find(['/', '?', '#'])
        .map_or(url.len(), |i| start + i);
    valid_origin(&url[..end])
}

/// Does this answer still count for a tab that is on `top` now?
fn stays(g: &Grant, tab: &str, top: Option<&str>) -> bool {
    g.tab != tab || Some(g.top.as_str()) == top
}

fn finish(a: &Ask, allow: bool, keep: bool) {
    let state = if allow {
        COREWEBVIEW2_PERMISSION_STATE_ALLOW
    } else {
        COREWEBVIEW2_PERMISSION_STATE_DENY
    };
    // SAFETY: owned COM references; the deferral keeps the arguments valid until `Complete`. UI thread.
    let r = unsafe {
        a.args
            .cast::<ICoreWebView2PermissionRequestedEventArgs3>()
            .and_then(|x| x.SetSavesInProfile(keep))
            .and_then(|()| a.args.SetState(state))
            // An answer that could not be written must not become an allowed one.
            .or_else(|_| a.args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY))
            .and_then(|()| a.wait.Complete())
    };
    if let Err(e) = r {
        tracing::warn!("permission answer failed: {e}");
    }
}

/// Ask with Flux's own question when a page of this tab wants something from `NAMED`; WebView2 asks
/// for kinds that Flux does not know.
pub fn hook(view: &WebView, tab: &str, private: bool, px: EventLoopProxy<Ev>) {
    let (tab, mut token) = (tab.to_string(), 0i64);
    // SAFETY: `webview()` is live for the call, `token` is a live out-param and the handler owns what it
    // captures. Events arrive on this UI thread.
    let r = unsafe {
        view.webview().add_PermissionRequested(
            &PermissionRequestedEventHandler::create(Box::new(move |wv, args| {
                let (Some(wv), Some(args)) = (wv, args) else {
                    return Ok(());
                };
                if private {
                    args.cast::<ICoreWebView2PermissionRequestedEventArgs3>()?
                        .SetSavesInProfile(false)?;
                }
                asked(&wv, &args, &tab, private, &px)
            })),
            &mut token,
        )
    };
    if let Err(e) = r {
        tracing::warn!("permission hook failed: {e}");
    }
}

fn asked(
    wv: &ICoreWebView2,
    args: &ICoreWebView2PermissionRequestedEventArgs,
    tab: &str,
    private: bool,
    px: &EventLoopProxy<Ev>,
) -> windows_core::Result<()> {
    let (mut k, mut uri, mut top) = (
        COREWEBVIEW2_PERMISSION_KIND(0),
        PWSTR::null(),
        PWSTR::null(),
    );
    // SAFETY: live COM references of the running callback, live out-params; `take_pwstr` frees the strings.
    let (uri, top) = unsafe {
        args.PermissionKind(&mut k)?;
        args.Uri(&mut uri)?;
        wv.Source(&mut top)?;
        (take_pwstr(uri), take_pwstr(top))
    };
    let kind = NAMED.iter().find(|x| x.1 == k).map(|x| x.0);
    let (Some(kind), Some(origin), Some(top)) = (kind, origin_of(&uri), origin_of(&top)) else {
        return Ok(()); // WebView2's own question
    };
    let never = OPEN.with_borrow(|o| o.never.contains(&kind));
    if kind.quiet() && !never {
        return Ok(());
    }
    let known = OPEN.with_borrow(|o| {
        o.grants
            .iter()
            .find(|g| g.tab == tab && g.top == top && g.origin == origin && g.kind == kind)
            .map(|g| g.allow)
            .or(never.then_some(false))
    });
    // SAFETY: `args` is live for the callback; the deferral is an owned reference.
    let ask = unsafe {
        Ask {
            view: AskView {
                id: 0,
                tab: tab.to_string(),
                origin,
                kind,
                private,
            },
            top,
            args: args.clone(),
            wait: args.GetDeferral()?,
        }
    };
    if let Some(allow) = known {
        finish(&ask, allow, false);
        return Ok(());
    }
    let full =
        OPEN.with_borrow(|o| o.asks.iter().filter(|a| a.view.tab == tab).count() >= MAX_ASKS);
    if full {
        finish(&ask, false, false);
        return Ok(());
    }
    OPEN.with_borrow_mut(|o| {
        o.next += 1;
        o.asks.push(Ask {
            view: AskView {
                id: o.next,
                ..ask.view
            },
            ..ask
        });
    });
    let _ = px.send_event(Ev::PermissionAsks);
    Ok(())
}

pub fn asks() -> Vec<AskView> {
    OPEN.with_borrow(|o| o.asks.iter().map(|a| a.view.clone()).collect())
}

/// The user's answer. The same question asked twice by the page is answered once.
pub fn answer(id: u64, what: Answer) {
    let done = OPEN.with_borrow_mut(|o| {
        let q = o.asks.iter().find(|a| a.view.id == id)?.view.clone();
        let (done, rest): (Vec<Ask>, Vec<Ask>) =
            std::mem::take(&mut o.asks).into_iter().partition(|a| {
                let v = &a.view;
                v.tab == q.tab && v.origin == q.origin && v.kind == q.kind
            });
        o.asks = rest;
        if what == Answer::Visit || (q.private && what != Answer::Dismiss) {
            o.grants.push(Grant {
                tab: q.tab,
                top: done[0].top.clone(),
                origin: q.origin,
                kind: q.kind,
                allow: what != Answer::Block,
            });
        }
        Some(done)
    });
    // Outside the borrow: completing one question may let the page ask the next.
    for a in done.into_iter().flatten() {
        let keep = matches!(what, Answer::Always | Answer::Block) && !a.view.private;
        finish(&a, matches!(what, Answer::Always | Answer::Visit), keep);
    }
}

/// The tab is at `url` now (`None`: closed or asleep): answers and questions of another site end.
/// True when a question went away.
pub fn moved(tab: &str, url: Option<&str>) -> bool {
    let top = url.and_then(origin_of);
    let gone: Vec<Ask> = OPEN.with_borrow_mut(|o| {
        o.grants.retain(|g| stays(g, tab, top.as_deref()));
        let (keep, gone) = std::mem::take(&mut o.asks)
            .into_iter()
            .partition(|a| a.view.tab != tab || Some(a.top.as_str()) == top.as_deref());
        o.asks = keep;
        gone
    });
    for a in &gone {
        finish(a, false, false);
    }
    !gone.is_empty()
}

/// The saved answer of a site changed: a temporary one must not outlive it.
pub fn forget(origin: &str, kind: PermissionKind) {
    OPEN.with_borrow_mut(|o| o.grants.retain(|g| g.origin != origin || g.kind != kind));
}

/// Tabs with an answer or a question that is still open.
pub fn tabs() -> Vec<String> {
    OPEN.with_borrow(|o| {
        o.grants
            .iter()
            .map(|g| g.tab.clone())
            .chain(o.asks.iter().map(|a| a.view.tab.clone()))
            .collect()
    })
}

/// Stored answers of this view's profile. `done` runs once on the UI thread (empty on failure).
pub fn list(view: &WebView, done: impl FnOnce(Vec<Item>) + 'static) {
    let done = std::rc::Rc::new(std::cell::Cell::new(Some(
        Box::new(done) as Box<dyn FnOnce(Vec<Item>)>
    )));
    let d2 = done.clone();
    let handler =
        GetNonDefaultPermissionSettingsCompletedHandler::create(Box::new(move |hr, list| {
            let items = match (hr, list) {
                (Ok(()), Some(l)) => read(&l).unwrap_or_default(),
                _ => vec![],
            };
            if let Some(f) = d2.take() {
                f(items);
            }
            Ok(())
        }));
    // SAFETY: the profile is an owned interface; the handler owns what it captures and WebView2 keeps its
    // own reference until completion on this UI thread.
    let r = profile4(view).and_then(|p| unsafe { p.GetNonDefaultPermissionSettings(&handler) });
    if let Err(e) = r {
        tracing::warn!("permission list failed: {e}");
        if let Some(f) = done.take() {
            f(vec![]);
        }
    }
}

fn read(l: &ICoreWebView2PermissionSettingCollectionView) -> windows_core::Result<Vec<Item>> {
    let mut out = vec![];
    // SAFETY: `l` is a live collection for the duration of the completion callback. All out-params are
    // live locals; the returned string is freed by `take_pwstr`.
    unsafe {
        let mut n = 0u32;
        l.Count(&mut n)?;
        for i in 0..n.min(10_000) {
            let s = l.GetValueAtIndex(i)?;
            let (mut k, mut st) = (
                COREWEBVIEW2_PERMISSION_KIND(0),
                COREWEBVIEW2_PERMISSION_STATE(0),
            );
            let mut o = PWSTR::null();
            s.PermissionKind(&mut k)?;
            s.PermissionState(&mut st)?;
            s.PermissionOrigin(&mut o)?;
            let origin = take_pwstr(o);
            let state = match st {
                COREWEBVIEW2_PERMISSION_STATE_ALLOW => "allow",
                COREWEBVIEW2_PERMISSION_STATE_DENY => "block",
                _ => continue,
            };
            let kind = NAMED
                .iter()
                .find(|x| x.1 == k)
                .map_or(PermissionKind::Other, |x| x.0);
            if let Some(origin) = valid_origin(&origin) {
                out.push(Item {
                    origin,
                    kind,
                    state,
                });
            }
        }
    }
    Ok(out)
}

/// Store (or forget) an answer in this view's profile. `done(ok)` runs once.
pub fn set(
    view: &WebView,
    origin: &str,
    kind: PermissionKind,
    change: PermissionChange,
    done: std::rc::Rc<dyn Fn(bool)>,
) {
    let state = match change {
        PermissionChange::Allow => COREWEBVIEW2_PERMISSION_STATE_ALLOW,
        PermissionChange::Block => COREWEBVIEW2_PERMISSION_STATE_DENY,
        PermissionChange::Ask => COREWEBVIEW2_PERMISSION_STATE_DEFAULT,
    };
    let Some(kind) = NAMED.iter().find(|x| x.0 == kind).map(|x| x.1) else {
        return done(false);
    };
    let d = done.clone();
    let handler = SetPermissionStateCompletedHandler::create(Box::new(move |hr| {
        d(hr.is_ok());
        Ok(())
    }));
    // SAFETY: the profile is owned, the HSTRING outlives the call (WebView2 copies it) and the handler
    // owns what it captures; completion arrives on this UI thread.
    let r = profile4(view).and_then(|p| unsafe {
        p.SetPermissionState(kind, &HSTRING::from(origin), state, &handler)
    });
    if let Err(e) = r {
        tracing::warn!("permission change failed: {e}");
        done(false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origins_are_bare_web_origins() {
        assert_eq!(
            valid_origin("https://Example.com/").as_deref(),
            Some("https://example.com")
        );
        assert!(valid_origin("http://127.0.0.1:8080").is_some());
        for bad in [
            "",
            "example.com",
            "https://",
            "https://a.com/path",
            "https://u@a.com",
            "https://a.com?q",
            "file:///c:",
            "chrome-extension://abc",
        ] {
            assert!(valid_origin(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn visit_answers_end_with_the_site() {
        let g = Grant {
            tab: "t".into(),
            top: "https://a.com".into(),
            origin: "https://a.com".into(),
            kind: PermissionKind::Camera,
            allow: true,
        };
        assert!(stays(
            &g,
            "t",
            origin_of("https://a.com/other?x").as_deref()
        ));
        assert!(stays(&g, "another tab", None));
        assert!(!stays(&g, "t", origin_of("https://b.com/").as_deref()));
        assert!(!stays(&g, "t", origin_of("http://a.com/").as_deref()));
        assert!(!stays(&g, "t", None));
        assert_eq!(origin_of("about:blank"), None);
        assert_eq!(origin_of("https://u:p@a.com/"), None);
    }

    #[test]
    fn merge_dedups_and_prefers_block() {
        let i = |o: &str, state| Item {
            origin: o.into(),
            kind: PermissionKind::Camera,
            state,
        };
        let got = merge(vec![i("b", "allow"), i("a", "allow"), i("a", "block")]);
        assert_eq!(got, vec![i("a", "block"), i("b", "allow")]);
    }
}
