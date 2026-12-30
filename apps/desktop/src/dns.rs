//! The DNS server pages use. WebView2 has no API or argument for it, but its browser process reads Chromium's own
//! "secure DNS" choice from the `Local State` file at start. So the setting is written there before the first view
//! exists, and a change applies after a restart. As in Chrome, a chosen server has no fall-back: a name it cannot
//! look up is an error, never a question to another server.
use serde_json::{json, Value};
use std::path::Path;
use std::sync::atomic::AtomicBool;

const KEY: &str = "dns_over_https";

/// A DNS-over-HTTPS address: https, a host, no sign-in, and nothing Chromium would read as a second server.
pub fn valid_server(s: &str) -> bool {
    let Some(rest) = s.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split(['/', '?', '{']).next().unwrap_or("");
    s.len() <= 300
        && host.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '[')
        && !rest.contains('@')
        && rest
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-._~:/?={}[]&%".contains(c))
}

/// What `Local State` should say, or `None` when it already does.
fn edited(now: Option<Value>, server: Option<&str>) -> Option<Value> {
    let mut v = now.unwrap_or_else(|| json!({}));
    let o = v.as_object_mut()?;
    match server {
        Some(s) => {
            let want = json!({"mode": "secure", "templates": s});
            if o.get(KEY) == Some(&want) {
                return None;
            }
            o.insert(KEY.into(), want);
        }
        None => {
            o.remove(KEY)?;
        }
    }
    Some(v)
}

/// Call before any view of this folder exists. `data_dir` is the WebView2 user data folder. False = the file could
/// not be brought in line.
pub fn apply(data_dir: &Path, server: Option<&str>) -> bool {
    let dir = data_dir.join("EBWebView");
    let file = dir.join("Local State");
    let text = match std::fs::read_to_string(&file) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        // It also holds the key of the cookies: a file that cannot be read now must not be replaced.
        Err(e) => return failed(&e),
    };
    // The usual case: nothing chosen, nothing to take back.
    if server.is_none() && !text.contains(KEY) {
        return true;
    }
    let now = match serde_json::from_str(&text) {
        Ok(v) => Some(v),
        Err(_) if text.is_empty() => None,
        // Not ours to repair: WebView2 makes a new one, and the next start sets it.
        Err(e) => return failed(&e),
    };
    let Some(v) = edited(now, server) else {
        return true;
    };
    let tmp = dir.join("Local State.flux");
    let done = std::fs::create_dir_all(&dir)
        .and_then(|()| std::fs::write(&tmp, v.to_string()))
        .and_then(|()| std::fs::rename(&tmp, &file));
    match done {
        Ok(()) => {
            tracing::info!(
                "DNS server setting applied (own server: {})",
                server.is_some()
            );
            true
        }
        Err(e) => failed(&e),
    }
}

/// The chosen server is not in use in this run; the user is told once the window is there.
pub static NOT_APPLIED: AtomicBool = AtomicBool::new(false);

fn failed(e: &dyn std::fmt::Display) -> bool {
    tracing::warn!("DNS setting not applied: {e}");
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_https_servers() {
        for ok in [
            "https://cloudflare-dns.com/dns-query",
            "https://dns.google/dns-query{?dns}",
            "https://[2606:4700::1111]:443/dns-query",
        ] {
            assert!(valid_server(ok), "{ok}");
        }
        for bad in [
            "",
            "1.1.1.1",
            "http://dns.google/dns-query",
            "https://",
            "https:///x",
            "https://u:p@dns.google/x",
            "https://a.com/x https://b.com/x",
            "https://a.com/\"x",
        ] {
            assert!(!valid_server(bad), "{bad}");
        }
    }

    #[test]
    fn the_rest_of_local_state_is_kept() {
        let s = "https://dns.google/dns-query";
        let v = edited(Some(json!({"os_crypt": {"k": 1}})), Some(s)).unwrap();
        assert_eq!(v["os_crypt"]["k"], 1);
        assert_eq!(v[KEY], json!({"mode": "secure", "templates": s}));
        assert!(edited(Some(v.clone()), Some(s)).is_none());
        assert_eq!(
            edited(Some(v), None).unwrap(),
            json!({"os_crypt": {"k": 1}})
        );
        assert!(edited(Some(json!({})), None).is_none());
    }

    #[test]
    fn written_and_taken_back() {
        let d = std::env::temp_dir().join(format!("flux-dns-{}", std::process::id()));
        let f = d.join("EBWebView").join("Local State");
        apply(&d, Some("https://dns.google/dns-query"));
        assert!(std::fs::read_to_string(&f).unwrap().contains("dns.google"));
        apply(&d, None);
        assert!(!std::fs::read_to_string(&f).unwrap().contains(KEY));
        std::fs::write(&f, "{broken").unwrap();
        apply(&d, Some("https://dns.google/dns-query"));
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "{broken");
        // Not readable as text: left alone too.
        std::fs::write(&f, [0xff, 0xfe, 0x00]).unwrap();
        apply(&d, Some("https://dns.google/dns-query"));
        assert_eq!(std::fs::read(&f).unwrap(), [0xff, 0xfe, 0x00]);
        let _ = std::fs::remove_dir_all(&d);
    }
}
