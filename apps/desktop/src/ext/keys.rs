//! Keyboard shortcuts that extensions suggest (`commands` in the manifest). WebView2 has no such thing for us, so Flux
//! listens for them itself and tells the extension. Flux's own shortcuts come first, see `platform::hook_keys`.
use std::sync::Mutex;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Key {
    pub vk: u32,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

/// Key, extension and command, for every extension that is on.
static KEYS: Mutex<Vec<(Key, String, String)>> = Mutex::new(Vec::new());

/// "Ctrl+Shift+Y", as in a manifest. As in Chrome it needs Ctrl or Alt, and not both.
pub fn parse(s: &str) -> Option<Key> {
    let mut k = Key {
        vk: 0,
        ctrl: false,
        shift: false,
        alt: false,
    };
    for part in s.split('+').map(str::trim) {
        match part {
            "Ctrl" => k.ctrl = true,
            "Alt" => k.alt = true,
            "Shift" => k.shift = true,
            _ if k.vk != 0 => return None,
            "Comma" => k.vk = 0xBC,
            "Period" => k.vk = 0xBE,
            "Home" => k.vk = 0x24,
            "End" => k.vk = 0x23,
            "PageUp" => k.vk = 0x21,
            "PageDown" => k.vk = 0x22,
            "Space" => k.vk = 0x20,
            "Insert" => k.vk = 0x2D,
            "Delete" => k.vk = 0x2E,
            "Left" => k.vk = 0x25,
            "Up" => k.vk = 0x26,
            "Right" => k.vk = 0x27,
            "Down" => k.vk = 0x28,
            _ => match part.as_bytes() {
                [c] if c.is_ascii_uppercase() || c.is_ascii_digit() => k.vk = u32::from(*c),
                _ => return None,
            },
        }
    }
    // Nobody takes the keys for editing text away, not from a password field either: Ctrl+A, C, V, X, Y, Z, Insert, Delete,
    // Home, End and the arrows, with Shift too.
    let edits =
        k.ctrl && matches!(k.vk, 0x41 | 0x43 | 0x56 | 0x58..=0x5A | 0x23..=0x28 | 0x2D | 0x2E);
    (k.vk != 0 && k.ctrl != k.alt && !edits).then_some(k)
}

/// The shortcuts of `list`, the extensions that run in the tab in front. Any other key is left to the page.
pub fn set<'a>(list: impl Iterator<Item = &'a super::Ext>) {
    let all = list.flat_map(of).collect();
    *KEYS.lock().unwrap_or_else(|e| e.into_inner()) = all;
}

/// Where two want the same key, the first has it. Without our wrapper only its button can be reached, and only if a press
/// of it does something: no key is taken for nothing.
fn of(e: &super::Ext) -> Vec<(Key, String, String)> {
    let heard = |name: &str| match name.starts_with("_execute_") {
        true => e.popup.is_some() || e.click,
        false => !e.page_key.is_empty(),
    };
    let all = e.commands.iter().filter(|(name, _)| heard(name));
    all.filter_map(|(name, key)| Some((parse(key)?, e.id.clone(), name.clone())))
        .collect()
}

/// Extension and command of a key.
pub fn find(key: Key) -> Option<(String, String)> {
    let all = KEYS.lock().unwrap_or_else(|e| e.into_inner());
    let hit = all.iter().find(|(k, ..)| *k == key)?;
    Some((hit.1.clone(), hit.2.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_of_a_manifest() {
        let k = |vk, ctrl, shift, alt| {
            Some(Key {
                vk,
                ctrl,
                shift,
                alt,
            })
        };
        assert_eq!(parse("Ctrl+E"), k(0x45, true, false, false));
        assert_eq!(parse("Alt+Shift+1"), k(0x31, false, true, true));
        assert_eq!(parse("Ctrl + Comma"), k(0xBC, true, false, false));
        for bad in [
            "",
            "E",
            "Shift+E",
            "Ctrl",
            "Ctrl+Alt+E",
            "Ctrl+E+F",
            "Command+E",
            "MediaStop",
            "Ctrl+V",
            "Ctrl+Shift+Z",
            "Ctrl+Insert",
            "Ctrl+Shift+Left",
        ] {
            assert_eq!(parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn only_what_can_be_told_has_a_key() {
        let ext = |key: &str, popup: Option<&str>| -> super::super::Ext {
            serde_json::from_value(serde_json::json!({"id":"a","name":"A","version":"1","mv":3,"source":"file","dir":"",
                "icon":null,"popup":popup,"options":null,"enabled":true,"compat":"full","reasons":[],"page_key":key,
                "commands":[["_execute_action","Alt+P"],["go","Ctrl+E"],["paste","Ctrl+V"]]}))
            .unwrap()
        };
        let names = |e| of(&e).into_iter().map(|k| k.2).collect::<Vec<_>>();
        assert_eq!(names(ext("k", Some("p.html"))), ["_execute_action", "go"]);
        assert_eq!(names(ext("", Some("p.html"))), ["_execute_action"]);
        assert!(names(ext("", None)).is_empty(), "its button does nothing");
    }
}
