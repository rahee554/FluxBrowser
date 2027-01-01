# Session management

Status: partly built. Sessions exist as a model (`model.rs`, `browser.rs`) with isolated, shared, existing,
and temporary modes, and the sidebar lists them. The isolation e2e test covers isolated, shared, and
temporary sessions across restart. Rename, clear data, archive, and search are still planned.

## What a session is

A session is one WebView2 profile. Each session has a name and a profile id `s-<uuid>`. All sessions live
in one shared user-data directory. Tabs reference a session; many tabs may share one.

Session fields (planned, per [IPC](IPC.md)):

- `id` (uuid), `name`, `profile` (`s-<uuid>`), `color`, `created_at`, `last_used_at`
- `temporary` (persistent or temporary)
- Tab references and status are derived, not stored on the session

## Profiles (OD-028)

A profile is a session with a workspace of its own (`Session.space`). Status: see
[FEATURE_INVENTORY](audit/FEATURE_INVENTORY.md) section 2.9.

- Shared by all profiles: bookmarks, history, settings. Own to each profile: tabs, cookies, sign-ins, site data, user agent.
- Main is the profile of the tabs that have none. It has a colour (orange by default, `Settings.interface.main_color`)
  and a picture (`main_avatar`).
- Create and edit in Manage profiles, a window over the page. Developer Mode is not needed.
- A tab of a profile can be shown among the Main tabs (`tabs_to_main`). It keeps its own sign-ins there. Drag one tab, or several
  (Ctrl or Shift+click), onto the Main picture ("Move 2 tabs to Main"), and back onto their profile. The right-click row
  "Bring to the main tabs (N)" stays.
- Message dots: a tab that got something new (`Tab.news`) shows a dot; the profile picture shows a red dot while any of its tabs has
  news. The dot is cleared when the tab is shown, or when a messaging title says none are left. Off in a profile whose rule is Off.
  Details: [UI_DESIGN](UI_DESIGN.md#profiles-messages-and-icon-only-tabs-02-unreleased).
- **Secret profile:** at most one. It has a PIN or password of 4 to 128 characters and starts locked after every start.
  It locks by hand or after `lock_after_min` minutes.
- While it is locked its tabs show "Locked tab", with no address, title or icon. Commands that name one are refused
  (exceptions in [IPC](IPC.md#profiles-od-028-od-030-behaviour-docssession_managementmd)). Its tabs never enter history,
  closed tabs or bookmarks. Agents, the automation API and the MCP server do not see it.
- `notify_locked` sets whether its pages notify while it is locked. Its folder is sealed while it is locked, except while a
  tab that stays running after the lock ("Stay active", or a messaging tab with `notify_locked`) runs. Then its files are not
  encrypted: [SECURITY](SECURITY.md#encryption-at-rest-od-030), [MEMORY](MEMORY.md#behind-the-secret-profiles-lock).
- A forgotten PIN cannot be reset. The profile can only be deleted.
- Encryption of the profile folder: [SECURITY](SECURITY.md#encryption-at-rest-od-030).

Limits, told to the user (full text in [OD-028](decisions/OD-028-profiles.md)):

- Notifications that a site sends through its service worker are shown by WebView2. Flux gets no event for them, so they
  can show over the lock. The profile's switches do not reach them.
- After a start nothing notifies until the profile was unlocked once.

## Modes for a new tab

| Mode | IPC `mode` | Behavior |
|---|---|---|
| A. Isolated | `isolated` | New session and profile, named after the first website it opens (OD-039). |
| B. Existing | `existing` + `session_id` | Use a chosen session. |
| C. Shared (default) | `shared` | The main session, whichever tab is in front. For an agent: the session of the tab in front. |
| D. Temporary | `temporary` | Profile deleted when the last tab closes or the app exits. |

## Converting a tab (OD-048)

`tab_convert` (`Browser::convert_tab`) opens the address of a tab in another session and closes the old one. The new tab has a new id, since
everything Flux knows about a tab hangs on the id: no cookie, storage, back list or picture goes along. Kept: place, own name, group, pin,
icon background, emulation, sleep timer, split tile (when it stays in the workspace), and the marks "taken over by the user" and "made by an
agent". A new private or isolated session gets the proxy, the user agent, the shields and the DNS server of the old one. From a private tab to a normal one,
the title of the page is not carried over.

Refused: extension and Flux pages, a locked session, another private session, a session made for a DNS server, isolated sessions while
isolated tabs are off, tabs of the secret profile (their addresses would be remembered outside the lock), and agents.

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
- Profile user agent: see Profiles above. Proxy per session: see [NETWORK](NETWORK.md).
