//! Extension manifest reading and the WebView2 compatibility analysis (docs/EXTENSIONS.md).
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Compat {
    Full,
    Partial,
    Limited,
}

#[derive(Debug, Clone, Default)]
pub struct Manifest {
    pub name: String,
    pub version: String,
    pub description: String,
    pub mv: u8,
    pub key: Option<String>,
    pub permissions: Vec<String>,
    pub hosts: Vec<String>,
    pub popup: Option<String>,
    pub options: Option<String>,
    /// Relative icon path (action icon, else the largest manifest icon).
    pub icon: Option<String>,
    pub raw: Value,
    /// What its shortcuts do.
    pub titles: BTreeMap<String, String>,
    /// Our wrapper delivers toolbar clicks to its worker (set after parsing).
    pub click: bool,
    /// That wrapper holds a key of its own, so its panel, groups and shortcuts work (set after parsing).
    pub keyed: bool,
}

fn strs(v: Option<&Value>) -> Vec<String> {
    v.and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default()
}

/// `{"16":"a.png","48":"b.png"}` or `"a.png"`: the largest entry.
fn pick_icon(v: Option<&Value>) -> Option<String> {
    match v? {
        Value::String(s) => Some(s.clone()),
        Value::Object(m) => m
            .iter()
            .filter_map(|(k, v)| Some((k.parse::<u32>().ok()?, v.as_str()?)))
            .max_by_key(|(k, _)| *k)
            .map(|(_, p)| p.to_string()),
        _ => None,
    }
}

/// Relative path inside the extension folder: no drive, no `..`, no leading slash issues.
pub(super) fn safe_rel(p: &str) -> Option<String> {
    let p = p.trim_start_matches('/');
    let ok = !p.is_empty()
        && !p.contains(':')
        && !p.contains('\\')
        && p.split('/').all(|c| !c.is_empty() && c != "..");
    ok.then(|| p.to_string())
}

/// `__MSG_key__` -> text from `_locales/<default_locale>/messages.json` (best effort).
fn localize(s: &str, dir: &Path, locale: Option<&str>) -> String {
    let Some(key) = s.strip_prefix("__MSG_").and_then(|k| k.strip_suffix("__")) else {
        return s.to_string();
    };
    let try_loc = |l: &str| -> Option<String> {
        let j = std::fs::read_to_string(dir.join("_locales").join(l).join("messages.json")).ok()?;
        let v: Value = serde_json::from_str(j.trim_start_matches('\u{feff}')).ok()?;
        let m = v.as_object()?;
        let hit = m.iter().find(|(k, _)| k.eq_ignore_ascii_case(key))?.1;
        Some(hit.get("message")?.as_str()?.to_string())
    };
    locale
        .and_then(try_loc)
        .or_else(|| try_loc("en"))
        .unwrap_or_else(|| s.to_string())
}

/// What each shortcut does, in words.
fn titles(raw: &Value, dir: &Path, locale: Option<&str>) -> BTreeMap<String, String> {
    let all = raw["commands"].as_object().into_iter().flatten();
    let text = |v: &Value| {
        let t = localize(v["description"].as_str()?, dir, locale);
        Some(t.chars().take(120).collect::<String>()).filter(|t| !t.trim().is_empty())
    };
    all.take(50)
        .filter_map(|(name, v)| Some((name.clone(), text(v)?)))
        .collect()
}

pub fn read(dir: &Path) -> Result<Manifest, String> {
    let txt = std::fs::read_to_string(dir.join("manifest.json"))
        .map_err(|_| "manifest.json not found".to_string())?;
    parse(&txt, dir)
}

pub fn parse(txt: &str, dir: &Path) -> Result<Manifest, String> {
    let raw: Value = serde_json::from_str(txt.trim_start_matches('\u{feff}'))
        .map_err(|e| format!("manifest.json is not valid JSON: {e}"))?;
    let s = |k: &str| raw.get(k).and_then(Value::as_str).map(String::from);
    let mv = raw
        .get("manifest_version")
        .and_then(Value::as_u64)
        .filter(|v| (2..=3).contains(v))
        .ok_or("Unsupported manifest_version")? as u8;
    // Themes are not extensions: WebView2 crashes its browser process (0xC0000005) on AddBrowserExtension.
    if raw.get("theme").is_some() {
        return Err("Browser themes are not supported".into());
    }
    let version = s("version").ok_or("manifest has no version")?;
    // The version becomes a folder name: 1-4 numbers with dots between them (Chrome's own format).
    let part = |p: &str| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit());
    if version.len() > 32 || version.split('.').count() > 4 || !version.split('.').all(part) {
        return Err(format!("Unsupported version string: {version}"));
    }
    let loc = s("default_locale");
    let action = raw
        .get("action")
        .or_else(|| raw.get("browser_action"))
        .or_else(|| raw.get("page_action"));
    let rel = |v: Option<String>| v.and_then(|p| safe_rel(&p));
    let popup = rel(action
        .and_then(|a| a.get("default_popup"))
        .and_then(Value::as_str)
        .map(String::from));
    let options = rel(raw
        .get("options_ui")
        .and_then(|o| o.get("page"))
        .or_else(|| raw.get("options_page"))
        .and_then(Value::as_str)
        .map(String::from));
    let icon = rel(pick_icon(action.and_then(|a| a.get("default_icon")))
        .or_else(|| pick_icon(raw.get("icons"))));
    let mut permissions = strs(raw.get("permissions"));
    permissions.extend(
        strs(raw.get("optional_permissions"))
            .into_iter()
            .map(|p| format!("{p} (optional)")),
    );
    let mut hosts = strs(raw.get("host_permissions"));
    let asks_later = strs(raw.get("optional_host_permissions"));
    permissions.extend(asks_later.into_iter().map(|h| format!("{h} (optional)")));
    // MV2 mixes host patterns into "permissions".
    let (h2, p2): (Vec<_>, Vec<_>) = permissions
        .into_iter()
        .partition(|p| !p.ends_with(" (optional)") && (p.contains("://") || p == "<all_urls>"));
    hosts.extend(h2);
    Ok(Manifest {
        titles: titles(&raw, dir, loc.as_deref()),
        name: localize(
            &s("name").ok_or("manifest has no name")?,
            dir,
            loc.as_deref(),
        ),
        description: localize(&s("description").unwrap_or_default(), dir, loc.as_deref()),
        version,
        mv,
        key: s("key"),
        permissions: p2,
        hosts,
        popup,
        options,
        icon,
        raw,
        click: false,
        keyed: false,
    })
}

/// Goes up when `compat` or `commands` would say something else about the same extension.
pub const RULES: u8 = 2;

impl Manifest {
    /// Name and suggested key of each shortcut, or an empty one. Chrome takes as many keys as this.
    pub fn commands(&self) -> Vec<(String, String)> {
        let all = self.raw["commands"].as_object();
        let key = |v: &Value| {
            let k = &v["suggested_key"];
            let k = k["windows"]
                .as_str()
                .or(k["default"].as_str())
                .or(k.as_str());
            k.map(String::from)
        };
        let mut left = 4;
        let mut one = |(name, v): (&String, &Value)| {
            let k = key(v).filter(|_| left > 0).unwrap_or_default();
            left -= usize::from(!k.is_empty());
            (name.clone(), k)
        };
        all.into_iter().flatten().take(50).map(&mut one).collect()
    }

    fn has(&self, p: &str) -> bool {
        self.permissions.iter().any(|x| x == p)
    }
    /// Every site it reaches: host permissions and the pages its content scripts run on.
    pub fn all_hosts(&self) -> Vec<String> {
        let mut v = self.hosts.clone();
        for s in self.raw["content_scripts"].as_array().into_iter().flatten() {
            for h in strs(s.get("matches")) {
                if !v.contains(&h) {
                    v.push(h);
                }
            }
        }
        v
    }
    pub fn native_messaging(&self) -> bool {
        self.has("nativeMessaging")
    }

    /// Worst level wins; every reason is shown to the user.
    pub fn compat(&self) -> (Compat, Vec<String>) {
        let mut level = Compat::Full;
        let mut why = vec![];
        let mut note = |l: Compat, t: &str| {
            level = level.max(l);
            why.push(t.to_string());
        };
        let r = &self.raw;
        let has_key = |k: &str| r.get(k).is_some();
        let button = has_key("action") || has_key("browser_action") || has_key("page_action");
        if self.has("userScripts") {
            note(Compat::Limited, "Userscripts will not run.");
        }
        if (self.has("sidePanel") || has_key("side_panel")) && !self.keyed {
            note(Compat::Limited, "Its side panel will not open.");
        }
        if self.popup.is_none()
            && ![
                "background",
                "content_scripts",
                "devtools_page",
                "declarative_net_request",
            ]
            .iter()
            .any(|k| has_key(k))
        {
            note(
                Compat::Limited,
                "It has nothing that Flux can run, so it may do nothing.",
            );
        }
        if button && self.popup.is_none() && has_key("background") && !self.click {
            note(
                Compat::Partial,
                "Clicking its toolbar button will not start its action.",
            );
        }
        // With access to sites granted up front, the missing click grant does not matter.
        if self.has("activeTab") && self.hosts.is_empty() {
            note(
                Compat::Partial,
                "It cannot read or change the page you are on when you click it.",
            );
        }
        for (used, t) in [
            (
                self.has("tabGroups") && !self.keyed,
                "Tab groups will not work.",
            ),
            (
                has_key("oauth2"),
                "Signing in with your Google account inside the extension will not work.",
            ),
            (
                has_key("chrome_url_overrides"),
                "It will not replace the new tab, history or bookmarks page.",
            ),
            (
                has_key("omnibox"),
                "Typing its keyword in the address bar does nothing.",
            ),
            (
                has_key("commands") && !self.keyed,
                "Its keyboard shortcuts may not work.",
            ),
            (
                self.native_messaging(),
                "Connecting to an app on your computer may not work.",
            ),
            (
                self.has("bookmarks"),
                "It cannot see or change your Flux bookmarks.",
            ),
            (self.has("sessions"), "It cannot see recently closed tabs."),
            (
                self.has("downloads"),
                "Files it saves may not show in Flux's downloads.",
            ),
            (self.has("tabCapture"), "It cannot record the tab."),
        ] {
            if used {
                note(Compat::Partial, t);
            }
        }
        // Worth knowing, but not enough to lower the level.
        if self.has("tabGroups") && self.keyed {
            note(
                Compat::Full,
                "The tab groups it makes are not shown in the tab strip.",
            );
        }
        if button && has_key("background") {
            note(
                Compat::Full,
                "Counts and icon changes on its toolbar button are not shown.",
            );
        }
        if self.has("notifications") {
            note(Compat::Full, "Clicking its notifications may do nothing.");
        }
        if has_key("devtools_page") {
            note(
                Compat::Full,
                "Its developer tools panels need Developer Mode.",
            );
        }
        if why.is_empty() {
            why.push("No known problems.".into());
        }
        (level, why)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(j: &str) -> Manifest {
        parse(j, Path::new("nowhere")).unwrap()
    }

    #[test]
    fn compat_levels() {
        let full = m(
            r#"{"manifest_version":3,"name":"A","version":"1.2","permissions":["storage","scripting"],
            "host_permissions":["<all_urls>"],"content_scripts":[{"matches":["<all_urls>"],"js":["a.js"]}]}"#,
        );
        assert_eq!(full.compat().0, Compat::Full);
        assert_eq!(full.hosts, ["<all_urls>"]);
        // measured as working: no downgrade, no warning
        let works = m(
            r#"{"manifest_version":2,"name":"A","version":"1","background":{"scripts":["b.js"]},
            "permissions":["https://a.com/*","tabs","windows","contextMenus","history","webRequestBlocking","activeTab"]}"#,
        );
        assert_eq!(
            works.compat(),
            (Compat::Full, vec!["No known problems.".to_string()])
        );
        assert_eq!(works.hosts, ["https://a.com/*"]);
        let cs = m(
            r#"{"manifest_version":3,"name":"A","version":"1","host_permissions":["https://a.com/*"],
            "content_scripts":[{"matches":["https://a.com/*","https://b.com/*"],"js":["a.js"]}]}"#,
        );
        assert_eq!(cs.all_hosts(), ["https://a.com/*", "https://b.com/*"]);
    }

    #[test]
    fn compat_real_gaps() {
        let check = |extra: &str, level: Compat, text: &str| {
            let (l, why) = m(&format!(
                r#"{{"manifest_version":3,"name":"A","version":"1","background":{{"service_worker":"b.js"}},{extra}}}"#
            ))
            .compat();
            assert_eq!(l, level, "{extra}");
            assert!(why.iter().any(|w| w.contains(text)), "{extra}: {why:?}");
        };
        check(
            r#""permissions":["userScripts"]"#,
            Compat::Limited,
            "Userscripts",
        );
        check(
            r#""side_panel":{"default_path":"s.html"}"#,
            Compat::Limited,
            "side panel",
        );
        check(r#""action":{}"#, Compat::Partial, "will not start");
        check(
            r#""permissions":["activeTab"]"#,
            Compat::Partial,
            "page you are on",
        );
        check(
            r#""permissions":["tabGroups"]"#,
            Compat::Partial,
            "Tab groups",
        );
        check(r#""oauth2":{}"#, Compat::Partial, "Google account");
        check(
            r#""permissions":["nativeMessaging"]"#,
            Compat::Partial,
            "an app on your computer",
        );
        check(
            r#""action":{"default_popup":"p.html"}"#,
            Compat::Full,
            "toolbar button",
        );
        check(
            r#""permissions":["notifications"]"#,
            Compat::Full,
            "notifications may do nothing",
        );
        check(
            r#""devtools_page":"d.html""#,
            Compat::Full,
            "Developer Mode",
        );
    }

    #[test]
    fn rejects_and_sanitizes() {
        assert!(parse(
            r#"{"manifest_version":1,"name":"a","version":"1"}"#,
            Path::new(".")
        )
        .is_err());
        assert!(parse(
            r#"{"manifest_version":3,"name":"a","version":"../1"}"#,
            Path::new(".")
        )
        .is_err());
        for v in ["", ".", "..", "1..2", "1.", ".1", "1.2.3.4.5", "1a"] {
            let j = format!(r#"{{"manifest_version":3,"name":"a","version":"{v}"}}"#);
            assert!(parse(&j, Path::new(".")).is_err(), "{v:?}");
        }
        let o = m(
            r#"{"manifest_version":3,"name":"a","version":"1.2.3.4","optional_host_permissions":["https://a.com/*"]}"#,
        );
        assert_eq!(o.permissions, ["https://a.com/* (optional)"]);
        assert!(o.hosts.is_empty());
        assert!(parse("nope", Path::new(".")).is_err());
        assert!(parse(
            r#"{"manifest_version":2,"name":"T","version":"1","theme":{"colors":{}}}"#,
            Path::new(".")
        )
        .is_err());
        let x = m(
            r#"{"manifest_version":3,"name":"A","version":"1","action":{"default_popup":"../x.html","default_icon":{"16":"i16.png","48":"i48.png"}}}"#,
        );
        assert_eq!(x.popup, None);
        assert_eq!(x.icon.as_deref(), Some("i48.png"));
        let y = m(
            r#"{"manifest_version":3,"name":"A","version":"1","action":{"default_popup":"/p/pop.html"}}"#,
        );
        assert_eq!(y.popup.as_deref(), Some("p/pop.html"));
    }
}
