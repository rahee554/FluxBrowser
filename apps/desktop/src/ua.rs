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
