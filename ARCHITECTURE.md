# Flux — Architecture

Status: early build, with the core in place. Built: frameless window with one top bar, chrome UI (Svelte 5,
`ui/`), page WebViews with named profiles, strict IPC parse, the Rust state core (`browser.rs`), SQLite
store, lifecycle and suspension, Shields, Chrome extensions, downloads, notifications, site permissions, and
(behind Developer Mode) the localhost automation API with the MCP server. Still planned:
parts of the tab, group, and workspace features. Wire contract:
[docs/IPC.md](docs/IPC.md).

## Components

| Component | Where | Responsibility |
|---|---|---|
| Chrome UI | `ui/` (Svelte 5 + TS + Vite) | Top bar, tab strip, address row, sidebar, settings modal, dialogs. Renders only the state Rust sends. |
| IPC | `apps/desktop/src/ipc.rs` | Accepts messages only from the chrome origin; parses into the `Cmd` enum; rejects everything else. |
| Browser state core | `apps/desktop/src/browser.rs`, `model.rs` | Owns workspaces, groups, tabs, sessions, settings. Pure logic, no WebView types. Builds the `State` snapshot. |
| App glue | `apps/desktop/src/app.rs` | Runs commands and webview events against the core, reconciles views, persists, pushes state. |
| WebView manager | `apps/desktop/src/webviews.rs`, `platform.rs` | Creates, positions, shows, hides, and destroys page WebViews. Navigation allow-list. Wry/WebView2 specifics. |
| Automation API | `apps/desktop/src/automation.rs` | Optional localhost JSON API (token, audit log). Forwards to the event loop. Driven by `crates/flux-mcp`. |
| Store | `apps/desktop/src/store.rs` | SQLite metadata. WAL. Migrations via `PRAGMA user_version`. Corrupt-DB recovery. History is written row by row, in one transaction, touching only rows that came or went. An unreadable settings row is copied to a backup and the readable parts are kept (`settings_backup`). |
| Encryption at rest | `apps/desktop/src/crypt.rs`, `apps/desktop/src/vault.rs` | Seals `flux.db` values (`crypt.rs`) and the secret profile while locked (`vault.rs`). See [SECURITY](docs/SECURITY.md#encryption-at-rest-od-030). |
| Saved passwords | `apps/desktop/src/logins.rs`, `apps/desktop/src/app/logincmd.rs` | Logins sealed in `flux.db`; matching, fill on click, CSV. See [PRIVACY](docs/PRIVACY.md#saved-passwords-od-031). |
| Script helper | `apps/desktop/src/app/scriptcmd.rs`, `crates/flux-mcp/src/run.rs` | Hidden helper view that runs `run_script` steps; it cannot reach the network or Flux. See [SECURITY](docs/SECURITY.md#page-tools-and-run_script-od-032). |
| Single instance | `apps/desktop/src/single.rs` | One process per data root. A `Local\` mutex; a second launch brings the first window forward, hands it the link it was started for (`links.rs`) and exits. |
| Fetch | `apps/desktop/src/fetch.rs` | Flux's own HTTPS requests (extension packages, filter lists). Uses the global proxy. HTTPS only. A SOCKS proxy is refused, never skipped. |
| Downloads | `apps/desktop/src/downloads.rs` | Download names, progress and actions for the downloads button. Kept in memory for this run only; nothing is written to disk. |
| Notifications | `apps/desktop/src/notify.rs` | Page web notifications shown as Windows toasts. Reports shown, clicked and closed back to the core. Content is not logged. |
| Site permissions | `apps/desktop/src/permissions.rs` | Reads and sets WebView2's saved site choices (camera, microphone, location, notifications, clipboard, other) for the Settings list. |
| Platform adapter | Wry / Tao / WebView2 | Window, event loop, WebView creation, profile names, DPI. Windows only. |

## Trust boundaries

```
+---------------------------- Trusted (Rust process) -----------------------------+
|  Browser state core   IPC validator   WebView manager   Store (SQLite)          |
+-----------^-------------------------------------------------------^-------------+
            | JSON cmd (chrome origin only)                         | profile dirs
            |                                                       | (cookies, cache)
+-----------+-----------------+                       +-------------+------------+
| Chrome WebView (UI)         |                       | Page WebViews (untrusted)|
| flux://ui/  -- IPC yes   |                       | external sites -- NO IPC |
+-----------------------------+                       +--------------------------+
```

- The chrome WebView is the only privileged view and the only one with an IPC channel.
- Page content is untrusted. Pages get no native bridge and no injected IPC.
- Any IPC message whose origin is not the chrome origin, or that does not parse into the command
  enum (`deny_unknown_fields`), is dropped and logged.
- Cookies live in WebView2 profile directories. Saved passwords are sealed in `flux.db`, and the secret profile's folder is
  sealed while it is locked. No secret is in source. See [SECURITY](docs/SECURITY.md#encryption-at-rest-od-030).

## Data flow

```
 User action in chrome UI
        |
        | window.ipc.postMessage(JSON Cmd)
        v
 +-------------+   validate origin + parse   +------------------+
 | IPC layer   | --------------------------> | Browser state    |
 +-------------+                             | core (mutate)    |
                                             +--------+---------+
                       persist metadata              |  side effects
                  +----------------------------------+------------------+
                  v                                                     v
          +---------------+                                   +-------------------+
          | Store (SQLite)|                                   | WebView manager   |
          +---------------+                                   | create/show/hide/ |
                                                              | navigate/destroy  |
                                                              +---------+---------+
                                                                        |
                                                                        v
                                                              Page WebViews (profile s-<uuid>)
                                                                        |
  state core builds full State snapshot  <----  title/url/state events --+
        |
        | evaluate_script("window.__flux.receive(...)")
        v
 Chrome UI re-renders from the snapshot
```

## Hierarchy

```
Workspace  (visual/logical container; has an active tab)
  └── Group  (color + name; visual only)
        └── Tab  (one page; holds a session reference)
              └── Session  (WebView2 profile s-<uuid>; many tabs may share one)
```

Rules:
- Groups and workspaces never change a tab's session.
- A session is one profile. Its cookies, storage, and cache are shared by every tab that references it. A profile (OD-028)
  is a session with a workspace of its own; see [SESSION_MANAGEMENT](docs/SESSION_MANAGEMENT.md#profiles-od-028).
- Deleting a group or workspace never deletes sessions.
- Deleting a session first closes its tabs, then deletes the profile data.

## Lifecycle state machine

Tab states as named in [docs/IPC.md](docs/IPC.md) (`TabState`):

```
            activate                 page loaded
 unloaded -----------> loading ----------------------> active
    ^                                                  |   ^
    |                                       deactivate |   | activate
    |                                                  v   |
    |                                             background
    |                                                  |
    |                              inactivity > policy |  (exempt: pinned)
    |                                                  v
    |        restore (on activate)                 suspended
    |  <-------------------------------------------- (WebView destroyed,
    |                                                metadata kept)
    |
    +-- any state --(WebView process/load failure)--> crashed | error
```

- `unloaded`: metadata only, no WebView. Set at startup for every restored tab.
- A WebView is created only when a tab is first activated (`loading`).
- `active` and `background` both have a live WebView; `background` ones count against the live-WebView cap.
- `suspended` has no WebView; reactivating it reloads from the stored URL.
- `crashed` and `error` are shown as warning states; the user can reload.

Open point: the first specification lists a `restoring` state, but `IPC.md` `TabState` does not. Reconcile in
`IPC.md` before implementing the state machine.

## Related docs

- [docs/decisions/README.md](docs/decisions/README.md): decisions
- [docs/SESSION_MANAGEMENT.md](docs/SESSION_MANAGEMENT.md), [docs/TAB_MANAGEMENT.md](docs/TAB_MANAGEMENT.md), [docs/PERFORMANCE.md](docs/PERFORMANCE.md), [docs/SECURITY.md](docs/SECURITY.md)
