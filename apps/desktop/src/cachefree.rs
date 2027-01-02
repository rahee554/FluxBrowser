//! Requests that leave out the cache: those to this computer, as a server one works on must always show its present
//! files, and those of a page the user reloaded with Ctrl+F5, until another one starts. `Page.reload` alone leaves out
//! what the page asks for after it has loaded.
//! Said with each request (shield/webview.rs). What the engine still has in memory asks for nothing, so that is dropped
//! when such a page starts. The engine's own switch does not stay on for the page: it goes off too late, and the next
//! website would be downloaded again.
use std::{cell::RefCell, collections::HashMap};
use webview2_com::{
    CallDevToolsProtocolMethodCompletedHandler, Microsoft::Web::WebView2::Win32::ICoreWebView2,
};
use windows::core::{HSTRING, PCWSTR};

#[derive(Clone, Copy, PartialEq, Debug)]
enum Hard {
    Asked,
    /// The navigation it became. A redirect has the same number.
    Nav(u64),
}

/// What is left of a hard reload when navigation `nav` to `url` starts.
fn next(h: Hard, nav: u64, url: &str) -> Option<Hard> {
    match h {
        // A woken tab starts with an empty page.
        Hard::Asked if url.starts_with("about:") => Some(h),
        Hard::Asked => Some(Hard::Nav(nav)),
        Hard::Nav(n) => (n == nav).then_some(h),
    }
}

thread_local! {
    static TABS: RefCell<HashMap<String, Hard>> = RefCell::default();
    /// Tabs whose Network domain a capture or a network condition has on, and whether it wants no cache.
    static ENGINE: RefCell<HashMap<String, bool>> = RefCell::default();
}

/// What netcmd.rs switched on in the engine for this tab. `None` = nothing.
pub fn engine(tab: &str, no_cache: Option<bool>) {
    ENGINE.with_borrow_mut(|m| match no_cache {
        Some(c) => m.insert(tab.to_string(), c),
        None => m.remove(tab),
    });
}

const OFF: (&str, &str) = ("Network.setCacheDisabled", r#"{"cacheDisabled":true}"#);
const ON: (&str, &str) = ("Network.setCacheDisabled", r#"{"cacheDisabled":false}"#);

/// The calls that drop what the engine has in memory, and leave its switches as they were.
fn drop_memory(engine: Option<bool>) -> &'static [(&'static str, &'static str)] {
    match engine {
        // Nobody reads the bodies, so it keeps none.
        None => &[
            (
                "Network.enable",
                r#"{"maxTotalBufferSize":0,"maxResourceBufferSize":0}"#,
            ),
            OFF,
            ON,
            ("Network.disable", "{}"),
        ],
        Some(false) => &[OFF, ON],
        // Its cache is off all the time.
        Some(true) => &[],
    }
}

/// A navigation starts. Comes before its first request.
pub fn starting(wv: &ICoreWebView2, tab: &str, nav: u64, url: &str) {
    moved(tab, nav, url);
    if !wanted(tab, url) {
        return;
    }
    for (method, params) in drop_memory(ENGINE.with_borrow(|m| m.get(tab).copied())) {
        let done = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |r, _| {
            if r.is_err() {
                tracing::debug!("{method} failed");
            }
            Ok(())
        }));
        let (m, p) = (HSTRING::from(*method), HSTRING::from(*params));
        // SAFETY: `wv` is a live view, used on the UI thread that made it. The strings outlive the call, and COM keeps
        // its own reference to the handler, which owns what it needs.
        let r =
            unsafe { wv.CallDevToolsProtocolMethod(PCWSTR(m.as_ptr()), PCWSTR(p.as_ptr()), &done) };
        if r.is_err() {
            tracing::debug!("{method} not sent");
        }
    }
}

fn moved(tab: &str, nav: u64, url: &str) {
    TABS.with_borrow_mut(|m| {
        if let Some(h) = m.remove(tab).and_then(|h| next(h, nav, url)) {
            m.insert(tab.to_string(), h);
        }
    });
}

/// The user reloads this tab without the cache.
pub fn hard(tab: &str) {
    TABS.with_borrow_mut(|m| m.insert(tab.to_string(), Hard::Asked));
}

/// This request of the tab goes past the cache.
pub fn wanted(tab: &str, url: &str) -> bool {
    TABS.with_borrow(|m| m.contains_key(tab)) || crate::browser::on_this_computer(url)
}

pub fn retain(keep: impl Fn(&str) -> bool) {
    TABS.with_borrow_mut(|m| m.retain(|t, _| keep(t)));
    ENGINE.with_borrow_mut(|m| m.retain(|t, _| keep(t)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_requests_have_no_cache_and_websites_have_theirs() {
        for (url, off) in [
            ("http://localhost:5173/a", true),
            ("http://app.localhost/", true),
            ("http://127.0.0.1:8000/", true),
            ("http://[::1]:3000/", true),
            ("https://example.com/", false),
            ("http://localhost.example.com/", false),
            ("http://192.168.1.4/", false),
        ] {
            assert_eq!(wanted("none", url), off, "{url}");
        }
    }

    #[test]
    fn a_hard_reload_counts_until_the_next_page() {
        let (t, site) = ("t", "https://example.com/");
        hard(t);
        moved(t, 6, "about:blank"); // the empty page of a woken tab
        moved(t, 7, site);
        moved(t, 7, site); // a redirect
        assert!(wanted(t, site) && !wanted("other", site));
        moved(t, 8, site);
        assert!(!wanted(t, site));
    }

    #[test]
    fn what_a_capture_switched_on_stays() {
        assert_eq!(drop_memory(None).last().unwrap().0, "Network.disable");
        assert_eq!(drop_memory(Some(false)), [OFF, ON]);
        assert!(drop_memory(Some(true)).is_empty());
    }
}
