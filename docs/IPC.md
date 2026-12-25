# Chrome UI ⇄ Rust IPC contract

Only the chrome WebView (Svelte UI, served from `flux://ui/`) has IPC. Page WebViews never do.
Rust must reject messages whose source URL/origin isn't the chrome origin and any JSON that
doesn't parse into the command enum (`#[serde(tag = "cmd", rename_all = "snake_case", deny_unknown_fields)]`).

## Developer Mode gate (one build)

The developer commands (`devtools`, `net_*`, `cookies_*`, `cookie_set`, `cookie_delete`, `set_emulation`,
`ext_load_unpacked`, `set_user_agent` scopes `tabs`/`session`, `net_conditions` with `user_agent`, and
`update_session` with `user_agent` or `proxy`) now parse in the public binary too. They are refused at one point
(`Cmd::dev_gate`, called first in `App::cmd`) unless `Settings::effective()` has the matching toggle on; a refused
command is dropped, a warning names only the command, and the UI gets an error toast. Toggles: devtools_shortcut,
network_console_panels (`net_*`), request_rules (`net_rule_*`), cookie_tools, responsive_toolbar (`set_emulation`),
per_tab_ua, load_unpacked_extensions, isolated_accounts (`update_session.proxy`). `set_user_agent` scope `all` is public
and writes `settings.user_agent`, the same field as `set_settings.user_agent` (validated by `valid_ua`).
`net_export_har` has a new field `confirm: boolean` (default false), required when `include_secrets` is true.
`session_export` only includes cookies when `cookie_tools` is on and never exports private sessions. Agent control
(the automation API and MCP server, docs/MCP.md) is one more switch: `developer.agent_control`, off by default. There is
one build, with no Cargo feature `dev` (OD-021).

## UI → Rust: `window.ipc.postMessage(JSON.stringify(cmd))`

```ts
type SessionMode = "isolated" | "shared" | "existing" | "temporary";
type Cmd =
  | { cmd: "ready" }                                   // UI loaded; Rust replies with full state
  | { cmd: "layout"; top: number; left: number; right: number; bottom: number } // page-area insets, logical px
  | { cmd: "cutout"; rects: { x: number; y: number; w: number; h: number; r: number }[] } // window px areas where the chrome shows through the page (max 32)
  | { cmd: "behind" } // take a picture of the visible page: smooth edges and glass for what is drawn over it. Dropped when `cutout` is empty
  | { cmd: "focus_page" }                              // give the keyboard back to the active page
  | { cmd: "overlay"; open: boolean }                  // legacy: hide the whole page view. The UI uses `cutout` instead
  | { cmd: "overlay_commit" }                          // legacy: accepted, does nothing
  | { cmd: "new_tab"; url?: string; mode?: SessionMode; session_id?: string; group_id?: string; background?: boolean } // background: load behind the current tab
  | { cmd: "agent_pause"; id: string; paused: boolean } // the user takes a tab over from an agent, or hands it back; refused over the automation API
  | { cmd: "window_size"; width: number; height: number } // logical px, 400-7680 x 300-4320 (agent control)
  | { cmd: "close_tabs"; ids: string[] }
  | { cmd: "reopen_closed" }
  | { cmd: "activate_tab"; id: string }
  | { cmd: "navigate"; id: string; url: string }      // raw address-bar text; Rust normalizes (search vs URL)
  | { cmd: "back" | "forward" | "stop"; id: string }
  | { cmd: "reload"; id: string; hard?: boolean }      // hard = ignore the cache
  | { cmd: "save_page"; id: string }                   // the system "Save as" dialog
  | { cmd: "mute_tabs"; ids: string[]; muted: boolean }
  | { cmd: "clear_browsing_data"; range: "last_hour" | "last_day" | "all";
      history: boolean; downloads: boolean; cookies: boolean; cache: boolean }  // cookies = cookies and all site data
  | { cmd: "download_action"; id: number; action: "open" | "show" | "pause" | "resume" | "cancel" | "remove" }
  | { cmd: "pick_background" }                         // file dialog; Rust copies the picture into the data folder and sets page_background = "image"
  | { cmd: "permissions_list" }                        // answers with `permissions`
  | { cmd: "permission_set"; origin: string; kind: PermissionKind; state: "allow" | "block" | "ask" }  // "ask" = forget the choice
  | { cmd: "downloads_clear" }                         // drop finished entries from the list; files stay
  | { cmd: "page_zoom"; id: string; step: -1 | 0 | 1 }   // 0 = reset to 100%
  | { cmd: "print_page"; id: string }
  | { cmd: "view_source"; id: string } // http(s) pages only: Chromium's source view in a new tab of the same session
  | { cmd: "toggle_fullscreen" }
  | { cmd: "toggle_bookmark"; id: string }          // tab id: bookmark its page, or remove it
  | { cmd: "remove_bookmark"; id: string }          // bookmark id
  | { cmd: "clear_history"; range: "last_hour" | "last_day" | "all" }
  | { cmd: "move_tab"; id: string; index: number; group_id?: string | null }
  | { cmd: "duplicate_tabs" | "suspend_tabs" | "wake_tabs" | "reload_tabs"; ids: string[] }
  | { cmd: "pin_tabs"; ids: string[]; pinned: boolean }
  | { cmd: "rename_tab"; id: string; title: string | null }
  | { cmd: "assign_group"; ids: string[]; group_id: string | null }
  | { cmd: "create_group"; name: string; color: string; tab_ids?: string[] }
  | { cmd: "update_group"; id: string; name?: string; color?: string; collapsed?: boolean; index?: number }
  | { cmd: "delete_group"; id: string; close_tabs: boolean }  // never deletes sessions
  | { cmd: "create_session"; name: string; color?: string; temporary?: boolean }
  | { cmd: "update_session"; id: string; name?: string; color?: string;
      user_agent?: string | null;  // default User-Agent of the session (null/"" clears); absent = unchanged
      proxy?: string | null }      // "http(s)://host:port" | "socks5://host:port" (null/"" clears); invalid = error toast, nothing changes
  | { cmd: "delete_session"; id: string }              // closes dependent tabs first, then removes profile data
  | { cmd: "clear_session_data"; id: string }
  | { cmd: "create_workspace"; name: string }
  | { cmd: "update_workspace"; id: string; name: string }
  | { cmd: "delete_workspace"; id: string }
  | { cmd: "switch_workspace"; id: string }
  | { cmd: "set_settings"; settings: Partial<Settings> }
  | { cmd: "devtools"; id: string }                         // Developer Mode (devtools_shortcut)
  | { cmd: "screenshot"; ids: string[] }
  | { cmd: "find"; id: string; text: string; forward: boolean }  // same text again = next/previous match; answers with find_result
  | { cmd: "find_stop"; id: string }                   // remove the highlights
  | { cmd: "window"; action: "minimize" | "toggle_maximize" | "close" | "drag" | "show" | "hide" }; // show/hide: the window of a headless run
  // frameless window controls; "drag" on mousedown in empty tab-strip area
  | { cmd: "open_external"; id: string; url?: string };            // user accepted a confirm_external prompt (see below)
// Rust → UI state additions: State.window = { maximized: boolean; focused: boolean }
```

`open_external` carries the `id` from a `confirm_external` message (optionally echoing its `url`, which must match): Rust launches the stored url only if the
id was issued in the last 60s, and consumes it. Rust issues at most 1 request per 3s. Declining = send nothing.

## Rust → UI: `window.__flux.receive(msg)` (via evaluate_script on chrome view)

```ts
type Msg =
  | { type: "state"; state: State; stale: ("history" | "bookmarks" | "metrics")[] } // snapshot after a change. `stale` fields are unchanged
                                                       // and sent empty: keep the previous value. An identical snapshot is not sent again
  | { type: "metrics"; metrics: State["metrics"] }
  | { type: "permissions"; items: { origin: string; kind: PermissionKind; state: "allow" | "block" }[] }  // choices saved by WebView2, for the normal profiles that have an open page, and always the main profile. `permission_set` writes to every normal profile, also one without an open page
  | { type: "behind"; rev: number }  // answer to `behind`: picture of the page at `/behind/<rev>` (memory only, chrome origin only); 0 = none
  | { type: "find_result"; id: string; index: number; count: number }  // index is 1-based; 0 = none
  | { type: "downloads"; items: Download[] }           // Download.kind: "file" | "extension" (a package on its way to the review dialog: cancel only; it leaves the list when it is ready)
                                                     //           // newest first, at most 4 a second; kept in memory only
  | { type: "shortcut"; action: string }               // native-caught accelerator, e.g. "focus_address", "search_tabs", "find"
  | { type: "toast"; level: "info" | "error"; text: string }
  | { type: "confirm_external"; id: string; url: string }; // page tried to open mailto:/tel:; UI shows a dialog

type TabState = "unloaded" | "loading" | "active" | "background" | "suspended" | "crashed" | "error";
interface Tab { id: string; workspace_id: string; group_id: string | null; session_id: string;
  url: string; title: string; custom_title: string | null; favicon: string | null;
  state: TabState; pinned: boolean; can_go_back: boolean; can_go_forward: boolean; last_active_at: number; }
interface Group { id: string; workspace_id: string; name: string; color: string; collapsed: boolean; }
interface Session { id: string; name: string; profile: string; color: string | null; temporary: boolean;
  created_at: number; last_used_at: number; user_agent?: string | null; proxy?: string | null; }
interface Workspace { id: string; name: string; }
interface Settings { theme: "system" | "light" | "dark"; tab_mode: "normal" | "compact" | "dots";
  default_session_mode: "isolated" | "shared"; perf_mode: "eco" | "balanced" | "performance";
  max_live_webviews: number; suspend_after_min: number; dot_size: number; group_line_px: number;
  search_url: string;
  developer_mode: boolean;      // Developer Mode master switch, off by default (OD-019)
  developer: DeveloperSettings; // one switch per feature; all read as off while developer_mode is off
  proxy?: string | null; }      // global proxy for the default environment; applied at next start (toast says so)
interface DeveloperSettings { responsive_toolbar: boolean; devtools_shortcut: boolean; dock: boolean;
  network_console_panels: boolean; // Settings label "Network conditions"
  isolated_accounts: boolean;      // "Isolated sessions"
  cookie_tools: boolean; load_unpacked_extensions: boolean; per_tab_ua: boolean; request_rules: boolean;
  agent_control: boolean;          // Settings > Developer > Agent control (docs/MCP.md)
  debug_port: boolean; }           // Debugging port for outside Playwright scripts, off by default (OD-022); applies after a restart
interface State { workspaces: Workspace[]; active_workspace_id: string;
  groups: Group[];          // ordered
  tabs: Tab[];              // ordered (strip order), all workspaces
  sessions: Session[]; active_tab_id: string | null;
  recently_closed: { url: string; title: string; session_id: string }[];
  settings: Settings;
  agent?: { exe: string; active: boolean; tabs: Record<string, "working" | "paused"> } | null; // tabs under an agent's control, or taken over by the user // set while agent control is on: exe = this program (setup command); active = an agent sent a command in the last 5 s
  debug_port?: number | null; // the debugging port open in this run; null = none
  metrics: { app_mem_mb: number | null; browser_mem_mb: number | null; total_mem_mb?: number | null; live_webviews: number } }
```

```ts
interface Download { id: number; name: string; host: string; received: number; total: number | null;
  state: "in_progress" | "paused" | "completed" | "cancelled" | "failed"; at: number; }
// Tab additions: audible: boolean; muted: boolean. State.window addition: fullscreen: boolean.
// Tab.error: null | "offline" | "not_found" | "refused" | "timeout" | "failed": the main document did not load. The chrome draws
// its own page and the native view is hidden until the next navigation. Certificate errors keep WebView2's own page (null).
// Settings.glass?: boolean (default true): liquid glass look. State.glass_on: Windows draws it (11 22H2 or later).
// Settings additions: startup: "restore" | "new_tab"; accent: "default" | "#rrggbb";
//   page_background: "theme" | "#rrggbb" | "grad:<preset>" | "grad:#rrggbb,#rrggbb" | "wall:<preset>" | "image";
//   new_tab: { search, clock, bookmarks, visited, recent: boolean; dim: number /* 0..80 % shade over a picture */ }
// State.background_rev: number. The user's picture is GET flux://ui/background/<rev> (404 when there is none).
type PermissionKind = "notifications" | "camera" | "microphone" | "location" | "clipboard" | "other";
```

**Page cutouts.** Page views are native windows above the chrome. Instead of hiding a page while a menu, panel, toast or
find bar is open, the UI sends the rectangles it draws over the page and Rust removes them from the page window's region
(`SetWindowRgn`). The page keeps running and stays visible around them, and clicks inside a cutout reach the chrome.
`about:blank` (start page) and `about:settings` are drawn by the chrome; their tabs show no native view.

Timestamps: unix ms. IDs: UUID v4 strings. Colors: `#rrggbb`.

- `window` actions `drag_resize_n|nw|ne` start an OS resize drag from the top edge/corners (sent by the 4px hit strip at the top of the tab strip when not maximized).

## Session / cookie import-export, emulation, User-Agent scopes

```ts
type Cmd = ...
  | { cmd: "set_emulation"; ids: string[]; emulation: EmuReq | null }   // null = off; bulk
  | { cmd: "set_user_agent"; scope: "all" | "tabs" | "session"; ids?: string[]; session_id?: string; user_agent?: string | null }
  | { cmd: "session_export"; id: string; path?: string; passphrase?: string; plaintext?: boolean;
      include?: { cookies?: boolean; tabs?: boolean; local_storage_origins?: string[] } }
  | { cmd: "session_import"; path: string; passphrase?: string; into_session_id?: string; confirm?: boolean }
  | { cmd: "cookies_export"; session_id: string; format: "netscape" | "json"; path?: string }
  | { cmd: "cookies_import"; session_id: string; format: "netscape" | "json"; path: string }
  | { cmd: "pick_file"; purpose: "export" | "import"; filters?: { name: string; extensions: string[] }[] };
type Msg = ... | { type: "file_picked"; purpose: "export" | "import"; path: string | null };  // null = cancelled
interface EmuReq { preset?: string; width?: number; height?: number; device_scale_factor?: number;
  mobile?: boolean; user_agent?: string | null; rotate?: boolean }
interface Emulation { name: string; width: number; height: number; device_scale_factor: number;
  mobile: boolean; user_agent: string | null; landscape: boolean }   // Tab.emulation (null/absent = off), persisted
// Settings.user_agent?: string | null  -- global default UA
```

- **Emulation.** `preset` ids: `iphone-15` (393x852 @3), `iphone-se` (375x667 @2), `pixel-8` (412x915 @2.625),
  `galaxy-s23` (360x780 @3), `ipad-air` (820x1180 @2), `ipad-pro` (1024x1366 @2), `laptop-1366`, `desktop-1920`,
  `4k` (3840x2160). Mobile presets enable touch (`pointer: coarse`) and set the device UA. Without `preset`, the tab's
  current emulation is the base, so `{rotate:true}` alone rotates; with neither, `width` and `height` are required
  (custom, 50-10000 px, scale 0.5-8). The page view keeps its allotted size: the page is laid out at the emulated
  size inside it (a UI may draw a device frame from `Tab.emulation`). Re-applied at every view creation (before the
  first load). Clearing a background tab takes effect when it is next shown.
- **User-Agent precedence:** tab condition (`net_conditions.user_agent` / scope `tabs`) > tab emulation device UA >
  session UA (scope `session`) > global `Settings.user_agent` (scope `all`) > engine default. `null`/`""` clears.
- **Export/import** results arrive as a toast (path, counts). Over automation (`session_export`, `session_import`,
  `cookies_export`, `cookies_import`) the reply carries `path`, `cookies`, `tabs`, `failed`, `session_id`, `message`.
  Export: `passphrase` (>= 8 chars) is required unless `plaintext:true` (the toast then warns that the file is unencrypted).
  `path` must be absolute, end in `.flux-session` / `.txt` / `.json`, in an existing folder outside the WebView2 data
  folder; it is never overwritten. Default: `<data root>/exports/`. Import always creates a new session unless
  `into_session_id` and `confirm:true` are both given. `local_storage_origins` is rejected (not implemented).
  `pick_file` is chrome-only (refused over automation). Format and threat model: [SESSION_IO.md](SESSION_IO.md).

## Shields and privacy (docs/PRIVACY.md)

```ts
// Settings.shields  { enabled, cosmetic, lists: { id, enabled, name?, last_updated?, rules?, error? }[] }
//   list ids: easylist, easyprivacy, ublock-filters, ublock-privacy, peter-lowe, easylist-cookie (off by default).
//   name/last_updated (ms)/rules/error are status filled by Rust; a patch only needs { id, enabled }.
// Settings.privacy  { block_3p_cookies, tracking_strict, https_upgrade, strip_params, webrtc_protect, gpc, password_save }
//   block_3p_cookies needs a restart (browser argument). password_save=false disables password save and autofill.
// Tab.shield_blocked: number               requests blocked on the page currently in the tab (restarts per document)
// Session.shields: boolean | null          per-session override of Settings.shields.enabled
// State.shield_stats { total_blocked (since app start), per_tab: { [tab_id]: number } }
// State.shield_sites_disabled: string[]    hosts (and their subdomains) with shields down; persisted
// NetEntry.blocked_by_shield: boolean      (net log, capture on)
type ShieldCmd =
  | { cmd: "shield_site"; host: string; enabled: boolean }          // shields down/up for a host
  | { cmd: "shield_update_lists" }                                  // download enabled lists now, rebuild engine
  | { cmd: "shield_session"; session_id: string; enabled: boolean | null }; // null = follow global
```
`set_settings` accepts `{ shields: { enabled?, cosmetic?, lists?: {id, enabled}[] }, privacy: { ...booleans } }`; unknown keys
or list ids are rejected. Changing the enabled lists triggers a background rebuild. Site and session changes apply from the next navigation.

## Chrome extensions (docs/EXTENSIONS.md)

```ts
// State.extensions: ExtInfo[]   { id, name, version, description, mv, source: "store"|"file"|"unpacked", icon (data: URI|null),
//                                 has_popup, has_click (button without a popup whose click reaches the extension), has_options, enabled, pinned, off_sessions: session_id[],
//                                 compat: "full"|"partial"|"limited", reasons: string[], native_messaging }
// State.ext_prompt: ExtPrompt | null  review of a package waiting for confirmation
//                                 { key, name, version, source, update, icon, permissions, hosts, compat, reasons, native_messaging }
type ExtCmd =
  | { cmd: "ext_install_store"; input: string }              // Web Store link or 32-letter id; downloads, verifies, sets ext_prompt
  | { cmd: "ext_install_file"; path: string | null }         // .crx/.zip; null = file dialog
  | { cmd: "ext_load_unpacked"; path: string | null }        // Developer Mode (unpacked toggle); absolute folder with manifest.json, no symlink; null = folder dialog
  | { cmd: "ext_confirm"; key: string; accept: boolean }     // answer to ext_prompt (field is `key`: `token` is the automation auth)
  | { cmd: "ext_set_enabled"; id: string; enabled: boolean }
  | { cmd: "ext_set_session"; id: string; session_id: string; enabled: boolean } // per-account switch
  | { cmd: "ext_pin"; id: string; pinned: boolean }
  | { cmd: "ext_remove"; id: string }
  | { cmd: "ext_update" }                                    // check the Web Store now
  | { cmd: "ext_popup_warm" }                                // pointer rests on an extension button: prepare an empty hidden view (no extension code runs); dropped after 10 s
  | { cmd: "ext_popup"; id: string; x: number; y: number; focus?: boolean }   // x = right edge, y = bottom of the toolbar button (logical px); same id again closes. With has_click it delivers the click instead
  | { cmd: "ext_close_popup" }
  | { cmd: "ext_options"; id: string };                      // options page in a new tab of the active account
```
Failures arrive as `toast` messages. Popups are native views without IPC. A popup is loaded out of sight and shown once,
at its measured size (or the size it had last time); later size changes follow the content. It takes the keyboard only with
`focus` (opened with the keyboard) or when it has a text field ready: to extensions, the focused view is "the current tab", which
must stay the page.

## Tab patches and native shortcuts (performance)

```ts
// UI -> Rust: opt in to deltas. Without `patches: true` every change is still a full "state" push.
{ cmd: "ready", patches?: boolean }
// Rust -> UI: high-frequency tab events (title, url, loading state, favicon, back/forward) after the 150 ms debounce.
{ type: "tab_patch"; id: string; fields: Partial<Pick<Tab, "url" | "title" | "favicon" | "state" | "can_go_back" | "can_go_forward">> }
```
Contract: a `tab_patch` only ever updates fields of an existing tab (merge `fields` into the tab with that `id`; ignore unknown ids).
Structural changes (tabs/groups/sessions/settings/metrics/net/shield data, window state) and commands that touch anything else
still send the full `state`, which also replaces any patched values. A patch may also carry `shield_blocked`; metrics have their own message.

Native page-focused accelerators arrive as `{ type: "shortcut", action }` and are marked handled (the page does not see them):
`new_tab, reopen_closed, close_tab, next_tab, prev_tab, reload, back, forward, find, focus_address, search_tabs, toggle_dock,
tab_1..tab_9` (handled natively, plus `focus_address` for new_tab) and, forwarded to the UI with chrome focused:
`new_temp (Ctrl+Shift+N), new_same (Ctrl+Shift+S), duplicate (Ctrl+D), pin (Ctrl+Shift+P), focus_search (Ctrl+K / Ctrl+E),
toggle_sidebar (Ctrl+Shift+B), cycle_focus (F6), move_left / move_right (Ctrl+Shift+PageUp / PageDown), new_group (Ctrl+Shift+G),
shortcuts (Ctrl+/), toggle_device (Ctrl+Shift+M), settings (Ctrl+,)`, and `toggle_dock` (Ctrl+Shift+E).

## Memory and task manager (docs/MEMORY.md)
UI -> Rust: `tab_lifecycle {ids, action: trim|freeze|idle|wake}`, `keep_awake {id, on}`, `free_memory_now`, `end_process {pid}`,
`task_manager {on}`, `clear_cache_keep_logins`. `suspend_tabs` still works and now means `idle`.
Rust -> UI (only while `task_manager` is on, every 2 s): `{type:"processes", sampled_at, system:{total_mb, avail_mb}, rows:[{kind:
"browser"|"tab"|"gpu"|"utility"|"extension", pid, mem_mb, cpu, tab_ids?, title?, state?}], saved_mb_est}`. Dev automation:
`{cmd:"processes"}` returns the latest rows.
