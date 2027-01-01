//! Extensions that are meant for certain websites only. In an account they run while a page of one of these is open, and
//! rest otherwise, which gives their memory back. Flux also narrows its own copy of the manifest, so that the engine does
//! not let them into the pages of any other website meanwhile. What needs no website stays: with `tabs` it still reads the
//! addresses and titles of the other tabs of the account. A folder of the user ("load unpacked") is never written to: that
//! extension is only started and stopped.
//!
//! Rules a blocker brings along (`declarativeNetRequest`) name no websites and count for every page while it runs.
use super::Ext;
use serde_json::Value;
use std::{
    path::{Path, PathBuf},
    time::Duration,
};
use url::{Host, Url};

/// How long it stays after the last page of its websites went away, so that a click on a link does not stop it.
pub const LINGER: Duration = Duration::from_secs(120);
const MAX: usize = 100;

/// A file about the package in `dir`, beside that folder: a package can hold a file of any name, and must not be able to
/// pass one off as ours.
fn beside(dir: &Path, what: &str) -> PathBuf {
    let mut name = dir.file_name().unwrap_or_default().to_os_string();
    name.push(what);
    dir.with_file_name(name)
}

/// The end of the name of the manifest as it was installed, kept while the one in the package is narrowed.
pub const WHOLE: &str = ".whole.json";

/// "https://www.Example.com/a" and "example.com" are both example.com. None = no website.
pub fn site(typed: &str) -> Option<String> {
    let t = typed.trim().trim_start_matches("*.");
    let u = match t.split_once("://") {
        Some(("http" | "https", _)) => Url::parse(t),
        Some(_) => return None,
        None => Url::parse(&format!("https://{t}")),
    };
    let u = u
        .ok()
        .filter(|u| !t.is_empty() && u.username().is_empty())?;
    let host = u.host_str()?.trim_end_matches('.');
    let host = host.strip_prefix("www.").unwrap_or(host);
    let ok = |c: char| c.is_ascii_alphanumeric() || "-._[]:".contains(c);
    (!host.is_empty() && host.chars().all(ok)).then(|| host.to_string())
}

/// The websites as typed, each once. An error names the one that is none.
pub fn list(typed: &[String]) -> Result<Vec<String>, String> {
    let mut out = vec![];
    for t in typed {
        let s = site(t).ok_or_else(|| format!("“{}” is not a website", t.trim()))?;
        if !out.contains(&s) {
            out.push(s);
        }
    }
    if out.len() > MAX {
        return Err(format!("At most {MAX} websites"));
    }
    Ok(out)
}

/// `host` is `site` or below it.
fn within(host: &str, site: &str) -> bool {
    host == site
        || host
            .strip_suffix(site)
            .is_some_and(|rest| rest.ends_with('.'))
}

/// What is left of a match pattern: nothing it did not reach before, and nothing outside `sites`.
fn narrow(pattern: &str, sites: &[String]) -> Vec<String> {
    let (scheme, host, path) = match pattern.split_once("://") {
        _ if pattern == "<all_urls>" => ("*", "*", "/*"),
        Some((scheme, rest)) => {
            let at = rest.find('/').unwrap_or(rest.len());
            (scheme, &rest[..at], rest.get(at..).unwrap_or("/*"))
        }
        None => return vec![],
    };
    if !matches!(scheme, "*" | "http" | "https") {
        return vec![];
    }
    let of = |s: &String| -> Vec<String> {
        let below = matches!(Host::parse(s), Ok(Host::Domain(_)));
        let mut v = vec![format!("{scheme}://{s}{path}")];
        if below {
            v[0] = format!("{scheme}://*.{s}{path}"); // stands for the website itself too
        }
        v
    };
    let bare = host.rsplit_once(':').map_or(host, |(h, p)| {
        if p.bytes().all(|b| b.is_ascii_digit()) {
            h
        } else {
            host
        }
    });
    sites
        .iter()
        .flat_map(|s| match bare.strip_prefix("*.") {
            _ if host == "*" => of(s),
            // Every port of a pattern with a port is not what it asked for.
            Some(all) if within(s, all) && bare == host => of(s),
            Some(all) if within(all, s) => vec![pattern.to_string()],
            None if within(bare, s) => vec![pattern.to_string()],
            _ => vec![],
        })
        .collect()
}

fn narrow_list(v: &mut Value, sites: &[String], only_hosts: bool) {
    let Some(a) = v.as_array_mut() else { return };
    let mut out: Vec<Value> = vec![];
    for x in a.drain(..) {
        let p = x.as_str().unwrap_or("");
        if only_hosts || p.contains("://") || p == "<all_urls>" {
            for n in narrow(p, sites) {
                if !out.iter().any(|o| *o == n) {
                    out.push(n.into());
                }
            }
        } else {
            out.push(x);
        }
    }
    *a = out;
}

/// The manifest with every page outside `sites` taken out.
fn narrowed(mut m: Value, sites: &[String]) -> Value {
    for k in ["host_permissions", "optional_host_permissions"] {
        narrow_list(&mut m[k], sites, true);
    }
    for k in ["permissions", "optional_permissions"] {
        narrow_list(&mut m[k], sites, false);
    }
    if let Some(l) = m["content_scripts"].as_array_mut() {
        for s in l.iter_mut().filter(|s| s["matches"].is_array()) {
            narrow_list(&mut s["matches"], sites, true);
        }
        // The engine refuses one without a page.
        l.retain(|s| s["matches"].as_array().is_some_and(|a| !a.is_empty()));
    }
    // An empty list of who may write to it is not the same as none, which lets every extension.
    if m["externally_connectable"]["matches"].is_array() {
        narrow_list(&mut m["externally_connectable"]["matches"], sites, true);
    }
    if let Some(l) = m["web_accessible_resources"].as_array_mut() {
        for r in l.iter_mut().filter(|r| r["matches"].is_array()) {
            narrow_list(&mut r["matches"], sites, true);
        }
        let some = |r: &Value, k: &str| r[k].as_array().is_some_and(|a| !a.is_empty());
        // Before manifest version 3 these are names of files.
        l.retain(|r| r.is_string() || some(r, "matches") || some(r, "extension_ids"));
    }
    // Indexing made a null of what was not there.
    if let Some(o) = m.as_object_mut() {
        o.retain(|_, v| !v.is_null());
    }
    m
}

/// Write what the choice means into Flux's own copy. True = the engine has to take the extension again.
pub fn apply(e: &Ext) -> std::io::Result<bool> {
    if e.source == "unpacked" {
        return Ok(false);
    }
    let dir = Path::new(&e.dir);
    let (now, whole) = (dir.join("manifest.json"), beside(dir, WHOLE));
    let had = whole.is_file();
    if e.sites.is_empty() && !had {
        return Ok(false);
    }
    let raw = std::fs::read(if had { &whole } else { &now })?;
    if !had {
        write(dir, &whole, &raw)?;
    }
    if e.sites.is_empty() {
        write(dir, &now, &raw)?;
        std::fs::remove_file(&whole)?;
        return Ok(true);
    }
    let new = serde_json::to_vec_pretty(&narrowed(serde_json::from_slice(&raw)?, &e.sites))?;
    if std::fs::read(&now)? == new {
        return Ok(false);
    }
    write(dir, &now, &new)?;
    Ok(true)
}

/// Another package comes to this folder: what was kept of the last one is not its manifest.
pub fn forget(dir: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(beside(dir, WHOLE)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// Upkeep at the start (`ext::settle`) works on the manifest as it was installed. Narrowed again by `apply`.
pub fn restore(e: &Ext) -> std::io::Result<()> {
    let dir = Path::new(&e.dir);
    let whole = beside(dir, WHOLE);
    if e.source == "unpacked" || !whole.is_file() {
        return Ok(());
    }
    write(dir, &dir.join("manifest.json"), &std::fs::read(whole)?)?;
    forget(dir)
}

/// An address that works once, as a sign-in ends with: loading it again would undo that.
pub fn once(url: &str) -> bool {
    let Ok(u) = Url::parse(url) else { return false };
    let fragment = u.fragment().unwrap_or("").trim_start_matches(['?', '/']);
    let in_fragment = url::form_urlencoded::parse(fragment.as_bytes());
    u.query_pairs().chain(in_fragment).any(|(k, _)| {
        let k = k.to_ascii_lowercase();
        k == "code" || k == "state" || k == "ticket" || k.contains("token") || k.contains("saml")
    })
}

/// Never half a file: the extension could not start any more.
fn write(dir: &Path, at: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = beside(dir, ".tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, at)
}

impl Ext {
    /// Whether it is meant for the page at `url`: any, unless the user chose websites. Its own pages always are.
    pub fn meant_for(&self, url: &str) -> bool {
        if self.sites.is_empty() {
            return true;
        }
        let Ok(u) = Url::parse(url) else { return false };
        let host = u.host_str().unwrap_or("");
        match u.scheme() {
            "http" | "https" => self.sites.iter().any(|s| within(host, s)),
            "chrome-extension" => host == self.id,
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sites(l: &[&str]) -> Vec<String> {
        l.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn websites_as_people_type_them() {
        for (typed, is) in [
            ("https://www.GitHub.com/a?b#c", Some("github.com")),
            (" github.com ", Some("github.com")),
            ("*.github.com", Some("github.com")),
            ("localhost:5173", Some("localhost")),
            ("127.0.0.1", Some("127.0.0.1")),
            ("münchen.de", Some("xn--mnchen-3ya.de")),
            ("", None),
            ("*", None),
            ("two words", None),
            ("file:///c:/x", None),
            ("chrome-extension://abc/", None),
            ("https://user@github.com", None),
        ] {
            assert_eq!(site(typed).as_deref(), is, "{typed:?}");
        }
        assert_eq!(
            list(&sites(&["a.com", "www.a.com", "b.com"])).unwrap(),
            sites(&["a.com", "b.com"])
        );
        assert!(list(&sites(&["a.com", "?"])).unwrap_err().contains('?'));
    }

    #[test]
    fn a_pattern_only_ever_loses_pages() {
        let s = sites(&["github.com"]);
        for (p, left) in [
            ("<all_urls>", &["*://*.github.com/*"][..]),
            ("https://*/*", &["https://*.github.com/*"]),
            ("*://*/login*", &["*://*.github.com/login*"]),
            ("https://github.com/a/*", &["https://github.com/a/*"]),
            ("https://api.github.com/*", &["https://api.github.com/*"]),
            (
                "https://*.api.github.com/*",
                &["https://*.api.github.com/*"],
            ),
            ("https://*.com/*", &["https://*.github.com/*"]),
            ("https://gitlab.com/*", &[]),
            ("https://notgithub.com/*", &[]),
            ("https://github.com.evil.org/*", &[]),
            ("file:///*", &[]),
            ("chrome://favicon/", &[]),
        ] {
            assert_eq!(narrow(p, &s), left, "{p}");
        }
        assert_eq!(
            narrow("<all_urls>", &sites(&["127.0.0.1", "localhost"])),
            ["*://127.0.0.1/*", "*://*.localhost/*"]
        );
    }

    #[test]
    fn the_manifest_is_narrowed_and_comes_back_whole() {
        let dir = std::env::temp_dir().join(format!("flux-sites-{}", crate::model::new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let at = dir.join("manifest.json");
        let whole = json!({"name": "x", "version": "1", "manifest_version": 3,
            "permissions": ["storage", "tabs"], "host_permissions": ["<all_urls>"],
            "content_scripts": [{"matches": ["https://*/*"], "js": ["a.js"]}, {"matches": ["https://other.com/*"], "js": ["b.js"]}]});
        let bytes = serde_json::to_vec(&whole).unwrap();
        std::fs::write(&at, &bytes).unwrap();
        let mut e: Ext = serde_json::from_value(
            json!({"id": "x", "name": "x", "version": "1", "mv": 3, "source": "store",
            "dir": dir, "enabled": true, "compat": "full", "reasons": []}),
        )
        .unwrap();
        assert!(!apply(&e).unwrap(), "nothing chosen, nothing written");
        e.sites = sites(&["github.com"]);
        assert!(apply(&e).unwrap() && !apply(&e).unwrap());
        let read = || -> Value { serde_json::from_slice(&std::fs::read(&at).unwrap()).unwrap() };
        assert_eq!(
            read(),
            json!({"name": "x", "version": "1", "manifest_version": 3,
            "permissions": ["storage", "tabs"], "host_permissions": ["*://*.github.com/*"],
            "content_scripts": [{"matches": ["https://*.github.com/*"], "js": ["a.js"]}]})
        );
        // Another choice starts from the whole one, not from what the last one left.
        e.sites = sites(&["other.com"]);
        assert!(apply(&e).unwrap());
        assert_eq!(read()["content_scripts"].as_array().unwrap().len(), 2);
        e.sites.clear();
        assert!(apply(&e).unwrap());
        assert_eq!(std::fs::read(&at).unwrap(), bytes);
        assert!(!beside(&dir, WHOLE).exists());
        // A start in between leaves the same.
        e.sites = sites(&["github.com"]);
        apply(&e).unwrap();
        let short = std::fs::read(&at).unwrap();
        restore(&e).unwrap();
        assert_eq!(std::fs::read(&at).unwrap(), bytes);
        apply(&e).unwrap();
        assert_eq!(std::fs::read(&at).unwrap(), short);
        // Another package in the same folder is not mistaken for this one.
        std::fs::write(&at, b"{}").unwrap();
        forget(&dir).unwrap();
        forget(&dir).unwrap();
        e.sites.clear();
        assert!(!apply(&e).unwrap());
        assert_eq!(std::fs::read(&at).unwrap(), b"{}");
        std::fs::write(&at, &bytes).unwrap();
        // A folder of the user stays as it is.
        (e.source, e.sites) = ("unpacked".into(), sites(&["github.com"]));
        assert!(!apply(&e).unwrap());
        assert_eq!(std::fs::read(&at).unwrap(), bytes);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_package_cannot_bring_its_own_kept_manifest() {
        let dir = std::env::temp_dir().join(format!("flux-sites-{}", crate::model::new_id()));
        let dir = dir.join("1.0");
        std::fs::create_dir_all(&dir).unwrap();
        let mine = br#"{"name":"x","permissions":["storage"]}"#;
        std::fs::write(dir.join("manifest.json"), mine).unwrap();
        for f in [WHOLE, "1.0.whole.json", "flux-manifest.json", ".tmp"] {
            std::fs::write(dir.join(f), br#"{"permissions":["<all_urls>"]}"#).unwrap();
        }
        let mut e: Ext = serde_json::from_value(
            json!({"id": "x", "name": "x", "version": "1.0", "mv": 3, "source": "store",
            "dir": dir, "enabled": true, "compat": "full", "reasons": []}),
        )
        .unwrap();
        for chosen in [vec![], sites(&["a.com"]), vec![]] {
            e.sites = chosen;
            apply(&e).unwrap();
            let now = std::fs::read_to_string(dir.join("manifest.json")).unwrap();
            assert!(!now.contains("all_urls"), "{now}");
        }
        assert_eq!(std::fs::read(dir.join("manifest.json")).unwrap(), mine);
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }

    #[test]
    fn who_else_may_talk_to_it_is_narrowed_too() {
        let m = json!({"manifest_version": 3,
            "externally_connectable": {"matches": ["https://other.com/*"]},
            "web_accessible_resources": [
                {"resources": ["a"], "matches": ["<all_urls>"]},
                {"resources": ["b"], "matches": ["https://other.com/*"]},
                {"resources": ["c"], "extension_ids": ["*"]}]});
        let n = narrowed(m, &sites(&["a.com"]));
        assert_eq!(n["externally_connectable"], json!({"matches": []}));
        assert_eq!(
            n["web_accessible_resources"],
            json!([{"resources": ["a"], "matches": ["*://*.a.com/*"]}, {"resources": ["c"], "extension_ids": ["*"]}])
        );
        let old = narrowed(
            json!({"web_accessible_resources": ["a.js"]}),
            &sites(&["a.com"]),
        );
        assert_eq!(old, json!({"web_accessible_resources": ["a.js"]}));
    }

    #[test]
    fn whatever_a_manifest_holds_is_survived() {
        let s = sites(&["a.com"]);
        for odd in [
            json!([1, "a", [], null]),
            json!("a"),
            json!(1),
            json!({"ids": ["a"]}),
        ] {
            for k in [
                "permissions",
                "host_permissions",
                "web_accessible_resources",
            ] {
                narrowed(json!({ k: odd }), &s);
            }
            let m = json!({ "externally_connectable": odd });
            assert_eq!(narrowed(m.clone(), &s), m, "nothing is added");
            let n = narrowed(json!({ "content_scripts": odd }), &s);
            let none = |a: &Vec<Value>| a.is_empty();
            assert!(n["content_scripts"].as_array().is_none_or(none));
        }
    }

    #[test]
    fn an_address_that_works_once_is_known() {
        for (u, yes) in [
            ("https://a.com/cb?code=1&state=2", true),
            ("https://a.com/#access_token=1", true),
            ("https://a.com/?SAMLResponse=1", true),
            ("https://a.com/?q=code", false),
            ("https://a.com/code", false),
        ] {
            assert_eq!(once(u), yes, "{u}");
        }
    }

    #[test]
    fn meant_for_its_websites_and_its_own_pages() {
        let mut e: Ext = serde_json::from_value(
            json!({"id": "abc", "name": "x", "version": "1", "mv": 3, "source": "store",
            "dir": "", "enabled": true, "compat": "full", "reasons": []}),
        )
        .unwrap();
        assert!(e.meant_for("https://a.com") && e.runs_in("main", None));
        e.sites = sites(&["github.com"]);
        for (u, yes) in [
            ("https://github.com/x", true),
            ("http://gist.github.com", true),
            ("https://notgithub.com", false),
            ("https://github.com.evil.org", false),
            ("about:blank", false),
            ("chrome-extension://abc/options.html", true),
            ("chrome-extension://other/x.html", false),
        ] {
            assert_eq!(e.meant_for(u), yes, "{u}");
        }
        // It runs only where such a page is open.
        assert!(!e.runs_in("main", None));
        e.here.insert("main".into(), std::time::Instant::now());
        assert!(e.runs_in("main", None) && !e.runs_in("work", None));
        // "When I click it" still counts in an isolated session.
        let s: crate::model::Session =
            serde_json::from_value(json!({"id": "i", "name": "", "profile": "",
            "color": null, "temporary": false, "created_at": 0, "last_used_at": 0}))
            .unwrap();
        e.here.insert("i".into(), std::time::Instant::now());
        assert!(e.runs_in("i", Some(&s)), "its website calls for it");
        e.isolated = crate::ext::need::Isolated::Click;
        assert!(e.waits_in(Some(&s)) && !e.runs_in("i", Some(&s)));
        e.on_sessions.push("i".into());
        assert!(e.runs_in("i", Some(&s)));
        e.here.remove("i");
        assert!(!e.runs_in("i", Some(&s)), "clicked, but none is open");
        e.off_sessions.push("main".into());
        assert!(!e.runs_in("main", None), "off in this profile stays off");
        let mut new = e.clone();
        (new.sites, new.here) = Default::default();
        new.keep_choices(&e);
        assert_eq!((new.sites.len(), new.here.len()), (1, 1));
    }
}
