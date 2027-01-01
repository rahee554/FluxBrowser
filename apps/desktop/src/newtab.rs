//! The built-in start page for a new, empty tab. Static HTML with no script and no IPC, so a page view
//! that shows it gets no bridge (CLAUDE.md: only the chrome WebView talks to Rust). Colours mirror the
//! chrome tokens in `ui/src/app.css`. `theme` is the Settings value: "light", "dark", or "system" (follow
//! the OS through `prefers-color-scheme` / `color-scheme`, so the page changes with the system live).

const CSS: &str = r#"
:root { color-scheme: light dark;
  --bg: light-dark(#eef0f5, #121316); --bg2: light-dark(#e4e7ef, #181a20);
  --text: light-dark(#1b1c20, #eceef2); --muted: light-dark(#5d5f68, #a3a5ad); --faint: light-dark(#7a7d87, #7c7f89);
  --border: light-dark(#d9dce5, #2c2e35); --surface: light-dark(#ffffff, #1d1f25); --surface-2: light-dark(#f5f6fa, #23252c);
  --accent: light-dark(#3b6fe0, #7aa2ff); --accent-soft: light-dark(#3b6fe014, #7aa2ff1f);
  --shadow: 0 1px 2px light-dark(#0f101a14, #00000066), 0 8px 24px light-dark(#0f101a12, #00000059); }
:root[data-theme="light"] { color-scheme: light; }
:root[data-theme="dark"] { color-scheme: dark; }
* { box-sizing: border-box; }
html, body { height: 100%; margin: 0; }
body { background: radial-gradient(1200px 600px at 50% -10%, var(--accent-soft), transparent 60%), var(--bg);
  color: var(--text); font: 14px/1.5 "Segoe UI Variable Text", "Segoe UI", system-ui, sans-serif;
  display: grid; place-items: center; -webkit-font-smoothing: antialiased; }
main { width: min(640px, calc(100vw - 48px)); display: grid; justify-items: center; gap: 28px; padding-bottom: 6vh; }
.brand { display: grid; justify-items: center; gap: 10px; }
.mark { width: 56px; height: 56px; border-radius: 16px; display: grid; place-items: center;
  background: linear-gradient(145deg, var(--accent), color-mix(in srgb, var(--accent) 55%, #000)); color: #fff;
  box-shadow: 0 10px 30px var(--accent-soft); }
h1 { font-size: 30px; font-weight: 650; margin: 0; letter-spacing: -0.02em; }
.lead { margin: 0; color: var(--muted); font-size: 14.5px; }
.pill { width: 100%; display: flex; align-items: center; gap: 12px; height: 52px; padding: 0 18px;
  border-radius: 26px; background: var(--surface); border: 1px solid var(--border); box-shadow: var(--shadow);
  color: var(--faint); font-size: 15px; }
.pill svg { color: var(--muted); flex: none; }
.pill kbd { margin-left: auto; }
.grid { width: 100%; display: grid; grid-template-columns: repeat(3, 1fr); gap: 12px; }
.card { display: grid; gap: 10px; padding: 16px; border-radius: 14px; background: var(--surface);
  border: 1px solid var(--border); box-shadow: var(--shadow); }
.ico { width: 32px; height: 32px; border-radius: 9px; display: grid; place-items: center; background: var(--accent-soft); color: var(--accent); }
.card b { font-weight: 600; font-size: 13.5px; }
.card span { color: var(--muted); font-size: 12.5px; }
.card kbd { justify-self: start; margin-top: 2px; }
kbd { font: 11.5px/1 Consolas, "Cascadia Mono", monospace; color: var(--text); padding: 4px 7px; border-radius: 6px;
  background: var(--surface-2); border: 1px solid var(--border); }
footer { color: var(--faint); font-size: 12px; }
@media (max-width: 560px) { .grid { grid-template-columns: 1fr; } }
@media (prefers-reduced-motion: no-preference) { main { animation: rise 320ms cubic-bezier(0.16, 1, 0.3, 1); }
  @keyframes rise { from { opacity: 0; transform: translateY(6px); } } }
"#;

/// Its title, by which the wrapper of an extension knows it (ext/base.rs).
pub const TITLE: &str = "New tab";

/// Marker in the start page HTML (`<meta name="flux-start">`).
const MARKER: &str = "flux-start";

/// True only when a `data:` navigation carries exactly one of our start pages. WebView2 reports
/// `with_html` content as `data:text/html;charset=utf-8;base64,...`; the decoded body must equal
/// `page(theme)` for a known theme, so no other `data:` document gets through.
pub fn is_start_page(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("data:text/html") else {
        return false;
    };
    let Some((params, payload)) = rest.split_once(',') else {
        return false;
    };
    if !params.ends_with(";base64") {
        return false;
    }
    let Ok(bytes) = base64::Engine::decode(&base64::engine::general_purpose::STANDARD, payload)
    else {
        return false;
    };
    let Ok(body) = String::from_utf8(bytes) else {
        return false;
    };
    ["system", "light", "dark"].iter().any(|t| page(t) == body)
}

/// Start page HTML for a tab whose URL is `about:blank`.
pub fn page(theme: &str) -> String {
    let attr = match theme {
        "light" => " data-theme=\"light\"",
        "dark" => " data-theme=\"dark\"",
        _ => "",
    };
    format!(
        "<!DOCTYPE html><html lang=\"en\"{attr}><head><meta charset=\"utf-8\"><meta name=\"{MARKER}\" content=\"1\">\
<meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><title>{TITLE}</title>\
<style>{CSS}</style></head><body><main>\
<div class=\"brand\"><div class=\"mark\"><svg width=\"26\" height=\"26\" viewBox=\"0 0 24 24\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"2.2\" stroke-linecap=\"round\"><circle cx=\"12\" cy=\"12\" r=\"3\"/><circle cx=\"12\" cy=\"12\" r=\"9\" opacity=\".45\"/></svg></div>\
<h1>Flux Browser</h1><p class=\"lead\">Type an address or search in the address bar above.</p></div>\
<div class=\"pill\"><svg width=\"18\" height=\"18\" viewBox=\"0 0 24 24\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"2\" stroke-linecap=\"round\"><circle cx=\"11\" cy=\"11\" r=\"7\"/><path d=\"M21 21l-4.3-4.3\"/></svg>\
<span>Search or enter an address</span><kbd>Ctrl+L</kbd></div>\
<section class=\"grid\">\
<div class=\"card\"><div class=\"ico\"><svg width=\"16\" height=\"16\" viewBox=\"0 0 24 24\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"2\" stroke-linecap=\"round\"><path d=\"M12 5v14M5 12h14\"/></svg></div><b>New tab</b><span>Open another page</span><kbd>Ctrl+T</kbd></div>\
<div class=\"card\"><div class=\"ico\"><svg width=\"16\" height=\"16\" viewBox=\"0 0 24 24\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"2\" stroke-linecap=\"round\"><circle cx=\"11\" cy=\"11\" r=\"7\"/><path d=\"M21 21l-4.3-4.3\"/></svg></div><b>Search tabs</b><span>Find an open tab fast</span><kbd>Ctrl+Shift+A</kbd></div>\
<div class=\"card\"><div class=\"ico\"><svg width=\"16\" height=\"16\" viewBox=\"0 0 24 24\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"2\" stroke-linecap=\"round\"><circle cx=\"12\" cy=\"12\" r=\"3\"/><path d=\"M12 2v3M12 19v3M2 12h3M19 12h3\"/></svg></div><b>Settings</b><span>Tabs, search, privacy</span><kbd>Ctrl+,</kbd></div>\
</section>\
<footer>Flux Browser</footer>\
</main></body></html>"
    )
}

#[cfg(test)]
mod tests {
    use super::page;

    #[test]
    fn start_page_has_no_script_or_remote_resources() {
        for theme in ["system", "light", "dark"] {
            let html = page(theme);
            assert!(
                !html.to_ascii_lowercase().contains("<script"),
                "no script allowed"
            );
            assert!(
                !html.contains("http://") && !html.contains("https://"),
                "no remote resources"
            );
            assert!(html.contains("color-scheme"));
        }
    }

    #[test]
    fn only_our_start_page_is_allowed_as_data_url() {
        let html = page("system");
        use base64::Engine;
        let b64 = |s: &str| base64::engine::general_purpose::STANDARD.encode(s);
        // exactly what WebView2 reports for with_html content
        assert!(super::is_start_page(&format!(
            "data:text/html;charset=utf-8;base64,{}",
            b64(&html)
        )));
        assert!(super::is_start_page(&format!(
            "data:text/html;charset=utf-8;base64,{}",
            b64(&page("dark"))
        )));
        // any other data: document is refused, even if it mentions the marker
        let evil = format!(
            "<!DOCTYPE html><meta name=\"{}\"><script>alert(1)</script>",
            super::MARKER
        );
        assert!(!super::is_start_page(&format!(
            "data:text/html;charset=utf-8;base64,{}",
            b64(&evil)
        )));
        assert!(!super::is_start_page(
            "data:text/html,<script>alert(1)</script>"
        ));
        assert!(!super::is_start_page("https://example.com/"));
    }

    #[test]
    fn explicit_theme_is_set_and_system_follows_os() {
        assert!(page("dark").contains("data-theme=\"dark\""));
        assert!(page("light").contains("data-theme=\"light\""));
        // "system": no attribute on the <html> tag (the stylesheet has data-theme selectors of its own).
        assert!(page("system").contains("<html lang=\"en\"><head>"));
    }
}
