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
(`devtools*`), agent_control (`agent_pause`, `window_size`, `agent_answer`, `agents_list`, `agent_stop`, `agent_show`), page_tools
("Page tools" and "Tools for agents and people" below), network_console_panels (`net_capture`, `net_clear`, `net_get`, `net_export_har`, `net_replay`), interceptor
(`net_intercept`, `net_export`), request_rules (`net_rule_*`), api_client (`api_send`), json_view (JSON pages, no command), cookie_tools, responsive_toolbar (`set_emulation`), per_tab_ua,
load_unpacked_extensions, isolated_accounts (`update_session.proxy`). While Developer Mode is off,
`effective()` still has `devtools_shortcut` on (OD-025), so the `devtools*` commands pass in public mode. It has
`isolated_accounts` on whenever the public setting `isolated_tabs` is on (OD-035). `set_user_agent` scope `all` is public
and writes `settings.user_agent`, the same field as `set_settings.user_agent` (validated by `valid_ua`).
`net_export_har` has a new field `confirm: boolean` (default false), required when `include_secrets` is true.
`session_export` only includes cookies when `cookie_tools` is on and never exports private sessions. AI Agent Control
(the automation API and MCP server, docs/MCP.md) is one more switch: `developer.agent_control`, off by default. There is
one build, with no Cargo feature `dev` (OD-021).

## UI → Rust: `window.ipc.postMessage(JSON.stringify(cmd))`

```ts
type SessionMode = "isolated" | "shared" | "existing" | "temporary" | "main"; // main = the session of the main tabs, whichever tab is in front (agents)
type Cmd =
  | { cmd: "ready" }                                   // UI loaded; Rust replies with full state
  | { cmd: "layout"; top: number; left: number; right: number; bottom: number } // page-area insets, logical px
  | { cmd: "cutout"; rects: { x: number; y: number; w: number; h: number; r: number }[] } // window px areas where the chrome shows through the page (max 32)
  | { cmd: "behind" } // take a picture of the visible page: smooth edges and glass for what is drawn over it. Dropped when `cutout` is empty
  | { cmd: "focus_page" }                              // give the keyboard back to the active page
  | { cmd: "overlay"; open: boolean }                  // legacy: hide the whole page view. The UI uses `cutout` instead
  | { cmd: "overlay_commit" }                          // legacy: accepted, does nothing
  | { cmd: "new_tab"; url?: string; mode?: SessionMode; session_id?: string; group_id?: string; background?: boolean; hidden?: boolean } // background: load behind the current tab; hidden: in no tab strip and not saved (agents)
  | { cmd: "agent_pause"; id: string; paused: boolean } // the user takes a tab over from an agent, or hands it back; refused over the automation API
  | { cmd: "window_size"; width: number; height: number } // logical px, 400-7680 x 300-4320 (AI Agent Control)
  | { cmd: "restart" }          // close and start again, for settings that apply at the start; not over automation
  | { cmd: "update_check" }     // look for a new version of Flux now; not over automation
  | { cmd: "default_browser" }  // opens the page of Flux in the settings of Windows (OD-051); not over automation
  | { cmd: "update_install" }   // state "ready" only: closes, updates, starts again; not over automation
  | { cmd: "close_tabs"; ids: string[] }
  | { cmd: "reopen_closed" }
  | { cmd: "activate_tab"; id: string }
  | { cmd: "navigate"; id: string; url: string }      // raw address-bar text; Rust normalizes (search vs URL)
  | { cmd: "back" | "forward" | "stop"; id: string }
  | { cmd: "reload"; id: string; hard?: boolean }      // hard = ignore the cache, until the next navigation of the tab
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
  | { cmd: "history_remove"; id: string }
  | { cmd: "history_remove_site"; url: string }        // every visit of the website of this address, closed tabs too
  | { cmd: "split_make"; ids: string[]; layout: "columns" | "rows" | "main" | "main_right" | "top" | "grid" } // SplitLayout. 2 to 6 tabs side by side (OD-037); each leaves the split it was in. One workspace; the secret profile only among itself. All split_*: never from agents
  | { cmd: "split_add"; tab: string; at: string; side: "left" | "right" | "top" | "bottom" } // `tab` beside `at`; both in one split = the tile moves there
  | { cmd: "split_swap"; tab: string; at: string }     // `tab` takes the place of `at`, which stays open; in one split the two change places
  | { cmd: "split_pick"; layout: SplitLayout; count: number } // a ready arrangement with 2 to 6 places for the tab in front: the tabs of its split, then those used last, then new ones
  | { cmd: "split_take_out"; tab: string }             // the tab stays open; with one left the split ends
  | { cmd: "split_end"; id: string }
  | { cmd: "split_share"; id: string; path: number[]; at: number; by: number | null } // edge after part `at` of the row or column at `path`, by a share of its length; null = all equal
  | { cmd: "split_layout"; id: string; layout: SplitLayout }
  | { cmd: "site_clear"; id: string; history: boolean; data: boolean; answers: boolean } // the website of this tab (OD-044). data: cookies and storage in the session of the tab only, then its open pages load again. answers: permissions, zoom, blocker exceptions (all sessions). Never from agents
  | { cmd: "move_tab"; id: string; index: number; group_id?: string | null }
  | { cmd: "duplicate_tabs" | "suspend_tabs" | "wake_tabs" | "reload_tabs"; ids: string[] }
  | { cmd: "pin_tabs"; ids: string[]; pinned: boolean }
  | { cmd: "icon_tabs"; ids: string[]; icon_only: boolean } // show only the icon; the tab stays where it is
  | { cmd: "tab_icon_background"; ids: string[]; color: string | null } // "#rrggbb" behind the icon of the site; null = none
  | { cmd: "tab_picture"; ids: string[]; show: TabPicture | null } // the picture of these tabs in Ctrl+Tab, on the hover card and in lists; null = the default; not over automation (nor is the setting `private_picture`)
  | { cmd: "tab_convert"; ids: string[]; mode: "main" | "temporary" | "isolated" | "existing"; session_id?: string } // the same page in another session. Within the same workspace it keeps its place, group and split; a tab that goes into or out of a profile changes workspace and keeps neither group nor split (one made private stays where it is). "existing": an isolated session or a profile (`session_id`). Each tab becomes a new one with a new id: nothing of the old session goes along, and what was typed is lost. Web pages and empty tabs only; "isolated" and isolated sessions need `isolated_accounts`; a tab of the secret profile cannot leave it; not over automation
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
  | { cmd: "sign_in_with"; tab: string; session: string | null } // to `sign_in_asks`; null = go on here; a session that was not offered is refused; refused over automation
  | { cmd: "tab_shot" }               // picture of the visible page for the tab hover card; answers with `tab_shot`
  | { cmd: "tab_mem"; id: string }    // memory of the tab's process; answers with `tab_mem`
  | { cmd: "set_tab_dns"; ids: string[]; server: string | null } // per_tab_dns; null = as other tabs; not over automation (docs/NETWORK.md)
  | { cmd: "net_intercept"; id: string; req: InterceptReq } // interceptor; see "Request interceptor" below
  | { cmd: "net_export"; id: string; req_ids: string[]; format: "har" | "json" | "curl" | "csv"; bodies: boolean; secrets: boolean } // interceptor; see "API client" below
  | { cmd: "api_send"; id: number; tab: string | null; request: ApiRequest } // api_client; answers with `api_answer`, see "API client" below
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
  | { type: "sign_in_asks"; items: { tab: string; provider: string; site: string; sessions: string[] }[] } // which session to sign in with (OD-042); `sessions[0]` = that of the tab; replaces the last list
  | { type: "tab_shot"; id: string; rev: number }    // picture at `/shot/<rev>`, handed out once; none if minimised or no page
  | { type: "tab_mem"; id: string; mb: number; tabs: number } // `tabs` = tabs sharing that process
  | { type: "store_theme"; id: string; url: string } // the Web Store page in front offers a theme, which Flux cannot install
  | { type: "net_held"; tab_id: string; on: boolean; pattern: string | null; responses: boolean; all: boolean; items: HeldItem[];
      log: PastItem[] }  // what went through, newest first, at most 100 per tab, memory only
  | { type: "net_resent"; tab_id: string; request_id: string; error?: string; status?: number;
      headers?: [string, string][]; body?: string; truncated?: boolean; binary?: boolean }  // answer to `resend`; the body is cut at 200000 characters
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
  url: string; title: string; custom_title: string | null; favicon: string | null; icon_background?: string | null;
  state: TabState; pinned: boolean; can_go_back: boolean; can_go_forward: boolean; last_active_at: number;
  zoom?: number | null;          // page zoom of the tab now (1.0 = 100%)
  net_capture: boolean; net_conditions_active: boolean;
  net_conditions?: object | null; // docs/NETWORK.md
  user_agent?: string | null;    // set for this tab alone
  net_held?: number | null;      // interceptor on: how many requests wait; null = off
  shield_blocked: number; emulation?: Emulation | null;
  keep_awake: boolean;
  news?: boolean;                // something new arrived since the user last looked (a page notification, or "(3) WhatsApp" in the title of a messaging tab). Live, never saved; off while the rule of the profile is Off. Cleared when the tab is shown. Locked tabs: only with notify_locked (`lock_secret_but`, browser.rs)
  sleep_after?: number | null;   // minutes in the background until it sleeps; null = as the memory saver says
  thumb?: string | null;         // data URL, idle tabs only, never saved; at most 24 px wide with "blur", none with "hide"
  picture?: TabPicture | null;   // chosen for this tab; null = "show", or `interface.private_picture` in private tabs and the secret profile
  audible: boolean; muted: boolean;
  error?: null | "offline" | "not_found" | "refused" | "timeout" | "failed" | "blocked" | "network_blocked" | `http_${number}`; }
interface Group { id: string; workspace_id: string; name: string; color: string; collapsed: boolean; }
interface Session { site?: string | null; // the website of an isolated session, set by Rust from the first page it opens (OD-039)
  id: string; name: string; profile: string; color: string | null; temporary: boolean;
  created_at: number; last_used_at: number; user_agent?: string | null; proxy?: string | null;
  shields?: boolean | null;
  dns_server?: string | null; home?: string | null; } // made by `set_tab_dns`: its server, and the session its tabs came from
interface Workspace { id: string; name: string; }
interface Settings { theme: "system" | "light" | "dark"; dark_shade: "grey" | "dark" | "black" /* how dark the dark theme is; default "dark" */; tab_mode: "normal" | "compact" | "dots";
  default_session_mode: "isolated" | "shared"; // no longer shown; a new tab is always a main one (OD-039). Counts only for an agent that names no mode
  perf_mode: "eco" | "balanced" | "performance";
  max_live_webviews: number; suspend_after_min: number; dot_size: number; group_line_px: number;
  search_url: string;
  never_ask: PermissionKind[];  // refused without a question, except where the user allowed it (OD-041)
  mail_links: string;           // mailto: links: "ask" = app of Windows, "off", or an https address with one {url}
  phone_links: "ask" | "off";   // tel: links
  ask_session: boolean;         // ask which session to sign in with (OD-042), default on. Agents can change none of these four
  ext_share: boolean;           // `ext_copy_data` allowed (OD-049), default off. Agents cannot change it
  isolated_tabs: boolean;       // isolated tabs and sessions without Developer Mode, off by default (OD-035); a patch with
                                // developer.isolated_accounts = false turns it off too
  developer_mode: boolean;      // Developer Mode master switch, off by default (OD-019)
  developer: DeveloperSettings; // one switch per feature; all read as off while developer_mode is off
  proxy?: string | null;        // global proxy for the default environment; applied at next start (toast says so)
  https_upgrade: boolean; show_bookmarks_bar: boolean; // bookmarks bar default true
  auto_update: boolean;         // default true; agents cannot change it (docs/AUTO_UPDATE.md)
  agent_rules: AgentRules;      // see "Agents"; a patch may carry any part; agents cannot change it
  devtools_side: "right" | "bottom" | "left" | "window"; // default "right"
  devtools_esc: boolean;        // Esc closes the DevTools that have the keyboard; default on (devdock.rs)
  dns_server?: string | null;   // DNS-over-HTTPS https:// address, null/"" clears; after a restart (docs/NETWORK.md)
  user_agent?: string | null;   // overall User-Agent (null/"" clears)
  site_user_agents: { site: string; ua: string }[]; // at most 200; a patch replaces the list (docs/NETWORK.md)
  user_agents: { name: string; ua: string }[];      // saved ones: at most 20, names 1-40 chars, unique ignoring case
  interface: InterfaceSettings; // window look; a patch may carry any part
  shields: object; privacy: object;     // see "Shields and privacy"
  cache: { smart_clean: boolean; keep_minutes: number; max_mb: number; trim_cachestorage: boolean };
  memory_saver: { mode: "off" | "balanced" | "max" | "custom"; trim_s: number; freeze_s: number; idle_s: number;
    ram_cap_mb: number | null; unload_min: number /* minutes until a paused tab is unloaded in "balanced" and "max"; 0 = never */; never_freeze: string[]; messengers: boolean; share_process: boolean /* tabs of one site and session share a process; needs a restart */; share_auto: boolean /* shared only when it is worth it, decided at start; share_process wins */; habits: boolean /* learn which sites are used daily or never again */; step_aside: boolean /* tabs rest while another program fills the screen */; keep_page: boolean /* Back and Forward from memory, one page kept per tab (OD-043); read at start, needs a restart */ }; } // docs/MEMORY.md
interface InterfaceSettings { corners: "square" | "soft" | "round"; density: "compact" | "normal" | "roomy";
  tab_width: number;            // 120-360 px, default 240
  motion: "full" | "always" | "less"; // full = as Windows says
  tab_preview: boolean; // picture card on tab hover
  private_picture: TabPicture; // of private tabs and tabs of the secret profile without a choice of their own; default "hide"
  hidden: ("sidebar" | "forward" | "reload" | "star" | "shield" | "extensions" | "device" | "dock" | "session" | "split" | "profiles")[]; // "profiles": Main and each profile side by side, red dot for new messages; hidden = only the profile in front (model.rs HIDEABLE). Default since 0.3.3: device, dock and split, added once for older settings
  pinned: PinnedTool[]; } // developer tools with a button in the main bar; none by default. Settings key is `interface.pinned` (model.rs PINNABLE)
type TabPicture = "show" | "blur" | "hide"; // "hide": no picture is made (`tab_shot` is not answered); "blur": only a tiny one is kept
type PinnedTool = "isolated_tab" | "devtools" | "api" | "agents" | "ask" | "moment" | "check" | "points" | "intercept" | "rules" | "conditions" | "cookies" | "scripts" | "servers";
interface DeveloperSettings { responsive_toolbar: boolean; devtools_shortcut: boolean; dock: boolean;
  network_console_panels: boolean; // Settings label "Network conditions"
  isolated_accounts: boolean;      // "Isolated sessions"
  cookie_tools: boolean; load_unpacked_extensions: boolean; per_tab_ua: boolean; per_tab_dns: boolean; request_rules: boolean; page_tools: boolean;
  interceptor: boolean;            // See and hold requests of a tab, and save them (the Interceptor; OD-034)
  api_client: boolean;             // Requests of your own to an API (the API panel; OD-034)
  json_view: boolean;              // A page that is only JSON is shown as a tree (OD-034)
  agent_control: boolean;          // Settings > Developer > AI Agent Control (docs/MCP.md)
  debug_port: boolean;             // Debugging port for outside Playwright scripts, off by default (OD-022): opens at the next start, for that run
  debug_port_keep: boolean; }      // open it at every start (OD-047)
interface State { workspaces: Workspace[]; active_workspace_id: string;
  groups: Group[];          // ordered
  tabs: Tab[];              // ordered (strip order), all workspaces
  sessions: Session[]; active_tab_id: string | null;
  recently_closed: { url: string; title: string; session_id: string; picture?: TabPicture }[];
  settings: Settings;
  agent?: { exe: string; active: boolean; tabs: Record<string, "working" | "paused">; names?: Record<string, string> /* tab -> name of its agent, only for the UI */ } | null; // tabs under an agent's control, or taken over by the user // set while AI Agent Control is on: exe = this program (setup command); active = an agent sent a command in the last 5 s
  debug_port?: number | null; // the debugging port open in this run; null = none
  restart?: boolean;          // a changed setting counts only after Flux starts again (model.rs `AtStart`): dot on the main menu, "Restart now" at its top
  devtools: string[];         // ids of tabs whose DevTools are docked beside the page; with devtools_side "window", of tabs with an open DevTools window
  window: { maximized: boolean; focused: boolean; fullscreen: boolean };
  net_rules: object[];        // docs/NETWORK.md
  bookmarks: { id: string; url: string; title: string; created_at: number; favicon?: string | null }[];
  history: { id: string; url: string; title: string; at: number }[];
  site_zoom: Record<string, number>;  // host -> zoom, only zoomed hosts
  shield_stats: object; shield_sites_disabled: string[];
  extensions: object[]; ext_prompt: object | null; ext_panel: string | null;  // see "Chrome extensions"
  background_rev: number; glass_on: boolean;
  ua_firefox?: number;     // present Firefox version, for the user agents one can choose (docs/NETWORK.md, User agent precedence)
  update: { current: string; copy: "installed" | "portable" | "source"; // "source" is never updated
    state: "idle" | "checking" | "latest" | "downloading" | "ready" | "error"; version: string | null; percent: number; error: string | null };
  default_browser: "yes" | "no" | null; // Flux opens the links of other programs; null = this copy is not registered (links.rs)
  metrics: { app_mem_mb: number | null; browser_mem_mb: number | null; total_mem_mb?: number | null; live_webviews: number;
    cache_mb?: number | null; cache_freed_mb?: number | null } }
```

```ts
interface Download { id: number; kind: "file" | "extension"; name: string; host: string; received: number; total: number | null;
  state: "in_progress" | "paused" | "completed" | "cancelled" | "failed"; at: number; }
// Tab additions: audible: boolean; muted: boolean. State.window addition: fullscreen: boolean.
// Tab.error: null | "offline" | "not_found" | "refused" | "timeout" | "failed": the main document did not load. "http_403" and so on: an
// error status without a page of the site (the engine would show Edge's). "blocked": stopped by the ad blocker.
// "network_blocked": the DNS server of the network sends the name nowhere (0.0.0.0); comes a moment after "not_found". The chrome draws
// its own page and the native view is hidden until another document arrives, so the error stays while a retry is loading. Certificate errors keep WebView2's own page (null).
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
`about:blank` (start page), `about:settings`, `about:downloads` and `about:sessions` (browser.rs `own_page`) are drawn by the chrome; their tabs show no native view.

Timestamps: unix ms. IDs: UUID v4 strings. Colors: `#rrggbb`.

- `window` actions `drag_resize_n|nw|ne` start an OS resize drag from the top edge/corners (sent by the 4px hit strip at the top of the tab strip when not maximized).

The tab switcher (Ctrl+Tab held) is drawn by the chrome from the `flip_*` shortcuts. Its pick ends with `activate_tab` and `focus_page`.

## Request interceptor (behaviour: docs/NETWORK.md)

Switch: `developer.interceptor` (OD-034; it was `request_rules` before). `net_intercept` and `net_export` need it.

```ts
type InterceptReq =
  | { action: "on"; pattern?: string; responses?: boolean; all?: boolean } // defaults "*", false, false
  | { action: "off" }
  | { action: "list" }                                      // UI: answered with `net_held`
  | { action: "get"; request_id: string; include_secrets?: boolean } // UI: answered with `net_held_detail`
  | { action: "continue"; request_id?: string; edit?: HeldEdit }    // no request_id = all, unchanged
  | { action: "abort"; request_id?: string }                        // no request_id = all
  | { action: "resend"; request_id: string; edit?: HeldEdit }        // one of the log, sent again from its page: `net_resent`
  | { action: "clear" }                                              // empty the log
  | { action: "respond"; request_id: string; status?: number; headers?: [string, string][]; body?: string }; // status 200
interface HeldEdit { url?: string; method?: string; headers?: [string, string][]; body?: string; status?: number }
interface HeldItem { request_id: string; url: string; method: string; type: string;
  stage: "request" | "response"; status: number | null; since: number }
interface PastItem { request_id: string; url: string; method: string; type: string; status: number | null;
  outcome: "passed" | "changed" | "answered" | "dropped"; since: number } // `get` works on it too
```
`include_secrets` matters only over automation: without it, headers are redacted there. The UI gets them as they are.

## API client, request export, JSON view (OD-034; behaviour: docs/NETWORK.md)

Switches: `developer.api_client` (`api_send`), `developer.interceptor` (`net_export`), `developer.json_view` (the JSON view, no command).

```ts
interface ApiRequest { method: string; url: string; headers: [string, string][]; body: string | null;
  timeout_s: number; follow: boolean; any_cert: boolean; cookies: boolean }
type Msg = ...
  | { type: "api_answer"; id: number; tab_id: string | null; answer: ApiAnswer }  // same id as `api_send`; answer: status and reason, headers, body, size, hops, picture, or `error`
```

- `api_send.tab` names the tab whose session, proxy and (if `cookies`) cookies the request uses. The request goes out from Flux, not from the page.
- `net_export` writes the picked requests (`req_ids`) to the Downloads folder in one of four formats. `secrets: false` leaves out cookies and sign-in headers.
- Refused for private tabs and the secret profile.
- The JSON view is started by Rust (`json_page`) in a world of its own. It runs only on pages whose type is JSON.
- The list of checks and what the API client refuses: [NETWORK.md](NETWORK.md#api-client).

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

## Profiles (OD-028, OD-030; behaviour: docs/SESSION_MANAGEMENT.md)

A profile is a session with a workspace of its own (`Session.space`). At most one is the secret one (`space.secret`). All of these
are refused over the automation API. While the secret profile is locked, Rust sends its tabs without address, title and icon
(`Tab.locked`), and refuses every command that names one, except `activate_tab`, `close_tabs`, `move_tab`, `pin_tabs`, `icon_tabs`, `delete_session`, and `tabs_to_main` with `main: false`.

```ts
type ProfileSpace = { workspace_id: string; ua_fixed: boolean; notify: boolean; avatar?: string | null; icon?: IconRule | null; secret: SecretSpace | null };
type IconRule = "always" | "news" | "never"; // the picture in the toolbar: always, only while something new waits, never. The profile in front keeps its picture. None = always (with more than four pictures: "news", but Main and the secret one always)
type SecretSpace = { notify_locked: boolean; lock_after_min: number; disabled: boolean; locked: boolean };
type ProfileCmd =
  | { cmd: "profile_create"; name: string; color: string | null; user_agent: string | null; ua_fixed: boolean; notify: boolean;
      avatar: string | null; secret?: { password: string; notify_locked: boolean; lock_after_min: number } }
  | { cmd: "profile_update"; id: string; name?: string; color?: string; user_agent?: string | null; ua_fixed?: boolean;
      notify?: boolean; notify_locked?: boolean; lock_after_min?: number; avatar?: string }  // avatar "" = the first letter
  | { cmd: "profile_icon"; id: string | null; show: IconRule } // null = the main tabs (`Settings.interface.main_icon`). Works on the locked secret profile too: it only changes what the toolbar shows. No answer
  | { cmd: "profile_switch"; id: string | null }          // null = the main tabs
  | { cmd: "tabs_to_main"; ids: string[]; main: boolean } // show tabs of a profile among the main ones, or send them back. The UI drags one or several tabs (Ctrl/Shift+click) onto the Main picture or back onto their profile; same command
  | { cmd: "profile_lock" }
  | { cmd: "profile_unlock"; password: string; open: boolean } // open = go to its tabs
  | { cmd: "profile_disable"; password: string }
  | { cmd: "profile_password"; old: string; new: string };
type Msg = ... | { type: "profile_result"; ok: boolean; error?: string | null }; // to create, update, unlock, disable, password
// unlock: ok = the PIN was right. Its files are decrypted after that; if this fails, a toast says so and it is locked again.
```

`Settings.interface` has `main_color` (`#rrggbb`), `main_avatar` and `main_icon` (`IconRule`, set by `profile_icon` only) for the main tabs, `toast_place` (`top_left`, `top`,
`top_right`, `bottom_left`, `bottom`, `bottom_right`; default `bottom_right` since 0.3.3, and a stored `top_right` from before becomes that once), `toast_stay` (`short`, `normal`, `long`) and `tab_switch` (Ctrl+Tab: `order`, `recent`, `off`; default `order` since 0.3.1, and a stored `recent` from before becomes `order` once, `v` marks that). `Settings.accent == "default"`
means the colour of the profile in front.

## Page tools (switch `developer.page_tools`; refused for locked tabs)

```ts
type ToolCmd =
  | { cmd: "snippet_run"; id: string; code: string }   // in the page itself, as in the DevTools console; at most 256 KB, 30 s; answers with `snippet_result`
  | { cmd: "page_check"; id: string }                  // reads the page in a world of its own; answers with `page_check`
  | { cmd: "page_check_show"; id: string; at: number } // scroll to an element of the last check and mark it for 2 s
  | { cmd: "site_reset"; id: string }                  // cookies, storage and service workers of the origin in this session, then a reload without the cache
  | { cmd: "local_servers" };                          // answers with `local_servers`
type Msg = ...
  | { type: "snippet_result"; tab_id: string; ok: boolean; value: string; logs: { level: string; text: string }[]; ms: number }
  | { type: "page_check"; tab_id: string; url: string; error?: string;
      facts: { label: string; value: string; level: "good" | "warn" | "bad" | "info" }[];
      items: { group: "access" | "page" | "speed"; level: "bad" | "warn"; text: string; help: string; at: number[]; count: number }[] }
  | { type: "local_servers"; items: { port: number; process: string; pid: number; open: boolean }[] }; // open = also reachable from the network
// Settings.snippets: { id: string; name: string; code: string }[]   at most 100, names 1..60, all code together at most 64 KB; not over automation
```

## Tools for agents and people (OD-033; agent side: docs/MCP.md)

These are the commands of the chrome. All are refused over the automation API: agents have tools of their own.
Asks, moments, save points and comparison pictures are kept in memory only.

### Point and ask, what just happened, before and after, save points (switch `developer.page_tools`)

```ts
type AskCmd =
  | { cmd: "ask_pick"; id: string }          // the user points at a part of the tab's page (http, https, file; not the secret profile); answers with `ask_picked`
  | { cmd: "ask_pick_end" }                  // stop pointing, drop what was chosen
  | { cmd: "ask_send"; note: string }        // the wish for the chosen part, cut at 4000 characters; empty does nothing; answers with `asks`
  | { cmd: "ask_delete"; ask: number }       // answers with `asks`
  | { cmd: "asks_list" }                     // answers with `asks`
  | { cmd: "moment_rec"; id: string; on: boolean }  // record a tab, or stop and drop what was kept; answers with `moment`
  | { cmd: "moment_get"; id: string; since?: number }  // answers with `moment`; `since`: only frames newer than this (ms)
  | { cmd: "page_compare"; id: string; action: "before" | "after" | "forget"; reload: boolean }  // http(s) only; answers with `page_compare`
  | { cmd: "page_speed"; id: string; reload: boolean }  // http(s) only; answers with `page_speed`
  | { cmd: "point_save"; id: string; name: string | null }   // null = the host; name cut at 60; answers with `save_points`
  | { cmd: "point_restore"; id: string; point: number }      // into this tab; the result is a toast
  | { cmd: "point_delete"; point: number }   // answers with `save_points`
  | { cmd: "points_list" };                  // answers with `save_points`

type Msg = ...
  | { type: "ask_picked"; tab_id: string; picked: { what: string; source: string; selector: string;
      picture: string | null } | null }      // picture: JPEG base64, null if the page holds a password Flux filled in; source: "" = not known
  | { type: "asks"; items: { id: number; tab_id: string; url: string; title: string; note: string; what: string; source: string;
      state: "waiting" | "taken" | "done"; by: string; reply: string; at: number }[] }   // newest first, at most 50
  | { type: "moment"; tab_id: string; on: boolean; now: number;
      events: { at: number; kind: "click" | "typed" | "key" | "sent" | "load" | "loaded" | "error" | "warn" | "log" | "request" | "failed";
        text: string }[];                    // the last 30 s, oldest first
      frames: { at: number; jpeg: string }[] }   // JPEG base64, about one a second, at most 30
  | { type: "page_compare"; tab_id: string; error: string | null;      // when `error` is set, ignore `result`
      result: { text: string; url?: string; at?: number; changed?: boolean; percent?: number;
        regions?: { x: number; y: number; w: number; h: number; what: string }[]; better?: string[]; worse?: string[];
        picture?: string | null; before_at?: number; numbers?: object } | null }   // picture: PNG base64
  | { type: "page_speed"; tab_id: string; error: string | null;
      result: { url: string; text: string; facts: { label: string; value: string; level: "good" | "warn" | "bad" | "info" }[];
        items: { what: string; cost: string; fix: string; at: string[] }[] } | null }   // worst first, at most 10
  | { type: "save_points"; items: { id: number; name: string; url: string; at: number; cookies: number; stored: number }[] };
      // the user's own only, newest first; no cookie or storage values
```

- **Refused:** `moment_rec` in a private tab (toast). `point_save` and `point_restore` in the secret profile, or outside http(s).
- **Recording:** requests are in it only while Network conditions is on. Typed text is never kept. No pictures while the page
  holds a password Flux filled in.
- **Save points:** cookies of the site, local and session storage, and the address. Not IndexedDB, caches or service workers.
  At most 30, at most 10 MB of storage each. Gone when Flux closes.
- The source file is what the page says about itself. It is known only for some development builds.

### Agents (switch `developer.agent_control`; only the user can send these)

```ts
type AgentCmd =
  | { cmd: "agent_answer"; ask: number; ok: boolean; always?: boolean }  // to `agent_ask`. always = until Flux closes, for this agent, site and kind
  | { cmd: "agents_list" }                               // answers with `agents`
  | { cmd: "agent_stop"; agent: string; paused: boolean } // pause one agent in all its tabs, or let it go on; answers with `agents`
  | { cmd: "agent_show"; id: string };                   // bring a hidden tab into the tab strip and to the front; answers with `agents`

type Msg = ...
  | { type: "agent_ask"; ask: { ask: number; agent: string; site: string; kind: "act" | "script" | "request" | "data";
      what: string; tab_id: string | null; title: string | null } | null }   // one question at a time; null = none. No answer in 60 s = no. `site` "" and `tab_id` null: not about one page, and the yes is for one time
  | { type: "agents";
      items: { id: string; name: string; since: number; last: number; doing: string; count: number; paused: boolean;
        active: boolean;                  // a command in the last 5 s
        tabs: { id: string; title: string; url: string; favicon: string | null; hidden: boolean;
          state: "working" | "paused" | null }[] }[];
      log: { at: number; agent: string; cmd: string; tab_id: string | null; error: string | null;
        title: string | null }[] };       // newest first, at most 300, memory only. Tabs of the secret profile are left out or untitled

interface AgentRules { only: boolean; sites: string[]; ask: boolean; signed_in: boolean; sessions: string[] }  // sessions: ids of the user's sessions agents may use while signed_in is off (at most 100)
// defaults: false, [], false, true, []. sites: "host" (with its subdomains) or "host:port", at most 200; a patch replaces the list.
```

- `name` is what the program calls itself. It is a label, not proof of who it is.
- What the rules do: [MCP.md](MCP.md#safety-rules).
- A headless run (`--headless`) uses `window` with `show` and `hide`.

## Saved passwords (OD-031; behaviour: docs/PRIVACY.md)

`scope` is `""` for the main tabs, else the id of a profile. Every command below is refused over the automation API, and so is
`privacy.password_manager` in `set_settings`. The scope of the secret profile answers only while it is unlocked. A password goes
to the chrome only as the answer to `login_reveal`; it is never in `state`, a log or an error.

```ts
type LoginCmd =
  | { cmd: "logins_list" }                                       // answers with `logins`
  | { cmd: "login_fill"; tab_id: string; scope: string; login_id: string } // only for a login of the open `login_offer`
  | { cmd: "login_save"; ask: number; answer: "save" | "never" | "no"; username?: string }
  | { cmd: "login_put"; scope: string; login_id?: string; url: string; username: string; password?: string } // no password = keep it (login_id only)
  | { cmd: "login_delete"; scope: string; login_id: string }
  | { cmd: "login_reveal" | "login_copy"; scope: string; login_id: string; pin?: string; sure?: boolean }
  | { cmd: "logins_import"; scope: string }                      // file dialog of the system, CSV of Chrome, Edge or Firefox
  | { cmd: "logins_export"; scope: string; pin?: string; sure?: boolean };
type Msg = ...
  | { type: "logins"; items: { id: string; scope: string; origin: string; username: string; created: number; changed: number;
      used: number; never: boolean }[]; error?: string }         // every scope that is open; `never` = do not ask for this site
  | { type: "login_offer"; tab_id: string; rect: { x: number; y: number; w: number; h: number }; insecure: boolean;
      items: { id: string; scope: string; username: string; origin: string; exact: boolean }[] } // the field in focus, window logical px; no items = close it
  | { type: "login_ask"; ask: number | null; tab_id: string; origin: string; username: string; update: boolean } // null = withdrawn
  | { type: "login_revealed"; login_id: string; password: string }
  | { type: "login_result"; op: string; ok: boolean; error?: string; need?: "sure" | "pin"; added?: number; updated?: number; skipped?: number };
```

Showing, copying and exporting ask Windows Hello first. `need: "sure"` = Windows has no such check here: ask the user, then send
the command again with `sure: true`. `need: "pin"` = the secret profile wants its password. A check counts for two minutes.

## Shields and privacy (docs/PRIVACY.md)

```ts
// Settings.shields  { enabled, cosmetic, lists: { id, enabled, name?, last_updated?, rules?, error? }[] }
//   list ids: easylist, easyprivacy, ublock-filters, ublock-privacy, peter-lowe, easylist-cookie (off by default).
//   name/last_updated (ms)/rules/error are status filled by Rust; a patch only needs { id, enabled }.
// Settings.privacy  { block_3p_cookies, tracking_strict, https_upgrade, strip_params, webrtc_protect, gpc, password_save, password_manager }
//   block_3p_cookies needs a restart (browser argument). password_save = the engine's own autofill of addresses and cards; its password saving is always off. password_manager = Flux saves and fills passwords.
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
//                                 has_popup, has_click (button without a popup whose click reaches the extension), has_options, enabled, pinned, off_sessions: session_id[], copied: session_id[] (sessions that got what it saved in Main, until `ext_revoke_data`),
//                                 isolated: "needed"|"always"|"click" (when it runs in isolated sessions and profiles, OD-047), wakes: "everywhere"|"logins"|"sites"|"click" (what starts it there by itself), waiting: session_id[] (isolated sessions and profiles where it has not started),
//                                 sites: string[] (works on these websites only, and runs in a session only while one of them is open there; [] = all),
//                                 shortcuts: { name, title, key }[] (key "" = none),
//                                 compat: "full"|"partial"|"limited", reasons: string[], native_messaging }
// State.ext_prompt: ExtPrompt | null  review of a package waiting for confirmation
//                                 { key, name, version, source, update, icon, permissions, hosts, compat, reasons, native_messaging }
// State.ext_panel: string | null    id of the extension whose side panel belongs beside the tab in front
type ExtCmd =
  | { cmd: "ext_install_store"; input: string }              // Web Store link or 32-letter id; downloads, verifies, sets ext_prompt
  | { cmd: "ext_install_file"; path: string | null }         // .crx/.zip; null = file dialog
  | { cmd: "ext_load_unpacked"; path: string | null }        // Developer Mode (unpacked toggle); absolute folder with manifest.json, no symlink; null = folder dialog
  | { cmd: "ext_confirm"; key: string; accept: boolean }     // answer to ext_prompt (field is `key`: `token` is the automation auth)
  | { cmd: "ext_set_enabled"; id: string; enabled: boolean }
  | { cmd: "ext_set_session"; id: string; session_id: string; enabled: boolean } // per-account switch
  | { cmd: "ext_set_isolated"; id: string; mode: "needed" | "always" | "click" } // also makes it wait again where it was only started on demand. Refused over the automation API (automation.rs): only the user chooses where extensions run
  | { cmd: "ext_set_sites"; id: string; sites: string[] }     // the only websites it works on, subdomains included; [] = all. Addresses are cut down to their host, at most 100. Refused over automation
  | { cmd: "ext_set_key"; id: string; name: string; key: string } // keys of a shortcut, "Ctrl+Shift+Y"; "" = none. Refused with a message when Flux or another extension has them, and over automation
  | { cmd: "ext_ask_key"; on: boolean }                      // the page waits for the keys of a shortcut: they reach it and do nothing else. Refused over automation
  | { cmd: "ext_copy_data"; id: string; session_id: string } // what it saved in Main (`storage.local` and `storage.sync`) replaces what it saved in this session, then it is started again; refused where it is switched off. Needs the setting `ext_share`. Refused for Main, private sessions and a locked profile; refused over automation. Result: a toast
  | { cmd: "ext_revoke_data"; id: string; session_id: string } // empties what it saved in a session of `copied`; Main keeps its own. Works with `ext_share` off. Refused over automation. Result: a toast
  | { cmd: "ext_reload"; id: string }                        // off and on again in every account where it runs now. What it saved stays, what it keeps in memory goes. Result: a toast
  | { cmd: "ext_pin"; id: string; pinned: boolean }
  | { cmd: "ext_remove"; id: string }
  | { cmd: "ext_update" }                                    // check the Web Store now
  | { cmd: "ext_popup_warm" }                                // pointer rests on an extension button: prepare an empty hidden view (no extension code runs); dropped after 10 s
  | { cmd: "ext_popup"; id: string; x: number; y: number; focus?: boolean }   // x = right edge, y = bottom of the toolbar button (logical px); same id again closes. With has_click it delivers the click instead
  | { cmd: "ext_close_popup" }
  | { cmd: "ext_panel_area"; x: number; y: number; w: number; h: number }     // room for that side panel, window logical px; w or h < 1 = none. Refused over automation
  | { cmd: "ext_panel_close" }                               // the panel on screen; its extension cannot bring it back by itself for 30 s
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
| Sent to the UI as `{ type: "shortcut", action }`, chrome focused | `profiles` (Ctrl+Shift+U), `flip_next` / `flip_prev` (Ctrl+Tab / Ctrl+Shift+Tab, once per press; with `tab_switch` "off" Rust runs `next_tab` / `prev_tab` instead), `flip_done` (Ctrl is let go), `new_temp` (Ctrl+Shift+N), `new_same` (Ctrl+Shift+S), `move_left` / `move_right` (Ctrl+Shift+PageUp / PageDown), `group_tabs` (Ctrl+G), `new_group` (Ctrl+Shift+G), `search_tabs` (Ctrl+Shift+A), `focus_address`, `focus_search` (Ctrl+K / Ctrl+E), `cycle_focus` (F6), `find`, `find_next`, `find_prev`, `bookmarks`, `history`, `downloads`, `clear_data`, `task_manager`, `menu`, `settings` (Ctrl+,), `shortcuts` (Ctrl+/, F1), `toggle_dock` (Ctrl+Shift+E), `device_mode` (Ctrl+Shift+M); without a key: `ext_shortcuts`, `extensions` (an extension asked for that page of Chrome) |

## Memory and task manager (docs/MEMORY.md)
UI -> Rust: `tab_lifecycle {ids, action: trim|freeze|idle|wake}`, `keep_awake {id, on}`, `free_memory_now`, `end_process {pid}`,
`task_manager {on}`, `clear_cache_keep_logins`, `tab_sleep {ids, minutes: number|null}`. `suspend_tabs` still works
and now means `idle`. `tab_sleep`: 0 = stays awake, null = as the memory saver says, at most 1440. Times are saved,
except for private tabs.
Rust -> UI (only while `task_manager` is on, every 2 s): `{type:"processes", sampled_at, system:{total_mb, avail_mb}, rows:[{kind:
"browser"|"tab"|"gpu"|"utility"|"extension", pid, mem_mb, cpu, tab_ids?, title?, state?}], saved_mb_est}`. Dev automation:
`{cmd:"processes"}` returns the latest rows.

## Tabs side by side

`State.splits`: `{ id, workspace_id, root }`. A node is `{ tile: { tab } }` or `{ parts: { dir: "row" | "column", parts: [{ share, node }] } }`; the
shares of one row or column add up to 1. While `active_tab_id` is in a split, all its tabs are visible, and `active_tab_id` is the tile with the
keyboard: the address bar, find, zoom and all shortcuts mean it. A click in a page makes it that tile. A locked tab is shown alone.

Rust places the pages, and the chrome draws the same tree with flex boxes and the same sizes (`split.rs`, `split.svelte.ts`): 6 px between two
tiles, and a bar of 28 px at the top of each. `layout` stays the whole page area.
