---
name: webview2-development
description: Working with Wry 0.57 / Tao 0.37 and Microsoft WebView2 in Flux - profiles, process lifecycle, crashes, downloads, extensions, bounds and overlays, CDP. Use when touching platform.rs, webviews.rs, procs.rs or anything that calls WebView2 COM APIs.
---

# WebView2 development

**Purpose.** Avoid the WebView2 pitfalls this project has already hit.

**When to use.** Changes in `platform.rs`, `webviews.rs`, `procs.rs`, `ext/wv.rs`, `app/cdp.rs`, overlay or
snapshot code, browser arguments.

**Required context.** One shared WebView2 environment; each session is a named profile. The chrome UI is its
own WebView (`flux://ui/`) and shares the browser process with pages.

**Known lessons (do not relearn).**
- A browser-process crash kills the chrome view too: `ProcessFailed kind=0` (BROWSER_PROCESS_EXITED). Log kind,
  reason and exit code (`platform.rs` `hook_chrome`). 0xC0000005 = access violation in WebView2, not our Rust.
- Chrome **themes** pushed via `AddBrowserExtension` crash the browser process. Themes are rejected
  (`ext/manifest.rs`) and filtered at sync (`app/extcmd.rs` `ext_sync_profile`).
- `set_bounds` repaints even when unchanged → flicker. Only call it when the layout changed (`Entry.at`).
- Overlays (menus, dialogs) hide the native page view and show a PNG snapshot; release overlays with a short
  delay so chained overlays do not show/re-capture the page.
- Web Store "Add to Chrome" starts a `.crx` download named `<ID>_<ver>.crx` (uppercase); cancel it in
  `DownloadStarting` and install through `ext::download_crx`.
- Handle `DownloadStarting` ourselves (path, `Handled`), or WebView2's flyout shows "Download Interrupted".

**Workflow.** Read the handler chain end to end (platform hook → `Ev` → `app.rs` handler) before changing it.
Keep COM callbacks short; send an `Ev` and do work on the event loop.

**Constraints.** Page WebViews never get IPC or injected bridges. Do not add browser arguments without a
measurement and a security note.

**Verification.** Unit tests for pure helpers; live check with `scripts\dev.ps1` and
`%LOCALAPPDATA%\FluxBrowser\logs\flux.log`; e2e when sessions/profiles change.

**Related.** docs/EXTENSIONS.md · docs/PERFORMANCE.md · docs/AI_ENVIRONMENT_AUDIT.md §5.3
