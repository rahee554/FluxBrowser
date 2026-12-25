> Older planning record (condensed from the first build prompt). Current status: [tasks/REGISTRY.md](tasks/REGISTRY.md) and [audit/FEATURE_INVENTORY.md](audit/FEATURE_INVENTORY.md). Where this file disagrees with them, they win.

# Flux — product spec (condensed from the master build prompt)

Tagline: "Every Tab. Every Session. Under Control." Windows 10/11 x64 desktop browser.
Rust + Wry + Tao + WebView2 (shared environment, one named profile per session), SQLite metadata
(rusqlite, bundled), serde, tracing, tokio only where needed. Chrome UI = Svelte 5 + TS + Vite,
plain CSS design tokens, inline SVG icons (lucide-style). No heavy UI frameworks. No iframes for pages.

## Hierarchy
Workspace → Groups → Tabs → Session reference. Groups and workspaces are visual/logical only and
NEVER change a tab's session. A session = one WebView2 profile; many tabs may share it.

## Sessions (top priority)
Modes for new tab: A isolated (new profile, default), B existing session, C share active tab's
session, D temporary (profile deleted on close of last tab / app exit). Session fields: uuid, name,
profile id, created/last used, color, icon, persistent|temporary, tab refs, status. Actions:
create, rename, reuse, duplicate *configuration only* (never copy cookies/auth), delete safely
(close dependent webviews first, then delete profile data), clear browsing data, reset, archive,
search/sort/filter, view tabs. Persist across restarts. Never store cookies/passwords in SQLite.

## Tabs
Dot indicator per tab: inactive = small subtle dot (group color), active = highlighted + thin ring,
loading = small animated ring, suspended = hollow/muted, error/crashed = warning state, attention.
Modes: normal (dot+favicon+title), compact (dot+title), dots (dot only + tooltip).
Interactions: click activate, middle-click close, right-click context menu, ctrl-click multi-select,
shift-click range, drag reorder/move between groups, hover tooltip (title, url, session, group),
double-click empty strip = new tab. Ops: open, close, reopen closed, duplicate, rename locally,
pin, mute, reload, back/fwd, move, search, quick switcher, restore after restart, bulk
(close/reload/move/group/suspend/wake/duplicate/pin) with confirm or undo for destructive ones.
Shortcuts: Ctrl+T, Ctrl+W, Ctrl+Shift+T, Ctrl+Tab/Ctrl+Shift+Tab, Ctrl+L, Ctrl+R, Ctrl+F,
Ctrl+1..8, Ctrl+9, Ctrl+Shift+A (search tabs), Alt+Left/Right. Must work while a page has focus.

## Groups
Name, color, optional icon. Shown as a ~2px colored line under its adjacent tabs (continuous), a
compact label, no colored backgrounds. Create/rename/recolor/delete/collapse/reorder, move tabs in,
close all, reload, suspend, save as template, tab counts, context menu. Deleting a group never
deletes sessions.

## Workspaces
Create/rename/delete/switch, remember active tab and group order, export/import layout JSON.
Switching hides (or suspends per policy) other workspaces' webviews.

## Layout
Frameless window (user decision): NO OS title bar. Single top bar = [sidebar toggle (far left)]
[tabs…][+] [drag space] [minimize][maximize/restore][close]. Below it: nav row with address bar
left-aligned (not centered, sensible max width). Settings is a separate panel/page (menu → Settings),
NOT in the sidebar. Sidebar holds only: workspaces, sessions, groups, tab search/list, recently closed.
Order top→bottom (user decision): B tab strip at the very top edge (Chrome-like placement; active
tab connects into the toolbar), then A nav/address bar below it.
B: tab strip (dot tabs, group lines, new tab, horizontal scroll overflow).
A: nav bar (back, fwd, reload, address/search with autocomplete, menu, devtools btn).
C: page area (native webviews, maximal). D: collapsible sidebar (workspaces, groups, sessions,
tab search, recently closed, downloads, dev tools) — collapsed by default. Focus mode hides chrome.
Design: minimal, compact, neutral surfaces, subtle borders, soft radii, short animations, light +
dark themes, works at 125–200% scaling and small laptop screens. Not a copy of any existing browser.

## Performance
Lifecycle state machine: unloaded → loading → active ⇄ background → suspended (webview destroyed,
metadata kept) → restoring; crashed. Lazy: restore metadata at startup, create webview only on
activation. Presets eco/balanced/performance = max live webviews + inactivity minutes. Exempt
pinned tabs. Metrics panel: app memory, browser process memory, live webviews, tab/session counts —
app-wide only, no fake per-tab numbers. Real benchmarks only; no unverified claims.

## Developer features (optional, can be disabled)
Native DevTools per tab, console error capture, screenshots (WebView2 CapturePreview), bulk
navigate same URL across selected tabs/sessions, compare URL/titles, export results JSON. Local only.
Future local automation API: localhost only, token auth, validated commands, audit log.

## Security
Chrome UI is the only privileged view; pages get no IPC. Validate every IPC message and its origin.
External URL schemes (mailto:, etc.) → ask/open via OS, never silently. Popups → open as new tab in
the same session. Downloads to user Downloads dir. No secrets in code or SQLite.

## Persistence (SQLite, versioned migrations, WAL)
workspaces, groups, tabs (order, url, title, session, group, pinned), sessions, recently_closed,
settings, app_state (window rect, active workspace/tab). Survive crash (write-through, WAL).

## Rules
Don't load all tabs at startup; don't recreate webviews on regroup; don't block the event loop;
don't hide build failures; don't mark unfinished work done; don't fake stats; minimal deps.
