# Open-source Rust browsers: what they use, and what Flux should take

Checked 2026-12-05 from the public repositories (GitHub API, READMEs, manifests). Benchmarks quoted from READMEs are the authors' own numbers and are **not verified** here.

Written for: Flux maintainers planning the next features.

## The three projects

| | Evergreen Browser | Ferrite | Oya Browser |
|---|---|---|---|
| Repo | ParthAeron/evergreen-browser | doktorigi/ferrite | Jatwaa/oya-browser |
| License | MIT | MIT | Apache-2.0 |
| Engine | WebView2 (OS runtime) | WebView2 via wry | WebView2 for pages; own Rust engine pieces (html5ever, boa JS, taffy layout) |
| Windowing | winit + raw Win32 HWND per tab | tao + wry | eframe/egui for the chrome, wry for pages |
| Key crates | `windows` 0.62, `webview2-com`, `wry` 0.57 | `tao` 0.37, `wry` 0.57 | `argon2`, `chacha20poly1305`, `aes-gcm`, `p256`, `windows-sys` (Job Objects, DPAPI), `ureq`+rustls, `eframe` 0.37 |
| Size claim | 2.77 MB exe | ~700 KB exe, ~23 MB working set | not stated |
| Architecture | `core` (tab state, settings, plugin trait), `engine-webview2`, `app`, `installer` crates | single small crate | 11 crates: `rc_sandbox`, `rc_vault`, `rc_net`, `rc_cdp`, `rc_ipc`, … |

### Evergreen Browser
- Ephemeral sessions by default (RAM-only, opt-in persistence per origin).
- Tab switching by toggling child-HWND visibility (no compositor work).
- Background tabs suspended with `TrySuspendAsync` after 5 minutes; audible tabs stay awake.
- Plugin trait (`BrowserPlugin`) for toolbar buttons, sidebars and content scripts.
- Portable mode: a `portable.ini` or `data/` folder next to the exe keeps all data beside it.
- Refuses to run as Administrator; intercepts Ctrl+W/T/L/J and F12 before pages see them.

### Ferrite
- Minimal feature set: tabs, bookmarks, history with address-bar suggestions, downloads panel.
- URLs on the command line open as tabs.
- Data in `%LOCALAPPDATA%\Ferrite`.
- Release profile tuned for size (`opt-level = "z"`, LTO, `panic = "abort"`).

### Oya Browser
- Security first: HTTPS-first upgrades, "Not secure" chip, strict tracker blocking, GPC on.
- Only web schemes open; `file:`, `javascript:`, `data:` and external-protocol links are blocked.
- Risky downloads (`.exe`, `.msi`, `.ps1`, `.bat`, `.js`, `.lnk`, images…) wait for an explicit **Keep**.
- Password vault: Argon2id, AES-256-GCM inside XChaCha20-Poly1305, keys bound to the Windows account with DPAPI; WebAuthn/passkey and Windows Hello confirmation.
- Settings changes that matter (search engine, privacy) need Windows Hello or the vault PIN.
- Sealed settings and bookmarks: an external edit while the browser is closed is detected and shown.
- Remote debugging asks first and shows a red bar.
- Pop-ups open as tabs; full-screen needs a user gesture.
- Media: 10-band equalizer, video enhancement, background playback. Panes: up to four live pages side by side.

## What Flux already has that they do not (keep and push)

- Per-session isolation with one shared WebView2 environment, plus named accounts and isolated tab accounts.
- Shields (filter lists, cosmetic filtering), privacy toggles, HTTPS upgrade for typed http.
- Developer Mode as a strict superset: device emulation, network panel, cookie tools, per-tab UA/proxy.
- Local MCP and automation API, compile-time only in the dev binary (tested to be absent from the public exe).
- Memory saver with trim, freeze and sleep, LRU over the live-webview cap, and a task manager.
- Cache cleaning that never touches cookies or logins.

## Where they are ahead (ranked by user value)

1. **Downloads with a risky-file gate and a panel** (Oya, Ferrite). We have no download UI.
2. **Command-line URLs** (Ferrite): `flux.exe url1 url2` opens tabs. Small.
3. **Portable mode** (Evergreen): `portable.ini` or `data/` beside the exe. Small: `FLUX_DATA_DIR` already exists.
4. **Vault / passwords** (Oya). Large, and a security-boundary change: needs an owner decision.
5. **Plugin trait** (Evergreen). Large. Defer until the IPC contract is stable.
6. **Panes / split view** (Oya). Medium-large; overlaps our native child-view layout.

## Our plan (what this round does, and what is next)

Changes made from this research (status and evidence belong in docs/tasks/REGISTRY.md; not yet verified in the running app):
- Zoom control at the right of the address bar (always visible; shows % when changed; menu with zoom in, zoom out, reset).
- Bookmarks bar under the address bar, shown only when bookmarks exist; click opens in this tab, Ctrl/middle-click in a new tab.
- Time-based idle no longer destroys pages: it freezes them (`TrySuspend`, page kept), so returning does not reload. Destroying is left to the Max policy's manual free and to a RAM cap.
- Memory saver mode Off now really means no time-based sleep (the old `suspend_after_min` rule ignored it).

Next, in order:
1. Downloads: intercept downloads in the WebView2 `DownloadStarting` event, gate risky types behind a Keep prompt, add a panel. Needs an IPC addition (docs/IPC.md first).
2. Command-line URLs and portable mode.
3. Async resume: `Resume` is currently synchronous on the UI thread and `TrySuspend` is fire-and-forget. Reveal a frozen tab only after its first paint (the snapshot overlay already exists), and move persistence and snapshot IO to a background thread with a channel back to the UI thread.

## Honest notes
- Evergreen's benchmark table is self-reported; treat its numbers as claims.
- Evergreen's own README says "no telemetry" and "zero residue"; those are claims about their code, and were not audited here.
- The idle flash (white or dark frame before a resumed page paints) is not yet fixed. Its cause is that the view becomes visible before WebView2 has painted and the page background is a fixed dark colour; the fix is in item 3 above.

## Architecture, read from their own docs (2026-12-06)

### Evergreen (`docs/architecture.md`, `docs/plugins.md`)
- Four crates: `core` (engine-agnostic tab state, settings, plugin registry, typed IPC), `engine-webview2` (an `EngineHost` trait implementation), `app` (winit window, chrome webview, accelerator hooks), `installer`.
- Chrome is an HTML page in its own webview. Tabs are child HWNDs; switching toggles visibility.
- Plugins implement `BrowserPlugin`: toolbar HTML, sidebar panel, **content script injected into web pages**, and IPC handlers reachable from web views.
- Refuses to run elevated; release build is a GUI subsystem; portable mode when `portable.ini` or `data/` sits beside the exe.
- Lessons for us: keep the engine behind a trait (we already keep WebView2 in `webviews.rs`); the admin refusal is cheap and worth adding. Do **not** copy the page content-script/IPC model: our rule is that page webviews get no bridge.

### Oya (`OyaBrowser.md`)
- 11 crates; most declare `#![forbid(unsafe_code)]`. A custom pipeline (html5ever, boa JS, taffy layout, egui GUI) is being built next to WebView2.
- Renderers in Job Objects (kill-on-close, one process, 1 GiB cap, dynamic code blocked). Top-level navigation limited to http/https/about:blank/blob; file, javascript, data and custom protocols blocked; pop-ups become tabs.
- Vault: Argon2id, AES-256-GCM inside XChaCha20-Poly1305, origin as associated data, DPAPI-bound to the PC, forced upgrade of weak or old vaults, lockout with growing delay, auto-lock, Windows Hello confirmation, passkeys.
- CDP server only with `--remote-debugging-port`: loopback only, rejects requests with an `Origin` header, random 128-bit token in the WebSocket URL, at most 8 connections.
- Lessons for us: the navigation allowlist and the CDP hardening are good checks to confirm in `webviews.rs` and the MCP server. The vault is the largest feature gap, and it is a security-boundary change (owner decision needed).

### Ferrite
- One `main.rs`; tao + wry; size-optimised release profile; bookmarks, history, downloads panel, command-line URLs.
- Lessons: command-line URLs and a downloads panel are small wins.

## What to build to beat all three (ordered; each needs its own task in docs/tasks)
1. **Speed of overlays**: menus and Settings open in one frame (no page snapshot before opening a menu). Current cause: each overlay waits for a page snapshot, then a commit (~250–300 ms each in the log).
2. **Vault with origin-bound, DPAPI-bound encryption** (Oya's design, with our per-session isolation). Owner decision required: it is a security-boundary change.
3. **Downloads**: gate risky file types behind an explicit Keep; a downloads panel (`DownloadStarting` event).
4. **Navigation hardening check**: confirm top-level navigation is limited to http, https, about:blank and our internal Settings tab; confirm CDP/MCP reject `Origin` headers.
5. **Admin refusal** at startup (Evergreen), and **portable mode** (`portable.ini` beside the exe).
6. **Command-line URLs** (Ferrite).
7. **Split panes** (Oya): two or more page views side by side; our native child-view layout already allows it.
8. **Plugin system** for the chrome only (toolbar and side panels), never page content scripts.
