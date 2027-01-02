//! UI <-> Rust wire types (docs/IPC.md). Unknown commands/fields are rejected by serde.
use crate::app::logincmd::{Answer as LoginAnswer, Item, OfferItem, Spot};
use crate::app::sessionio::{CookieFormat, FileFilter, Include, PickPurpose, Secret, UaScope};
use crate::model::{SessionMode, SettingsPatch, State};
use serde::{Deserialize, Deserializer, Serialize};

/// Distinguishes "absent" (outer None) from explicit `null` (Some(None)).
pub fn some<'de, D, T>(d: D) -> Result<Option<Option<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(d).map(Some)
}

#[derive(Deserialize, Debug)]
#[serde(tag = "cmd", rename_all = "snake_case", deny_unknown_fields)]
pub enum Cmd {
    /// `patches: true` = the UI applies `tab_patch` messages; otherwise every change is a full state push.
    LoginsList {},
    LoginFill {
        tab_id: String,
        scope: String,
        login_id: String,
    },
    LoginSave {
        ask: u64,
        answer: LoginAnswer,
        #[serde(default)]
        username: Option<String>,
    },
    LoginPut {
        scope: String,
        #[serde(default)]
        login_id: Option<String>,
        url: String,
        username: String,
        #[serde(default)]
        password: Option<Secret>,
    },
    LoginDelete {
        scope: String,
        login_id: String,
    },
    LoginReveal {
        scope: String,
        login_id: String,
        #[serde(default)]
        pin: Option<Secret>,
        #[serde(default)]
        sure: bool,
    },
    LoginCopy {
        scope: String,
        login_id: String,
        #[serde(default)]
        pin: Option<Secret>,
        #[serde(default)]
        sure: bool,
    },
    LoginsImport {
        scope: String,
    },
    LoginsExport {
        scope: String,
        #[serde(default)]
        pin: Option<Secret>,
        #[serde(default)]
        sure: bool,
    },
    Ready {
        #[serde(default)]
        patches: bool,
    },
    Layout {
        top: f64,
        left: f64,
        right: f64,
        bottom: f64,
    },
    /// Areas (window px) where the chrome draws over the page: cut out of the page window.
    Cutout {
        rects: Vec<Hole>,
    },
    /// Take a picture of the visible page for what is drawn over it (answered with `behind`).
    Behind {},
    /// Give the keyboard back to the active page.
    FocusPage {},
    /// Legacy: hide the whole page view. The UI uses `Cutout`.
    Overlay {
        open: bool,
    },
    /// Legacy: accepted, does nothing.
    OverlayCommit {},
    SavePage {
        id: String,
    },
    MuteTabs {
        ids: Vec<String>,
        muted: bool,
    },
    ClearBrowsingData {
        range: crate::model::HistoryRange,
        history: bool,
        downloads: bool,
        cookies: bool,
        cache: bool,
    },
    DownloadAction {
        id: u32,
        action: crate::downloads::Action,
    },
    DownloadsClear {},
    FindStop {
        id: String,
    },
    NewTab {
        url: Option<String>,
        mode: Option<SessionMode>,
        session_id: Option<String>,
        group_id: Option<String>,
        /// Load it behind the current tab instead of switching to it.
        #[serde(default)]
        background: bool,
        /// Out of the user's sight: in no tab strip, and not saved (agents).
        #[serde(default)]
        hidden: bool,
    },
    /// Answer to `agent_ask`. Never accepted from an agent, nor are the three after it.
    AgentAnswer {
        ask: u64,
        ok: bool,
        #[serde(default)]
        always: bool,
    },
    /// Answered with `agents`.
    AgentsList {},
    /// Pause one agent in all its tabs, or let it go on.
    AgentStop {
        agent: String,
        paused: bool,
    },
    /// Bring a hidden tab of an agent into the tab strip.
    AgentShow {
        id: String,
    },
    /// The user takes a tab over from an agent, or hands it back. Never accepted from an agent.
    AgentPause {
        id: String,
        paused: bool,
    },
    /// Size of the window in logical px (agents).
    WindowSize {
        width: u32,
        height: u32,
    },
    CloseTabs {
        ids: Vec<String>,
    },
    ReopenClosed {},
    ActivateTab {
        id: String,
    },
    Navigate {
        id: String,
        url: String,
    },
    Back {
        id: String,
    },
    Forward {
        id: String,
    },
    Reload {
        id: String,
        /// Ignore the cache.
        #[serde(default)]
        hard: bool,
    },
    Stop {
        id: String,
    },
    /// Page zoom: step -1 / 1 moves through the zoom levels; 0 resets to 100%.
    PageZoom {
        id: String,
        step: i8,
    },
    /// Source of the page in a new tab of the same session.
    ViewSource {
        id: String,
    },
    PrintPage {
        id: String,
    },
    ToggleFullscreen {},
    /// Bookmark the tab's page, or remove it if already bookmarked.
    ToggleBookmark {
        id: String,
    },
    RemoveBookmark {
        id: String,
    },
    /// Tabs side by side (split.rs). A tab that is in another split leaves it.
    SplitMake {
        ids: Vec<String>,
        layout: crate::split::Layout,
    },
    /// `tab` beside `at`. Both in one split: the tile moves there.
    SplitAdd {
        tab: String,
        at: String,
        side: crate::split::Side,
    },
    /// `tab` takes the place of `at`; in one split they change places.
    SplitSwap {
        tab: String,
        at: String,
    },
    /// A ready arrangement for the tab in front; free places get the tabs used last, then new ones.
    SplitPick {
        layout: crate::split::Layout,
        count: usize,
    },
    SplitTakeOut {
        tab: String,
    },
    SplitEnd {
        id: String,
    },
    /// Moves the edge after part `at` of the row or column at `path` by a share of its length; null = all parts equal.
    SplitShare {
        id: String,
        path: Vec<usize>,
        at: usize,
        by: Option<f64>,
    },
    SplitLayout {
        id: String,
        layout: crate::split::Layout,
    },
    /// One website, in the session of this tab (OD-044). `answers`: permissions, zoom and exceptions of the blocker.
    SiteClear {
        id: String,
        history: bool,
        data: bool,
        answers: bool,
    },
    HistoryRemove {
        id: String,
    },
    /// Every visit of the website this address belongs to.
    HistoryRemoveSite {
        url: String,
    },
    ClearHistory {
        range: crate::model::HistoryRange,
    },
    MoveTab {
        id: String,
        index: usize,
        #[serde(default, deserialize_with = "some")]
        group_id: Option<Option<String>>,
    },
    DuplicateTabs {
        ids: Vec<String>,
    },
    SuspendTabs {
        ids: Vec<String>,
    },
    WakeTabs {
        ids: Vec<String>,
    },
    ReloadTabs {
        ids: Vec<String>,
    },
    PinTabs {
        ids: Vec<String>,
        pinned: bool,
    },
    /// Show only the icon of these tabs, or the title again.
    IconTabs {
        ids: Vec<String>,
        icon_only: bool,
    },
    /// A colour behind the icons of these tabs, for an icon that is dark on dark; null = none.
    TabIconBackground {
        ids: Vec<String>,
        color: Option<String>,
    },
    /// The same page in another session: a normal, private or isolated tab, or one of a profile.
    TabConvert {
        ids: Vec<String>,
        mode: SessionMode,
        #[serde(default)]
        session_id: Option<String>,
    },
    /// What the picture of these tabs shows; null = the default.
    TabPicture {
        ids: Vec<String>,
        show: Option<crate::model::TabPicture>,
    },
    RenameTab {
        id: String,
        title: Option<String>,
    },
    AssignGroup {
        ids: Vec<String>,
        group_id: Option<String>,
    },
    CreateGroup {
        name: String,
        color: String,
        tab_ids: Option<Vec<String>>,
    },
    UpdateGroup {
        id: String,
        name: Option<String>,
        color: Option<String>,
        collapsed: Option<bool>,
        index: Option<usize>,
    },
    DeleteGroup {
        id: String,
        close_tabs: bool,
    },
    CreateSession {
        name: String,
        color: Option<String>,
        temporary: Option<bool>,
    },
    UpdateSession {
        id: String,
        name: Option<String>,
        color: Option<String>,
        /// Absent = unchanged; null or "" = clear.
        #[serde(default, deserialize_with = "some")]
        user_agent: Option<Option<String>>,
        #[serde(default, deserialize_with = "some")]
        proxy: Option<Option<String>>,
    },
    /// Another DNS server for these tabs only; null = the normal one (OD-027).
    SetTabDns {
        ids: Vec<String>,
        server: Option<String>,
    },
    DeleteSession {
        id: String,
    },
    ClearSessionData {
        id: String,
    },
    CreateWorkspace {
        name: String,
    },
    UpdateWorkspace {
        id: String,
        name: String,
    },
    DeleteWorkspace {
        id: String,
    },
    SwitchWorkspace {
        id: String,
    },
    SetSettings {
        settings: Box<SettingsPatch>,
    },
    Devtools {
        id: String,
    },
    Screenshot {
        ids: Vec<String>,
    },
    Find {
        id: String,
        text: String,
        forward: bool,
    },
    Window {
        action: WindowAction,
    },
    OpenExternal {
        id: String,
        /// Optional echo of the url from `confirm_external`; if present it must match the stored one.
        url: Option<String>,
    },
    // ---- network tools (docs/NETWORK.md) ----
    NetCapture {
        id: String,
        on: bool,
    },
    NetClear {
        id: String,
    },
    NetGet {
        id: String,
        req_id: String,
        body: bool,
    },
    NetExportHar {
        id: String,
        include_secrets: bool,
        /// Required when `include_secrets` is true.
        #[serde(default)]
        confirm: bool,
    },
    NetReplay {
        id: String,
        req_id: String,
    },
    /// Save recorded requests to the Downloads folder (app/netexport.rs). No `req_ids` = all.
    NetExport {
        id: String,
        req_ids: Vec<String>,
        format: crate::app::netexport::Format,
        /// With the answers of the server.
        bodies: bool,
        /// With cookies and other sign-in headers.
        secrets: bool,
    },
    NetConditions {
        id: String,
        preset: String,
        down_kbps: Option<f64>,
        up_kbps: Option<f64>,
        latency_ms: Option<f64>,
        disable_cache: Option<bool>,
        user_agent: Option<String>,
    },
    NetRuleUpsert {
        rule: crate::net::NetRule,
    },
    NetRuleDelete {
        rule_id: String,
    },
    /// Stop requests of a tab to look at, change or answer them (app/intercept.rs).
    NetIntercept {
        id: String,
        req: crate::app::intercept::InterceptReq,
    },
    NetRuleMove {
        rule_id: String,
        index: usize,
    },
    CookiesList {
        session_id: String,
        url: Option<String>,
    },
    CookieSet {
        session_id: String,
        cookie: crate::net::Cookie,
    },
    CookieDelete {
        session_id: String,
        name: String,
        domain: String,
        path: String,
    },
    // ---- emulation, User-Agent, session import/export (docs/SESSION_IO.md) ----
    SetEmulation {
        ids: Vec<String>,
        /// null = off.
        emulation: Option<crate::net::EmuReq>,
    },
    SetUserAgent {
        scope: UaScope,
        ids: Option<Vec<String>>,
        session_id: Option<String>,
        /// null / absent / "" = clear.
        user_agent: Option<String>,
    },
    SessionExport {
        id: String,
        path: Option<String>,
        passphrase: Option<Secret>,
        #[serde(default)]
        plaintext: bool,
        include: Option<Include>,
    },
    SessionImport {
        path: String,
        passphrase: Option<Secret>,
        into_session_id: Option<String>,
        /// Required with `into_session_id` (merging into an existing session).
        #[serde(default)]
        confirm: bool,
    },
    CookiesExport {
        session_id: String,
        format: CookieFormat,
        path: Option<String>,
    },
    CookiesImport {
        session_id: String,
        format: CookieFormat,
        path: String,
    },
    PickFile {
        purpose: PickPurpose,
        filters: Option<Vec<FileFilter>>,
    },
    /// Choose the picture of the start page.
    PickBackground {},
    PermissionsList {},
    /// The user's answer to an open question (`permission_asks`).
    PermissionAnswer {
        id: u64,
        answer: crate::permissions::Answer,
    },
    /// The user's answer to a question of `sign_in_asks`; None = go on in this session.
    SignInWith {
        tab: String,
        session: Option<String>,
    },
    /// Where the UI has room for docked DevTools (logical px of the window).
    DevtoolsArea {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
    },
    DevtoolsClose {
        id: String,
    },
    /// Take a picture of the visible tab for its hover card (answered with `tab_shot`).
    TabShot {},
    // ---- page tools (app/toolcmd.rs) ----
    SnippetRun {
        id: String,
        code: String,
    },
    PageCheck {
        id: String,
    },
    PageCheckShow {
        id: String,
        at: u32,
    },
    SiteReset {
        id: String,
    },
    LocalServers {},
    /// Send a request to an API (api.rs); `api_answer` with the same `id` follows. `tab`: whose session, proxy and,
    /// if asked for, cookies are used.
    ApiSend {
        id: u64,
        tab: Option<String>,
        request: crate::api::Send,
    },
    // ---- point and ask, what just happened, before and after, save points (OD-033) ----
    AskPick {
        id: String,
    },
    AskPickEnd {},
    AskSend {
        note: String,
    },
    AskDelete {
        ask: u64,
    },
    AsksList {},
    MomentRec {
        id: String,
        on: bool,
    },
    MomentGet {
        id: String,
        /// Only pictures newer than this (ms).
        #[serde(default)]
        since: Option<i64>,
    },
    PageCompare {
        id: String,
        action: crate::compare::Action,
        reload: bool,
    },
    PageSpeed {
        id: String,
        reload: bool,
    },
    PointSave {
        id: String,
        name: Option<String>,
    },
    PointRestore {
        id: String,
        point: u64,
    },
    PointDelete {
        point: u64,
    },
    PointsList {},
    /// Memory of a tab's process (answered with `tab_mem`).
    TabMem {
        id: String,
    },
    PermissionSet {
        origin: String,
        kind: crate::permissions::PermissionKind,
        state: crate::permissions::PermissionChange,
    },
    // ---- Shields (docs/PRIVACY.md) ----
    ShieldSite {
        host: String,
        enabled: bool,
    },
    ShieldUpdateLists {},
    ShieldSession {
        session_id: String,
        /// null = follow the global switch.
        enabled: Option<bool>,
    },
    // ---- Chrome extensions (docs/EXTENSIONS.md) ----
    /// Web Store link or 32-letter id.
    ExtInstallStore {
        input: String,
    },
    /// `path` null = ask with a file dialog (.crx / .zip).
    ExtInstallFile {
        path: Option<String>,
    },
    ExtLoadUnpacked {
        path: Option<String>,
    },
    /// Answer to `State.ext_prompt`.
    ExtConfirm {
        /// `ext_prompt.key`
        key: String,
        accept: bool,
    },
    ExtSetEnabled {
        id: String,
        enabled: bool,
    },
    ExtSetSession {
        id: String,
        session_id: String,
        enabled: bool,
    },
    /// When an extension runs in isolated sessions.
    ExtSetIsolated {
        id: String,
        mode: crate::ext::need::Isolated,
    },
    /// The only websites an extension works on; none = all.
    ExtSetSites {
        id: String,
        sites: Vec<String>,
    },
    /// Another key for a shortcut of an extension: "Ctrl+Shift+Y", "" = none.
    ExtSetKey {
        id: String,
        name: String,
        key: String,
    },
    /// The settings page waits for the keys of a shortcut, so they do nothing else.
    ExtAskKey {
        on: bool,
    },
    /// What it saved in Main replaces what it saved in this session (OD-049). Only with the setting `ext_share`.
    ExtCopyData {
        id: String,
        session_id: String,
    },
    /// What it saved in this session goes, where that came from Main. Main keeps its own.
    ExtRevokeData {
        id: String,
        session_id: String,
    },
    /// Off and on again, wherever it runs now.
    ExtReload {
        id: String,
    },
    ExtPin {
        id: String,
        pinned: bool,
    },
    ExtRemove {
        id: String,
    },
    /// Look for a new version of Flux now.
    UpdateCheck {},
    /// Open the page of Flux in the settings of Windows, to make it the default browser.
    DefaultBrowser {},
    /// Restart into the downloaded version.
    UpdateInstall {},
    /// Close Flux and start it again (for settings that are read at start). Tabs come back.
    Restart {},
    /// Check the Web Store for newer versions now.
    ExtUpdate {},
    /// The pointer rests on an extension button: get an empty popup view ready.
    ExtPopupWarm {},
    /// Open the popup under the toolbar button: `x` = right edge, `y` = bottom (logical px).
    ExtPopup {
        id: String,
        x: f64,
        y: f64,
        /// Opened with the keyboard: the popup takes it.
        #[serde(default)]
        focus: bool,
    },
    ExtClosePopup {},
    /// Where the UI has room for the side panel of an extension (logical px of the window).
    ExtPanelArea {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
    },
    ExtPanelClose {},
    ExtOptions {
        id: String,
    },
    // ---- memory & task manager (docs/MEMORY.md) ----
    TabLifecycle {
        ids: Vec<String>,
        action: LifeAction,
    },
    KeepAwake {
        id: String,
        on: bool,
    },
    /// How long tabs stay awake in the background: 0 = always, null = as the memory saver says.
    TabSleep {
        ids: Vec<String>,
        minutes: Option<u32>,
    },
    FreeMemoryNow {},
    EndProcess {
        pid: u32,
    },
    TaskManager {
        on: bool,
    },
    ClearCacheKeepLogins {},
    // ---- profiles (OD-028) ----
    ProfileCreate {
        name: String,
        color: Option<String>,
        user_agent: Option<String>,
        /// The user agent can never be changed again.
        #[serde(default)]
        ua_fixed: bool,
        #[serde(default = "yes")]
        notify: bool,
        avatar: Option<String>,
        /// Present = the secret profile (at most one).
        secret: Option<crate::app::profilecmd::NewSecret>,
    },
    ProfileUpdate {
        id: String,
        name: Option<String>,
        color: Option<String>,
        #[serde(default, deserialize_with = "some")]
        user_agent: Option<Option<String>>,
        ua_fixed: Option<bool>,
        notify: Option<bool>,
        notify_locked: Option<bool>,
        lock_after_min: Option<u32>,
        /// Empty = the first letter of the name.
        avatar: Option<String>,
    },
    /// When the picture of a profile is in the toolbar; null = of the main tabs.
    ProfileIcon {
        id: Option<String>,
        show: String,
    },
    /// null = the main tabs.
    ProfileSwitch {
        id: Option<String>,
    },
    /// Bring tabs of a profile to the main tabs (`main`), or send them back.
    TabsToMain {
        ids: Vec<String>,
        main: bool,
    },
    ProfileLock {},
    /// Also switches a disabled secret profile on.
    ProfileUnlock {
        password: Secret,
        /// Go to its tabs afterwards.
        #[serde(default)]
        open: bool,
    },
    ProfileDisable {
        password: Secret,
    },
    ProfilePassword {
        old: Secret,
        new: Secret,
    },
}

fn yes() -> bool {
    true
}

impl Cmd {
    /// The single Developer Mode gate (docs/SECURITY.md). `Err(name)` = a developer command whose
    /// toggle is off in `d` (= `Settings::effective()`): drop it, log only `name`. Public commands pass.
    pub fn dev_gate(&self, d: &crate::model::DeveloperSettings) -> Result<(), &'static str> {
        let (name, on) = match self {
            Cmd::Devtools { .. } => ("devtools", d.devtools_shortcut),
            Cmd::DevtoolsArea { .. } => ("devtools_area", d.devtools_shortcut),
            Cmd::DevtoolsClose { .. } => ("devtools_close", d.devtools_shortcut),
            Cmd::AgentPause { .. } => ("agent_pause", d.agent_control),
            Cmd::WindowSize { .. } => ("window_size", d.agent_control),
            Cmd::AgentAnswer { .. } => ("agent_answer", d.agent_control),
            Cmd::AgentsList { .. } => ("agents_list", d.agent_control),
            Cmd::AgentStop { .. } => ("agent_stop", d.agent_control),
            Cmd::AgentShow { .. } => ("agent_show", d.agent_control),
            Cmd::NetCapture { .. } => ("net_capture", d.network_console_panels || d.interceptor),
            Cmd::NetClear { .. } => ("net_clear", d.network_console_panels || d.interceptor),
            Cmd::NetGet { .. } => ("net_get", d.network_console_panels || d.interceptor),
            Cmd::NetExportHar { .. } => {
                ("net_export_har", d.network_console_panels || d.interceptor)
            }
            Cmd::NetReplay { .. } => ("net_replay", d.network_console_panels || d.interceptor),
            Cmd::NetConditions { user_agent, .. } if user_agent.is_some() => {
                ("net_conditions", d.network_console_panels && d.per_tab_ua)
            }
            Cmd::NetConditions { .. } => ("net_conditions", d.network_console_panels),
            Cmd::NetRuleUpsert { .. } => ("net_rule_upsert", d.request_rules),
            Cmd::NetRuleDelete { .. } => ("net_rule_delete", d.request_rules),
            Cmd::NetRuleMove { .. } => ("net_rule_move", d.request_rules),
            Cmd::NetIntercept { .. } => ("net_intercept", d.interceptor),
            Cmd::NetExport { .. } => ("net_export", d.interceptor),
            Cmd::CookiesList { .. } => ("cookies_list", d.cookie_tools),
            Cmd::CookieSet { .. } => ("cookie_set", d.cookie_tools),
            Cmd::CookieDelete { .. } => ("cookie_delete", d.cookie_tools),
            Cmd::CookiesExport { .. } => ("cookies_export", d.cookie_tools),
            Cmd::CookiesImport { .. } => ("cookies_import", d.cookie_tools),
            Cmd::SetEmulation { .. } => ("set_emulation", d.responsive_toolbar),
            // Scope `all` is the public global UA (same field as SettingsPatch.user_agent).
            Cmd::SetUserAgent { scope, .. } => (
                "set_user_agent",
                matches!(scope, UaScope::All) || d.per_tab_ua,
            ),
            Cmd::SetTabDns { .. } => ("set_tab_dns", d.per_tab_dns),
            Cmd::SnippetRun { .. } => ("snippet_run", d.page_tools),
            Cmd::PageCheck { .. } => ("page_check", d.page_tools),
            Cmd::PageCheckShow { .. } => ("page_check_show", d.page_tools),
            Cmd::SiteReset { .. } => ("site_reset", d.page_tools),
            Cmd::LocalServers { .. } => ("local_servers", d.page_tools),
            Cmd::ApiSend { .. } => ("api_send", d.api_client),
            Cmd::AskPick { .. } => ("ask_pick", d.page_tools),
            Cmd::AskPickEnd { .. } => ("ask_pick_end", d.page_tools),
            Cmd::AskSend { .. } => ("ask_send", d.page_tools),
            Cmd::AskDelete { .. } => ("ask_delete", d.page_tools),
            Cmd::AsksList { .. } => ("asks_list", d.page_tools),
            Cmd::MomentRec { .. } => ("moment_rec", d.page_tools),
            Cmd::MomentGet { .. } => ("moment_get", d.page_tools),
            Cmd::PageCompare { .. } => ("page_compare", d.page_tools),
            Cmd::PageSpeed { .. } => ("page_speed", d.page_tools),
            Cmd::PointSave { .. } => ("point_save", d.page_tools),
            Cmd::PointRestore { .. } => ("point_restore", d.page_tools),
            Cmd::PointDelete { .. } => ("point_delete", d.page_tools),
            Cmd::PointsList { .. } => ("points_list", d.page_tools),
            Cmd::ExtLoadUnpacked { .. } => ("ext_load_unpacked", d.load_unpacked_extensions),
            Cmd::UpdateSession {
                user_agent, proxy, ..
            } => (
                "update_session",
                (user_agent.is_none() || d.per_tab_ua) && (proxy.is_none() || d.isolated_accounts),
            ),
            _ => return Ok(()),
        };
        if on {
            Ok(())
        } else {
            Err(name)
        }
    }
}

/// A rounded rectangle in window coordinates (logical px).
#[derive(Deserialize, Debug, Clone, Copy, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Hole {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub r: f64,
}

pub const MAX_HOLES: usize = 32;

/// Drop malformed rectangles and cap the list (the values end up in Win32 region calls).
pub fn valid_holes(v: Vec<Hole>) -> Vec<Hole> {
    let ok = |n: f64| n.is_finite() && (-20_000.0..=20_000.0).contains(&n);
    v.into_iter()
        .filter(|h| [h.x, h.y, h.w, h.h, h.r].into_iter().all(ok))
        .filter(|h| h.w >= 1.0 && h.h >= 1.0 && h.r >= 0.0)
        .take(MAX_HOLES)
        .collect()
}

#[derive(Deserialize, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum LifeAction {
    Trim,
    Freeze,
    Idle,
    Wake,
}

#[derive(Deserialize, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum WindowAction {
    Minimize,
    ToggleMaximize,
    Close,
    /// Bring the window of a headless run on screen, or put it away again.
    Show,
    Hide,
    Drag,
    DragResizeN,
    DragResizeNw,
    DragResizeNe,
}

#[derive(Serialize, Debug)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Msg<'a> {
    State {
        state: &'a State,
        /// Fields left empty because they did not change: the UI keeps its previous value.
        stale: &'a [&'a str],
    },
    Metrics {
        metrics: &'a crate::model::Metrics,
    },
    FindResult {
        id: &'a str,
        index: i32,
        count: i32,
    },
    Permissions {
        items: &'a [crate::permissions::Item],
    },
    PermissionAsks {
        items: &'a [crate::permissions::AskView],
    },
    SignInAsks {
        items: &'a [crate::signin::Ask],
    },
    /// Picture at `/shot/<rev>`, handed out once.
    TabShot {
        id: &'a str,
        rev: u64,
    },
    SnippetResult {
        tab_id: &'a str,
        ok: bool,
        value: &'a str,
        logs: serde_json::Value,
        ms: f64,
    },
    PageCheck {
        tab_id: &'a str,
        url: &'a str,
        error: Option<&'a str>,
        facts: serde_json::Value,
        items: serde_json::Value,
    },
    LocalServers {
        items: &'a [crate::app::toolcmd::Server],
    },
    /// `tabs` = how many tabs share the process that uses `mb`.
    TabMem {
        id: &'a str,
        mb: f64,
        tabs: usize,
    },
    /// The store page of this tab offers a theme, which Flux cannot install.
    StoreTheme {
        id: &'a str,
        url: &'a str,
    },
    Downloads {
        items: &'a [crate::downloads::View],
    },
    /// Small delta for high-frequency tab events (title/url/loading/favicon/nav).
    TabPatch {
        id: &'a str,
        fields: serde_json::Map<String, serde_json::Value>,
    },
    Shortcut {
        action: &'a str,
    },
    /// Answer to `profile_create`, `_update`, `_unlock`, `_disable` and `_password`.
    ProfileResult {
        ok: bool,
        error: Option<&'a str>,
    },
    Logins {
        items: &'a [Item],
        error: Option<&'a str>,
    },
    /// No items = close it.
    LoginOffer {
        tab_id: &'a str,
        rect: Spot,
        insecure: bool,
        items: &'a [OfferItem],
    },
    /// `ask` None = withdrawn.
    LoginAsk {
        ask: Option<u64>,
        tab_id: &'a str,
        origin: &'a str,
        username: &'a str,
        update: bool,
    },
    LoginRevealed {
        login_id: &'a str,
        password: Hidden<'a>,
    },
    LoginResult {
        op: &'a str,
        ok: bool,
        error: Option<&'a str>,
        need: Option<&'a str>,
        added: Option<usize>,
        updated: Option<usize>,
        skipped: Option<usize>,
    },
    Toast {
        level: &'a str,
        text: &'a str,
    },
    ConfirmExternal {
        id: &'a str,
        url: &'a str,
    },
    FilePicked {
        purpose: &'a str,
        path: Option<&'a str>,
    },
    Processes {
        sampled_at: i64,
        system: crate::procs::Sys,
        rows: &'a [crate::procs::Row],
        saved_mb_est: f64,
    },
}

/// A password on its way to the chrome: `Debug` never prints it.
#[derive(Serialize)]
#[serde(transparent)]
pub struct Hidden<'a>(pub &'a str);

impl std::fmt::Debug for Hidden<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("[redacted]")
    }
}

pub fn parse(body: &str) -> Result<Cmd, serde_json::Error> {
    serde_json::from_str(body)
}

/// Origins the chrome view can have. wry on Windows maps `flux://ui/` to `http://flux.ui/`.
pub fn is_chrome_origin(uri: &str) -> bool {
    ["http://flux.ui", "flux://ui"].iter().any(|p| {
        uri == *p
            || uri
                .strip_prefix(p)
                .is_some_and(|r| r.starts_with(['/', '?', '#']))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn holes_are_bounded() {
        let h = |x: f64, w: f64| Hole {
            x,
            y: 0.0,
            w,
            h: 10.0,
            r: 4.0,
        };
        let got = valid_holes(vec![
            h(0.0, 5.0),
            h(f64::NAN, 5.0),
            h(1e9, 5.0),
            h(0.0, 0.0),
        ]);
        assert_eq!(got, vec![h(0.0, 5.0)]);
        assert_eq!(valid_holes(vec![h(0.0, 5.0); 100]).len(), MAX_HOLES);
        assert!(
            parse(r#"{"cmd":"cutout","rects":[{"x":1,"y":2,"w":3,"h":4,"r":5,"z":1}]}"#).is_err()
        );
        assert!(parse(r#"{"cmd":"cutout","rects":[]}"#).is_ok());
    }

    #[test]
    fn profile_commands() {
        let c = parse(r#"{"cmd":"profile_unlock","password":"hunter22"}"#).unwrap();
        assert!(matches!(c, Cmd::ProfileUnlock { open: false, .. }));
        assert!(!format!("{c:?}").contains("hunter22"));
        let c = r#"{"cmd":"profile_create","name":"S","secret":{"password":"hunter22"}}"#;
        let c = parse(c).unwrap();
        assert!(matches!(
            c,
            Cmd::ProfileCreate {
                notify: true,
                ua_fixed: false,
                secret: Some(_),
                ..
            }
        ));
        assert!(!format!("{c:?}").contains("hunter22"));
        assert!(parse(r#"{"cmd":"profile_create","name":"S","locked":false}"#).is_err());
        let bad = r#"{"cmd":"profile_create","name":"S","secret":{"password":"a","x":1}}"#;
        assert!(parse(bad).is_err());
        assert!(parse(r#"{"cmd":"profile_switch","id":null}"#).is_ok());
        assert!(parse(r#"{"cmd":"tabs_to_main","ids":["a"]}"#).is_err());
    }

    #[test]
    fn parses_valid() {
        assert!(matches!(
            parse(r#"{"cmd":"overlay_commit"}"#),
            Ok(Cmd::OverlayCommit {})
        ));
        assert!(matches!(
            parse(r#"{"cmd":"ext_install_store","input":"abc"}"#),
            Ok(Cmd::ExtInstallStore { .. })
        ));
        assert!(matches!(
            parse(r#"{"cmd":"ext_install_file","path":null}"#),
            Ok(Cmd::ExtInstallFile { path: None })
        ));
        assert!(matches!(
            parse(r#"{"cmd":"ext_popup","id":"a","x":1.5,"y":2}"#),
            Ok(Cmd::ExtPopup { .. })
        ));
        assert!(matches!(
            parse(
                r#"{"cmd":"permission_set","origin":"https://a.com","kind":"camera","state":"ask"}"#
            ),
            Ok(Cmd::PermissionSet { .. })
        ));
        assert!(
            parse(r#"{"cmd":"permission_set","origin":"a","kind":"x","state":"ask"}"#).is_err()
        );
        assert!(matches!(
            parse(r#"{"cmd":"pick_background"}"#),
            Ok(Cmd::PickBackground {})
        ));
        assert!(matches!(
            parse(r#"{"cmd":"ext_popup_warm"}"#),
            Ok(Cmd::ExtPopupWarm {})
        ));
        assert!(matches!(
            parse(r#"{"cmd":"ready"}"#),
            Ok(Cmd::Ready { patches: false })
        ));
        let c = parse(r#"{"cmd":"new_tab","url":"x.com","mode":"temporary"}"#).unwrap();
        assert!(matches!(
            c,
            Cmd::NewTab {
                mode: Some(SessionMode::Temporary),
                ..
            }
        ));
        let c = parse(r#"{"cmd":"move_tab","id":"a","index":1,"group_id":null}"#).unwrap();
        assert!(matches!(
            c,
            Cmd::MoveTab {
                group_id: Some(None),
                ..
            }
        ));
        let c = parse(r#"{"cmd":"move_tab","id":"a","index":1}"#).unwrap();
        assert!(matches!(c, Cmd::MoveTab { group_id: None, .. }));
        assert!(parse(r#"{"cmd":"set_settings","settings":{"perf_mode":"eco"}}"#).is_ok());
        assert!(matches!(
            parse(r#"{"cmd":"tab_lifecycle","ids":["a"],"action":"idle"}"#),
            Ok(Cmd::TabLifecycle {
                action: LifeAction::Idle,
                ..
            })
        ));
        assert!(parse(r#"{"cmd":"end_process","pid":-1}"#).is_err());
        assert!(parse(r#"{"cmd":"free_memory_now"}"#).is_ok());
        let c = parse(r#"{"cmd":"window","action":"toggle_maximize"}"#).unwrap();
        assert!(matches!(
            c,
            Cmd::Window {
                action: WindowAction::ToggleMaximize
            }
        ));
        assert!(parse(r#"{"cmd":"open_external","id":"x"}"#).is_ok());
        let c = parse(r#"{"cmd":"update_session","id":"s","name":"n"}"#).unwrap();
        assert!(matches!(c, Cmd::UpdateSession { .. }));
        assert!(parse(r#"{"cmd":"shield_site","host":"a.com","enabled":false}"#).is_ok());
        assert!(parse(r#"{"cmd":"shield_update_lists"}"#).is_ok());
        assert!(parse(r#"{"cmd":"shield_session","session_id":"s","enabled":null}"#).is_ok());
        assert!(parse(r#"{"cmd":"set_settings","settings":{"shields":{"enabled":false,"lists":[{"id":"easylist","enabled":true}]},"privacy":{"gpc":false}}}"#).is_ok());
        let c = parse(r#"{"cmd":"session_export","id":"s","passphrase":"hunter2hunter2","include":{"cookies":true}}"#).unwrap();
        assert!(
            !format!("{c:?}").contains("hunter2"),
            "passphrase must not reach Debug output"
        );
        assert!(parse(r#"{"cmd":"session_import","path":"C:/x.flux-session"}"#).is_ok());
        assert!(parse(r#"{"cmd":"pick_file","purpose":"export","filters":[{"name":"x","extensions":["txt"]}]}"#).is_ok());
    }

    #[test]
    fn rejects_bad() {
        assert!(parse(r#"{"cmd":"rm_rf"}"#).is_err());
        assert!(parse(r#"{"cmd":"ext_remove"}"#).is_err());
        assert!(parse(r#"{"cmd":"ext_popup","id":"a","x":1}"#).is_err());
        assert!(parse(r#"{"cmd":"ext_confirm","key":"t","accept":true,"x":1}"#).is_err());
        assert!(parse(r#"{"cmd":"shield_site","host":"a.com"}"#).is_err());
        assert!(parse(r#"{"cmd":"set_settings","settings":{"privacy":{"nope":true}}}"#).is_err());
        assert!(parse(r#"{"cmd":"ready","extra":1}"#).is_err());
        assert!(parse(r#"{"cmd":"close_tabs"}"#).is_err());
        assert!(parse(r#"{"cmd":"close_tabs","ids":"a"}"#).is_err());
        assert!(parse(r#"{"cmd":"set_settings","settings":{"bogus":1}}"#).is_err());
        assert!(parse(r#"{"cmd":"new_tab","mode":"weird"}"#).is_err());
        assert!(parse(r#"{"cmd":"window","action":"explode"}"#).is_err());
        assert!(parse(r#"{"cmd":"window"}"#).is_err());
        assert!(parse("not json").is_err());
        assert!(parse(r#"{"t":"back"}"#).is_err());
    }

    #[test]
    fn parses_dev() {
        let c =
            parse(r#"{"cmd":"update_session","id":"s","user_agent":null,"proxy":"http://h:1"}"#)
                .unwrap();
        assert!(matches!(
            c,
            Cmd::UpdateSession {
                user_agent: Some(None),
                proxy: Some(Some(_)),
                ..
            }
        ));
        let c = parse(r#"{"cmd":"update_session","id":"s","name":"n"}"#).unwrap();
        assert!(matches!(
            c,
            Cmd::UpdateSession {
                user_agent: None,
                proxy: None,
                ..
            }
        ));
        assert!(parse(r#"{"cmd":"net_capture","id":"x","on":true}"#).is_ok());
        assert!(
            parse(r#"{"cmd":"net_conditions","id":"x","preset":"slow3g","user_agent":null}"#)
                .is_ok()
        );
        assert!(parse(r#"{"cmd":"net_rule_upsert","rule":{"id":"1","scope":{"kind":"global"},"enabled":true,"pattern":"*","action":{"kind":"block"}}}"#).is_ok());
        assert!(
            parse(r#"{"cmd":"net_rule_upsert","rule":{"id":"1","scope":{"kind":"x"}}}"#).is_err()
        );
        assert!(parse(
            r#"{"cmd":"cookie_delete","session_id":"s","name":"a","domain":"d","path":"/"}"#
        )
        .is_ok());
        assert!(
            parse(r#"{"cmd":"set_emulation","ids":["a"],"emulation":{"preset":"iphone-15"}}"#)
                .is_ok()
        );
        assert!(parse(r#"{"cmd":"set_emulation","ids":["a"],"emulation":null}"#).is_ok());
        assert!(parse(r#"{"cmd":"set_user_agent","scope":"all","user_agent":null}"#).is_ok());
        assert!(parse(r#"{"cmd":"cookies_export","session_id":"s","format":"netscape"}"#).is_ok());
        assert!(parse(
            r#"{"cmd":"cookies_import","session_id":"s","format":"json","path":"C:/c.json"}"#
        )
        .is_ok());
    }

    #[test]
    fn rejects_bad_dev() {
        assert!(parse(r#"{"cmd":"set_user_agent","scope":"everything"}"#).is_err());
        assert!(parse(r#"{"cmd":"set_emulation","ids":["a"],"emulation":{"bogus":1}}"#).is_err());
        assert!(parse(r#"{"cmd":"cookies_export","session_id":"s","format":"xml"}"#).is_err());
        assert!(
            parse(r#"{"cmd":"session_export","id":"s","include":{"cookies":true,"x":1}}"#).is_err()
        );
    }

    #[test]
    fn developer_commands_refused_when_off() {
        use crate::model::DeveloperSettings;
        let off = DeveloperSettings::none();
        let on = DeveloperSettings {
            cookie_tools: true,
            load_unpacked_extensions: true,
            per_tab_ua: true,
            ..Default::default()
        };
        for b in [
            r#"{"cmd":"devtools","id":"x"}"#,
            r#"{"cmd":"ext_load_unpacked","path":null}"#,
            r#"{"cmd":"net_capture","id":"x","on":true}"#,
            r#"{"cmd":"net_clear","id":"x"}"#,
            r#"{"cmd":"net_get","id":"x","req_id":"r","body":false}"#,
            r#"{"cmd":"net_export_har","id":"x","include_secrets":false}"#,
            r#"{"cmd":"net_replay","id":"x","req_id":"r"}"#,
            r#"{"cmd":"net_conditions","id":"x","preset":"slow3g"}"#,
            r#"{"cmd":"net_rule_delete","rule_id":"1"}"#,
            r#"{"cmd":"net_rule_move","rule_id":"1","index":0}"#,
            r#"{"cmd":"cookies_list","session_id":"s"}"#,
            r#"{"cmd":"cookie_delete","session_id":"s","name":"a","domain":"d","path":"/"}"#,
            r#"{"cmd":"set_emulation","ids":["a"],"emulation":null}"#,
            r#"{"cmd":"set_user_agent","scope":"tabs","ids":["a"],"user_agent":"x"}"#,
            r#"{"cmd":"set_user_agent","scope":"session","session_id":"s","user_agent":"x"}"#,
            r#"{"cmd":"set_tab_dns","ids":["a"],"server":"https://dns.google/dns-query"}"#,
            r#"{"cmd":"snippet_run","id":"a","code":"1"}"#,
            r#"{"cmd":"page_check","id":"a"}"#,
            r#"{"cmd":"page_check_show","id":"a","at":0}"#,
            r#"{"cmd":"site_reset","id":"a"}"#,
            r#"{"cmd":"local_servers"}"#,
            r#"{"cmd":"cookies_export","session_id":"s","format":"json"}"#,
            r#"{"cmd":"cookies_import","session_id":"s","format":"json","path":"C:/c.json"}"#,
            r#"{"cmd":"update_session","id":"s","proxy":"http://h:1"}"#,
            r#"{"cmd":"update_session","id":"s","user_agent":"x"}"#,
        ] {
            let c = parse(b).unwrap();
            assert!(c.dev_gate(&off).is_err(), "{b} must be refused");
            assert!(c.dev_gate(&on).is_ok(), "{b} must pass when enabled");
        }
        // Public commands are never gated.
        for b in [
            r#"{"cmd":"set_user_agent","scope":"all","user_agent":null}"#,
            r#"{"cmd":"update_session","id":"s","name":"n"}"#,
            r#"{"cmd":"new_tab"}"#,
            r#"{"cmd":"session_export","id":"s"}"#,
        ] {
            assert!(parse(b).unwrap().dev_gate(&off).is_ok(), "{b}");
        }
        // Sub-toggles are separate: cookie tools do not unlock unpacked extensions.
        let only = DeveloperSettings {
            cookie_tools: true,
            load_unpacked_extensions: false,
            ..DeveloperSettings::none()
        };
        assert!(parse(r#"{"cmd":"cookies_list","session_id":"s"}"#)
            .unwrap()
            .dev_gate(&only)
            .is_ok());
        assert!(parse(r#"{"cmd":"ext_load_unpacked","path":null}"#)
            .unwrap()
            .dev_gate(&only)
            .is_err());
    }

    #[test]
    fn origin_check() {
        assert!(is_chrome_origin("http://flux.ui/index.html"));
        assert!(is_chrome_origin("flux://ui/"));
        assert!(!is_chrome_origin("http://flux.ui.evil.com/"));
        assert!(!is_chrome_origin("https://example.com/"));
        assert!(!is_chrome_origin("http://flux.uix/"));
        assert!(!is_chrome_origin("https://flux.ui/"));
    }
}
