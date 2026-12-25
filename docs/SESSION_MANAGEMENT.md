# Session management

Status: partly built. Sessions exist as a model (`model.rs`, `browser.rs`) with isolated, shared, existing,
and temporary modes, and the sidebar lists them. The isolation e2e test covers isolated, shared, and
temporary sessions across restart. Rename, clear data, archive, and search are still planned.

## What a session is

A session is one WebView2 profile. Each session has a name and a profile id `s-<uuid>`. All sessions live
in one shared user-data directory. Tabs reference a session; many tabs may share one.

Session fields (planned, per [SPEC](SPEC.md) and [IPC](IPC.md)):

- `id` (uuid), `name`, `profile` (`s-<uuid>`), `color`, `created_at`, `last_used_at`
- `temporary` (persistent or temporary)
- Tab references and status are derived, not stored on the session

## Modes for a new tab

| Mode | IPC `mode` | Behavior |
|---|---|---|
| A. Isolated (default) | `isolated` | New session and profile. |
| B. Existing | `existing` + `session_id` | Use a chosen session. |
| C. Shared | `shared` | Use the active tab's session. |
| D. Temporary | `temporary` | Profile deleted when the last tab closes or the app exits. |

## Actions (planned)

- Create, rename, recolor
- Duplicate configuration only. Cookies and auth are never copied.
- Delete: close dependent tabs first, then delete profile data
- Clear browsing data; reset
- Archive; search, sort, filter; list tabs per session

## Invariants

- Sessions persist across restarts; metadata lives in SQLite.
- Cookies, passwords, and tokens are never written to SQLite or source.
- Deleting a group or workspace never deletes a session.
- Any change touching profile code needs an isolation test (see [DEVELOPMENT](DEVELOPMENT.md)).

## Known limits

- Profile isolation is per WebView2 profile name inside one environment. This has been checked at the POC
  level only; the manual isolation test in DEVELOPMENT.md is the acceptance check.
- Proxy and user-agent per session are in the product goal but not designed here yet.
