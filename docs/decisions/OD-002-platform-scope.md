# OD-002 Platform scope: Windows only, or macOS and Linux too

Status: PROPOSED · Date: 2026-12-05 · Blocks: architecture seam work

## Problem
The brief asks to evaluate WKWebView and WebKitGTK and a platform-independent core. CLAUDE.md stack is
Windows 10/11 x64 + WebView2 only.

## Facts (docs/research/ENGINE_EXTENSIONS_AUTOMATION.md §3; docs/audit/ARCHITECTURE_REVIEW.md)
- macOS/Linux engines give per-session storage isolation, but no Chrome extensions, no CDP, and little network
  inspection. Developer Mode, extensions and automation would be Windows-only or need a different design.
- CEF would restore parity but adds a ~100+ MB bundled engine, months of work, and makes Flux responsible
  for Chromium security patching - against the "lightweight" goal.
- `browser.rs`/`model.rs` are largely WebView-free already; the WebView2 surface is concentrated in
  `webviews.rs`, `platform.rs`, `ext/wv.rs`, `shield/webview.rs`, `app/cdp.rs`.

## Options
A. Windows only for v1 (recommended). B. Windows + macOS with reduced feature set. C. Move to CEF everywhere.

## Recommendation
A. Keep new code WebView-free in `browser.rs`/`model.rs` (cheap discipline, no abstraction layer now). Revisit
after v1 with a measured spike.

## Owner decision
(blank)
