# Live test workflow

Purpose: test every feature and every visible UI detail of Flux in the running app, and record
the result against a stable ID. Status vocabulary follows CLAUDE.md (`LIVE_VERIFIED` only after a real run).

Scope: one browser, `flux.exe`. Items marked **[DEV]** need Developer Mode and the matching switch on.
Automation runs through the MCP server (`flux.exe --mcp`) with Agent control on, against a separate data folder (`FLUX_DATA_DIR`).

## Never show windows on the user's screen

Every test or agent run sets all three. Without them windows appear on the owner's screen.

| Variable | Value |
|---|---|
| `FLUX_AUTOMATION` | `1` |
| `FLUX_HEADLESS` | `1` (works only with agent control on, which `FLUX_AUTOMATION=1` gives) |
| `FLUX_DATA_DIR` | an own, throwaway folder, not the normal data folder |

Checks that need a real screen (mouse, movement, glass) run only when the owner agrees. Example of a headless test:
`agent_intercepts_headless` in `apps/desktop/tests/e2e_net.rs`.

## 0. Prerequisites

| Need | How to check |
|---|---|
| Build current | `cargo build -p flux --bin flux` |
| UI built | `cd ui && npm run build` |
| No stale app | `tasklist` shows no `flux.exe` before a run |
| MCP connected | `/mcp` reconnect after any `.mcp.json` change; `get_state` answers |
| Clean profile for a run | use a throwaway `FLUX_DATA_DIR`; a run must not depend on earlier data |
| Desktop session | the run needs an interactive desktop (not SSH or a service) |

Known blocker: the chrome WebView crashes (`ProcessFailed` exit `0xc0000005`) about
13 s after launch (A-6 in `docs/tasks/REGISTRY.md`). Until A-6 is fixed, a live run may stop early.
Record the crash in the run log; do not treat a crash as a test pass.

## 1. Run order

1. **Smoke** (5 min): launch, window opens, new tab page shows, address bar takes input, one page loads, close.
2. **Public features** (section 3): run in order A-Z; each item has a steps line and an expected line.
3. **Developer Mode** (section 4): enable in Settings, then run the **[DEV]** items.
4. **Persistence**: quit and relaunch; check tabs, bookmarks, history, site zoom, theme, settings survived.
5. **Privacy**: temporary tab leaves no rows (check `flux.db` with a read-only query, never by editing it).
6. **Regression sweep**: rerun the smoke list plus any item touched by the last change.

For each item: take a screenshot before and after the action (`screenshot`), record the observed
result, and set the status. Stop the run and file a blocker on the first crash, hang, or data loss.

## 2. Recording

Results go to `docs/testing/runs/YYYY-MM-DD-<build>.md` (one file per run):

```
| ID | Result | Evidence (screenshot path / log line) | Notes |
```

Result is one of: `PASS`, `FAIL`, `BLOCKED`, `SKIP` (with reason). Never `PASS` without evidence.

## 3. Public checklist

### 3.1 Window and chrome
- W-1 Window opens at a usable size; title bar shows the Flux icon and name.
- W-2 Minimise, maximise/restore, close buttons work (window controls at the top right).
- W-3 F11 toggles full screen; the top bar hides in full screen and returns on exit (P3-3: Esc does not exit yet, so record that).
- W-4 Top bar order (left to right): back, forward, reload/stop, address bar, zoom chip (only off 100%), bookmark star, shield, extensions bar, memory chip (if enabled), menu.
- W-5 Back, forward buttons: disabled when there is no history in the direction; enabled after navigation.
- W-6 Reload becomes Stop (X) while a page loads; Stop halts loading.
- W-7 Tab strip: normal, compact, dots-only modes (Settings / menu > Tab mode) each render; tab width and close buttons are legible.

### 3.2 Tabs
- T-1 Ctrl+T opens a new tab (default account mode); it becomes active.
- T-2 Ctrl+W closes the active tab; a toast offers undo; undo restores it.
- T-3 Ctrl+Shift+T reopens the last closed tab; order of reopen is newest first.
- T-4 Ctrl+D duplicates the tab.
- T-5 Ctrl+Shift+P pins/unpins; pinned tabs keep their position after a restart.
- T-6 Ctrl+Shift+PageUp/PageDown move the tab left/right; not past the ends.
- T-7 Ctrl+G groups the selection at once, again ungroups; Ctrl+Shift+G asks for a name; title and colour render.
- T-8 Ctrl+Shift+A opens tab search; typing filters; Enter activates; Escape closes.
- T-9 Clicking a background tab switches to it; the page content matches the tab (no blank or reloaded page on switch-back: TAB-1 regression check).
- T-10 Idle tab suspension (Performance mode Eco): an idle background tab is suspended and wakes on click without losing scroll position or form input (snapshot restore).
- T-11 Tab loading indicator: a loading background tab shows a spinner (A-4 open).
- T-12 Tab context menu (right-click): all items present; each works or is disabled with a reason.

### 3.3 Address bar and navigation
- N-1 Ctrl+L focuses the address bar and selects its text.
- N-2 Typing a domain adds `https://` (with the HTTPS upgrade setting on, a typed `http://` becomes `https://`; `localhost`, LAN and single-label hosts stay `http://`).
- N-3 Typing words searches with the search engine in Settings.
- N-4 `about:blank` loads the new-tab page; Ctrl+K / Ctrl+E puts the address bar in search mode.
- N-5 Blocked schemes (`javascript:`, `file:`, `blob:https://...`) show an error and do not navigate.
- N-6 `mailto:` and `tel:` links ask for confirmation before opening externally.
- N-7 F6 cycles focus: address bar, active tab, page, address bar.
- N-8 Alt+Left / Alt+Right (or the back/forward buttons) navigate; the buttons' enabled state updates.

### 3.4 New tab page
- NT-1 Shows title "New tab", the hint line, and three shortcut rows (Open a new tab Ctrl+T, Search tabs Ctrl+Shift+A, Settings Ctrl+,).
- NT-2 Background matches the theme: light in light mode, dark in dark mode, follows the OS in system mode.
- NT-3 Clicking each row performs its action.
- NT-4 Address shows `about:blank`, not a `data:` URL.

### 3.5 Bookmarks
- B-1 Star is disabled on `about:blank` and temporary-session tabs (tooltip explains).
- B-2 Clicking the star on a web page bookmarks it: toast "Bookmarked"; star is filled.
- B-3 Clicking again removes it: toast "Bookmark removed"; star is empty.
- B-4 Ctrl+Shift+O and menu > Bookmarks open the Library on the Bookmarks tab.
- B-5 Bookmarks list shows title and host; clicking opens a new tab at the URL; the X removes it.
- B-6 A URL with a query string or credentials is stored without them (star still lights up on that page).
- B-7 Empty state text: "No bookmarks yet. Use the star in the address bar to save a page."
- B-8 Escape and the scrim close the Library; focus returns to the page or address bar.

### 3.6 History
- H-1 Ctrl+H and menu > History open the Library on the History tab.
- H-2 Visiting a page adds one entry; reloading within a minute adds none.
- H-3 Search filters by title and URL, case-insensitive; "Nothing matches." when empty.
- H-4 Clear last hour / last day / all: first click arms ("Confirm: ..."), second click clears; the list updates.
- H-5 Private (temporary) and internal pages are never recorded.
- H-6 Empty state: "No history yet. Private and temporary-session pages are never recorded."

### 3.7 Zoom and print
- Z-1 Ctrl+= and Ctrl+Shift+= zoom in; Ctrl+- zooms out; Ctrl+0 resets. Levels: 25, 33, 50, 67, 80, 90, 100, 110, 125, 150, 200, 300 %.
- Z-2 The zoom chip shows the site's percentage when not 100 %; clicking it resets to 100 %.
- Z-3 Zoom is remembered per site across tabs and restarts; reset removes it.
- Z-4 Ctrl+P prints the page (print dialog opens).

### 3.8 Shields and privacy
- S-1 Shield button shows a block count; the count matches the shield status (LV-05 open: record both numbers).
- S-2 Shield menu: per-site on/off, and the level options respond.
- S-3 Tracking prevention level and the HTTPS upgrade setting in Settings > Privacy & Shields take effect on the next navigation.
- S-4 Password autosave/autofill are off (no prompts appear on a login form).

### 3.9 Settings
- ST-1 Ctrl+, opens Settings; sections listed in the sidebar; Escape closes.
- ST-2 Theme: System, Light, Dark each change the UI immediately, including the new tab page.
- ST-3 Tab mode, performance mode (Eco / Balanced / Performance), search engine, startup behaviour: each persists after restart.
- ST-4 Privacy & Shields: HTTPS upgrade checkbox persists.
- ST-5 Extensions section: lists installed extensions; enable/disable and remove work.

### 3.10 Menus, dialogs and overlays
- M-1 Main menu (hamburger) opens; every item is present and works or is disabled with a reason: Settings, Extensions, Bookmarks, History, Task manager, Search tabs, Theme, Tab mode, Performance mode, Focus mode, Reopen closed tab.
- M-2 Keyboard shortcuts overlay (Ctrl+/ or Ctrl+Shift+?) lists every shortcut in `ui/src/lib/shortcuts.ts`; Escape closes.
- M-3 Task manager (Shift+Escape): lists tabs with memory and state; closing a row closes that tab.
- M-4 Focus mode hides chrome and restores on exit.
- M-5 Toasts: appear, show the message, dismiss automatically or by click; an error toast uses the error colour.
- M-6 Ctrl+Shift+A tab switcher overlay (see T-8).
- M-7 Menus and tooltips: hover tooltips show the shortcut in brackets where one exists (for example "Bookmark this page (Ctrl+D)" if mapped).

### 3.11 Downloads and external
- D-1 A download starts, shows progress, and completes; the file carries the Mark-of-the-Web (SEC-01 open).
- D-2 `.crx` and `.zip` extension files follow the extension install flow (confirmation, no silent install).

### 3.12 Persistence and sessions
- P-1 Restart restores tabs, active tab, pins, groups, bookmarks, history, site zoom, theme, settings.
- P-2 Temporary (private) tab: nothing about it is written to disk after close (check the database with a read-only query).
- P-3 Recently closed tabs survive restart only when they were not temporary.
- P-4 Clear browsing data (where offered) removes what it says and nothing else.

### 3.13 Resource behaviour
- R-1 Memory chip (when shown) is within 10 % of the Task manager total (LV-04 open).
- R-2 With 20 tabs open and Eco mode, idle CPU stays low (record the number; P5-1 open).
- R-3 Closing the app exits within about 1 s with no browser processes left.

## 4. Developer Mode checklist [DEV]

Enable: Settings > Developer Mode (default off). Each item must also be verified with Developer Mode
**off**, where it must be hidden or disabled, and never removed from a public feature.

- DV-1 Developer Mode switch appears in Settings; off by default; the menu entries appear only when on.
- DV-2 Developer dock (Ctrl+Shift+E): opens, closes, resizes; tabs inside the dock (request rules, conditions, cookies) fill it.
- DV-3 Responsive / device mode (Ctrl+Shift+M): presets, custom size, rotate.
- DV-4 Native DevTools (menu > Open native DevTools) opens for the active tab.
- DV-5 The dock's "Open DevTools" button and F12 open WebView2's DevTools; its Network tab shows requests.
- DV-6 Ctrl+Shift+J opens the same DevTools; its Console shows the page's messages.
- DV-7 Request rules: add, list, remove a rule; the rule takes effect on the next matching request.
- DV-8 Cookie tools: list, set, delete a cookie on a test page.
- DV-9 Isolated tab accounts: a new tab in another account does not share cookies with the first (session isolation test; must pass before any release).
- DV-10 Per-tab user agent and proxy: applied to that tab only; other tabs unchanged.
- DV-11 Load unpacked extension (P4-2 open): gated by Developer Mode.
- DV-12 Automation (MCP) reports the same state as the UI for every action in sections 3.2-3.6.

## Items added 2026-12-25 (feature list: FEATURE_INVENTORY section 2.3a)

- X-1 Hover card, tab drag slide, logo animation, sleep time and Stay active.
- X-2 Page menu and Inspect with Developer Mode off and on; DevTools right, bottom, left, window; element picker.
- X-3 Permission question: each answer; private tab.
- X-4 Extensions panel; in-page "Add to Flux"; theme note.
- X-5 `view-source:` address; zoom icon; DNS after restart; user agents (all, saved, per site, per tab).
- X-6 Window settings and reset; live wallpapers; sidebar; offline game.
- X-7 [DEV] Interceptor in the UI and through `net_intercept`.

## 5. Results and sign-off

A run is complete when every item has a result. The run file lists counts per section and every FAIL or
BLOCKED item with its evidence. Update the matching rows in `docs/audit/FEATURE_INVENTORY.md` to the
real status (`LIVE_VERIFIED` only where a run passed with evidence). Open a registry task for each FAIL.
