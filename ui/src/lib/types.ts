export type SessionMode = "isolated" | "shared" | "existing" | "temporary";
export type TabState = "unloaded" | "loading" | "active" | "background" | "suspended" | "trimmed" | "frozen" | "idle" | "crashed" | "error";

export interface Emulation { name: string; width: number; height: number; device_scale_factor: number;
  mobile: boolean; user_agent: string | null; landscape: boolean }
export interface EmuReq { preset?: string; width?: number; height?: number; device_scale_factor?: number;
  mobile?: boolean; user_agent?: string | null; rotate?: boolean }
export type CookieFormat = "netscape" | "json";
/** What the small picture of a tab shows. */
export type TabPicture = "show" | "blur" | "hide";
export interface Tab {
  id: string; workspace_id: string; group_id: string | null; session_id: string;
  url: string; title: string; custom_title: string | null; favicon: string | null;
  state: TabState; pinned: boolean; /** Drawn as its icon alone, where it stands. */ icon_only?: boolean; /** "#rrggbb" behind its icon. */ icon_background?: string | null; /** Chosen for this tab; null = the default (shots.svelte.ts pictureOf). */ picture?: TabPicture | null; can_go_back: boolean; can_go_forward: boolean; last_active_at: number;
  zoom?: number | null;
  /** The request interceptor is on: how many requests wait. */ net_held?: number | null;
  /** User agent set for this tab alone. */ user_agent?: string | null;
  net_capture?: boolean; net_conditions_active?: boolean; net_conditions?: { preset: string; disable_cache: boolean; user_agent: string | null } | null;
  shield_blocked?: number; // requests Shields blocked on the page now loaded
  emulation?: Emulation | null;
  audible?: boolean; muted?: boolean;
  error?: LoadError | null; // the page could not be loaded: the chrome draws ErrorPage
  sleep_after?: number | null; // minutes in the background until it sleeps; null = as the memory saver says
  /** Something new arrived since the user last looked. */ news?: boolean;
  locked?: boolean; // of the locked secret profile: only id, place, pinned and news are true
  keep_awake?: boolean; thumb?: string; // docs/MEMORY.md; thumb = data URL, idle only
}
export interface Group { id: string; workspace_id: string; name: string; color: string; collapsed: boolean }
export interface Session {
  id: string; name: string; profile: string; color: string | null; temporary: boolean;
  created_at: number; last_used_at: number;
  user_agent?: string | null; proxy?: string | null;
  shields?: boolean | null; // Shields override for this session; null = follow global
  /** Made for tabs with a DNS server of their own: that server, and the session they came from. */ dns_server?: string | null; home?: string | null;
  space?: ProfileSpace | null; // a profile: a session with tabs of its own
  site?: string | null; // the website of an isolated tab: the first one it opened
}
export interface ProfileSpace { workspace_id: string; /** The user agent can never be changed again. */ ua_fixed: boolean; notify: boolean; /** A picture of Avatar.svelte; none = the first letter. */ avatar?: string | null; /** None = `iconRule` decides. */ icon?: IconRule | null; secret: SecretSpace | null }
/** When the picture of a profile is in the toolbar: always, only while something new waits, never. */
export type IconRule = "always" | "news" | "never";
/** The lock of the secret profile. `disabled` = shown only in Settings. */
export interface SecretSpace { notify_locked: boolean; /** 0 = only by hand. */ lock_after_min: number; disabled: boolean; locked: boolean }
export interface Workspace { id: string; name: string }
export interface Settings {
  theme: "system" | "light" | "dark"; dark_shade?: "grey" | "dark" | "black"; tab_mode: "normal" | "compact" | "dots";
  default_session_mode: "isolated" | "shared"; perf_mode: "eco" | "balanced" | "performance";
  max_live_webviews: number; suspend_after_min: number; dot_size: number; group_line_px: number;
  search_url: string; https_upgrade: boolean;
  never_ask?: PermissionKind[]; // refused without a question
  ask_session?: boolean; // ask which session to sign in with (default on)
  mail_links?: string; phone_links?: "ask" | "off"; // "ask" = app of Windows, "off", or for mail an https address with {url}
  proxy?: string | null;
  shields?: ShieldSettings; privacy?: PrivacySettings; // docs/PRIVACY.md
  cache?: CacheSettings; memory_saver?: MemorySaverSettings; // docs/EDITIONS.md
  user_agent?: string | null; // global default User-Agent (below session and tab UA)
  site_user_agents?: { site: string; ua: string }[]; // sites that always get this User-Agent
  snippets?: Snippet[];       // scripts of the user (dock, Scripts)
  api_requests?: Snippet[];   // saved requests (dock, API); `code` is an ApiSaved as JSON
  api_vars?: string;          // "name=value" lines for {{name}} in them
  user_agents?: NamedUa[];    // saved User-Agents (Settings > User agents); at most 20, names unique
  developer_mode?: boolean;   // Developer Mode master switch (off by default)
  /** Developer sub-settings. Each one is a separate tool; all are ignored while developer_mode is off. */
  developer?: DeveloperSettings;
  agent_rules?: AgentRules;
  startup?: "restore" | "new_tab"; // which tabs open when Flux starts
  page_background?: string;        // see background.ts: "theme" | "#rrggbb" | "grad:…" | "wall:…" | "image"
  glass?: boolean;                 // liquid glass look (default on)
  accent?: string;                 // "default" | "#rrggbb"
  interface?: InterfaceSettings;
  new_tab?: NewTabSettings;
  dns_server?: string | null;      // DNS-over-HTTPS address; null = as Windows says (after a restart)
  devtools_side?: DevtoolsSide;    // where the DevTools of a tab open (default "right")
  devtools_esc?: boolean;          // Esc closes the DevTools that have the keyboard (default on)
  ext_share?: boolean;             // extensions may take their data from Main into another session (default off)
  isolated_tabs?: boolean;         // isolated tabs without Developer Mode (default off)
  auto_update?: boolean;           // look for new versions of Flux and fetch them (default on)
  show_bookmarks_bar?: boolean;   // Bookmarks bar under the address bar (default on; Ctrl+Shift+B)
}
/** What the new tab page shows. dim = % shade over the user's own picture. */
/** Flux's own version. copy: "source" is never updated. state "ready": the new version is used after a restart. */
export interface UpdateView { current: string; copy: "installed" | "portable" | "source";
  state: "idle" | "checking" | "latest" | "downloading" | "ready" | "error"; version: string | null; percent: number; error: string | null }
/** What can be hidden from the bars. */
export type BarButton = "sidebar" | "forward" | "reload" | "star" | "shield" | "extensions" | "device" | "dock" | "session" | "split" | "profiles";
export type PinnedTool = "isolated_tab" | "devtools" | "api" | "agents" | "ask" | "moment" | "check" | "points" | "intercept" | "rules" | "conditions" | "cookies" | "scripts" | "servers";
export interface InterfaceSettings {
  corners: "square" | "soft" | "round"; density: "compact" | "normal" | "roomy"; tab_width: number;
  motion: "full" | "always" | "less"; tab_preview: boolean;
  /** Pictures of private tabs without a choice of their own. */ private_picture: TabPicture;
  /** Where messages appear on the page, and for how long. */ toast_place: "top_left" | "top" | "top_right" | "bottom_left" | "bottom" | "bottom_right"; toast_stay: "short" | "normal" | "long";
  /** Ctrl+Tab: pictures of the tabs, as in the strip or last used first; off = the next tab at once. */ tab_switch: "recent" | "order" | "off";
  /** Of the main tabs; the other profiles have theirs. */ main_color: string; main_avatar: string | null; main_icon?: IconRule | null; hidden: BarButton[];
  /** Developer tools with a button of their own in the main bar. */ pinned: PinnedTool[];
}
/** A request or an answer that waits in the interceptor. */
export interface HeldItem { request_id: string; url: string; method: string; type: string; stage: "request" | "response"; status: number | null; since: number }
/** A request that went through the interceptor, kept to look at, send again or make a rule of. */
export interface PastItem { request_id: string; url: string; method: string; type: string; status: number | null; outcome: "passed" | "changed" | "answered" | "dropped"; since: number }
export interface HeldEdit { url?: string; method?: string; headers?: [string, string][]; body?: string; status?: number }
export type InterceptReq =
  | { action: "on"; pattern: string; responses: boolean; all: boolean } | { action: "off" } | { action: "list" }
  | { action: "get"; request_id: string } | { action: "continue"; request_id?: string; edit?: HeldEdit } | { action: "abort"; request_id?: string }
  | { action: "resend"; request_id: string; edit?: HeldEdit } | { action: "clear" }
  | { action: "respond"; request_id: string; status: number; headers: [string, string][]; body: string };
export interface NewTabSettings { search: boolean; clock: boolean; bookmarks: boolean; visited: boolean; recent: boolean; dim: number }
export type DevtoolsSide = "right" | "bottom" | "left" | "window";
/** A page asks for something: the UI shows the question (docs/IPC.md). */
export interface SignInAsk { tab: string; provider: string; site: string; sessions: string[] } // the first session is the one of the tab
export interface PermissionAsk { id: number; tab: string; origin: string; kind: PermissionKind; private: boolean }
export type LoadError = "offline" | "not_found" | "refused" | "timeout" | "failed" | "blocked" | "network_blocked" | `http_${number}`;
export type PermissionKind = "notifications" | "camera" | "microphone" | "location" | "clipboard" | "downloads" | "files" | "fonts" | "windows" | "midi" | "sensors" | "autoplay" | "other";
export interface SitePermission { origin: string; kind: PermissionKind; state: "allow" | "block" }
export interface NamedUa { name: string; ua: string }
export interface CacheSettings { smart_clean: boolean; keep_minutes: number; max_mb: number; trim_cachestorage: boolean }
export interface MemorySaverSettings { mode: "off" | "balanced" | "max" | "custom"; trim_s: number; freeze_s: number; idle_s: number; /** Minutes before a paused tab is unloaded; 0 = never. */ unload_min: number;
  ram_cap_mb: number | null; never_freeze: string[]; messengers: boolean; share_process: boolean; /** Shared only when it is worth it. */ share_auto: boolean; habits: boolean; step_aside: boolean; /** Back and Forward from memory; needs a restart. */ keep_page: boolean } // docs/MEMORY.md
export interface ShieldList { id: string; enabled: boolean; name?: string; last_updated?: number | null; rules?: number; error?: string | null }
export interface ShieldSettings { enabled: boolean; cosmetic: boolean; lists: ShieldList[] }
export interface PrivacySettings { block_3p_cookies: boolean; tracking_strict: boolean; https_upgrade: boolean;
  strip_params: boolean; webrtc_protect: boolean; gpc: boolean; password_save: boolean; /** Flux saves and fills in passwords. */ password_manager: boolean }
/** One request of the API panel, as it is sent (docs/IPC.md, "API client"). */
export interface ApiRequest { method: string; url: string; headers: [string, string][]; body: string | null; timeout_s: number; follow: boolean; any_cert: boolean; cookies: boolean }
export interface ApiAnswer { error?: string; ms: number; status?: number; reason?: string; url?: string; headers?: [string, string][]; kind?: string; body?: string; size?: number;
  cut?: boolean; broke?: string | null; binary?: boolean; picture?: string | null; hops?: { status: number; url: string }[]; first_ms?: number }
export interface Snippet { id: string; name: string; code: string }
export interface SnippetResult { type: "snippet_result"; tab_id: string; ok: boolean; value: string; logs: { level: string; text: string }[]; ms: number }
export interface PageCheck { type: "page_check"; tab_id: string; url: string; error?: string; facts: { label: string; value: string; level: "good" | "warn" | "bad" | "info" }[];
  items: { group: "access" | "page" | "speed"; level: "bad" | "warn"; text: string; help: string; at: number[]; count: number }[] }
/** What agents may do (OD-033). `only`: nothing but `sites`. */
export interface AgentRules { only: boolean; sites: string[]; ask: boolean; signed_in: boolean; /** Sessions they may use while `signed_in` is off. */ sessions: string[] }
export type AgentRisk = "act" | "script" | "request" | "data";
export interface AgentAsk { ask: number; agent: string; site: string; kind: AgentRisk; what: string; tab_id: string | null; title: string | null }
export interface AgentInfo { id: string; name: string; since: number; last: number; doing: string; count: number; paused: boolean; active: boolean;
  tabs: { id: string; title: string; url: string; favicon: string | null; hidden: boolean; state: string | null }[] }
export interface AgentDid { at: number; agent: string; cmd: string; tab_id: string | null; error: string | null; title: string | null }
/** Point and ask. */
export interface Picked { what: string; source: string; selector: string; picture: string | null }
export interface AskItem { id: number; tab_id: string; url: string; title: string; note: string; what: string; source: string; state: "waiting" | "taken" | "done"; by: string; reply: string; at: number }
export interface MomentEvent { at: number; kind: "click" | "typed" | "key" | "sent" | "load" | "loaded" | "error" | "warn" | "log" | "request" | "failed"; text: string }
export interface Moment { type: "moment"; tab_id: string; on: boolean; now: number; events: MomentEvent[]; frames: { at: number; jpeg: string }[] }
export interface PageCompare { type: "page_compare"; tab_id: string; error: string | null;
  result: { text: string; url?: string; changed?: boolean; percent?: number; regions?: { x: number; y: number; w: number; h: number; what: string }[]; better?: string[]; worse?: string[]; picture?: string | null; before_at?: number } | null }
export interface PageSpeed { type: "page_speed"; tab_id: string; error: string | null;
  result: { url: string; facts: PageCheck["facts"]; items: { what: string; cost: string; fix: string; at: string[] }[] } | null }
export interface SavePoint { id: number; name: string; url: string; at: number; cookies: number; stored: number }
export interface LocalServer { port: number; process: string; pid: number; open: boolean }
/** A saved password without the password. `scope`: "" = the main tabs, else a profile. */
export interface Login { id: string; scope: string; origin: string; username: string; created: number; changed: number; used: number; never: boolean }
export interface LoginOffer { tab_id: string; rect: { x: number; y: number; w: number; h: number }; insecure: boolean; items: { id: string; scope: string; username: string; origin: string; exact: boolean }[] }
export interface LoginAsk { ask: number | null; tab_id: string; origin: string; username: string; update: boolean }
/** set_settings payload: shields/privacy are partial, lists need only { id, enabled }. */
export type SettingsPatch = Omit<Partial<Settings>, "new_tab" | "interface" | "shields" | "privacy" | "cache" | "memory_saver" | "developer" | "agent_rules"> & {
  agent_rules?: Partial<AgentRules>;
  interface?: Partial<InterfaceSettings>;
  new_tab?: Partial<NewTabSettings>;
  cache?: Partial<CacheSettings>; memory_saver?: Partial<MemorySaverSettings>; developer?: Partial<DeveloperSettings>;
  shields?: { enabled?: boolean; cosmetic?: boolean; lists?: { id: string; enabled: boolean }[] };
  privacy?: Partial<PrivacySettings>;
};
export type ExtCompat = "full" | "partial" | "limited";
export type ExtIsolated = "needed" | "always" | "click";
/** Installed Chrome extension (docs/EXTENSIONS.md). */
export interface ExtInfo {
  id: string; name: string; version: string; description: string; mv: number; source: "store" | "file" | "unpacked";
  icon: string | null; has_popup: boolean; has_click?: boolean; has_options: boolean; enabled: boolean; pinned: boolean; off_sessions: string[]; /** Sessions that got what it saved in Main. */ copied: string[];
  /** When it runs in isolated sessions and profiles, what starts it there by itself, and those where it has not started yet. */
  isolated: ExtIsolated; wakes: "everywhere" | "logins" | "sites" | "click"; waiting: string[];
  /** The only websites it works on, and runs for; none = all. */ sites: string[];
  /** Keys as in "Ctrl+Shift+Y"; empty = none. */ shortcuts: { name: string; title: string; key: string }[];
  compat: ExtCompat; reasons: string[]; native_messaging: boolean;
}
/** Permission review before an install/update completes. */
export interface ExtPrompt {
  key: string; name: string; version: string; source: string; update: boolean; icon: string | null;
  permissions: string[]; hosts: string[]; compat: ExtCompat; reasons: string[]; native_messaging: boolean;
}
export interface DeveloperSettings {
  responsive_toolbar: boolean;
  devtools_shortcut: boolean;
  dock: boolean;
  network_console_panels: boolean;
  isolated_accounts: boolean;
  cookie_tools: boolean;
  load_unpacked_extensions: boolean;
  per_tab_ua: boolean;
  page_tools: boolean; per_tab_dns: boolean;
  request_rules: boolean;
  /** See, stop and save the requests of a tab. */ interceptor: boolean;
  api_client: boolean; json_view: boolean;
  /** Programs on this computer may drive Flux (docs/MCP.md). */
  agent_control: boolean;
  /** A debugging port without a password for outside Playwright scripts (OD-022). Applies after a restart. */
  debug_port: boolean; /** Open it at every start, not only at the next one. */ debug_port_keep: boolean;
}
export interface Bookmark { id: string; url: string; title: string; created_at: number; favicon?: string | null }
export interface HistoryEntry { id: string; url: string; title: string; at: number }
export interface Download { id: number; kind: "file" | "extension"; name: string; host: string; received: number; total: number | null;
  state: "in_progress" | "paused" | "completed" | "cancelled" | "failed"; at: number }
/** A rectangle the chrome draws over the page, in window px; `r` = corner radius. */
export interface Hole { x: number; y: number; w: number; h: number; r: number }
/** A tab under an agent's control: the page takes no input from the user, or the user took it over. */
export type AgentMark = "working" | "paused";
export type Range = "last_hour" | "last_day" | "all";

export type SplitSide = "left" | "right" | "top" | "bottom";
export type SplitLayout = "columns" | "rows" | "main" | "main_right" | "top" | "grid";
/** `share`: of the length of its row or column; all of one add up to 1. */
export type SplitNode = { tile: { tab: string } } | { parts: { dir: "row" | "column"; parts: { share: number; node: SplitNode }[] } };
export interface Split { id: string; workspace_id: string; root: SplitNode }

export interface State {
  extensions?: ExtInfo[];
  ext_prompt?: ExtPrompt | null;
  /** The extension whose side panel belongs beside the tab in front. */
  ext_panel?: string | null;
  shield_stats?: { total_blocked: number; per_tab: Record<string, number> };
  shield_sites_disabled?: string[];
  bookmarks?: Bookmark[];
  history?: HistoryEntry[];
  /** Page zoom per host (1 = 100%); only non-default entries. */
  site_zoom?: Record<string, number>;
  workspaces: Workspace[]; active_workspace_id: string; groups: Group[]; tabs: Tab[];
  sessions: Session[]; active_tab_id: string | null;
  /** Tabs shown side by side. */
  splits?: Split[];
  recently_closed: { url: string; title: string; session_id: string; picture?: TabPicture }[];
  settings: Settings;
  update?: UpdateView | null;
  /** Flux opens the links of other programs. null: this copy is not registered with Windows as a browser. */
  default_browser?: "yes" | "no" | null;
  glass_on?: boolean; // the look is on and Windows draws it
  ua_firefox?: number;     // present version of Firefox, for the user agents one can choose
  background_rev?: number; // the user's picture is /background/<rev>; 0 = none
  window?: { maximized: boolean; focused: boolean; fullscreen?: boolean };
  net_rules?: NetRule[];
  /** Set while agent control is on: this program (for the setup command), and whether an agent is working now. */
  agent?: { exe: string; active: boolean; tabs?: Record<string, AgentMark>; /** Who works in them. */ names?: Record<string, string> } | null;
  /** Tabs whose DevTools are docked beside the page. */
  devtools?: string[];
  /** The debugging port that is open in this run. */
  debug_port?: number | null;
  /** A changed setting counts only after a restart of Flux. */
  restart?: boolean;
  metrics: { app_mem_mb: number | null; browser_mem_mb: number | null; total_mem_mb?: number | null; live_webviews: number; cache_mb?: number | null; cache_freed_mb?: number | null };
}

export type Cmd =
  | { cmd: "ready"; patches?: boolean }
  | { cmd: "layout"; top: number; left: number; right: number; bottom: number }
  | { cmd: "cutout"; rects: Hole[] }
  | { cmd: "behind" }
  | { cmd: "focus_page" }
  | { cmd: "pick_background" }
  | { cmd: "permissions_list" }
  | { cmd: "permission_set"; origin: string; kind: PermissionKind; state: "allow" | "block" | "ask" }
  | { cmd: "new_tab"; url?: string; mode?: SessionMode; session_id?: string; group_id?: string; background?: boolean }
  | { cmd: "agent_pause"; id: string; paused: boolean }
  | { cmd: "window_size"; width: number; height: number }
  | { cmd: "update_check" } | { cmd: "update_install" } | { cmd: "default_browser" } | { cmd: "restart" }
  | { cmd: "close_tabs"; ids: string[] }
  | { cmd: "reopen_closed" }
  | { cmd: "activate_tab"; id: string }
  | { cmd: "navigate"; id: string; url: string }
  | { cmd: "back" | "forward" | "stop"; id: string }
  | { cmd: "reload"; id: string; hard?: boolean }
  | { cmd: "save_page"; id: string }
  | { cmd: "mute_tabs"; ids: string[]; muted: boolean }
  | { cmd: "clear_browsing_data"; range: Range; history: boolean; downloads: boolean; cookies: boolean; cache: boolean }
  | { cmd: "download_action"; id: number; action: "open" | "show" | "pause" | "resume" | "cancel" | "remove" }
  | { cmd: "downloads_clear" }
  | { cmd: "page_zoom"; id: string; step: -1 | 0 | 1 }
  | { cmd: "print_page"; id: string }
  | { cmd: "view_source"; id: string }
  | { cmd: "toggle_fullscreen" }
  | { cmd: "toggle_bookmark"; id: string }
  | { cmd: "remove_bookmark"; id: string }
  | { cmd: "clear_history"; range: Range }
  | { cmd: "history_remove"; id: string }
  | { cmd: "history_remove_site"; url: string }
  | { cmd: "split_make"; ids: string[]; layout: SplitLayout }
  | { cmd: "split_add"; tab: string; at: string; side: SplitSide }
  | { cmd: "split_swap"; tab: string; at: string }
  | { cmd: "split_pick"; layout: SplitLayout; count: number }
  | { cmd: "split_take_out"; tab: string }
  | { cmd: "split_end"; id: string }
  | { cmd: "split_share"; id: string; path: number[]; at: number; by: number | null }
  | { cmd: "split_layout"; id: string; layout: SplitLayout }
  | { cmd: "site_clear"; id: string; history: boolean; data: boolean; answers: boolean }
  | { cmd: "move_tab"; id: string; index: number; group_id?: string | null }
  | { cmd: "duplicate_tabs" | "suspend_tabs" | "wake_tabs" | "reload_tabs"; ids: string[] }
  | { cmd: "pin_tabs"; ids: string[]; pinned: boolean }
  | { cmd: "icon_tabs"; ids: string[]; icon_only: boolean }
  | { cmd: "tab_icon_background"; ids: string[]; color: string | null }
  /** The same page in another session; each tab becomes a new one in its place. */
  | { cmd: "tab_convert"; ids: string[]; mode: "main" | "temporary" | "isolated" | "existing"; session_id?: string }
  | { cmd: "tab_picture"; ids: string[]; show: TabPicture | null }
  | { cmd: "rename_tab"; id: string; title: string | null }
  | { cmd: "assign_group"; ids: string[]; group_id: string | null }
  | { cmd: "create_group"; name: string; color: string; tab_ids?: string[] }
  | { cmd: "update_group"; id: string; name?: string; color?: string; collapsed?: boolean; index?: number }
  | { cmd: "delete_group"; id: string; close_tabs: boolean }
  | { cmd: "create_session"; name: string; color?: string; temporary?: boolean }
  | { cmd: "update_session"; id: string; name?: string; color?: string;
      user_agent?: string | null; proxy?: string | null }
  | { cmd: "delete_session"; id: string }
  | { cmd: "clear_session_data"; id: string }
  | { cmd: "create_workspace"; name: string }
  | { cmd: "update_workspace"; id: string; name: string }
  | { cmd: "delete_workspace"; id: string }
  | { cmd: "switch_workspace"; id: string }
  | { cmd: "set_settings"; settings: SettingsPatch }
  | { cmd: "window"; action: "minimize" | "toggle_maximize" | "close" | "drag" | "drag_resize_n" | "drag_resize_nw" | "drag_resize_ne" | "show" | "hide" }
  | { cmd: "open_external"; id: string; url?: string }
  | { cmd: "devtools" | "devtools_close" | "tab_mem"; id: string }
  | { cmd: "devtools_area"; x: number; y: number; w: number; h: number }
  | { cmd: "permission_answer"; id: number; answer: "always" | "visit" | "block" | "dismiss" }
  | { cmd: "sign_in_with"; tab: string; session: string | null }
  | { cmd: "tab_shot" }
  | { cmd: "tab_sleep"; ids: string[]; minutes: number | null }
  | { cmd: "screenshot"; ids: string[] }
  | { cmd: "find"; id: string; text: string; forward: boolean }
  | { cmd: "find_stop"; id: string }
  // docs/NETWORK.md
  | { cmd: "net_capture"; id: string; on: boolean }
  | { cmd: "net_clear"; id: string }
  | { cmd: "net_get"; id: string; req_id: string; body: boolean }
  | { cmd: "net_export_har"; id: string; include_secrets: boolean; confirm?: boolean }
  | { cmd: "net_replay"; id: string; req_id: string }
  | { cmd: "net_export"; id: string; req_ids: string[]; format: "har" | "json" | "curl" | "csv"; bodies: boolean; secrets: boolean }
  | { cmd: "api_send"; id: number; tab: string | null; request: ApiRequest }
  | { cmd: "net_conditions"; id: string; preset: NetPreset; down_kbps?: number; up_kbps?: number; latency_ms?: number; disable_cache?: boolean; user_agent?: string | null }
  | { cmd: "net_rule_upsert"; rule: NetRule }
  | { cmd: "net_rule_delete"; rule_id: string }
  | { cmd: "net_intercept"; id: string; req: InterceptReq }
  | { cmd: "cookies_list"; session_id: string; url?: string }
  | { cmd: "cookie_set"; session_id: string; cookie: Cookie }
  | { cmd: "shield_site"; host: string; enabled: boolean }
  | { cmd: "shield_update_lists" }
  | { cmd: "shield_session"; session_id: string; enabled: boolean | null }
  | { cmd: "ext_install_store"; input: string }
  | { cmd: "ext_install_file"; path: string | null }
  | { cmd: "ext_load_unpacked"; path: string | null }
  | { cmd: "ext_confirm"; key: string; accept: boolean }
  | { cmd: "ext_set_enabled"; id: string; enabled: boolean }
  | { cmd: "ext_set_session"; id: string; session_id: string; enabled: boolean }
  | { cmd: "ext_set_isolated"; id: string; mode: ExtIsolated }
  | { cmd: "ext_set_sites"; id: string; sites: string[] }
  | { cmd: "ext_set_key"; id: string; name: string; key: string }
  | { cmd: "ext_ask_key"; on: boolean }
  | { cmd: "ext_copy_data"; id: string; session_id: string }
  | { cmd: "ext_revoke_data"; id: string; session_id: string }
  | { cmd: "ext_reload"; id: string }
  | { cmd: "ext_pin"; id: string; pinned: boolean }
  | { cmd: "ext_remove"; id: string }
  | { cmd: "ext_update" }
  | { cmd: "ext_popup_warm" }
  | { cmd: "ext_popup"; id: string; x: number; y: number; focus?: boolean }
  | { cmd: "ext_panel_area"; x: number; y: number; w: number; h: number }
  | { cmd: "ext_panel_close" }
  | { cmd: "ext_close_popup" }
  | { cmd: "ext_options"; id: string }
  | { cmd: "cookie_delete"; session_id: string; name: string; domain: string; path: string }
  | { cmd: "set_emulation"; ids: string[]; emulation: EmuReq | null }
  | { cmd: "set_tab_dns"; ids: string[]; server: string | null }
  | { cmd: "set_user_agent"; scope: "all" | "tabs" | "session"; ids?: string[]; session_id?: string; user_agent?: string | null }
  | { cmd: "session_export"; id: string; path?: string; passphrase?: string; plaintext?: boolean;
      include?: { cookies?: boolean; tabs?: boolean } }
  | { cmd: "session_import"; path: string; passphrase?: string; into_session_id?: string; confirm?: boolean }
  | { cmd: "cookies_export"; session_id: string; format: CookieFormat; path?: string }
  | { cmd: "cookies_import"; session_id: string; format: CookieFormat; path: string }
  // docs/MEMORY.md
  | { cmd: "tab_lifecycle"; ids: string[]; action: "trim" | "freeze" | "idle" | "wake" }
  | { cmd: "keep_awake"; id: string; on: boolean }
  | { cmd: "free_memory_now" } | { cmd: "clear_cache_keep_logins" }
  | { cmd: "end_process"; pid: number } | { cmd: "task_manager"; on: boolean }
  // profiles (OD-028); all but switch, tabs_to_main and lock are answered with `profile_result`
  | { cmd: "profile_create"; name: string; color: string | null; user_agent: string | null; ua_fixed: boolean; notify: boolean; avatar: string | null;
      secret: { password: string; notify_locked: boolean; lock_after_min: number } | null }
  | { cmd: "profile_update"; id: string; name?: string; color?: string; user_agent?: string | null; ua_fixed?: boolean; notify?: boolean; notify_locked?: boolean; lock_after_min?: number; /** "" = the first letter. */ avatar?: string }
  | { cmd: "profile_icon"; id: string | null; show: IconRule }
  | { cmd: "profile_switch"; id: string | null }
  | { cmd: "tabs_to_main"; ids: string[]; main: boolean }
  | { cmd: "profile_lock" }
  | { cmd: "profile_unlock"; password: string; open: boolean }
  | { cmd: "profile_disable"; password: string }
  | { cmd: "profile_password"; old: string; new: string }
  // page tools (docs/IPC.md)
  | { cmd: "snippet_run"; id: string; code: string }
  | { cmd: "page_check" | "site_reset"; id: string }
  | { cmd: "page_check_show"; id: string; at: number }
  | { cmd: "local_servers" }
  | { cmd: "ask_pick"; id: string } | { cmd: "moment_get"; id: string; since?: number } | { cmd: "ask_pick_end" | "asks_list" | "points_list" | "agents_list" }
  | { cmd: "ask_send"; note: string } | { cmd: "ask_delete"; ask: number }
  | { cmd: "moment_rec"; id: string; on: boolean }
  | { cmd: "page_compare"; id: string; action: "before" | "after" | "forget"; reload: boolean } | { cmd: "page_speed"; id: string; reload: boolean }
  | { cmd: "point_save"; id: string; name: string | null } | { cmd: "point_restore"; id: string; point: number } | { cmd: "point_delete"; point: number }
  // agents (OD-033)
  | { cmd: "agent_answer"; ask: number; ok: boolean; always: boolean } | { cmd: "agent_stop"; agent: string; paused: boolean } | { cmd: "agent_show"; id: string }
  // saved passwords (OD-031)
  | { cmd: "logins_list" }
  | { cmd: "login_fill"; tab_id: string; scope: string; login_id: string }
  | { cmd: "login_save"; ask: number; answer: "save" | "never" | "no"; username?: string }
  | { cmd: "login_put"; scope: string; login_id?: string; url: string; username: string; password?: string }
  | { cmd: "login_delete"; scope: string; login_id: string }
  | { cmd: "login_reveal"; scope: string; login_id: string; pin?: string; sure?: boolean }
  | { cmd: "login_copy"; scope: string; login_id: string; pin?: string; sure?: boolean }
  | { cmd: "logins_import"; scope: string }
  | { cmd: "logins_export"; scope: string; pin?: string; sure?: boolean }
  | { cmd: "pick_file"; purpose: "export" | "import"; filters?: { name: string; extensions: string[] }[] };

export type NetPreset = "none" | "offline" | "slow3g" | "fast3g" | "4g" | "custom";
export interface NetEntry {
  req_id: string; method: string; url: string; rtype: string; status: number | null; mime: string | null;
  size: number | null; start_ms: number; ttfb_ms: number | null; total_ms: number | null;
  from_cache: boolean; failed: string | null; blocked_by_shield?: boolean; blocked_by_rule: string | null; mocked_by_rule: string | null;
}
export type NetRuleAction =
  | { kind: "block" } | { kind: "mock"; status: number; headers: [string, string][]; body: string }
  | { kind: "modify_headers" | "modify_response"; set: [string, string][]; remove: string[] }
  | { kind: "redirect"; url: string } | { kind: "delay"; ms: number };
export type RuleScope = { kind: "global" } | { kind: "session"; id: string } | { kind: "tab"; id: string };
export interface NetRule { id: string; scope: RuleScope; enabled: boolean; pattern: string; action: NetRuleAction; by_agent?: boolean }
export interface Cookie {
  name: string; value: string; domain: string; path: string; expires: number | null;
  http_only: boolean; secure: boolean; same_site: "Strict" | "Lax" | "None" | null;
}
export interface NetDetail {
  tab_id: string; entry: NetEntry; req_headers: [string, string][]; res_headers: [string, string][]; curl?: string; fetch?: string;
  req_body?: { text: string; truncated: boolean }; body_error?: string;
  body?: { text?: string; base64?: string; truncated: boolean };
}
// PROPOSED (not in NETWORK.md): console ring buffer entries, streamed like net_batch.
export interface ConsoleEntry { ts: number; level: "log" | "info" | "warn" | "error" | "debug"; text: string; source?: string }

export interface ProcRow { kind: "browser" | "tab" | "gpu" | "utility" | "extension"; pid: number; mem_mb: number; cpu: number;
  tab_ids?: string[]; title?: string; state?: TabState }
export interface Processes { sampled_at: number; system: { total_mb: number; avail_mb: number }; rows: ProcRow[]; saved_mb_est: number }

export type Msg =
  | ({ type: "processes" } & Processes)
  | { type: "state"; state: State; stale?: ("history" | "bookmarks" | "metrics")[] }
  | { type: "metrics"; metrics: State["metrics"] }
  | { type: "permissions"; items: SitePermission[] }
  | { type: "permission_asks"; items: PermissionAsk[] }
  | { type: "sign_in_asks"; items: SignInAsk[] }
  | { type: "tab_shot"; id: string; rev: number }
  | { type: "tab_mem"; id: string; mb: number; tabs: number }
  | { type: "store_theme"; id: string; url: string }
  | { type: "behind"; rev: number }
  | { type: "find_result"; id: string; index: number; count: number }
  | { type: "downloads"; items: Download[] }
  | { type: "tab_patch"; id: string; fields: Partial<Pick<Tab, "url" | "title" | "favicon" | "state" | "can_go_back" | "can_go_forward" | "audible" | "muted" | "shield_blocked" | "error">> }
  | { type: "shortcut"; action: string }
  | { type: "confirm_external"; id: string; url: string }
  | { type: "file_picked"; purpose: "export" | "import"; path: string | null }
  | { type: "profile_result"; ok: boolean; error?: string | null }
  | { type: "api_answer"; id: number; tab_id: string | null; answer: ApiAnswer }
  | SnippetResult | PageCheck
  | { type: "local_servers"; items: LocalServer[] }
  | { type: "agent_ask"; ask: AgentAsk | null } | { type: "agents"; items: AgentInfo[]; log: AgentDid[] }
  | { type: "ask_picked"; tab_id: string; picked: Picked | null } | { type: "asks"; items: AskItem[] }
  | Moment | PageCompare | PageSpeed | { type: "save_points"; items: SavePoint[] }
  | { type: "logins"; items: Login[]; error?: string }
  | ({ type: "login_offer" } & LoginOffer)
  | ({ type: "login_ask" } & LoginAsk)
  | { type: "login_revealed"; login_id: string; password: string }
  | { type: "login_result"; op: string; ok: boolean; error?: string; need?: "sure" | "pin"; added?: number; updated?: number; skipped?: number }
  | { type: "toast"; level: "info" | "error"; text: string }
  | { type: "net_batch"; tab_id: string; entries: NetEntry[] }
  | { type: "net_held"; tab_id: string; on: boolean; pattern: string | null; responses: boolean; all: boolean; items: HeldItem[]; log: PastItem[] }
  | { type: "net_resent"; tab_id: string; request_id: string; error?: string; status?: number; headers?: [string, string][]; body?: string; truncated?: boolean; binary?: boolean }
  | { type: "net_held_detail"; tab_id: string; request_id: string; headers: [string, string][]; body: string | null; binary?: boolean; no_body?: boolean; truncated?: boolean }
  | ({ type: "net_detail" } & NetDetail)
  | { type: "cookies"; session_id: string; cookies: Cookie[] }
  | { type: "console"; tab_id: string; entries: ConsoleEntry[] }; // PROPOSED, see ConsoleEntry

declare global {
  interface Window {
    ipc?: { postMessage(s: string): void };
    __flux?: { receive(msg: Msg): void };
  }
}
