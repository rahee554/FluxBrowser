//! Site permissions. WebView2 asks with its own prompt and keeps the answers in each profile; this only
//! lists and changes what is stored there (no second store). Private profiles are neither saved nor listed.
use serde::{Deserialize, Serialize};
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
    Other,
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

const NAMED: [(PermissionKind, COREWEBVIEW2_PERMISSION_KIND); 5] = [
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
];

const UNNAMED: [COREWEBVIEW2_PERMISSION_KIND; 6] = [
    COREWEBVIEW2_PERMISSION_KIND_OTHER_SENSORS,
    COREWEBVIEW2_PERMISSION_KIND_MULTIPLE_AUTOMATIC_DOWNLOADS,
    COREWEBVIEW2_PERMISSION_KIND_FILE_READ_WRITE,
    COREWEBVIEW2_PERMISSION_KIND_AUTOPLAY,
    COREWEBVIEW2_PERMISSION_KIND_LOCAL_FONTS,
    COREWEBVIEW2_PERMISSION_KIND_WINDOW_MANAGEMENT,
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

/// Private tabs: WebView2 still prompts, but the answer is not written to the profile.
pub fn private_view(view: &WebView) {
    let mut token = 0i64;
    // SAFETY: `webview()` is live for the call, `token` is a live out-param and the handler captures
    // nothing. Events arrive on this UI thread.
    let r = unsafe {
        view.webview().add_PermissionRequested(
            &PermissionRequestedEventHandler::create(Box::new(|_, args| {
                if let Some(a) = args {
                    a.cast::<ICoreWebView2PermissionRequestedEventArgs3>()?
                        .SetSavesInProfile(false)?;
                }
                Ok(())
            })),
            &mut token,
        )
    };
    if let Err(e) = r {
        tracing::warn!("private permission hook failed: {e}");
    }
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

/// Store (or forget) an answer in this view's profile. `done(ok)` runs once. `Other` can only be forgotten.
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
    let kinds: Vec<COREWEBVIEW2_PERMISSION_KIND> = match NAMED.iter().find(|x| x.0 == kind) {
        Some(x) => vec![x.1],
        None => UNNAMED.to_vec(),
    };
    let left = std::rc::Rc::new(std::cell::Cell::new((kinds.len(), true)));
    for k in kinds {
        let (l, d) = (left.clone(), done.clone());
        let finish = std::rc::Rc::new(move |ok: bool| {
            let (n, all) = l.get();
            l.set((n - 1, all && ok));
            if n == 1 {
                d(all && ok);
            }
        });
        let f = finish.clone();
        let handler = SetPermissionStateCompletedHandler::create(Box::new(move |hr| {
            f(hr.is_ok());
            Ok(())
        }));
        // SAFETY: the profile is owned, the HSTRING outlives the call (WebView2 copies it) and the handler
        // owns what it captures; completion arrives on this UI thread.
        let r = profile4(view).and_then(|p| unsafe {
            p.SetPermissionState(k, &HSTRING::from(origin), state, &handler)
        });
        if let Err(e) = r {
            tracing::warn!("permission change failed: {e}");
            finish(false);
        }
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
