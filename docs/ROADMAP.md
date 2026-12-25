> Superseded for planning by [docs/roadmap/ROADMAP.md](roadmap/ROADMAP.md) and docs/tasks/REGISTRY.md (2026-12-05). Kept for history.

# Roadmap

Derived from the open (unchecked) items in [PLAN.md](../PLAN.md); PLAN.md stays the source of truth for
what is verified. Items marked **good first issue** are small, well-scoped, and low-risk to the
isolation invariants. Read [CONTRIBUTING.md](../CONTRIBUTING.md) first; IPC changes start in [IPC.md](IPC.md).

## Near term: finish the browser basics

- Window rect and app state persisted across restarts. *(good first issue: window rect only)*
- Back, forward, reload, stop.
- Keyboard shortcuts that work while a page has focus (Ctrl+T/W/Tab/L/R/F, Ctrl+1..9, Alt+Left/Right).
- Tab strip dot indicator per state (inactive, active, loading, suspended, error, attention).
- Click to activate, middle-click to close, right-click menu; double-click empty strip opens a tab. *(good first issue: middle-click, double-click)*
- Hover tooltip (title, URL, session, group). *(good first issue)*
- Scaling checks at 125-200% and small-laptop layouts. *(good first issue: manual checks + screenshots)*

## Sessions

- Rename, recolor, duplicate session configuration. *(good first issue: rename/recolor)*
- Delete session: close dependent WebViews, then delete profile data.
- Clear browsing data and reset per session.
- Archive, search, sort, filter sessions.
- Run the manual isolation check against `fixture-server` and record the result. *(good first issue)*

## Groups, workspaces, tabs

- Group CRUD, colors, collapse, reorder; continuous ~2px group line; save group as template.
- Workspace CRUD and switching; per-workspace active tab and group order; export/import layout JSON.
- Drag to reorder, multi-select, duplicate, local rename (`custom_title`), pin, mute.
- Tab search and quick switcher polish; bulk actions with confirm/undo.
- Sidebar collapsed by default and focus mode.

## Performance

- Lifecycle state machine, lazy start, suspend policy (pinned exempt).
- Metrics panel: app memory, live WebViews, tab and session counts.
- Benchmark harness and recorded results ([PERFORMANCE.md](PERFORMANCE.md)). *(good first issue: record a baseline)*

## Developer tools (optional)

- Native DevTools per tab; console error capture.
- Bulk navigate selected tabs; compare URLs/titles across tabs; JSON export (local only).

## AI and automation

- Console capture exposed to automation and MCP (new MCP tool).
- Record and replay multi-session checks.
- More MCP tool tests. *(good first issue)*

## Packaging and release

- Windows 10/11 x64 release artifact (CI builds `flux.exe`; versioning pending).
- Installer, code signing, WebView2 runtime presence check with user guidance.
- Release notes and user-facing docs. *(good first issue: user docs)*

## Project hygiene

- Repository: https://github.com/rahee554/FluxBrowser. Security and conduct reports go through GitHub private reporting.
- Add screenshots or a short demo GIF to the README. *(good first issue)*
