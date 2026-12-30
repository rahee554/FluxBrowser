//! The user agent of a page: a rule for its site, else that of the session, else the one for all tabs. It is set on
//! the view when a navigation starts; the first request of that navigation gets it as a header. A user agent for one tab or a
//! device in Device mode is stronger and goes over CDP (`App::ua_step`).
use crate::model::valid_ua;
use serde::{Deserialize, Serialize};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
};
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use windows::core::{HSTRING, PWSTR};
use windows_core::Interface;

/// "Always open this site with this user agent."
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct SiteUa {
    /// `example.com` (with its subdomains), `localhost:3000`, or with a path: `example.com/shop`.
    pub site: String,
    pub ua: String,
}

pub const MAX_SITES: usize = 200;

/// Host (with port) and path of an address, in lower-case host form.
fn split(s: &str) -> (String, &str) {
    let s = s.split_once("://").map_or(s, |x| x.1);
    let s = s.split(['?', '#']).next().unwrap_or("");
    let i = s.find('/').unwrap_or(s.len());
    let host = s[..i].rsplit('@').next().unwrap_or("");
    (host.to_ascii_lowercase(), &s[i..])
}

/// What the user typed or pasted, as a rule: no scheme, `www.`, `*.`, query or closing slash.
fn clean_site(s: &str) -> Result<String, String> {
    let (host, path) = split(s.trim());
    let host = host.trim_start_matches("*.").trim_start_matches("www.");
    let ok = !host.is_empty()
        && host.len() + path.len() <= 300
        && host
            .chars()
            .all(|c| c.is_alphanumeric() || "-._:[]".contains(c))
        && !path.chars().any(|c| c.is_control() || c.is_whitespace());
    if !ok {
        return Err(format!("“{}” is not a site", s.trim()));
    }
    Ok(format!("{host}{}", path.trim_end_matches('/')))
}

pub fn valid_sites(list: Vec<SiteUa>) -> Result<Vec<SiteUa>, String> {
    if list.len() > MAX_SITES {
        return Err(format!("at most {MAX_SITES} sites"));
    }
    let mut out: Vec<SiteUa> = Vec::with_capacity(list.len());
    for x in list {
        let site = clean_site(&x.site)?;
        let ua = valid_ua(&x.ua)?;
        out.retain(|o| o.site != site); // the newer rule for a site counts
        out.push(SiteUa { site, ua });
    }
    Ok(out)
}

fn fits(rule: &str, host: &str, path: &str) -> bool {
    let i = rule.find('/').unwrap_or(rule.len());
    let (h, p) = rule.split_at(i);
    // Without a port the rule is for every port.
    let bare = host.rsplit_once(':').map_or(host, |x| x.0);
    let host = if h.contains(':') { host } else { bare };
    let on = host == h || host.strip_suffix(h).is_some_and(|r| r.ends_with('.'));
    on && path
        .strip_prefix(p)
        .is_some_and(|r| p.is_empty() || r.is_empty() || r.starts_with('/'))
}

/// The most exact rule for this address.
pub fn for_url<'a>(sites: &'a [SiteUa], url: &str) -> Option<&'a str> {
    let (host, path) = split(url);
    sites
        .iter()
        .filter(|s| fits(&s.site, &host, path))
        .max_by_key(|s| s.site.len())
        .map(|s| s.ua.as_str())
}

// ---------- the versions in the user agents one can choose ----------
//
// Chrome and Edge carry the version of the engine that runs, which Windows keeps up to date. Firefox comes from Mozilla's
// public list of versions, asked at most once a week together with the check for updates and only in Developer Mode; the
// request says nothing about the user. Safari and Samsung Internet have no such list and come with Flux.

/// The newest one when this Flux was made (as in ui/src/lib/uas.ts, like the two below).
const FIREFOX: u32 = 162;
const SAFARI: u32 = 27;
const SAFARI_VERSION: &str = "Version/27.3 ";
/// (as Flux offered it before, now)
const SAMSUNG: (&str, &str) = (
    "SamsungBrowser/28.0 Chrome/130.0.0.0",
    "SamsungBrowser/30.0 Chrome/143.0.0.0",
);
/// The oldest versions Flux ever offered. Below them somebody chose an old browser on purpose.
const OLDEST: (u32, u32, u32) = (124, 140, 17);
const VERSIONS: &str = "https://product-details.mozilla.org/1.0/firefox_versions.json";
const WEEK_MS: i64 = 7 * 24 * 3600 * 1000;
const KEY: &str = "ua_firefox";

fn stored(store: &crate::store::Store) -> (u32, i64) {
    let s = store.kv_get(KEY).ok().flatten().unwrap_or_default();
    serde_json::from_str(&s).unwrap_or_default()
}

fn plausible(v: u32) -> bool {
    (FIREFOX..FIREFOX + 200).contains(&v)
}

/// The present version of Firefox, as far as Flux knows.
pub fn firefox(store: &crate::store::Store) -> u32 {
    Some(stored(store).0)
        .filter(|v| plausible(*v))
        .unwrap_or(FIREFOX)
}

pub fn fetch_due(store: &crate::store::Store) -> bool {
    (crate::model::now_ms() - stored(store).1).abs() > WEEK_MS
}

/// `v` = 0: the list could not be read; the next try is in a week all the same.
pub fn save_firefox(store: &crate::store::Store, v: u32) {
    let v = if plausible(v) { v } else { firefox(store) };
    let j = serde_json::json!([v, crate::model::now_ms()]).to_string();
    if let Err(e) = store.kv_set(KEY, &j) {
        tracing::warn!("saving the version of Firefox failed: {e}");
    }
}

pub fn fetch_firefox(px: tao::event_loop::EventLoopProxy<crate::Ev>) {
    std::thread::spawn(move || {
        let list = crate::ext::get_with(VERSIONS, "Mozilla/5.0", 64 << 10, &mut |_, _| true);
        let v = list.as_deref().map_or(0, newest);
        let _ = px.send_event(crate::Ev::UaFirefox(v));
    });
}

fn newest(list: &[u8]) -> u32 {
    let v: serde_json::Value = serde_json::from_slice(list).unwrap_or_default();
    let v = v["LATEST_FIREFOX_VERSION"].as_str().unwrap_or("");
    v.split('.')
        .next()
        .and_then(|m| m.parse().ok())
        .unwrap_or(0)
}

/// The same browser in its present version; None = it is that already, or no browser that Flux offers. `firefox` = 0:
/// leave that one alone.
pub fn renew(ua: &str, firefox: u32) -> Option<String> {
    static ENGINE: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    let engine = || *ENGINE.get_or_init(|| crate::ext::wv::runtime_major().unwrap_or(0));
    renew_to(ua, engine, firefox)
}

fn renew_to(ua: &str, engine: impl Fn() -> u32, firefox: u32) -> Option<String> {
    let major = |name: &str| -> Option<u32> {
        let v = &ua[ua.find(name)? + name.len()..];
        v[..v.find(|c: char| !c.is_ascii_digit()).unwrap_or(v.len())]
            .parse()
            .ok()
    };
    if !ua.starts_with("Mozilla/5.0 (") {
        return None;
    }
    if ua.contains(SAMSUNG.0) {
        return Some(ua.replace(SAMSUNG.0, SAMSUNG.1));
    }
    if ["SamsungBrowser", "OPR/", "bot", "WebView"]
        .iter()
        .any(|x| ua.contains(x))
    {
        return None;
    }
    if let Some(v) = major(" Firefox/").filter(|v| (OLDEST.1..firefox).contains(v)) {
        let to = |s: String, a: &str, b: &str| {
            s.replace(&format!("{a}{v}{b}"), &format!("{a}{firefox}{b}"))
        };
        let s = to(ua.into(), "rv:", ".0)");
        let s = to(s, "Gecko/", ".0 ");
        return Some(to(s, " Firefox/", ".0"));
    }
    if let Some(v) =
        major(" Chrome/").filter(|v| *v >= OLDEST.0 && ua.contains(&format!(" Chrome/{v}.0.0.0 ")))
    {
        let e = engine();
        return (v < e).then(|| {
            ua.replace(&format!(" Chrome/{v}.0.0.0"), &format!(" Chrome/{e}.0.0.0"))
                .replace(&format!(" Edg/{v}.0.0.0"), &format!(" Edg/{e}.0.0.0"))
        });
    }
    let v = major(" Version/")
        .filter(|v| (OLDEST.2..=SAFARI).contains(v) && ua.contains(" Safari/6"))?;
    let at = ua.find(" Version/")? + 1;
    let end = at + ua[at..].find(' ')? + 1;
    let old = &ua[at..end];
    (v < SAFARI || old != SAFARI_VERSION).then(|| ua.replace(old, SAFARI_VERSION))
}

#[derive(Default)]
struct Now {
    sites: Vec<SiteUa>,
    /// Session or overall user agent of a tab.
    tabs: HashMap<String, String>,
    /// Tabs whose user agent CDP sets: it must not be overwritten here.
    fixed: HashSet<String>,
    /// Tabs of a profile whose user agent is fixed: no rule for a site changes it.
    strict: HashSet<String>,
    /// Changed for the navigation that runs now. The setting comes too late for its first request, so the request
    /// hook (shield/webview.rs) writes the header.
    late: HashMap<String, String>,
    /// WebView2's own.
    normal: Option<String>,
}

thread_local! {
    static NOW: RefCell<Now> = RefCell::default(); // views and their events live on the UI thread
}

pub fn set_sites(sites: &[SiteUa]) {
    NOW.with_borrow_mut(|n| n.sites = sites.to_vec());
}

/// Forget the tabs that are gone.
pub fn retain(alive: impl Fn(&str) -> bool) {
    NOW.with_borrow_mut(|n| {
        n.tabs.retain(|t, _| alive(t));
        n.fixed.retain(|t| alive(t));
        n.strict.retain(|t| alive(t));
        n.late.retain(|t, _| alive(t));
    });
}

/// `fixed` = the tab has a stronger one of its own over CDP. `strict` = rules for sites do not count.
pub fn set_tab(tab: &str, ua: Option<String>, fixed: bool, strict: bool) {
    NOW.with_borrow_mut(|n| {
        if strict {
            n.strict.insert(tab.into());
        } else {
            n.strict.remove(tab);
        }
        match ua {
            Some(u) => _ = n.tabs.insert(tab.into(), u),
            None => _ = n.tabs.remove(tab),
        }
        if fixed {
            n.fixed.insert(tab.into());
            n.late.remove(tab);
        } else {
            n.fixed.remove(tab);
        }
    });
}

/// What a page at `url` in a tab without an override of its own is told: the rule for the site, else `rest`, else
/// WebView2's own. For a page that is open while a choice changes.
pub fn now(url: &str, rest: Option<&str>, strict: bool) -> Option<String> {
    NOW.with_borrow(|n| {
        for_url(&n.sites, url)
            .filter(|_| !strict)
            .or(rest)
            .map(String::from)
            .or_else(|| n.normal.clone())
    })
}

/// The user agent header the requests of this tab need, if the engine does not know it yet.
pub fn late(tab: &str) -> Option<HSTRING> {
    NOW.with_borrow(|n| n.late.get(tab).map(HSTRING::from))
}

/// A navigation to `url` starts: give the view the user agent for it.
pub fn starting(wv: &ICoreWebView2, tab: &str, url: &str) -> windows_core::Result<()> {
    if NOW.with_borrow(|n| n.fixed.contains(tab)) {
        NOW.with_borrow_mut(|n| n.late.remove(tab));
        return Ok(());
    }
    // SAFETY: `wv` is the live view of the running event on the UI thread; the out-param is live, `take_pwstr`
    // frees the string and the HSTRING outlives the synchronous call.
    unsafe {
        let s: ICoreWebView2Settings2 = wv.Settings()?.cast()?;
        let mut p = PWSTR::null();
        s.UserAgent(&mut p)?;
        let has = webview2_com::take_pwstr(p);
        let want = NOW.with_borrow_mut(|n| {
            let normal = n.normal.get_or_insert_with(|| has.clone()).clone();
            for_url(&n.sites, url)
                .filter(|_| !n.strict.contains(tab))
                .map(String::from)
                .or_else(|| n.tabs.get(tab).cloned())
                .unwrap_or(normal)
        });
        if has != want {
            s.SetUserAgent(&HSTRING::from(&want))?;
            NOW.with_borrow_mut(|n| n.late.insert(tab.into(), want));
        } else {
            NOW.with_borrow_mut(|n| n.late.remove(tab));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(site: &str) -> SiteUa {
        SiteUa {
            site: site.into(),
            ua: site.into(),
        }
    }

    #[test]
    fn sites_are_cleaned() {
        for (typed, site) in [
            ("https://www.Example.com/", "example.com"),
            ("*.example.com", "example.com"),
            ("example.com/Shop/?q=1#x", "example.com/Shop"),
            ("http://localhost:3000", "localhost:3000"),
        ] {
            assert_eq!(clean_site(typed).unwrap(), site);
        }
        for bad in ["", "https://", "a b.com", "exa\nmple.com", "/path"] {
            assert!(clean_site(bad).is_err(), "{bad:?}");
        }
        let l = valid_sites(vec![rule("a.com"), rule("b.com"), rule("www.a.com")]).unwrap();
        assert_eq!(
            l.iter().map(|x| x.site.as_str()).collect::<Vec<_>>(),
            ["b.com", "a.com"]
        );
        assert!(valid_sites(vec![SiteUa {
            site: "a.com".into(),
            ua: "x\r\ny".into()
        }])
        .is_err());
    }

    #[test]
    fn chosen_user_agents_get_the_present_version() {
        let r = |ua: &str| renew_to(ua, || 159, 162);
        let chrome = |v: &str| {
            format!("Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/{v} Safari/537.36")
        };
        assert_eq!(r(&chrome("150.0.0.0")), Some(chrome("159.0.0.0")));
        let edge = |v: u32| format!("{} Edg/{v}.0.0.0", chrome(&format!("{v}.0.0.0")));
        assert_eq!(r(&edge(155)), Some(edge(159)));
        let fox = |v: u32| {
            format!("Mozilla/5.0 (Android 14; Mobile; rv:{v}.0) Gecko/{v}.0 Firefox/{v}.0")
        };
        assert_eq!(r(&fox(140)), Some(fox(162)));
        let fox = |v: u32| {
            format!(
                "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:{v}.0) Gecko/20100101 Firefox/{v}.0"
            )
        };
        assert_eq!(r(&fox(161)), Some(fox(162)));
        assert_eq!(renew_to(&fox(161), || 159, 0), None);
        let safari = |v: &str| {
            format!("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/{v} Safari/605.1.15")
        };
        assert_eq!(r(&safari("26.0")), Some(safari("27.3")));
        // Up to date, newer, old on purpose, with a full version, or none of ours.
        for ua in [
            chrome("159.0.0.0"),
            chrome("161.0.0.0"),
            chrome("100.0.0.0"),
            chrome("150.0.7204.12"),
            fox(162),
            fox(170),
            fox(78),
            safari("27.3"),
            safari("28.0"),
            safari("15.4"),
            "Mozilla/5.0 (compatible; Googlebot/2.1; +http://www.google.com/bot.html)".into(),
            "curl/8.4".into(),
            String::new(),
        ] {
            assert_eq!(r(&ua), None, "{ua}");
        }
        assert_eq!(newest(br#"{"LATEST_FIREFOX_VERSION":"163.0.1"}"#), 163);
        assert_eq!(newest(b"<html>"), 0);
        assert!(plausible(FIREFOX) && !plausible(0) && !plausible(99_999));
    }

    #[test]
    fn the_most_exact_rule_counts() {
        let l = [
            rule("example.com"),
            rule("example.com/shop"),
            rule("m.example.com"),
            rule("localhost:3000"),
        ];
        for (url, want) in [
            ("https://example.com/", Some("example.com")),
            ("https://www.example.com:8443/x", Some("example.com")),
            ("https://example.com/shop?a", Some("example.com/shop")),
            ("https://example.com/shop/1", Some("example.com/shop")),
            ("https://example.com/shopping", Some("example.com")),
            ("https://m.example.com/", Some("m.example.com")),
            ("https://badexample.com/", None),
            ("https://evil.com/example.com", None),
            ("https://example.com@evil.com/", None),
            ("http://localhost:3000/a", Some("localhost:3000")),
            ("http://localhost:4000/a", None),
            ("about:blank", None),
        ] {
            assert_eq!(for_url(&l, url), want, "{url}");
        }
    }
}
