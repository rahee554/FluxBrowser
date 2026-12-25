> Superseded for planning by [docs/roadmap/ROADMAP.md](docs/roadmap/ROADMAP.md) and docs/tasks/REGISTRY.md (2026-12-05). Kept for history.

# Flux — Plan

Source of truth for scope: [docs/SPEC.md](docs/SPEC.md). Chrome↔Rust contract: [docs/IPC.md](docs/IPC.md).
Only items verified by build, test, or a recorded manual check are checked off. Everything else is planned.

## Phase 1 — Foundation

- [x] Initialize Rust workspace
- [x] Native window + WebView2 via Wry (POC)
- [x] Named-profile POC
- [x] Chrome UI shell in `ui/` (Svelte 5 + TS + Vite, plain CSS tokens); frameless window with one top bar
- [x] Strict IPC layer: `flux://ui/` origin check, serde command enum with `deny_unknown_fields` (unit tests in `ipc.rs`)
- [x] Full-state snapshot (`state` message) after every change
- [x] Page-area layout insets (`layout` command) and native page WebView positioning
- [x] SQLite store (rusqlite bundled, WAL, versioned migrations via `user_version`; corrupt-DB recovery)
- [ ] Window rect and app state persisted across restarts
- [x] Logging via `tracing` (`RUST_LOG`)

## Phase 2 — Isolated sessions

- [x] Session model: uuid, name, profile `s-<uuid>`, color, timestamps, persistent/temporary
- [x] Create session and open a tab in a new isolated profile (mode A, default)
- [x] Open a tab in an existing session (mode B) and in a shared session (mode C)
- [x] Temporary sessions (mode D): profile removed on app exit (verified by e2e); last-tab-close path unit-tested only
- [ ] Rename, recolor, and duplicate session configuration only (no cookies or auth)
- [ ] Delete session: close dependent WebViews first, then delete profile data
- [ ] Clear browsing data and reset per session
- [ ] Archive, search, sort, and filter sessions
- [x] Isolation tests: cookies, localStorage, and IndexedDB do not cross between isolated, shared, and temporary sessions, including after restart (e2e: `cargo test -p flux --test e2e -- --ignored`)
- [ ] Manual isolation check against `fixture-server` (see docs/DEVELOPMENT.md)

## Phase 3 — Dot UI

- [ ] Tab strip with dot indicator per state (inactive, active, loading, suspended, error/crashed, attention)
- [x] Display modes: normal, compact, dots (screenshots in `ui/shots/`)
- [ ] Click to activate, middle-click to close, right-click context menu
- [ ] Double-click empty strip opens a new tab
- [x] Address bar with search-or-URL normalization in Rust (`normalize_url` in `browser.rs`)
- [ ] Back, forward, reload, stop
- [ ] Keyboard shortcuts that work while a page has focus (Ctrl+T/W/Tab/L/R/F, Ctrl+1..9, Alt+Left/Right)
- [ ] Hover tooltip (title, URL, session, group)
- [ ] Light and dark themes (done); 125–200% scaling and small-laptop layout checks (not done)

## Phase 4 — Groups and workspaces

- [ ] Group CRUD: name, color, collapse, reorder
- [ ] Group indicator as a continuous ~2px line under its tabs
- [ ] Move tabs into and out of groups (`assign_group`, `move_tab`)
- [ ] Close all, reload, and suspend a group's tabs; deleting a group never deletes sessions
- [ ] Save group as template
- [ ] Workspace CRUD and switching; hide or suspend other workspaces' WebViews per policy
- [ ] Remember active tab and group order per workspace
- [ ] Export and import layout JSON

## Phase 5 — Advanced tabs

- [ ] Drag to reorder and to move between groups
- [ ] Ctrl-click and shift-click multi-select
- [ ] Open, close, reopen closed (Ctrl+Shift+T), duplicate
- [ ] Local tab rename (`custom_title`)
- [ ] Pin and mute
- [ ] Tab search (Ctrl+Shift+A) and quick switcher
- [ ] Bulk actions (close, reload, move, group, suspend, wake, duplicate, pin) with confirm or undo for destructive ones
- [x] Restore tabs after restart
- [ ] Sidebar (collapsed by default) and focus mode

## Phase 6 — Performance

- [ ] Lifecycle state machine implemented as specified in docs/ARCHITECTURE.md
- [ ] Lazy start: metadata restored at launch, WebView created only on activation
- [ ] Suspend policy: destroy WebView, keep metadata; pinned tabs exempt
- [x] Presets: eco (3 live, 5 min), balanced (6 live, 20 min), performance (15 live, suspension off)
- [ ] Metrics panel: app memory, browser process memory, live WebViews, tab and session counts (app-wide only)
- [x] Memory & app management (docs/MEMORY.md): idle with scroll/form snapshot + thumbnail, RAM cap / low-RAM pressure, task manager
  (Shift+Esc, per-tab memory via WebView2 process info), tab_lifecycle / keep_awake / free_memory_now / end_process / clear cache (keep logins)
- [x] Benchmark harness and recorded results (see docs/PERFORMANCE.md)
- [x] Startup timeline logging, `tab_patch` deltas for high-frequency tab events, shield engine bounded wait on first request

## Phase 7 — Developer tools (optional, can be disabled)

- [ ] Native DevTools per tab
- [ ] Console error capture
- [x] Screenshots via WebView2 CapturePreview
- [ ] Bulk navigate selected tabs to the same URL
- [ ] Compare URLs and titles across tabs
- [ ] Export results as JSON (local only)

## Phase 8 — Packaging and release

- [ ] Windows 10/11 x64 release build
- [ ] Installer and versioned release artifacts
- [ ] Code signing
- [ ] WebView2 runtime presence check and user guidance
- [ ] Settings UI for theme, tab mode, default session mode, performance preset, dev features (separate modal exists; full verification pending)
- [ ] Release notes and user-facing docs

## Phase 9 — AI and agentic testing

- [x] Local automation API: localhost only, per-run token, validated commands, audit log (off by default; Settings > Developer > Agent control, or `FLUX_AUTOMATION=1` in a test profile; OD-021)
- [x] MCP server, now `flux.exe --mcp` (stdio, 79 tools; unit test asserts 79 in `crates/flux-mcp/src/lib.rs`) over the automation API (test: `cargo test -p flux --test e2e_mcp -- --ignored`)
- [x] Console capture exposed to automation and MCP (console_logs, Phase 10)
- [ ] Recorded test workflows: record and replay multi-session checks

## Phase 10 — Network tools (core + MCP; UI panel tracked separately)

- [x] CDP adapter (call + event subscription per page webview), capture ring buffer 2000/tab, batching, filters
- [x] Rules (block, mock) with Fetch only enabled when a rule applies; persisted in SQLite (verified by e2e_net)
- [x] Rules modify_headers / redirect / delay (verified by e2e_net)
- [x] Conditions: offline and slow3g (vs none) verified end to end; other presets share the same code path
- [x] HAR 1.2 export with redaction; cURL/fetch strings; response bodies (5 MB cap); replay (verified by e2e_net)
- [x] Cookies list/set/delete per session; console ring buffer (500/tab)
- [x] MCP: net_*, cookies_*, console_logs, snapshot/click/type/press_key/wait_for (test: stdio.rs)
- [x] First-request race fixed (views start at about:blank, CDP setup awaited, then navigate; e2e_net)
- [x] Per-session default UA and per-session proxy (10b) with global proxy setting (e2e_net; global proxy unit-tested only)
- [x] Session export/import (encrypted `.flux-session`), cookies.txt/JSON import/export, `pick_file` (e2e_io; crypto and formats unit-tested). localStorage export not done.
- [x] Per-tab device emulation + presets, global/tab/session UA precedence (e2e_io, unit tests)
- [ ] Network panel UI (ui/)

## Decisions log

- **Crates pinned:** `wry 0.57.1`, `tao 0.37.2` (exact `=` pins in `apps/desktop/Cargo.toml`). Verified in the POC.
- **Session = named WebView2 profile `s-<uuid>` in one shared user-data dir.** Same profile name in the same environment shares storage; different names are isolated. One user-data dir for all views.
- **Layout = full-window chrome WebView + native page WebViews** positioned in the rect the chrome UI reports via `layout` insets. Page WebViews have no IPC.
- **IPC = full-state snapshot.** Rust sends the complete `State` after every change; the UI does not patch state incrementally. Simpler to get right; revisit only if measured cost is a problem.
- **Storage = SQLite via rusqlite (bundled) with WAL.** Metadata only; cookies and passwords are never stored in SQLite.
- **Automation = opt-in local API, with the MCP server as a thin client.** No page-side bridge; the API runs on 127.0.0.1 with a per-run token.
