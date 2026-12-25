# Chrome UI ⇄ Rust IPC contract

Only the chrome WebView (Svelte UI, served from `flux://ui/`) has IPC. Page WebViews never do.
Rust must reject messages whose source URL/origin isn't the chrome origin and any JSON that
doesn't parse into the command enum (`#[serde(tag = "cmd", rename_all = "snake_case", deny_unknown_fields)]`).

## Developer Mode gate (one build)

The developer commands (`devtools`, `devtools_area`, `devtools_close`, `agent_pause`, `window_size`, `net_*`,
`cookies_*`, `cookie_set`, `cookie_delete`, `set_emulation`, `ext_load_unpacked`, `set_user_agent` scopes
`tabs`/`session`, `net_conditions` with `user_agent`, and `update_session` with `user_agent` or `proxy`) now parse in
the public binary too. They are refused at one point
(`Cmd::dev_gate`, called first in `App::cmd`) unless `Settings::effective()` has the matching toggle on; a refused
command is dropped, a warning names only the command, and the UI gets an error toast. Toggles: devtools_shortcut
(`devtools*`), agent_control (`agent_pause`, `window_size`), network_console_panels (`net_*`), request_rules
(`net_rule_*`, `net_intercept`), cookie_tools, responsive_toolbar (`set_emulation`), per_tab_ua,
load_unpacked_extensions, isolated_accounts (`update_session.proxy`). While Developer Mode is off,
`effective()` still has `devtools_shortcut` on (OD-025), so the `devtools*` commands pass in public mode. `set_user_agent` scope `all` is public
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
  | { cmd: "update_check" }     // look for a new version of Flux now; not over automation
  | { cmd: "update_install" }   // state "ready" only: closes, updates, starts again; not over automation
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
  | { cmd: "devtools"; id: string }   // devtools_shortcut. Opens the tab's DevTools; closes them if docked beside it
  | { cmd: "devtools_close"; id: string }
  | { cmd: "devtools_area"; x: number; y: number; w: number; h: number } // room for docked DevTools, window logical px; w or h < 1 = none
  | { cmd: "permission_answer"; id: number; answer: "always" | "visit" | "block" | "dismiss" } // to `permission_asks`; refused over automation
  | { cmd: "tab_shot" }               // picture of the visible page for the tab hover card; answers with `tab_shot`
  | { cmd: "tab_mem"; id: string }    // memory of the tab's process; answers with `tab_mem`
  | { cmd: "net_intercept"; id: string; req: InterceptReq } // request_rules; see "Request interceptor" below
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
  | { type: "permission_asks"; items: PermissionAsk[] } // all open site questions (at most 8 per tab); replaces the last list
  | { type: "tab_shot"; id: string; rev: number }    // picture at `/shot/<rev>`, handed out once; none if minimised or no page
  | { type: "tab_mem"; id: string; mb: number; tabs: number } // `tabs` = tabs sharing that process
  | { type: "store_theme"; id: string; url: string } // the Web Store page in front offers a theme, which Flux cannot install
  | { type: "net_held"; tab_id: string; on: boolean; pattern: string | null; responses: boolean; all: boolean; items: HeldItem[] }
  | { type: "net_held_detail"; tab_id: string; request_id: string; headers: [string, string][]; body: string | null;
      truncated?: boolean; binary?: boolean; no_body?: boolean }  // the last three only for a held response
  // `net_batch`, `net_detail`, `cookies`, `console`: docs/NETWORK.md. `tab_patch`, `processes`, `file_picked`: below.
  | { type: "find_result"; id: string; index: number; count: number }  // index is 1-based; 0 = none
  | { type: "downloads"; items: Download[] }           // Download.kind: "file" | "extension" (a package on its way to the review dialog: cancel only; it leaves the list when it is ready)
                                                     //           // newest first, at most 4 a second; kept in memory only
  | { type: "shortcut"; action: string }               // native-caught accelerator, e.g. "focus_address", "search_tabs", "find"
  | { type: "toast"; level: "info" | "error"; text: string }
  | { type: "confirm_external"; id: string; url: string }; // page tried to open mailto:/tel:; UI shows a dialog

type TabState = "unloaded" | "loading" | "active" | "background" | "trimmed" | "frozen" | "idle" | "suspended"
  | "crashed" | "error";
interface Tab { id: string; workspace_id: string; group_id: string | null; session_id: string;
  url: string; title: string; custom_title: string | null; favicon: string | null;
  state: TabState; pinned: boolean; can_go_back: boolean; can_go_forward: boolean; last_active_at: number;
  zoom?: number | null;          // page zoom of the tab now (1.0 = 100%)
  net_capture: boolean; net_conditions_active: boolean;
  net_conditions?: object | null; // docs/NETWORK.md
  net_held?: number | null;      // interceptor on: how many requests wait; null = off
  shield_blocked: number; emulation?: Emulation | null;
  keep_awake: boolean;
  sleep_after?: number | null;   // minutes in the background until it sleeps; null = as the memory saver says
  thumb?: string | null;         // data URL, idle tabs only, never saved
  audible: boolean; muted: boolean;
  error?: null | "offline" | "not_found" | "refused" | "timeout" | "failed"; }
interface Group { id: string; workspace_id: string; name: string; color: string; collapsed: boolean; }
interface Session { id: string; name: string; profile: string; color: string | null; temporary: boolean;
  created_at: number; last_used_at: number; user_agent?: string | null; proxy?: string | null;
  shields?: boolean | null; }
interface Workspace { id: string; name: string; }
interface Settings { theme: "system" | "light" | "dark"; tab_mode: "normal" | "compact" | "dots";
  default_session_mode: "isolated" | "shared"; perf_mode: "eco" | "balanced" | "performance";
  max_live_webviews: number; suspend_after_min: number; dot_size: number; group_line_px: number;
  search_url: string;
  developer_mode: boolean;      // Developer Mode master switch, off by default (OD-019)
  developer: DeveloperSettings; // one switch per feature; all read as off while developer_mode is off
  proxy?: string | null;        // global proxy for the default environment; applied at next start (toast says so)
  https_upgrade: boolean; show_bookmarks_bar: boolean; // bookmarks bar default true
  auto_update: boolean;         // default true; agents cannot change it (docs/AUTO_UPDATE.md)
  devtools_side: "right" | "bottom" | "left" | "window"; // default "right"
  dns_server?: string | null;   // DNS-over-HTTPS https:// address, null/"" clears; after a restart (docs/NETWORK.md)
  user_agent?: string | null;   // overall User-Agent (null/"" clears)
  site_user_agents: { site: string; ua: string }[]; // at most 200; a patch replaces the list (docs/NETWORK.md)
  user_agents: { name: string; ua: string }[];      // saved ones: at most 20, names 1-40 chars, unique ignoring case
  interface: InterfaceSettings; // window look; a patch may carry any part
  shields: object; privacy: object;     // see "Shields and privacy"
  cache: { smart_clean: boolean; keep_minutes: number; max_mb: number; trim_cachestorage: boolean };
  memory_saver: { mode: "off" | "balanced" | "max" | "custom"; trim_s: number; freeze_s: number; idle_s: number;
    ram_cap_mb: number | null; never_freeze: string[] }; } // docs/MEMORY.md
interface InterfaceSettings { corners: "square" | "soft" | "round"; density: "compact" | "normal" | "roomy";
  tab_width: number;            // 120-360 px, default 240
  motion: "full" | "less"; tab_preview: boolean; // picture card on tab hover
  hidden: ("sidebar" | "forward" | "reload" | "star" | "shield" | "extensions" | "device" | "dock" | "session")[]; }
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
  devtools: string[];         // ids of tabs whose DevTools are docked beside the page
  window: { maximized: boolean; focused: boolean; fullscreen: boolean };
  net_rules: object[];        // docs/NETWORK.md
  bookmarks: { id: string; url: string; title: string; created_at: number; favicon?: string | null }[];
  history: { id: string; url: string; title: string; at: number }[];
  site_zoom: Record<string, number>;  // host -> zoom, only zoomed hosts
  shield_stats: object; shield_sites_disabled: string[];
  extensions: object[]; ext_prompt: object | null;  // see "Chrome extensions"
  background_rev: number; glass_on: boolean;
  update: { current: string; copy: "installed" | "portable" | "source"; // "source" is never updated
    state: "idle" | "checking" | "latest" | "downloading" | "ready" | "error"; version: string | null; percent: number; error: string | null };
  metrics: { app_mem_mb: number | null; browser_mem_mb: number | null; total_mem_mb?: number | null; live_webviews: number;
    cache_mb?: number | null; cache_freed_mb?: number | null } }
```

```ts
interface Download { id: number; kind: "file" | "extension"; name: string; host: string; received: number; total: number | null;
  state: "in_progress" | "paused" | "completed" | "cancelled" | "failed"; at: number; }
// Tab additions: audible: boolean; muted: boolean. State.window addition: fullscreen: boolean.
// Tab.error: null | "offline" | "not_found" | "refused" | "timeout" | "failed": the main document did not load. The chrome draws
// its own page and the native view is hidden until the next navigation. Certificate errors keep WebView2's own page (null).
// Settings.glass?: boolean (default true): liquid glass look. State.glass_on: Windows draws it (11 22H2 or later).
// Settings additions: startup: "restore" | "new_tab"; accent: "default" | "#rrggbb";
//   page_background: "theme" | "#rrggbb" | "grad:<preset>" | "grad:#rrggbb,#rrggbb" | "wall:<preset>"
//     | "live:<id>" (liquid, aurora, silk, stars, tide, bokeh) | "image";
//   new_tab: { search, clock, bookmarks, visited, recent: boolean; dim: number /* 0..80 % shade over a picture */ }
// State.background_rev: number. The user's picture is GET flux://ui/background/<rev> (404 when there is none).
type PermissionKind = "notifications" | "camera" | "microphone" | "location" | "clipboard" | "other";
interface PermissionAsk { id: number; tab: string; origin: string; kind: PermissionKind; private: boolean }
```

**Site questions.** `always` and `block` are kept in the profile. `visit` lasts until the tab leaves the site or closes.
`dismiss` means "not now". A private tab keeps nothing in the profile, so there is no "always" there. One answer
settles every open question with the same tab, origin and kind.

**Page cutouts.** Page views are native windows above the chrome. Instead of hiding a page while a menu, panel, toast or
find bar is open, the UI sends the rectangles it draws over the page and Rust removes them from the page window's region
(`SetWindowRgn`). The page keeps running and stays visible around them, and clicks inside a cutout reach the chrome.
`about:blank` (start page) and `about:settings` are drawn by the chrome; their tabs show no native view.

Timestamps: unix ms. IDs: UUID v4 strings. Colors: `#rrggbb`.

- `window` actions `drag_resize_n|nw|ne` start an OS resize drag from the top edge/corners (sent by the 4px hit strip at the top of the tab strip when not maximized).

## Request interceptor (behaviour: docs/NETWORK.md)

```ts
type InterceptReq =
  | { action: "on"; pattern?: string; responses?: boolean; all?: boolean } // defaults "*", false, false
  | { action: "off" }
  | { action: "list" }                                      // UI: answered with `net_held`
  | { action: "get"; request_id: string; include_secrets?: boolean } // UI: answered with `net_held_detail`
  | { action: "continue"; request_id?: string; edit?: HeldEdit }    // no request_id = all, unchanged
  | { action: "abort"; request_id?: string }                        // no request_id = all
  | { action: "respond"; request_id: string; status?: number; headers?: [string, string][]; body?: string }; // status 200
interface HeldEdit { url?: string; method?: string; headers?: [string, string][]; body?: string; status?: number }
interface HeldItem { request_id: string; url: string; method: string; type: string;
  stage: "request" | "response"; status: number | null; since: number }
```
`include_secrets` matters only over automation: without it, headers are redacted there. The UI gets them as they are.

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
- **User-Agent:** `null`/`""` clears. Which one wins: [NETWORK.md](NETWORK.md#user-agent-precedence).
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
{ type: "tab_patch"; id: string; fields: Partial<Pick<Tab, "url" | "title" | "favicon" | "state" | "can_go_back" | "can_go_forward"
  | "shield_blocked" | "audible" | "muted">> }
```
Contract: a `tab_patch` only ever updates fields of an existing tab (merge `fields` into the tab with that `id`; ignore unknown ids).
Structural changes (tabs/groups/sessions/settings/metrics/net/shield data, window state) and commands that touch anything else
still send the full `state`, which also replaces any patched values. Metrics have their own message.

Native page-focused accelerators are marked handled (the page does not see them). The key map is `map_shortcut`
(`apps/desktop/src/platform.rs`).

| Handled | Actions |
|---|---|
| In Rust | `new_tab` (then sends `focus_address`), `close_tab`, `reopen_closed`, `next_tab`, `prev_tab`, `tab_1..tab_9`, `reload`, `hard_reload`, `back`, `forward`, `home`, `zoom_in`, `zoom_out`, `zoom_reset`, `print`, `save_page`, `view_source`, `bookmark` (Ctrl+D), `duplicate` (Ctrl+Shift+K), `pin` (Ctrl+Shift+P), `mute` (Ctrl+M), `toggle_bookmarks_bar` (Ctrl+Shift+B), `fullscreen`, `close_window` |
| Sent to the UI as `{ type: "shortcut", action }`, chrome focused | `new_temp` (Ctrl+Shift+N), `new_same` (Ctrl+Shift+S), `move_left` / `move_right` (Ctrl+Shift+PageUp / PageDown), `group_tabs` (Ctrl+G), `new_group` (Ctrl+Shift+G), `search_tabs` (Ctrl+Shift+A), `focus_address`, `focus_search` (Ctrl+K / Ctrl+E), `cycle_focus` (F6), `find`, `find_next`, `find_prev`, `bookmarks`, `history`, `downloads`, `clear_data`, `task_manager`, `menu`, `settings` (Ctrl+,), `shortcuts` (Ctrl+/, F1), `toggle_dock` (Ctrl+Shift+E), `device_mode` (Ctrl+Shift+M) |

## Memory and task manager (docs/MEMORY.md)
UI -> Rust: `tab_lifecycle {ids, action: trim|freeze|idle|wake}`, `keep_awake {id, on}`, `free_memory_now`, `end_process {pid}`,
`task_manager {on}`, `clear_cache_keep_logins`, `tab_sleep {ids, minutes: number|null}`. `suspend_tabs` still works
and now means `idle`. `tab_sleep`: 0 = stays awake, null = as the memory saver says, at most 1440. Times are saved,
except for private tabs.
Rust -> UI (only while `task_manager` is on, every 2 s): `{type:"processes", sampled_at, system:{total_mb, avail_mb}, rows:[{kind:
"browser"|"tab"|"gpu"|"utility"|"extension", pid, mem_mb, cpu, tab_ids?, title?, state?}], saved_mb_est}`. Dev automation:
`{cmd:"processes"}` returns the latest rows.
