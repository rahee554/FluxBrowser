//! Data model, serialized exactly as docs/IPC.md describes.
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TabState {
    Unloaded,
    Loading,
    Active,
    Background,
    /// Memory target LOW (memory saver); still instant to return to.
    Trimmed,
    /// TrySuspend: JS/timers paused, state kept in memory.
    Frozen,
    /// Hibernated: view destroyed, scroll/form snapshot kept (docs/MEMORY.md).
    Idle,
    Suspended,
    Crashed,
    Error,
}

impl TabState {
    /// Does a WebView exist (or should exist) for a tab in this state?
    pub fn is_live(self) -> bool {
        matches!(
            self,
            Self::Loading
                | Self::Active
                | Self::Background
                | Self::Trimmed
                | Self::Frozen
                | Self::Error
        )
    }

    /// Hidden but with a live view.
    pub fn is_background(self) -> bool {
        matches!(self, Self::Background | Self::Trimmed | Self::Frozen)
    }
}

/// Why a tab's main document did not load (`Tab.error`); the chrome draws the page for it.
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(into = "String")]
pub enum LoadError {
    Offline,
    NotFound,
    Refused,
    Timeout,
    Failed,
    /// The server answered with this error status and no page of its own: the engine would show Edge's.
    Http(u16),
    /// Stopped by the ad blocker (which answers 403).
    Blocked,
    /// The DNS server of the network answers with an address that leads nowhere, as ad blockers in routers do.
    NetworkBlocked,
}

impl From<LoadError> for String {
    fn from(e: LoadError) -> String {
        match e {
            LoadError::Offline => "offline".into(),
            LoadError::NotFound => "not_found".into(),
            LoadError::Refused => "refused".into(),
            LoadError::Timeout => "timeout".into(),
            LoadError::Failed => "failed".into(),
            LoadError::Http(n) => format!("http_{n}"),
            LoadError::Blocked => "blocked".into(),
            LoadError::NetworkBlocked => "network_blocked".into(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Tab {
    pub id: String,
    pub workspace_id: String,
    pub group_id: Option<String>,
    pub session_id: String,
    pub url: String,
    pub title: String,
    pub custom_title: Option<String>,
    pub favicon: Option<String>,
    pub state: TabState,
    pub pinned: bool,
    /// Drawn as its icon alone. Unlike a pinned tab it stays where it is and closes like any other.
    #[serde(default)]
    pub icon_only: bool,
    /// Colour behind the icon, `#rrggbb`: some icons are as dark as the tab.
    #[serde(default)]
    pub icon_background: Option<String>,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    #[serde(default)]
    pub net_capture: bool,
    /// Page zoom of the tab right now (1.0 = 100 %).
    #[serde(default)]
    pub zoom: Option<f64>,
    /// The request interceptor is on in this tab: how many requests wait.
    #[serde(default)]
    pub net_held: Option<u32>,
    /// User agent set for this tab alone (filled from the tab's conditions when sent to the UI, never saved).
    #[serde(default)]
    pub user_agent: Option<String>,
    #[serde(default)]
    pub net_conditions_active: bool,
    #[serde(default)]
    pub net_conditions: Option<serde_json::Value>,
    /// Requests Shields blocked on the page currently loaded in this tab.
    #[serde(default)]
    pub shield_blocked: u32,
    /// Device emulation (None = off). Persisted; re-applied whenever the tab's view is created.
    #[serde(default)]
    pub emulation: Option<Emulation>,
    /// What its picture shows; None = the default (`Browser::picture_of`).
    #[serde(default)]
    pub picture: Option<TabPicture>,
    /// Exempt from the memory saver.
    #[serde(default)]
    pub keep_awake: bool,
    /// Minutes in the background until this tab goes to sleep; None = as the memory saver says.
    #[serde(default)]
    pub sleep_after: Option<u32>,
    /// Thumbnail data URL (~240 px JPEG) of an idle tab; never persisted.
    #[serde(default)]
    pub thumb: Option<String>,
    /// The page is playing sound / the user muted it. Live state, not persisted.
    #[serde(default)]
    pub audible: bool,
    #[serde(default)]
    pub muted: bool,
    /// The main document did not load (filled from `Browser::errors` when sent to the UI).
    #[serde(default, skip_deserializing)]
    pub error: Option<LoadError>,
    /// Something new arrived here since the user last looked (`Browser::set_news`). Live state, not persisted.
    #[serde(default, skip_deserializing)]
    pub news: bool,
    /// Behind the lock of the secret profile: everything else about the tab is left out (`Browser::mask`).
    #[serde(default, skip_deserializing)]
    pub locked: bool,
    pub last_active_at: i64,
}

/// The small picture of a tab: Ctrl+Tab, the hover card, lists.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TabPicture {
    Show,
    /// Only a tiny one is kept, so nothing in it can be read.
    Blur,
    /// None is made.
    Hide,
}

/// Resolved device emulation of one tab (see `net::resolve_emulation`). The page view keeps its size;
/// the page is laid out at `width` x `height` CSS px inside it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Emulation {
    /// Preset id ("iphone-15", ...) or "custom".
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub device_scale_factor: f64,
    pub mobile: bool,
    /// Device User-Agent; wins over the session/global UA, loses to a tab condition UA.
    pub user_agent: Option<String>,
    /// True after a rotate (width/height are swapped).
    pub landscape: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Group {
    pub id: String,
    pub workspace_id: String,
    pub name: String,
    pub color: String,
    pub collapsed: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Session {
    pub id: String,
    pub name: String,
    pub profile: String,
    pub color: Option<String>,
    pub temporary: bool,
    pub created_at: i64,
    pub last_used_at: i64,
    /// Default User-Agent for every tab of this session (CDP override); a tab's own condition wins.
    #[serde(default)]
    pub user_agent: Option<String>,
    /// `http(s)://host:port` or `socks5://host:port`; such sessions run in their own WebView2 environment.
    #[serde(default)]
    pub proxy: Option<String>,
    /// Shields override for this session: None = follow the global switch.
    #[serde(default)]
    pub shields: Option<bool>,
    /// DNS-over-HTTPS server of this session's tabs; like a proxy it needs a WebView2 environment of its own.
    #[serde(default)]
    pub dns_server: Option<String>,
    /// Made for tabs with a DNS server of their own: the session they came from and go back to.
    #[serde(default)]
    pub home: Option<String>,
    /// Set when the session is a profile the user made (OD-028).
    #[serde(default)]
    pub space: Option<ProfileSpace>,
    /// The website of an isolated tab: the first one it opened, without "www.". None for the main session.
    #[serde(default)]
    pub site: Option<String>,
}

impl Session {
    /// Neither private, nor a profile, nor made for a DNS server. The first of these is the main one, the others isolated.
    pub fn may_be_main(&self) -> bool {
        !self.temporary && self.home.is_none() && self.space.is_none()
    }
}

/// What makes a session a profile: tabs of its own, rules of its own, and for the secret one a lock.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ProfileSpace {
    /// Its tabs live in this workspace, unless they were brought to the main one.
    pub workspace_id: String,
    /// The user agent was chosen for good: nothing else sets one, and it cannot be changed later.
    #[serde(default)]
    pub ua_fixed: bool,
    /// Sites in it may show notifications.
    #[serde(default = "yes")]
    pub notify: bool,
    /// One of `AVATARS`; None = the first letter of the name.
    #[serde(default)]
    pub avatar: Option<String>,
    /// When its picture is in the toolbar: one of `ICON_RULES`; None = the interface decides.
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub secret: Option<SecretSpace>,
}

pub const ICON_RULES: &[&str] = &["always", "news", "never"];

/// The lock of the secret profile. The password itself is only kept as a hash, outside the state (secretcmd.rs).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SecretSpace {
    /// Its pages stay open behind the lock, so that they can still say that something is new.
    #[serde(default)]
    pub notify_locked: bool,
    /// Lock after this many minutes without use; 0 = only by hand and when Flux closes.
    #[serde(default)]
    pub lock_after_min: u32,
    /// Switched off: locked, and shown nowhere but in Settings.
    #[serde(default)]
    pub disabled: bool,
    /// Never read from disk: every start begins locked.
    #[serde(skip_deserializing, default = "yes")]
    pub locked: bool,
}

/// Changes to a profile; `None` = as it was.
#[derive(Default, Debug)]
pub struct ProfileUpdate {
    pub name: Option<String>,
    pub color: Option<String>,
    pub user_agent: Option<Option<String>>,
    pub ua_fixed: Option<bool>,
    pub notify: Option<bool>,
    pub notify_locked: Option<bool>,
    pub lock_after_min: Option<u32>,
    /// Empty = the letter again.
    pub avatar: Option<String>,
}

/// The pictures a profile can have. The interface draws them (Avatar.svelte), so both lists are the same.
pub const AVATARS: &[&str] = &[
    "cat",
    "fox",
    "bear",
    "panda",
    "owl",
    "penguin",
    "frog",
    "robot",
    "astronaut",
    "ninja",
    "ghost",
    "work",
    "study",
    "game",
    "coffee",
    "leaf",
    "rocket",
    "cart",
    "music",
];

/// Empty = none. Anything the interface cannot draw is refused.
pub fn valid_avatar(a: &str) -> Result<Option<String>, String> {
    match a {
        "" => Ok(None),
        a if AVATARS.contains(&a) => Ok(Some(a.into())),
        _ => Err("Unknown picture".into()),
    }
}

pub const LOCK_AFTER_MAX: u32 = 24 * 60;

impl ProfileSpace {
    /// Stored options that cannot be read. An unlocked secret profile must never come out of that.
    pub fn unreadable() -> Self {
        Self {
            workspace_id: String::new(),
            ua_fixed: true,
            notify: false,
            avatar: None,
            icon: None,
            secret: Some(SecretSpace {
                notify_locked: false,
                lock_after_min: 0,
                disabled: false,
                locked: true,
            }),
        }
    }
}

impl Session {
    pub fn secret(&self) -> Option<&SecretSpace> {
        self.space.as_ref()?.secret.as_ref()
    }
    pub fn locked(&self) -> bool {
        self.secret().is_some_and(|s| s.locked)
    }
    /// Leaves no trace in lists that are kept: history, closed tabs, bookmarks, zoom, snapshots.
    pub fn discreet(&self) -> bool {
        self.temporary || self.secret().is_some()
    }
    pub fn ua_fixed(&self) -> bool {
        self.space.as_ref().is_some_and(|p| p.ua_fixed)
    }
}

/// Bracketed IPv6, dotted IPv4, or a hostname (labels of [A-Za-z0-9-], not starting/ending with '-').
fn valid_host(h: &str) -> bool {
    if let Some(v6) = h.strip_prefix('[').and_then(|x| x.strip_suffix(']')) {
        return v6.parse::<std::net::Ipv6Addr>().is_ok();
    }
    if h.chars().all(|c| c.is_ascii_digit() || c == '.') {
        return h.parse::<std::net::Ipv4Addr>().is_ok();
    }
    h.len() <= 253
        && h.split('.').all(|l| {
            (1..=63).contains(&l.len())
                && !l.starts_with('-')
                && !l.ends_with('-')
                && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        })
}

/// Validate a proxy URL (no credentials, no path): returns it trimmed. Also guards the browser-args string.
pub fn valid_proxy(p: &str) -> Result<String, String> {
    let p = p.trim();
    let bad = || {
        format!(
            "invalid proxy '{p}': use http://host:port, https://host:port or socks5://host:port"
        )
    };
    let (scheme, rest) = p.split_once("://").ok_or_else(bad)?;
    let (host, port) = rest.rsplit_once(':').ok_or_else(bad)?;
    let host_ok = valid_host(host);
    if ["http", "https", "socks5"].contains(&scheme)
        && host_ok
        && port.bytes().all(|c| c.is_ascii_digit())
        && port.parse::<u16>().is_ok_and(|n| n > 0)
    {
        Ok(p.to_string())
    } else {
        Err(bad())
    }
}

/// Validate a default User-Agent string.
pub fn valid_ua(u: &str) -> Result<String, String> {
    let u = u.trim();
    if u.is_empty() || u.len() > 512 || u.chars().any(char::is_control) {
        return Err("invalid user agent (1-512 chars, no control characters)".into());
    }
    Ok(u.to_string())
}

/// A User-Agent the user saved under a name (Settings > User agents). At most `MAX_NAMED_UAS`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct NamedUa {
    pub name: String,
    pub ua: String,
}

pub const MAX_NAMED_UAS: usize = 20;

/// Trim, check and de-duplicate (names are case-insensitive) a saved User-Agent list.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Snippet {
    pub id: String,
    pub name: String,
    pub code: String,
}

/// They are sent to the interface with every change of the state, so all of them together stay small.
fn valid_snippets(mut list: Vec<Snippet>, what: &str) -> Result<Vec<Snippet>, String> {
    if list.len() > 100 || list.iter().map(|s| s.code.len()).sum::<usize>() > 64 * 1024 {
        return Err(format!("Saved {what}s: at most 100, and 64 KB together"));
    }
    let mut ids = std::collections::HashSet::new();
    for s in &mut list {
        s.name = s.name.trim().to_string();
        let plain =
            !s.id.is_empty() && s.id.len() <= 32 && s.id.bytes().all(|b| b.is_ascii_alphanumeric());
        if !plain || !ids.insert(s.id.clone()) {
            return Err(format!("invalid {what} id"));
        }
        if !(1..=60).contains(&s.name.chars().count()) || s.name.chars().any(char::is_control) {
            return Err(format!("The name of a {what} must have 1 to 60 characters"));
        }
    }
    Ok(list)
}

pub fn valid_named_uas(list: Vec<NamedUa>) -> Result<Vec<NamedUa>, String> {
    if list.len() > MAX_NAMED_UAS {
        return Err(format!("at most {MAX_NAMED_UAS} user agents"));
    }
    let mut out: Vec<NamedUa> = Vec::with_capacity(list.len());
    for x in list {
        let name = x.name.trim().to_string();
        if name.is_empty() || name.chars().count() > 40 || name.chars().any(char::is_control) {
            return Err("user agent name must be 1-40 characters".into());
        }
        if out.iter().any(|o| o.name.eq_ignore_ascii_case(&name)) {
            return Err(format!("duplicate user agent name \u{201c}{name}\u{201d}"));
        }
        out.push(NamedUa {
            name,
            ua: valid_ua(&x.ua)?,
        });
    }
    Ok(out)
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Workspace {
    pub id: String,
    pub name: String,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PerfMode {
    Eco,
    Balanced,
    Performance,
}

impl PerfMode {
    /// (max_live_webviews, suspend_after_min); 0 minutes = never by idle time.
    pub fn numbers(self) -> (u32, u32) {
        match self {
            Self::Eco => (3, 5),
            Self::Balanced => (6, 20),
            Self::Performance => (15, 0),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SessionMode {
    Isolated,
    Shared,
    Existing,
    Temporary,
    /// The user's own session in the main tabs, whichever tab is in front (agents).
    Main,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Settings {
    pub theme: String,
    /// How dark the dark theme is: "grey", "dark" or "black".
    #[serde(default = "default_shade")]
    pub dark_shade: String,
    pub tab_mode: String,
    pub default_session_mode: String,
    pub perf_mode: PerfMode,
    pub max_live_webviews: u32,
    pub suspend_after_min: u32,
    pub dot_size: u32,
    pub group_line_px: u32,
    /// Bookmarks bar under the address bar (Ctrl+Shift+B). On by default.
    #[serde(default = "yes")]
    pub show_bookmarks_bar: bool,
    /// Background of the new-tab and Settings pages (see `valid_background`).
    #[serde(default = "default_background")]
    pub page_background: String,
    /// Accent colour of the chrome: "default" or "#rrggbb".
    #[serde(default = "default_accent")]
    pub accent: String,
    /// Liquid glass look: the desktop shines through the bars, the page through menus and messages.
    #[serde(default = "yes")]
    pub glass: bool,
    /// Where the DevTools of a tab open: "right", "bottom", "left", or "window".
    #[serde(default = "default_devtools_side")]
    pub devtools_side: String,
    /// Esc closes the DevTools (else it shows and hides their console drawer, as in Chrome).
    #[serde(default = "yes")]
    pub devtools_esc: bool,
    /// Isolated tabs and sessions without Developer Mode (OD-035).
    #[serde(default)]
    pub isolated_tabs: bool,
    /// Extensions may take their data from Main into another session, when the user asks (OD-049).
    #[serde(default)]
    pub ext_share: bool,
    /// DNS-over-HTTPS server for every page; None = as Windows says. Read at startup (dns.rs).
    #[serde(default)]
    pub dns_server: Option<String>,
    /// Look for a new version of Flux and get it without asking.
    #[serde(default = "yes")]
    pub auto_update: bool,
    /// How the window looks: corners, sizes, which buttons show.
    #[serde(default)]
    pub interface: InterfaceSettings,
    /// What the new-tab page shows.
    #[serde(default)]
    pub new_tab: NewTabSettings,
    /// What opens at launch: "restore" (the tabs of last time) or "new_tab" (pinned tabs plus one new tab).
    #[serde(default = "default_startup")]
    pub startup: String,
    pub search_url: String,
    /// What no site may ask for (permissions.rs).
    #[serde(default)]
    pub never_ask: Vec<crate::permissions::PermissionKind>,
    /// E-mail links (`mailto:`): "ask" for the app of Windows, "off", or the https address of a website with `{url}`.
    #[serde(default = "ask")]
    pub mail_links: String,
    /// Phone links (`tel:`): "ask" or "off".
    #[serde(default = "ask")]
    pub phone_links: String,
    /// Ask which session to sign in with when several hold an account of the provider (signin.rs).
    #[serde(default = "yes")]
    pub ask_session: bool,
    /// Master switch for Developer Mode; off unless the user turns it on.
    #[serde(default)]
    pub developer_mode: bool,
    /// Typed http:// addresses open as https:// (no silent fallback to http). On by default.
    #[serde(default = "yes")]
    pub https_upgrade: bool,
    /// Per-feature toggles; only honoured through `developer_effective()`.
    #[serde(default, deserialize_with = "stored_developer")]
    pub developer: DeveloperSettings,
    /// Global proxy for the default WebView2 environment (read at startup: needs a restart).
    #[serde(default)]
    pub proxy: Option<String>,
    #[serde(default)]
    pub shields: crate::shield::ShieldSettings,
    #[serde(default)]
    pub privacy: crate::shield::PrivacySettings,
    /// Global default User-Agent (below tab and session UA, above the engine default).
    #[serde(default)]
    pub user_agent: Option<String>,
    /// Saved User-Agents the user can pick from (Settings > User agents).
    #[serde(default)]
    pub user_agents: Vec<NamedUa>,
    /// Scripts the user keeps (developer dock, Scripts).
    #[serde(default)]
    pub snippets: Vec<Snippet>,
    /// Requests the user keeps (developer dock, API). `code` is the request as the panel writes it (JSON). They may
    /// hold keys, so agents never see them, nor the variables (`name=value` lines).
    #[serde(default)]
    pub api_requests: Vec<Snippet>,
    #[serde(default)]
    pub api_vars: String,
    /// What AI agents may do (app/guard.rs, OD-033).
    #[serde(default)]
    pub agent_rules: AgentRules,
    /// Sites that always get a user agent of their own (ua.rs).
    #[serde(default)]
    pub site_user_agents: Vec<crate::ua::SiteUa>,
    /// Smart cache cleaning (docs/EDITIONS.md).
    #[serde(default)]
    pub cache: CacheSettings,
    #[serde(default)]
    pub memory_saver: MemorySaverSettings,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct DeveloperSettings {
    pub responsive_toolbar: bool,
    pub devtools_shortcut: bool,
    pub dock: bool,
    pub network_console_panels: bool,
    pub isolated_accounts: bool,
    pub cookie_tools: bool,
    pub load_unpacked_extensions: bool,
    /// Per-tab and per-session user agent (the public global UA is not gated).
    pub per_tab_ua: bool,
    /// Another DNS server for single tabs (OD-027).
    pub per_tab_dns: bool,
    /// Kept scripts, page check, fresh start of a site, local servers.
    pub page_tools: bool,
    /// Request rules (block, mock, modify headers, redirect, delay).
    pub request_rules: bool,
    /// Requests of the user's own to an API (api.rs).
    pub api_client: bool,
    /// See what a page asks for, stop it on the way, and save it (dock, Interceptor).
    pub interceptor: bool,
    /// A page that is only JSON is shown as a tree (jsonview.js).
    pub json_view: bool,
    /// Programs on this computer may drive the browser (automation.rs, OD-021).
    pub agent_control: bool,
    /// A browser debugging port without a password for outside Playwright scripts (OD-022). Applies at start.
    pub debug_port: bool,
    /// Open it at every start. Without this one run of Flux uses `debug_port` up.
    pub debug_port_keep: bool,
}

impl DeveloperSettings {
    /// While Developer Mode is off. Only WebView2's own DevTools work (Inspect in the page menu, F12), as in
    /// Chrome (OD-025).
    pub const fn public() -> Self {
        Self {
            devtools_shortcut: true,
            ..Self::none()
        }
    }

    /// Everything off.
    pub const fn none() -> Self {
        Self {
            responsive_toolbar: false,
            devtools_shortcut: false,
            dock: false,
            network_console_panels: false,
            isolated_accounts: false,
            cookie_tools: false,
            load_unpacked_extensions: false,
            per_tab_ua: false,
            per_tab_dns: false,
            page_tools: false,
            request_rules: false,
            api_client: false,
            interceptor: false,
            json_view: false,
            agent_control: false,
            debug_port: false,
            debug_port_keep: false,
        }
    }
}

impl DeveloperSettings {
    /// Every switch on, for separate agent and test profiles (`FLUX_AUTOMATION=1`). Not the debugging port:
    /// it has no password, so it is asked for by name (`FLUX_DEBUG_PORT=1`).
    pub const fn all() -> Self {
        Self {
            responsive_toolbar: true,
            devtools_shortcut: true,
            dock: true,
            network_console_panels: true,
            isolated_accounts: true,
            cookie_tools: true,
            load_unpacked_extensions: true,
            per_tab_ua: true,
            per_tab_dns: true,
            page_tools: true,
            request_rules: true,
            api_client: true,
            interceptor: true,
            json_view: true,
            agent_control: true,
            debug_port: false,
            debug_port_keep: false,
        }
    }
}

/// Defaults once Developer Mode is switched on: risky tools (cookies, unpacked extensions, per-tab UA, agents) stay off.
impl Default for DeveloperSettings {
    fn default() -> Self {
        Self {
            responsive_toolbar: true,
            devtools_shortcut: true,
            dock: true,
            network_console_panels: true,
            isolated_accounts: true,
            cookie_tools: false,
            load_unpacked_extensions: false,
            per_tab_ua: false,
            per_tab_dns: true,
            page_tools: true,
            request_rules: true,
            api_client: true,
            interceptor: true,
            json_view: true,
            agent_control: false,
            debug_port: false,
            debug_port_keep: false,
        }
    }
}

/// The user's rules for AI agents. Only the user can change them.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct AgentRules {
    /// Only the sites below; otherwise every site.
    pub only: bool,
    /// `host` (with what is under it) or `host:port`.
    pub sites: Vec<String>,
    /// Ask the user before a step that pays, sends or deletes, and before scripts run on a site.
    pub ask: bool,
    /// Agents may work in the user's own sessions, where the user is signed in.
    pub signed_in: bool,
    /// The user's sessions agents may use all the same (ids). They count while `signed_in` is off.
    pub sessions: Vec<String>,
}

impl Default for AgentRules {
    fn default() -> Self {
        Self {
            only: false,
            sites: vec![],
            ask: false,
            signed_in: true,
            sessions: vec![],
        }
    }
}

#[derive(Deserialize, Debug, Default, Clone)]
#[serde(deny_unknown_fields)]
pub struct AgentRulesPatch {
    pub sessions: Option<Vec<String>>,
    pub only: Option<bool>,
    pub sites: Option<Vec<String>>,
    pub ask: Option<bool>,
    pub signed_in: Option<bool>,
}

#[derive(Deserialize, Debug, Default, Clone)]
#[serde(deny_unknown_fields)]
pub struct DeveloperPatch {
    pub responsive_toolbar: Option<bool>,
    pub devtools_shortcut: Option<bool>,
    pub dock: Option<bool>,
    pub network_console_panels: Option<bool>,
    pub isolated_accounts: Option<bool>,
    pub cookie_tools: Option<bool>,
    pub load_unpacked_extensions: Option<bool>,
    pub per_tab_ua: Option<bool>,
    pub per_tab_dns: Option<bool>,
    pub page_tools: Option<bool>,
    pub request_rules: Option<bool>,
    pub api_client: Option<bool>,
    pub interceptor: Option<bool>,
    pub json_view: Option<bool>,
    pub agent_control: Option<bool>,
    pub debug_port: Option<bool>,
    pub debug_port_keep: Option<bool>,
}

/// Disk cache policy: never touches cookies, storage, service workers or passwords.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct CacheSettings {
    /// Every 10 min drop cached files older than `keep_minutes`.
    pub smart_clean: bool,
    pub keep_minutes: u32,
    /// `--disk-cache-size` cap per environment (applies after a restart).
    pub max_mb: u32,
    /// Also trim CacheStorage (time-ranged; off by default).
    pub trim_cachestorage: bool,
    /// 1: made or looked at since the defaults keep the files (OD-041).
    #[serde(default)]
    pub v: u8,
}

impl CacheSettings {
    /// Until 0.2.8 files older than 30 minutes went by default, so a second visit found nothing. Who chose
    /// something else keeps it.
    pub fn migrate(&mut self) {
        let old = (true, 30, 512);
        if self.v == 0 && (self.smart_clean, self.keep_minutes, self.max_mb) == old {
            (self.smart_clean, self.max_mb) = (false, 1024);
        }
        self.v = 1;
    }
}

impl Default for CacheSettings {
    fn default() -> Self {
        Self {
            smart_clean: false,
            keep_minutes: 30,
            max_mb: 1024,
            trim_cachestorage: false,
            v: 1,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SaverMode {
    Off,
    Balanced,
    Max,
    Custom,
}

/// Memory saver (docs/MEMORY.md): background tabs are trimmed (memory target LOW) after `trim_s`, then
/// frozen (TrySuspend) after `freeze_s`. `idle_s`, `ram_cap_mb` and the per-site list are stored here for
/// the idle-with-snapshot builder; only trim and freeze are acted on.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct MemorySaverSettings {
    pub mode: SaverMode,
    pub trim_s: u32,
    pub freeze_s: u32,
    pub idle_s: u32,
    /// Minutes in the background before a paused tab is unloaded (`Balanced`, `Max`); 0 = never.
    pub unload_min: u32,
    pub ram_cap_mb: Option<u32>,
    pub never_freeze: Vec<String>,
    /// Tabs of messaging sites, and of sites that may show notifications, keep running (perfcmd.rs).
    pub messengers: bool,
    /// Tabs of one website in the same session share a renderer process. Read at the start (browser argument).
    pub share_process: bool,
    /// The same only when it is worth it: several open tabs of one website, or little memory (`perf::worth_sharing`).
    pub share_auto: bool,
    /// Websites used daily stay loaded, those nobody comes back to are unloaded early (habits.rs).
    pub habits: bool,
    /// Tabs rest while another program fills the screen (app/aside.rs).
    pub step_aside: bool,
    /// The page a tab showed last stays in memory, so Back and Forward open at once (OD-043). Read at the start.
    pub keep_page: bool,
    /// Pre-MEMORY.md shape ({enabled, level}); read once, never written.
    #[serde(skip_serializing)]
    enabled: Option<bool>,
    #[serde(skip_serializing)]
    level: Option<String>,
}

impl Default for MemorySaverSettings {
    fn default() -> Self {
        Self {
            mode: SaverMode::Balanced,
            trim_s: 30,
            freeze_s: 300,
            idle_s: 1800,
            unload_min: 60,
            ram_cap_mb: None,
            never_freeze: vec![],
            messengers: true,
            share_process: false,
            share_auto: true,
            habits: true,
            step_aside: true,
            keep_page: true,
            enabled: None,
            level: None,
        }
    }
}

impl MemorySaverSettings {
    /// (trim_s, freeze_s) in effect; None = saver off.
    pub fn timers(&self) -> Option<(u32, u32)> {
        match self.mode {
            SaverMode::Off => None,
            SaverMode::Balanced => Some((15, 120)),
            SaverMode::Max => Some((10, 60)),
            SaverMode::Custom => Some((self.trim_s, self.freeze_s.max(self.trim_s))),
        }
    }

    /// Seconds in the background before a tab is put to sleep (idle); None = never. A paused tab keeps its memory, a
    /// sleeping one loads again on return: so only what nobody looked at for hours, or after the time of `Custom`.
    pub fn idle_timer(&self) -> Option<u32> {
        match self.mode {
            SaverMode::Off => None,
            SaverMode::Balanced | SaverMode::Max => {
                (self.unload_min > 0).then_some(self.unload_min * 60)
            }
            SaverMode::Custom => Some(self.idle_s.max(self.freeze_s)),
        }
    }

    /// Fold the old {enabled, level} shape into `mode`.
    pub fn migrate(&mut self) {
        let (en, lv) = (self.enabled.take(), self.level.take());
        if en == Some(false) {
            self.mode = SaverMode::Off;
        } else if lv.as_deref() == Some("max") {
            self.mode = SaverMode::Max;
        }
    }
}

#[derive(Deserialize, Debug, Default, Clone)]
#[serde(deny_unknown_fields)]
pub struct CachePatch {
    pub smart_clean: Option<bool>,
    pub keep_minutes: Option<u32>,
    pub max_mb: Option<u32>,
    pub trim_cachestorage: Option<bool>,
}

#[derive(Deserialize, Debug, Default, Clone)]
#[serde(deny_unknown_fields)]
pub struct SaverPatch {
    pub mode: Option<SaverMode>,
    pub trim_s: Option<u32>,
    pub freeze_s: Option<u32>,
    pub idle_s: Option<u32>,
    pub unload_min: Option<u32>,
    #[serde(default, deserialize_with = "crate::ipc::some")]
    pub ram_cap_mb: Option<Option<u32>>,
    pub never_freeze: Option<Vec<String>>,
    pub messengers: Option<bool>,
    pub share_process: Option<bool>,
    pub share_auto: Option<bool>,
    pub habits: Option<bool>,
    pub step_aside: Option<bool>,
    pub keep_page: Option<bool>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct NewTabSettings {
    pub search: bool,
    pub clock: bool,
    pub bookmarks: bool,
    pub visited: bool,
    pub recent: bool,
    /// Shade over a background picture, 0..=80 %.
    pub dim: u32,
}

impl Default for NewTabSettings {
    fn default() -> Self {
        Self {
            search: true,
            clock: false,
            bookmarks: true,
            visited: true,
            recent: false,
            dim: 20,
        }
    }
}

/// Buttons of the toolbar and the tab strip that can be hidden. What they do stays in the main menu.
pub const HIDEABLE: &[&str] = &[
    "sidebar",
    "forward",
    "reload",
    "star",
    "shield",
    "extensions",
    "device",
    "dock",
    "session",
    "split",
    "profiles",
];

/// Those that are hidden until the user asks for them: Settings, Appearance, Buttons (edition.ts `RARE`).
const RARE: &[&str] = &["device", "dock", "split"];

/// Developer tools that can have a button of their own in the bars. None has one until the user asks for it.
pub const PINNABLE: &[&str] = &[
    "isolated_tab",
    "devtools",
    "api",
    "agents",
    "ask",
    "moment",
    "check",
    "points",
    "intercept",
    "rules",
    "conditions",
    "cookies",
    "scripts",
    "servers",
];

/// Blue. Before 0.2.5 it was the orange of the brand.
pub const MAIN_COLOR: &str = "#4f7fe0";

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct InterfaceSettings {
    /// "square", "soft" or "round": tabs, buttons, address bar and panels alike.
    pub corners: String,
    /// "compact", "normal" or "roomy": height of the tab strip and the toolbar.
    pub density: String,
    /// Widest tab, px.
    pub tab_width: u32,
    /// "full" (unless Windows shows no animations), "always" or "less".
    pub motion: String,
    /// Picture card when the pointer rests on a tab.
    pub tab_preview: bool,
    /// Pictures of private tabs and of the secret profile, unless a tab has a choice of its own.
    pub private_picture: TabPicture,
    /// Where messages appear on the page: "top_right", "top", "bottom_left" and so on.
    pub toast_place: String,
    /// "short", "normal" or "long".
    pub toast_stay: String,
    /// Ctrl+Tab shows the tabs as pictures: "order" (as in the strip) or "recent" (last used first). "off": next tab.
    pub tab_switch: String,
    /// Colour (`#rrggbb`) and picture (one of `AVATARS`) of the main tabs; the other profiles have theirs.
    pub main_color: String,
    pub main_avatar: Option<String>,
    /// As `ProfileSpace::icon`; set by `profile_icon`.
    pub main_icon: Option<String>,
    pub hidden: Vec<String>,
    /// Some of `PINNABLE`, in the order in which they stand.
    pub pinned: Vec<String>,
    /// 1: made or looked at since Ctrl+Tab goes in the order of the strip (0.3.1). 2: since messages stand at the bottom
    /// right and `RARE` is hidden (0.3.3).
    #[serde(default)]
    pub v: u8,
}

impl Default for InterfaceSettings {
    fn default() -> Self {
        Self {
            corners: "soft".into(),
            density: "normal".into(),
            tab_width: 240,
            motion: "full".into(),
            tab_preview: true,
            private_picture: TabPicture::Hide,
            toast_place: "bottom_right".into(),
            toast_stay: "normal".into(),
            tab_switch: "order".into(),
            main_color: MAIN_COLOR.into(),
            main_avatar: None,
            main_icon: None,
            hidden: RARE.iter().map(|b| b.to_string()).collect(),
            pinned: vec![],
            v: 2,
        }
    }
}

#[derive(Deserialize, Debug, Default, Clone)]
#[serde(deny_unknown_fields)]
pub struct InterfacePatch {
    pub corners: Option<String>,
    pub density: Option<String>,
    pub tab_width: Option<u32>,
    pub motion: Option<String>,
    pub tab_preview: Option<bool>,
    pub private_picture: Option<TabPicture>,
    pub toast_place: Option<String>,
    pub toast_stay: Option<String>,
    pub tab_switch: Option<String>,
    pub main_color: Option<String>,
    /// Empty = none.
    pub main_avatar: Option<String>,
    pub hidden: Option<Vec<String>>,
    pub pinned: Option<Vec<String>>,
}

impl InterfaceSettings {
    /// Until 0.3.0 "recent" was the default, and is stored also for who never chose it: it becomes "order" once.
    pub fn migrate(&mut self) {
        if self.v == 0 && self.tab_switch == "recent" {
            self.tab_switch = "order".into();
        }
        if self.v < 2 {
            // The old place was the default, and is stored also for who never chose it.
            if self.toast_place == "top_right" {
                self.toast_place = "bottom_right".into();
            }
            self.hidden.extend(RARE.iter().map(|b| b.to_string()));
            self.hidden.sort();
            self.hidden.dedup();
        }
        self.v = 2;
    }

    fn apply(&mut self, p: InterfacePatch) -> Result<(), String> {
        let mut n = self.clone();
        for (to, v, ok) in [
            (
                &mut n.corners,
                p.corners,
                ["square", "soft", "round"].as_slice(),
            ),
            (&mut n.density, p.density, &["compact", "normal", "roomy"]),
            (&mut n.motion, p.motion, &["full", "always", "less"]),
            (
                &mut n.toast_place,
                p.toast_place,
                &[
                    "top_left",
                    "top",
                    "top_right",
                    "bottom_left",
                    "bottom",
                    "bottom_right",
                ],
            ),
            (
                &mut n.toast_stay,
                p.toast_stay,
                &["short", "normal", "long"],
            ),
            (&mut n.tab_switch, p.tab_switch, &["recent", "order", "off"]),
        ] {
            if let Some(v) = v {
                if !ok.contains(&v.as_str()) {
                    return Err(format!("unknown value '{v}'"));
                }
                *to = v;
            }
        }
        if let Some(mut h) = p.hidden {
            if h.iter().any(|x| !HIDEABLE.contains(&x.as_str())) {
                return Err("this button cannot be hidden".into());
            }
            h.sort();
            h.dedup();
            n.hidden = h;
        }
        if let Some(l) = p.pinned {
            let mut seen = std::collections::HashSet::new();
            if !l
                .iter()
                .all(|x| PINNABLE.contains(&x.as_str()) && seen.insert(x))
            {
                return Err("this tool has no button".into());
            }
            n.pinned = l;
        }
        if let Some(c) = p.main_color {
            n.main_color = valid_hex(&c).ok_or("Unknown colour")?;
        }
        if let Some(a) = p.main_avatar {
            n.main_avatar = valid_avatar(&a)?;
        }
        n.tab_width = p.tab_width.unwrap_or(n.tab_width).clamp(120, 360);
        n.tab_preview = p.tab_preview.unwrap_or(n.tab_preview);
        n.private_picture = p.private_picture.unwrap_or(n.private_picture);
        *self = n;
        Ok(())
    }
}

#[derive(Deserialize, Debug, Default, Clone)]
#[serde(deny_unknown_fields)]
pub struct NewTabPatch {
    pub search: Option<bool>,
    pub clock: Option<bool>,
    pub bookmarks: Option<bool>,
    pub visited: Option<bool>,
    pub recent: Option<bool>,
    pub dim: Option<u32>,
}

fn default_accent() -> String {
    "default".into()
}

/// Six hex digits after '#', lowercased.
fn valid_hex(v: &str) -> Option<String> {
    let hex = v.strip_prefix('#')?;
    (hex.len() == 6 && hex.bytes().all(|c| c.is_ascii_hexdigit())).then(|| v.to_ascii_lowercase())
}

/// Settings from before the interceptor had a switch of its own: it stays off if the user had turned off what it was
/// part of. An update must not open anything (agents use it too).
fn stored_developer<'de, D: serde::Deserializer<'de>>(d: D) -> Result<DeveloperSettings, D::Error> {
    let mut v = serde_json::Value::deserialize(d)?;
    if let Some(m) = v.as_object_mut().filter(|m| !m.contains_key("interceptor")) {
        let on = |k: &str| {
            m.get(k)
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(true)
        };
        let on = on("request_rules") && on("network_console_panels");
        m.insert("interceptor".into(), on.into());
    }
    serde_json::from_value(v).map_err(serde::de::Error::custom)
}

fn default_shade() -> String {
    "dark".into()
}

fn default_devtools_side() -> String {
    "right".into()
}

fn default_startup() -> String {
    "restore".into()
}

impl Default for Settings {
    fn default() -> Self {
        let (max, min) = PerfMode::Balanced.numbers();
        Self {
            theme: "system".into(),
            dark_shade: default_shade(),
            tab_mode: "normal".into(),
            devtools_side: default_devtools_side(),
            devtools_esc: true,
            isolated_tabs: false,
            ext_share: false,
            dns_server: None,
            auto_update: true,
            default_session_mode: "isolated".into(),
            perf_mode: PerfMode::Balanced,
            max_live_webviews: max,
            suspend_after_min: min,
            dot_size: 8,
            group_line_px: 2,
            show_bookmarks_bar: true,
            page_background: default_background(),
            accent: default_accent(),
            glass: true,
            interface: Default::default(),
            new_tab: Default::default(),
            startup: default_startup(),
            search_url: "https://www.google.com/search?q={q}".into(),
            never_ask: Vec::new(),
            ask_session: true,
            mail_links: ask(),
            phone_links: ask(),
            developer_mode: false,
            https_upgrade: true,
            developer: Default::default(),
            proxy: None,
            shields: Default::default(),
            privacy: Default::default(),
            user_agent: None,
            user_agents: Vec::new(),
            site_user_agents: Vec::new(),
            snippets: Vec::new(),
            api_requests: Vec::new(),
            api_vars: String::new(),
            agent_rules: AgentRules::default(),
            cache: Default::default(),
            memory_saver: Default::default(),
        }
    }
}

/// `Partial<Settings>` from the UI. Unknown fields rejected.
#[derive(Deserialize, Debug, Default, Clone)]
#[serde(deny_unknown_fields)]
pub struct SettingsPatch {
    pub theme: Option<String>,
    pub dark_shade: Option<String>,
    pub tab_mode: Option<String>,
    pub default_session_mode: Option<String>,
    pub perf_mode: Option<PerfMode>,
    pub max_live_webviews: Option<u32>,
    pub suspend_after_min: Option<u32>,
    pub dot_size: Option<u32>,
    pub group_line_px: Option<u32>,
    pub show_bookmarks_bar: Option<bool>,
    pub page_background: Option<String>,
    pub accent: Option<String>,
    pub glass: Option<bool>,
    pub devtools_side: Option<String>,
    pub devtools_esc: Option<bool>,
    pub isolated_tabs: Option<bool>,
    pub ext_share: Option<bool>,
    /// Absent = unchanged; null or "" = clear.
    #[serde(default, deserialize_with = "crate::ipc::some")]
    pub dns_server: Option<Option<String>>,
    pub auto_update: Option<bool>,
    pub interface: Option<InterfacePatch>,
    pub new_tab: Option<NewTabPatch>,
    pub startup: Option<String>,
    pub search_url: Option<String>,
    /// Replaces the whole list.
    pub never_ask: Option<Vec<crate::permissions::PermissionKind>>,
    pub ask_session: Option<bool>,
    pub mail_links: Option<String>,
    pub phone_links: Option<String>,
    pub developer_mode: Option<bool>,
    pub developer: Option<DeveloperPatch>,
    pub https_upgrade: Option<bool>,
    /// Absent = unchanged; null or "" = clear.
    #[serde(default, deserialize_with = "crate::ipc::some")]
    pub proxy: Option<Option<String>>,
    pub shields: Option<crate::shield::ShieldsPatch>,
    pub privacy: Option<crate::shield::PrivacyPatch>,
    /// Absent = unchanged; null or "" = clear.
    #[serde(default, deserialize_with = "crate::ipc::some")]
    pub user_agent: Option<Option<String>>,
    /// Replaces the whole saved list (names unique, at most 20).
    pub user_agents: Option<Vec<NamedUa>>,
    pub site_user_agents: Option<Vec<crate::ua::SiteUa>>,
    /// Replaces the whole list.
    pub snippets: Option<Vec<Snippet>>,
    /// Replaces the whole list.
    pub api_requests: Option<Vec<Snippet>>,
    pub api_vars: Option<String>,
    pub agent_rules: Option<AgentRulesPatch>,
    pub cache: Option<CachePatch>,
    pub memory_saver: Option<SaverPatch>,
}

fn ask() -> String {
    "ask".into()
}

/// "ask", "off", or an https address with one `{url}` behind the name of the website, so that a link cannot choose it.
fn valid_mail_links(v: &str) -> Result<String, String> {
    let v = v.trim();
    let site = v.strip_prefix("https://").and_then(|r| {
        let (host, rest) = r.split_at(r.find('/')?);
        let host_ok = !host.is_empty()
            && host
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "-.:".contains(c));
        (host_ok && rest.matches("{url}").count() == 1).then_some(())
    });
    let ok = v == "ask" || v == "off" || (site.is_some() && v.len() <= 500);
    ok.then(|| v.to_string()).ok_or_else(|| {
        "The address must start with https:// and have {url} once, where the e-mail link goes"
            .into()
    })
}

pub fn valid_color(c: &str) -> bool {
    c.len() == 7 && c.starts_with('#') && c[1..].bytes().all(|b| b.is_ascii_hexdigit())
}

impl Settings {
    /// Developer sub-settings in effect: `public()` unless `developer_mode` is on (enforced in Rust). Isolated
    /// sessions also have a public switch.
    pub fn effective(&self) -> DeveloperSettings {
        let mut d = if self.developer_mode {
            self.developer.clone()
        } else {
            DeveloperSettings::public()
        };
        d.isolated_accounts |= self.isolated_tabs;
        d
    }

    /// The colour of the interface while the main tabs are in front: the logo of the window takes it.
    pub fn colour(&self) -> &str {
        match self.accent.as_str() {
            "default" => &self.interface.main_color,
            own => own,
        }
    }

    /// Run after load.
    pub fn migrate(&mut self) {
        self.memory_saver.migrate();
        self.cache.migrate();
        self.interface.migrate();
        // Up to 0.3.3 these were duller.
        for (was, now) in [
            ("#7c5cdb", "#8b5cf6"),
            ("#c2478f", "#e5408f"),
            ("#c9503c", "#e5303c"),
            ("#3c8a4c", "#25a854"),
        ] {
            if self.accent == was {
                self.accent = now.into();
            }
        }
    }

    /// Apply a patch; a perf preset sets the two numbers first, explicit numbers in the same patch win.
    pub fn apply(&mut self, p: SettingsPatch) -> Result<(), String> {
        if let Some(t) = p.theme {
            if !["system", "light", "dark"].contains(&t.as_str()) {
                return Err("invalid theme".into());
            }
            self.theme = t;
        }
        if let Some(t) = p.dark_shade {
            if !["grey", "dark", "black"].contains(&t.as_str()) {
                return Err("invalid dark_shade".into());
            }
            self.dark_shade = t;
        }
        if let Some(t) = p.devtools_side {
            if !["right", "bottom", "left", "window"].contains(&t.as_str()) {
                return Err("invalid devtools_side".into());
            }
            self.devtools_side = t;
        }
        if let Some(v) = p.devtools_esc {
            self.devtools_esc = v;
        }
        self.ext_share = p.ext_share.unwrap_or(self.ext_share);
        // Switched off in the list of Developer Mode means off, also without it.
        let off = p.developer.as_ref().and_then(|d| d.isolated_accounts) == Some(false);
        self.isolated_tabs = p.isolated_tabs.unwrap_or(self.isolated_tabs && !off);
        if let Some(t) = p.dns_server {
            let t = t.map(|t| t.trim().to_string()).filter(|t| !t.is_empty());
            if t.as_ref().is_some_and(|t| !crate::dns::valid_server(t)) {
                return Err("The DNS server must be an address that starts with https://".into());
            }
            self.dns_server = t;
        }
        if let Some(v) = p.auto_update {
            self.auto_update = v;
        }
        if let Some(t) = p.tab_mode {
            if !["normal", "compact", "dots"].contains(&t.as_str()) {
                return Err("invalid tab_mode".into());
            }
            self.tab_mode = t;
        }
        if let Some(t) = p.default_session_mode {
            if !["isolated", "shared"].contains(&t.as_str()) {
                return Err("invalid default_session_mode".into());
            }
            self.default_session_mode = t;
        }
        if let Some(m) = p.perf_mode {
            self.perf_mode = m;
            (self.max_live_webviews, self.suspend_after_min) = m.numbers();
        }
        if let Some(n) = p.max_live_webviews {
            self.max_live_webviews = n.clamp(1, 64);
        }
        if let Some(n) = p.suspend_after_min {
            self.suspend_after_min = n.min(24 * 60);
        }
        if let Some(n) = p.dot_size {
            self.dot_size = n.clamp(4, 24);
        }
        if let Some(n) = p.group_line_px {
            self.group_line_px = n.clamp(1, 8);
        }
        if let Some(v) = p.show_bookmarks_bar {
            self.show_bookmarks_bar = v;
        }
        if let Some(v) = p.page_background {
            self.page_background =
                valid_background(&v).ok_or_else(|| "Unknown background".to_string())?;
        }
        if let Some(v) = p.glass {
            self.glass = v;
        }
        if let Some(v) = p.accent {
            self.accent = match v.as_str() {
                "default" => v,
                _ => valid_hex(&v).ok_or_else(|| "Unknown accent colour".to_string())?,
            };
        }
        if let Some(n) = p.interface {
            self.interface.apply(n)?;
        }
        if let Some(n) = p.new_tab {
            let t = &mut self.new_tab;
            t.search = n.search.unwrap_or(t.search);
            t.clock = n.clock.unwrap_or(t.clock);
            t.bookmarks = n.bookmarks.unwrap_or(t.bookmarks);
            t.visited = n.visited.unwrap_or(t.visited);
            t.recent = n.recent.unwrap_or(t.recent);
            t.dim = n.dim.map_or(t.dim, |d| d.min(80));
        }
        if let Some(v) = p.startup {
            if !["restore", "new_tab"].contains(&v.as_str()) {
                return Err("invalid startup".into());
            }
            self.startup = v;
        }
        self.ask_session = p.ask_session.unwrap_or(self.ask_session);
        if let Some(mut l) = p.never_ask {
            l.sort();
            l.dedup();
            self.never_ask = l;
        }
        if let Some(v) = p.mail_links {
            self.mail_links = valid_mail_links(&v)?;
        }
        if let Some(v) = p.phone_links {
            if v != "ask" && v != "off" {
                return Err("phone_links must be ask or off".into());
            }
            self.phone_links = v;
        }
        if let Some(u) = p.search_url {
            if !(u.starts_with("https://") || u.starts_with("http://")) {
                return Err("search_url must be http(s)".into());
            }
            self.search_url = u;
        }
        if let Some(b) = p.https_upgrade {
            self.https_upgrade = b;
        }
        if let Some(b) = p.developer_mode {
            self.developer_mode = b;
        }
        if let Some(d) = p.developer {
            let t = &mut self.developer;
            t.responsive_toolbar = d.responsive_toolbar.unwrap_or(t.responsive_toolbar);
            t.devtools_shortcut = d.devtools_shortcut.unwrap_or(t.devtools_shortcut);
            t.dock = d.dock.unwrap_or(t.dock);
            t.network_console_panels = d.network_console_panels.unwrap_or(t.network_console_panels);
            t.isolated_accounts = d.isolated_accounts.unwrap_or(t.isolated_accounts);
            t.cookie_tools = d.cookie_tools.unwrap_or(t.cookie_tools);
            t.load_unpacked_extensions = d
                .load_unpacked_extensions
                .unwrap_or(t.load_unpacked_extensions);
            t.per_tab_ua = d.per_tab_ua.unwrap_or(t.per_tab_ua);
            t.per_tab_dns = d.per_tab_dns.unwrap_or(t.per_tab_dns);
            t.page_tools = d.page_tools.unwrap_or(t.page_tools);
            t.request_rules = d.request_rules.unwrap_or(t.request_rules);
            t.api_client = d.api_client.unwrap_or(t.api_client);
            t.interceptor = d.interceptor.unwrap_or(t.interceptor);
            t.json_view = d.json_view.unwrap_or(t.json_view);
            t.agent_control = d.agent_control.unwrap_or(t.agent_control);
            t.debug_port = d.debug_port.unwrap_or(t.debug_port);
            t.debug_port_keep = d.debug_port_keep.unwrap_or(t.debug_port_keep);
        }
        if let Some(x) = p.proxy {
            self.proxy = match x.filter(|x| !x.trim().is_empty()) {
                Some(x) => Some(valid_proxy(&x)?),
                None => None,
            };
        }
        if let Some(x) = p.user_agent {
            self.user_agent = match x.filter(|x| !x.trim().is_empty()) {
                Some(x) => Some(valid_ua(&x)?),
                None => None,
            };
        }
        if let Some(l) = p.site_user_agents {
            self.site_user_agents = crate::ua::valid_sites(l)?;
        }
        if let Some(l) = p.snippets {
            self.snippets = valid_snippets(l, "script")?;
        }
        if let Some(l) = p.api_requests {
            self.api_requests = valid_snippets(l, "request")?;
        }
        if let Some(v) = p.api_vars {
            if v.len() > 16 * 1024 {
                return Err("Variables: at most 16 KB".into());
            }
            self.api_vars = v;
        }
        if let Some(r) = p.agent_rules {
            let t = &mut self.agent_rules;
            if let Some(l) = r.sites {
                t.sites = crate::app::guard::valid_sites(l)?;
            }
            if let Some(l) = r.sessions {
                if l.len() > 100 || l.iter().any(|s| s.len() > 64) {
                    return Err("at most 100 sessions".into());
                }
                t.sessions = l;
            }
            t.only = r.only.unwrap_or(t.only);
            t.ask = r.ask.unwrap_or(t.ask);
            t.signed_in = r.signed_in.unwrap_or(t.signed_in);
        }
        if let Some(l) = p.user_agents {
            self.user_agents = valid_named_uas(l)?;
        }
        if let Some(c) = p.cache {
            let d = &mut self.cache;
            d.smart_clean = c.smart_clean.unwrap_or(d.smart_clean);
            d.keep_minutes = c.keep_minutes.map_or(d.keep_minutes, |n| n.min(24 * 60));
            d.max_mb = c.max_mb.map_or(d.max_mb, |n| n.clamp(64, 16384));
            d.trim_cachestorage = c.trim_cachestorage.unwrap_or(d.trim_cachestorage);
        }
        if let Some(m) = p.memory_saver {
            let s = &mut self.memory_saver;
            s.mode = m.mode.unwrap_or(s.mode);
            s.trim_s = m.trim_s.map_or(s.trim_s, |n| n.clamp(5, 86_400));
            s.freeze_s = m.freeze_s.map_or(s.freeze_s, |n| n.clamp(5, 86_400));
            s.idle_s = m.idle_s.map_or(s.idle_s, |n| n.clamp(30, 7 * 86_400));
            s.unload_min = m.unload_min.map_or(s.unload_min, |n| n.min(7 * 1440));
            if let Some(c) = m.ram_cap_mb {
                s.ram_cap_mb = c.filter(|c| *c > 0);
            }
            s.messengers = m.messengers.unwrap_or(s.messengers);
            s.share_process = m.share_process.unwrap_or(s.share_process);
            s.share_auto = m.share_auto.unwrap_or(s.share_auto);
            s.habits = m.habits.unwrap_or(s.habits);
            s.step_aside = m.step_aside.unwrap_or(s.step_aside);
            s.keep_page = m.keep_page.unwrap_or(s.keep_page);
            if let Some(l) = m.never_freeze {
                s.never_freeze = l
                    .into_iter()
                    .map(|h| h.trim().to_ascii_lowercase())
                    .filter(|h| !h.is_empty() && h.len() <= 253)
                    .take(200)
                    .collect();
            }
        }
        if let Some(x) = p.shields {
            self.shields.apply(x)?;
        }
        if let Some(x) = p.privacy {
            self.privacy.apply(x);
        }
        Ok(())
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Closed {
    pub url: String,
    pub title: String,
    pub session_id: String,
    /// The user's rule for the picture of the tab, as on `Tab`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<TabPicture>,
}

/// Preset gradients offered for the page background (ids are part of the saved setting).
pub const BACKGROUND_PRESETS: &[&str] = &["sunset", "ocean", "forest", "slate", "aurora", "violet"];
/// Built-in wallpapers (drawn by the chrome).
pub const WALLPAPERS: &[&str] = &["dunes", "waves", "peaks", "mesh", "night", "paper"];

/// Drawn by the graphics card (ui/src/lib/live.ts).
pub const LIVE_WALLPAPERS: &[&str] = &["liquid", "aurora", "silk", "stars", "tide", "bokeh"];

fn default_background() -> String {
    "theme".into()
}

/// Accepts "theme", "image", "#rrggbb", "grad:<preset>", "grad:#rrggbb,#rrggbb", "wall:<preset>"
/// or "live:<preset>".
pub fn valid_background(v: &str) -> Option<String> {
    let v = v.trim();
    if v == "theme" || v == "image" {
        return Some(v.into());
    }
    if v.starts_with('#') {
        return valid_hex(v);
    }
    if let Some(id) = v.strip_prefix("live:") {
        return LIVE_WALLPAPERS.contains(&id).then(|| v.to_string());
    }
    if let Some(id) = v.strip_prefix("wall:") {
        return WALLPAPERS.contains(&id).then(|| v.to_string());
    }
    let id = v.strip_prefix("grad:")?;
    if let Some((a, b)) = id.split_once(',') {
        return Some(format!("grad:{},{}", valid_hex(a)?, valid_hex(b)?));
    }
    BACKGROUND_PRESETS.contains(&id).then(|| v.to_string())
}

#[cfg(test)]
mod background_tests {
    use super::valid_background;

    #[test]
    fn an_update_does_not_open_the_interceptor() {
        let load = |dev: serde_json::Value| {
            let mut j = serde_json::to_value(super::Settings::default()).unwrap();
            j["developer"] = dev;
            serde_json::from_value::<super::Settings>(j)
                .unwrap()
                .developer
                .interceptor
        };
        assert!(load(serde_json::json!({})));
        assert!(!load(serde_json::json!({ "request_rules": false })));
        assert!(!load(
            serde_json::json!({ "network_console_panels": false })
        ));
        assert!(load(
            serde_json::json!({ "request_rules": false, "interceptor": true })
        ));
    }

    #[test]
    fn the_dark_theme_has_three_shades() {
        let mut s = super::Settings::default();
        assert_eq!(s.dark_shade, "dark");
        let shade = |v: &str| super::SettingsPatch {
            dark_shade: Some(v.into()),
            ..Default::default()
        };
        assert!(s.apply(shade("black")).is_ok());
        assert!(s.apply(shade("#000")).is_err());
        assert_eq!(s.dark_shade, "black");
    }

    #[test]
    fn ctrl_tab_goes_in_tab_order_once() {
        let stored = |j| {
            let mut s: super::Settings = serde_json::from_value(j).unwrap();
            s.migrate();
            s
        };
        let switch = |v: &str| {
            let mut j = serde_json::to_value(super::Settings::default()).unwrap();
            j["interface"] = serde_json::json!({ "tab_switch": v });
            stored(j)
        };
        assert_eq!(super::Settings::default().interface.tab_switch, "order");
        assert_eq!(switch("recent").interface.tab_switch, "order");
        assert_eq!(switch("off").interface.tab_switch, "off");
        // Chosen from now on, it stays over the next start.
        let mut s = switch("recent");
        s.apply(serde_json::from_str(r#"{"interface":{"tab_switch":"recent"}}"#).unwrap())
            .unwrap();
        let s = stored(serde_json::to_value(&s).unwrap());
        assert_eq!(s.interface.tab_switch, "recent");
    }

    #[test]
    fn interface_changes_only_to_known_values() {
        let mut s = super::InterfaceSettings::default();
        let p = |j| serde_json::from_value::<super::InterfacePatch>(j).unwrap();
        s.apply(p(serde_json::json!({"corners": "square", "tab_width": 9999, "hidden": ["star", "dock", "star"]})))
            .unwrap();
        assert_eq!((s.corners.as_str(), s.tab_width), ("square", 360));
        assert_eq!(s.hidden, ["dock", "star"]);
        // One wrong value changes nothing.
        for bad in [
            serde_json::json!({"density": "compact", "motion": "none"}),
            serde_json::json!({"density": "compact", "hidden": ["menu"]}),
        ] {
            assert!(s.apply(p(bad)).is_err());
            assert_eq!(s.density, "normal");
        }
    }

    #[test]
    fn page_background_accepts_only_known_forms() {
        assert_eq!(valid_background("theme").as_deref(), Some("theme"));
        assert_eq!(valid_background("#AABBCC").as_deref(), Some("#aabbcc"));
        assert_eq!(
            valid_background("grad:ocean").as_deref(),
            Some("grad:ocean")
        );
        for bad in [
            "",
            "#abc",
            "#gggggg",
            "url(x)",
            "grad:nope",
            "javascript:1",
            "#aabbcc;x",
            "red",
            "wall:nope",
            "live:nope",
            "grad:#aabbcc",
            "grad:#aabbcc,red",
            "grad:#aabbcc,#aabbcc,#aabbcc",
            "image:x",
        ] {
            assert!(valid_background(bad).is_none(), "{bad} must be refused");
        }
        assert_eq!(valid_background("image").as_deref(), Some("image"));
        assert_eq!(
            valid_background("wall:night").as_deref(),
            Some("wall:night")
        );
        assert_eq!(
            valid_background("grad:#AABBCC,#001122").as_deref(),
            Some("grad:#aabbcc,#001122")
        );
    }

    #[test]
    fn accent_and_new_tab_settings() {
        use super::{Settings, SettingsPatch};
        let patch = |j: &str| serde_json::from_str::<SettingsPatch>(j);
        let mut s = Settings::default();
        assert!(!s.developer_mode && !s.developer.agent_control);
        // The debugging port: off by default, never part of "all", nothing while Developer Mode is off.
        assert!(!s.developer.debug_port && !super::DeveloperSettings::all().debug_port);
        s.apply(patch(r#"{"developer":{"debug_port":true}}"#).unwrap())
            .unwrap();
        assert!(s.developer.debug_port && !s.effective().debug_port);
        assert_eq!(s.accent, "default");
        let n = &s.new_tab;
        assert!(n.search && !n.clock && n.bookmarks && n.visited && !n.recent && n.dim == 20);
        s.apply(patch(r##"{"accent":"#FF8800","new_tab":{"clock":true,"dim":200}}"##).unwrap())
            .unwrap();
        assert_eq!(s.accent, "#ff8800");
        assert!(s.new_tab.clock && s.new_tab.search && s.new_tab.dim == 80);
        for bad in ["red", "#fff", "#gg0000", ""] {
            let p = patch(&format!(r#"{{"accent":"{bad}"}}"#)).unwrap();
            assert!(s.apply(p).is_err(), "{bad}");
        }
        assert!(patch(r#"{"new_tab":{"x":1}}"#).is_err());
        assert!(patch(r#"{"new_tab":{"dim":-1}}"#).is_err());
        // Settings files written before these fields existed still load.
        let mut old = serde_json::to_value(Settings::default()).unwrap();
        let o = old.as_object_mut().unwrap();
        o.remove("accent");
        o.remove("new_tab");
        let old: Settings = serde_json::from_value(old).unwrap();
        assert_eq!(old.accent, "default");
        s.accent = "#3c8a4c".into();
        s.migrate();
        assert_eq!(s.accent, "#25a854");
        assert_eq!(old.new_tab, Default::default());
    }
}

fn yes() -> bool {
    true
}

/// A saved page. Only http(s) URLs are stored.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Bookmark {
    pub id: String,
    pub url: String,
    pub title: String,
    pub created_at: i64,
    /// Site icon as a small data: URL (copied from the tab when saved). Optional; older files lack it.
    #[serde(default)]
    pub favicon: Option<String>,
}

/// A visit in a normal (non-temporary) session. Temporary-session visits are never recorded (SEC-03).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct HistoryEntry {
    pub id: String,
    pub url: String,
    pub title: String,
    pub at: i64,
}

/// What "Clear browsing history" removes.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum HistoryRange {
    LastHour,
    LastDay,
    All,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Metrics {
    pub app_mem_mb: Option<f64>,
    pub browser_mem_mb: Option<f64>,
    /// This process and all its WebView2 processes, private memory (what Task Manager counts). Shown to people.
    pub total_mem_mb: Option<f64>,
    pub live_webviews: u32,
    /// Size of the cache folders under the data root (refreshed ~every 60 s).
    #[serde(default)]
    pub cache_mb: Option<f64>,
    /// Disk cache removed by smart cleaning since start (estimate from folder sizes).
    #[serde(default)]
    pub cache_freed_mb: Option<f64>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct WindowState {
    pub maximized: bool,
    pub focused: bool,
    #[serde(default)]
    pub fullscreen: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct State {
    pub workspaces: Vec<Workspace>,
    pub active_workspace_id: String,
    pub groups: Vec<Group>,
    pub tabs: Vec<Tab>,
    pub sessions: Vec<Session>,
    pub active_tab_id: Option<String>,
    /// Tabs shown side by side (split.rs).
    #[serde(default)]
    pub splits: Vec<crate::split::Split>,
    pub recently_closed: Vec<Closed>,
    pub settings: Settings,
    pub metrics: Metrics,
    #[serde(default)]
    pub window: WindowState,
    #[serde(default)]
    pub net_rules: Vec<crate::net::NetRule>,
    #[serde(default)]
    pub shield_stats: crate::shield::ShieldStats,
    #[serde(default)]
    pub shield_sites_disabled: Vec<String>,
    #[serde(default)]
    pub bookmarks: Vec<Bookmark>,
    #[serde(default)]
    pub history: Vec<HistoryEntry>,
    /// Page zoom per host (1.0 = 100%); only hosts the user zoomed.
    #[serde(default)]
    pub site_zoom: std::collections::BTreeMap<String, f64>,
    /// Installed Chrome extensions and a pending install review (docs/EXTENSIONS.md).
    #[serde(default)]
    pub extensions: Vec<crate::ext::ExtView>,
    #[serde(default)]
    pub ext_prompt: Option<crate::ext::ExtPrompt>,
    /// The extension whose side panel belongs beside the tab in front.
    #[serde(default)]
    pub ext_panel: Option<String>,
    /// Version of the user's start page picture, served at `/background/<rev>`; 0 = none.
    #[serde(default)]
    pub background_rev: u64,
    /// The glass look is on and Windows draws it (Windows 11 22H2 or later).
    #[serde(default)]
    pub glass_on: bool,
    /// Set while agent control runs (docs/MCP.md).
    #[serde(default)]
    pub agent: Option<AgentView>,
    /// The debugging port that is open in this run (OD-022).
    #[serde(default)]
    pub debug_port: Option<u16>,
    /// A changed setting counts only after Flux starts again (`AtStart`).
    #[serde(default)]
    pub restart: bool,
    /// The version, and a newer one on its way (update.rs).
    #[serde(skip_deserializing)]
    pub update: Option<crate::update::View>,
    /// Flux opens the links of other programs (`links::default_browser`): "yes", "no"; none = this copy cannot.
    #[serde(skip_deserializing)]
    pub default_browser: Option<&'static str>,
    /// Tabs whose DevTools are docked beside the page.
    #[serde(default)]
    pub devtools: Vec<String>,
    /// The present version of Firefox, for the user agents one can choose (`ua.rs`).
    #[serde(default)]
    pub ua_firefox: u32,
}

/// The settings that are read once, at the start of Flux. Whoever changes one is told that a restart is needed.
#[derive(Clone, Debug, PartialEq)]
pub struct AtStart {
    proxy: Option<String>,
    dns: Option<String>,
    cache_mb: u32,
    keep_page: bool,
    block_3p_cookies: bool,
    /// Animations on websites although Windows shows none.
    motion: bool,
    /// Tabs of one website share a process: yes, no, or decided at the start.
    share: Option<bool>,
    debug_port: bool,
}

impl AtStart {
    pub fn of(s: &Settings) -> Self {
        let m = &s.memory_saver;
        Self {
            proxy: s.proxy.clone(),
            dns: s.dns_server.clone(),
            cache_mb: s.cache.max_mb,
            keep_page: m.keep_page,
            block_3p_cookies: s.privacy.block_3p_cookies,
            motion: s.interface.motion == "always",
            share: match m.share_process || !m.share_auto || m.timers().is_none() {
                true => Some(m.share_process),
                false => None,
            },
            debug_port: s.effective().debug_port,
        }
    }

    /// Does something only a restart brings wait? `shared` and `port_open`: how this run really is.
    pub fn stale(&self, now: &Settings, shared: bool, port_open: bool) -> bool {
        let mut n = Self::of(now);
        // The port closes its own switch at the start, and stays open until the end.
        let port = (n.debug_port && !port_open && !self.debug_port)
            || (port_open && self.debug_port && !now.developer_mode);
        n.debug_port = self.debug_port;
        if n.share == Some(shared) {
            n.share = self.share;
        }
        port || n != *self
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct AgentView {
    /// This program, for the setup command.
    pub exe: String,
    /// An agent sent a command in the last few seconds.
    pub active: bool,
    /// Tabs under an agent's control: "working", or "paused" when the user took the tab over.
    #[serde(default)]
    pub tabs: std::collections::BTreeMap<String, String>,
    /// The name of the agent that used such a tab last. Only for the user.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub names: std::collections::BTreeMap<String, String>,
}

pub fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod cache_tests {
    use super::*;

    #[test]
    fn a_restart_is_asked_for_only_while_it_changes_something() {
        let mut s = Settings::default();
        let at = AtStart::of(&s);
        assert!(!at.stale(&s, false, false));
        s.theme = "dark".into();
        s.interface.motion = "less".into(); // counts at once
        assert!(!at.stale(&s, false, false));
        let change: [fn(&mut Settings); 7] = [
            |s| s.proxy = Some("http://127.0.0.1:1".into()),
            |s| s.dns_server = Some("https://dns.example/q".into()),
            |s| s.cache.max_mb += 1,
            |s| s.memory_saver.keep_page = !s.memory_saver.keep_page,
            |s| s.privacy.block_3p_cookies = !s.privacy.block_3p_cookies,
            |s| s.interface.motion = "always".into(),
            |s| s.memory_saver.share_process = true,
        ];
        for (i, f) in change.iter().enumerate() {
            let mut c = s.clone();
            f(&mut c);
            assert!(at.stale(&c, false, false), "{i}");
        }
        assert!(!at.stale(&s, false, false), "changed back");
        // Automatic had already decided the same.
        s.memory_saver.share_auto = false;
        assert!(!at.stale(&s, false, false));
        assert!(at.stale(&s, true, false));
    }

    #[test]
    fn the_debugging_port_asks_for_a_restart_until_it_is_as_wanted() {
        let mut s = Settings::default();
        let without = AtStart::of(&s);
        s.developer_mode = true;
        s.developer.debug_port = true;
        assert!(without.stale(&s, false, false));
        let with = AtStart::of(&s);
        s.developer.debug_port = false; // for one run: it closed its own switch
        assert!(!with.stale(&s, false, true));
        s.developer_mode = false;
        assert!(with.stale(&s, false, true), "still open");
    }

    #[test]
    fn cache_and_saver_defaults_and_patch() {
        let mut s = Settings::default();
        assert!(!s.cache.smart_clean && !s.cache.trim_cachestorage);
        assert_eq!((s.cache.keep_minutes, s.cache.max_mb), (30, 1024));
        assert_eq!(s.memory_saver.timers(), Some((15, 120)));
        // Paused tabs that nobody opened for an hour are unloaded; the user can turn that off.
        assert_eq!(s.memory_saver.idle_timer(), Some(3600));
        let never = MemorySaverSettings {
            unload_min: 0,
            ..Default::default()
        };
        assert_eq!(never.idle_timer(), None);
        let p: SettingsPatch = serde_json::from_str(
            r#"{"cache":{"keep_minutes":5,"max_mb":1},"memory_saver":{"mode":"max","never_freeze":[" Mail.Example.com "]}}"#,
        )
        .unwrap();
        s.apply(p).unwrap();
        assert_eq!((s.cache.keep_minutes, s.cache.max_mb), (5, 64));
        assert_eq!(s.memory_saver.timers(), Some((10, 60)));
        assert_eq!(s.memory_saver.never_freeze, ["mail.example.com"]);
        let mut old: MemorySaverSettings =
            serde_json::from_str(r#"{"enabled":false,"level":"balanced"}"#).unwrap();
        old.migrate();
        assert_eq!(old.mode, SaverMode::Off);
        assert_eq!(old.timers(), None);
        assert!(serde_json::from_str::<SettingsPatch>(r#"{"cache":{"x":1}}"#).is_err());
    }

    #[test]
    fn the_new_look_of_the_bars_comes_once() {
        let read = |s: &str| {
            let mut i: InterfaceSettings = serde_json::from_str(s).unwrap();
            i.migrate();
            i
        };
        let i = read(r#"{"toast_place":"top_right","hidden":["star","split"],"v":1}"#);
        assert_eq!(i.toast_place, "bottom_right");
        assert_eq!(i.hidden, ["device", "dock", "split", "star"]);
        assert_eq!(read(r#"{"toast_place":"top","v":1}"#).toast_place, "top");
        // What the user chooses afterwards stays.
        let i = read(r#"{"toast_place":"top_right","hidden":[],"v":2}"#);
        assert!(i.toast_place == "top_right" && i.hidden.is_empty());
        assert_eq!(read("{}"), InterfaceSettings::default());
    }

    #[test]
    fn developer_mode_model() {
        let old = r#"{"theme":"system","tab_mode":"normal","default_session_mode":"isolated","perf_mode":"balanced","max_live_webviews":8,"suspend_after_min":10,"dot_size":8,"group_line_px":2,"search_url":"https://x/?q={q}","dev_features":true,"automation":true}"#;
        let s: Settings = serde_json::from_str(old).unwrap();
        assert!(!s.developer_mode && s.developer == DeveloperSettings::default());
        let mut s = Settings::default();
        s.developer.cookie_tools = true;
        s.developer.dock = true;
        assert_eq!(s.effective(), DeveloperSettings::public());
        let p: SettingsPatch =
            serde_json::from_str(r#"{"developer_mode":true,"developer":{"cookie_tools":true}}"#)
                .unwrap();
        s.apply(p).unwrap();
        assert!(s.developer_mode && s.effective().cookie_tools && s.effective().dock);
        assert!(s.effective().responsive_toolbar && !s.effective().load_unpacked_extensions);
        assert!(!s.effective().per_tab_ua);
    }

    #[test]
    fn isolated_tabs_work_without_developer_mode() {
        let mut s = Settings::default();
        let patch = |s: &mut Settings, j: &str| s.apply(serde_json::from_str(j).unwrap()).unwrap();
        assert!(!s.isolated_tabs, "off by default");
        patch(&mut s, r#"{"isolated_tabs":true}"#);
        // This one thing, and nothing else of Developer Mode.
        let only = DeveloperSettings {
            isolated_accounts: true,
            ..DeveloperSettings::public()
        };
        assert_eq!(s.effective(), only);
        patch(
            &mut s,
            r#"{"developer_mode":true,"developer":{"cookie_tools":true}}"#,
        );
        assert!(s.effective().isolated_accounts);
        patch(&mut s, r#"{"developer":{"isolated_accounts":false}}"#);
        assert!(!s.effective().isolated_accounts && !s.isolated_tabs);
    }

    #[test]
    fn user_agent_rejects_control_chars_and_length() {
        assert!(valid_ua("Mozilla/5.0 X").is_ok());
        assert!(valid_ua(
            "a
X-Evil: 1"
        )
        .is_err());
        assert!(valid_ua(
            "a
b"
        )
        .is_err());
        assert!(valid_ua(&"a".repeat(513)).is_err());
        assert!(valid_ua("  ").is_err());
    }

    #[test]
    fn named_user_agents_validate() {
        let ua = |n: &str| NamedUa {
            name: n.into(),
            ua: "Mozilla/5.0 Test".into(),
        };
        let ok = valid_named_uas(vec![ua(" Work "), ua("Phone")]).unwrap();
        assert_eq!(ok[0].name, "Work");
        assert!(
            valid_named_uas(vec![ua("work"), ua("WORK ")]).is_err(),
            "names are case-insensitive"
        );
        assert!(valid_named_uas(vec![ua("  ")]).is_err());
        assert!(valid_named_uas(vec![NamedUa {
            name: "x".into(),
            ua: "a\nb".into()
        }])
        .is_err());
        let many: Vec<NamedUa> = (0..=MAX_NAMED_UAS).map(|i| ua(&format!("n{i}"))).collect();
        assert!(valid_named_uas(many).is_err());
        let mut s = Settings::default();
        assert_eq!(s.search_url, "https://www.google.com/search?q={q}");
        let p: SettingsPatch =
            serde_json::from_str(r#"{"user_agents":[{"name":"Phone","ua":"Mozilla/5.0 Phone"}]}"#)
                .unwrap();
        s.apply(p).unwrap();
        assert_eq!(s.user_agents.len(), 1);
        assert!(serde_json::from_str::<SettingsPatch>(
            r#"{"user_agents":[{"name":"x","ua":"y","z":1}]}"#
        )
        .is_err());
    }

    #[test]
    fn kept_scripts_validate() {
        let s = |id: &str, name: &str, len: usize| Snippet {
            id: id.into(),
            name: name.into(),
            code: "x".repeat(len),
        };
        let ok =
            valid_snippets(vec![s("a1", " Links ", 5), s("b2", "Links", 0)], "script").unwrap();
        assert_eq!(ok[0].name, "Links");
        for bad in [
            vec![s("", "n", 1)],
            vec![s("a-1", "n", 1)],
            vec![s("a", "n", 1), s("a", "m", 1)],
            vec![s("a", "  ", 1)],
            vec![s("a", &"n".repeat(61), 1)],
            vec![s("a", "n\nm", 1)],
            vec![s("a", "n", 40_000), s("b", "m", 40_000)],
            (0..101).map(|i| s(&format!("i{i}"), "n", 1)).collect(),
        ] {
            assert!(valid_snippets(bad, "script").is_err());
        }
        // Settings of an older Flux have none, and the switch is off with Developer Mode.
        let old: Settings = serde_json::from_str("{}").unwrap_or_default();
        assert!(old.snippets.is_empty() && !DeveloperSettings::none().page_tools);
    }
    #[test]
    fn agent_rules_change_one_at_a_time() {
        let mut s = Settings::default();
        assert!(s.agent_rules.signed_in && s.agent_rules.sessions.is_empty());
        let mut set = |j: &str| {
            let p: SettingsPatch = serde_json::from_str(j).map_err(|e| e.to_string())?;
            s.apply(p).map(|_| s.agent_rules.clone())
        };
        set(r#"{"agent_rules":{"signed_in":false}}"#).unwrap();
        let r = set(r#"{"agent_rules":{"sessions":["a","b"]}}"#).unwrap();
        assert!(!r.signed_in && !r.only && r.sessions == ["a", "b"]);
        let many = serde_json::json!({"agent_rules": {"sessions": vec!["a"; 101]}}).to_string();
        assert!(set(&many).is_err());
        assert!(set(r#"{"agent_rules":{"all":true}}"#).is_err());
        // A refused change leaves the rest as it was, and rules of an older Flux open no session.
        assert_eq!(set("{}").unwrap().sessions.len(), 2);
        let old: AgentRules = serde_json::from_str(r#"{"only":true}"#).unwrap();
        assert!(old.only && old.sessions.is_empty());
    }

    /// A link on a page fills in `{url}` only: it can never choose the website that opens.
    #[test]
    fn links_and_permissions_are_checked() {
        let mut s = Settings::default();
        assert_eq!(
            (s.mail_links.as_str(), s.phone_links.as_str()),
            ("ask", "ask")
        );
        let mut mail = |v: &str| {
            s.apply(SettingsPatch {
                mail_links: Some(v.into()),
                ..Default::default()
            })
            .is_ok()
        };
        for ok in [
            "ask",
            "off",
            "https://mail.google.com/mail/?extsrc=mailto&url={url}",
        ] {
            assert!(mail(ok), "{ok}");
        }
        for bad in [
            "",
            "gmail",
            "http://a.com/?to={url}",
            "https://{url}/",
            "https://a.com{url}/",
            "https://u:p@a.com/{url}",
            "https://a.com/",
            "https://a.com/{url}{url}",
            "javascript:{url}",
        ] {
            assert!(!mail(bad), "{bad}");
        }
        let never = r#"{"never_ask":["midi","camera","midi"],"phone_links":"off"}"#;
        s.apply(serde_json::from_str(never).unwrap()).unwrap();
        assert_eq!((s.never_ask.len(), s.phone_links.as_str()), (2, "off"));
        assert!(serde_json::from_str::<SettingsPatch>(r#"{"never_ask":["x"]}"#).is_err());
    }

    #[test]
    fn stored_files_are_kept_unless_the_user_chose_otherwise() {
        let load = |c: &str| {
            let mut c: CacheSettings = serde_json::from_str(c).unwrap();
            c.migrate();
            (c.smart_clean, c.keep_minutes, c.max_mb)
        };
        let old =
            r#"{"smart_clean":true,"keep_minutes":30,"max_mb":512,"trim_cachestorage":false}"#;
        assert_eq!(load(old), (false, 30, 1024));
        let own = r#"{"smart_clean":true,"keep_minutes":60,"max_mb":512}"#;
        assert_eq!(load(own), (true, 60, 512));
        let again = r#"{"smart_clean":true,"keep_minutes":30,"max_mb":512,"v":1}"#;
        assert_eq!(load(again), (true, 30, 512), "chosen after the change");
    }
}
