# Flux POC findings

Versions: wry 0.57.1, tao 0.37.2 (pinned), rustc 1.99.1, WebView2 runtime 156.

## APIs (verified in wry-0.57.1 source)
- `WebViewBuilderExtWindows::with_profile_name<S: Into<String>>(self, name: S) -> Self` (lib.rs:1873). Same name in same env = shared cookies/storage; different = isolated.
- `WebViewBuilderExtWindows::with_environment(self, environment: ICoreWebView2Environment) -> Self` (lib.rs:1860). Needs the `webview2-com` types; NOT used.
- `WebContext::new(data_directory: Option<PathBuf>) -> WebContext` + `WebViewBuilder::new_with_web_context(&'a mut WebContext)`. Used: one shared user data dir for all views. wry creates an environment per webview (webview2/mod.rs:139) but identical data dir + args means WebView2 reuses one browser process and profiles live under that dir. Use `with_environment` only if a single explicit env object is needed (e.g. `with_new_window_req_handler`, which requires matching envs).
- `WebViewBuilder::with_document_title_changed_handler(Fn(String))`, `build_as_child(&window)`, `WebView::{set_bounds(Rect), set_visible(bool), load_url, evaluate_script}`.

## Works
- Chrome strip (80 logical px) + N page child webviews; isolated/shared tabs by profile name; tab switch = set_visible + set_bounds; resize updates bounds; title changes reach the tab list; address bar (adds https://); back/fwd/reload via JS.
- IPC only on chrome view; parsed as `#[serde(tag="t", deny_unknown_fields)] enum Ipc`, anything else rejected (logged).
- Built, launched 6s, process alive, empty stderr. Visual/interactive behavior (profile isolation) not verified by hand.

## Limitations
- Handler for title uses an EventLoopProxy because closures run on the UI thread but must hand state back to the loop.
- DPI: bounds sent as `dpi::Logical*` computed from `inner_size().to_logical(scale_factor())`; wry converts using the HWND DPI. Per-monitor DPI moves not tested.
- Focus: clicking a page view gives it keyboard focus; the chrome input does not regain focus automatically (need `webview.focus()` calls).
- Z-order: child HWNDs are siblings; non-active views are hidden, not destroyed. Overlays (menus, dropdowns) over page content are impossible from the chrome view since it only covers the top strip; needs a separate overlay webview or a taller chrome view.
- Shortcuts (Ctrl+T/L/W) are swallowed by the focused page view; need `with_initialization_script` on pages (forwarding via IPC would violate "no page IPC") or WebView2 AcceleratorKeyPressed via webview2-com.
- Back/forward via `history.*` JS; no can-go-back state. Tab closing not implemented. Page webviews aren't dropped until exit.
