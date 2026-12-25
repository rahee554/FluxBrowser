//! Keyboard names and combinations, with Playwright's spelling (`Control+Shift+K`, `F5`, `ArrowDown`).
use super::Page;
use serde_json::json;

pub struct Key {
    pub key: String,
    pub code: String,
    pub vk: i32,
    pub text: Option<String>,
}

/// CDP modifier bits.
pub fn modifier(name: &str) -> Option<i32> {
    Some(match name.to_ascii_lowercase().as_str() {
        "alt" => 1,
        "control" | "ctrl" | "controlormeta" => 2,
        "meta" | "win" => 4,
        "shift" => 8,
        _ => return None,
    })
}

/// Unshifted and shifted character of the US-layout punctuation keys, with code and virtual key.
const PUNCT: [(char, char, &str, i32); 11] = [
    ('-', '_', "Minus", 189),
    ('=', '+', "Equal", 187),
    ('[', '{', "BracketLeft", 219),
    (']', '}', "BracketRight", 221),
    ('\\', '|', "Backslash", 220),
    (';', ':', "Semicolon", 186),
    ('\'', '"', "Quote", 222),
    ('`', '~', "Backquote", 192),
    (',', '<', "Comma", 188),
    ('.', '>', "Period", 190),
    ('/', '?', "Slash", 191),
];
const DIGIT_SHIFT: &str = ")!@#$%^&*(";

pub fn key_def(k: &str) -> Option<Key> {
    let make = |key: &str, code: String, vk: i32, text: Option<&str>| {
        Some(Key {
            key: key.into(),
            code,
            vk,
            text: text.map(String::from),
        })
    };
    let vk = match k {
        "Enter" => return make("Enter", "Enter".into(), 13, Some("\r")),
        " " | "Space" => return make(" ", "Space".into(), 32, Some(" ")),
        "Tab" => 9,
        "Escape" | "Esc" => return make("Escape", "Escape".into(), 27, None),
        "Backspace" => 8,
        "Delete" => 46,
        "Insert" => 45,
        "ArrowLeft" => 37,
        "ArrowUp" => 38,
        "ArrowRight" => 39,
        "ArrowDown" => 40,
        "Home" => 36,
        "End" => 35,
        "PageUp" => 33,
        "PageDown" => 34,
        "Alt" => return make("Alt", "AltLeft".into(), 18, None),
        "Control" => return make("Control", "ControlLeft".into(), 17, None),
        "Meta" => return make("Meta", "MetaLeft".into(), 91, None),
        "Shift" => return make("Shift", "ShiftLeft".into(), 16, None),
        _ => 0,
    };
    if vk != 0 {
        return make(k, k.into(), vk, None);
    }
    if let Some(n) = k.strip_prefix('F').and_then(|n| n.parse::<i32>().ok()) {
        return (1..=24)
            .contains(&n)
            .then(|| make(k, k.into(), 111 + n, None))
            .flatten();
    }
    let mut it = k.chars();
    let (Some(c), None) = (it.next(), it.next()) else {
        return None;
    };
    if c.is_ascii_alphabetic() {
        let up = c.to_ascii_uppercase();
        return make(k, format!("Key{up}"), up as i32, Some(k));
    }
    if let Some(n) = c
        .to_digit(10)
        .or_else(|| DIGIT_SHIFT.find(c).map(|i| i as u32))
    {
        return make(k, format!("Digit{n}"), 48 + n as i32, Some(k));
    }
    let p = PUNCT.iter().find(|p| p.0 == c || p.1 == c)?;
    make(k, p.2.into(), p.3, Some(k))
}

/// `Control+Shift+K` -> (modifier bits, key). A lone or trailing `+` is the plus key.
pub fn parse_combo(s: &str) -> Result<(i32, Key), String> {
    let bad = || {
        format!("unknown key '{s}' (use Enter, Tab, Escape, ArrowDown, F5, a, A, ?, or a combination such as Control+Shift+K)")
    };
    let (mods, last) = match s.strip_suffix('+') {
        Some(rest) => (rest.strip_suffix('+').unwrap_or(rest), "+"),
        None => s.rsplit_once('+').unwrap_or(("", s)),
    };
    let mut bits = 0;
    for m in mods.split('+').filter(|m| !m.is_empty()) {
        bits |= modifier(m).ok_or_else(bad)?;
    }
    let mut key = key_def(last).ok_or_else(bad)?;
    // With Shift the character changes: Shift+a types "A".
    if bits & 8 != 0 && key.key.len() == 1 && key.key.chars().all(|c| c.is_ascii_lowercase()) {
        key.key = key.key.to_ascii_uppercase();
        key.text = Some(key.key.clone());
    }
    if bits & !8 != 0 {
        key.text = None; // a shortcut, not typing
    }
    Ok((bits, key))
}

/// Press and release a key or a combination.
pub fn press(p: Page, combo: &str) -> Result<(), String> {
    let (bits, k) = parse_combo(combo)?;
    let mut down = json!({"type": if k.text.is_some() {"keyDown"} else {"rawKeyDown"},
        "modifiers": bits, "key": k.key, "code": k.code, "windowsVirtualKeyCode": k.vk});
    if let Some(t) = &k.text {
        down["text"] = json!(t);
    }
    if bits == 2 && k.code == "KeyA" {
        down["commands"] = json!(["selectAll"]);
    }
    (p.call)("", "Input.dispatchKeyEvent", down)?;
    (p.call)(
        "",
        "Input.dispatchKeyEvent",
        json!({"type": "keyUp", "modifiers": bits, "key": k.key, "code": k.code, "windowsVirtualKeyCode": k.vk}),
    )
    .map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_and_combinations() {
        let k = |s: &str| parse_combo(s).map(|(b, k)| (b, k.key, k.code, k.vk, k.text));
        let t = |s: &str| Some(s.to_string());
        assert_eq!(
            k("Enter").unwrap(),
            (0, "Enter".into(), "Enter".into(), 13, t("\r"))
        );
        assert_eq!(k("a").unwrap(), (0, "a".into(), "KeyA".into(), 65, t("a")));
        assert_eq!(
            k("Shift+a").unwrap(),
            (8, "A".into(), "KeyA".into(), 65, t("A"))
        );
        assert_eq!(
            k("Control+Shift+K").unwrap(),
            (10, "K".into(), "KeyK".into(), 75, None)
        );
        assert_eq!(k("F5").unwrap().3, 116);
        assert_eq!(
            k("?").unwrap(),
            (0, "?".into(), "Slash".into(), 191, t("?"))
        );
        assert_eq!(k("%").unwrap().2, "Digit5");
        for plus in ["+", "Control++"] {
            assert_eq!(k(plus).unwrap().2, "Equal", "{plus}");
        }
        assert_eq!(k("Control").unwrap().3, 17);
        for bad in ["", "Foo", "F99", "Hyper+a", "é"] {
            assert!(k(bad).is_err(), "{bad}");
        }
    }
}
