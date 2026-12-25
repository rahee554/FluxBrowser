> **2026-12-05 correction (main session):** rows marked VERIFIED here mean a named test exists; the unit tests were then run and pass (67 public / 90 dev), but e2e tests were not run. Live results for both builds, which override this table where they differ: [LIVE_VERIFICATION_2026-12-05.md](LIVE_VERIFICATION_2026-12-05.md). Session isolation, Shields, network/console capture, navigation are now LIVE-verified; Developer Mode switch confirmed absent in the public build.

# Flux feature inventory and implementation matrix

Date: 2026-12-05. Scope: what EXISTS in code today (`apps/desktop/src/**`, `crates/flux-mcp`, `ui/src/lib/*`, `apps/desktop/tests/*`).

Method: read `CLAUDE.md`, `docs/audit/2026-11-30-backlog-audit.md` (2026-11-30 audit, reused, not redone), `project-discovery.md` section 23, then grep and read of code for each feature. Absence claims come from grep over `apps/desktop/src`, `crates`, `ui/src`, not from missing docs. **Nothing was built, run or tested for this document.** No test result is quoted; "VERIFIED" means a named test exists that covers the behaviour (or 2026-11-30-backlog-audit.md cites log evidence), not that it was run today. e2e tests are `#[ignore]` and were not run (2026-11-30-backlog-audit.md G-9).

Legend. Edition: **P** public build, **DM** Developer Mode runtime (switch exists in `model.rs` but nothing consumes it yet, see F-01), **DEV** developer feature that was compile-time in the old dev binary (`cfg(feature = "dev")`; UI `DEV` const). OD-021 (2026-12-25) moves these to Developer Mode switches in one binary; the code change is in progress, so the status of each row is unchanged until verified. Status words: BUILT, VERIFIED, PARTIAL, NEEDS REVIEW, NEEDS IMPROVEMENT, BROKEN, PLANNED, PROPOSED, BLOCKED, DEPRECATED. PLANNED = in `IMPROVEMENT_PLAN`/TASK_BACKLOG with an id; PROPOSED = no commitment (project-discovery Q-list "UNDECIDED" or no mention). Cell prefixes: L limits, S security, P perf. "Unit" tests are `#[test]` fns in the named file.

## 1. Summary counts (rows in section 2)

- VERIFIED: 39
- BUILT: 22
- PROPOSED: 12
- PARTIAL: 8
- PLANNED: 6
- NEEDS REVIEW: 6
- NEEDS IMPROVEMENT: 2
- BROKEN: 1
- Total rows: 96. BLOCKED and DEPRECATED: 0 rows (`dev_features` is DEPRECATED in code, listed in section 4).

Totals: 94 `#[test]` fns found in `apps/desktop/src` and `crates` (grep, not run); 8 e2e files in `apps/desktop/tests` (all `#[ignore]`). MCP tools registered: **51** (`crates/flux-mcp/src/main.rs:603-653`, 51 `tool(` entries; test `base64_and_rpc` asserts 51 at :722). `docs/MCP.md` has no count; README says 21, PLAN 39, AGENTS/CHANGELOG 42.

## 2. Feature matrix

Columns: Feature | Source (file:line, key fn) | Ed | Status | Docs | Tests | Limits / security / perf | Recommended improvement.

### 2.1 Tabs, windows, organisation

| Feature | Source | Ed | Status | Docs | Tests | Notes | Improve |
|---|---|---|---|---|---|---|---|
| Tabs: new, close, activate, navigate, back/fwd/reload/stop | `browser.rs:322 new_tab`, `:399 activate`, `:435 close_tabs`, `:531 navigate`; `app.rs:1052-1095`; `webviews.rs` | P | VERIFIED | TAB_MANAGEMENT, IPC | `tab_create_close_reopen`, `url_normalization`; LIVE log (backlog 1.1) | L: `new_tab` default mode isolates (D-10). P: one WebView per live tab | Default public new tab to the single profile (P2-4) |
| Address bar / URL+search normalisation | `browser.rs:1016 normalize_url`; `ui/lib/AddressBar.svelte` | P | VERIFIED | SPEC | `url_normalization` | L: no suggestions (no history/bookmarks). S: scheme handling tested | Add history-less suggestions only after Q12 decision |
| Reopen closed tab | `browser.rs:492 reopen_closed`; SQLite `recently_closed` (`store.rs:19`) | P | VERIFIED | TAB_MANAGEMENT | `tab_create_close_reopen`; store `roundtrip` | L: list, not a menu of items; persisted across restarts | Add "recently closed" menu entry list |
| Recently closed list UI | `store.rs:19`; `actions.ts` closeWithUndo | P | PARTIAL | - | none | L: undo toast + Ctrl+Shift+T only; no browsable list | Expose list in menu |
| Pinned tabs | `browser.rs:574 pin_tabs`; shortcut Ctrl+Shift+P | P | BUILT | TAB_MANAGEMENT | `move_and_state_roundtrip` (state only) | L: no distinct pinned visual verified live | Add live check, small-tab rendering |
| Duplicate / rename / move / reorder tabs, multi-select + BulkBar | `browser.rs:513,581,590`; `ui/lib/BulkBar.svelte`, `TabStrip.svelte` | P | VERIFIED | TAB_MANAGEMENT | `move_and_state_roundtrip` | P5-3: no virtualisation, 50+ tabs unmeasured | Measure 50+ tabs (P5-3) |
| Tab groups (name, colour, collapse, reorder, delete) | `browser.rs:623-722`; `TabStrip.svelte`; `actions.ts newGroupDialog` | P | VERIFIED | TAB_MANAGEMENT | `group_reassign_keeps_session_and_delete_keeps_sessions` | - | - |
| Vertical tabs / sidebar | `ui/lib/Sidebar.svelte`; `ui.svelte.ts:22` (sidebar forced off unless `VITE_EDITION=dev`); `platform.rs:48` Ctrl+Shift+B | DEV | BUILT | UI_DESIGN | none | L: public hides it; shortcut dead in public (P5-5); Q10 UNDECIDED | Owner decision Q10 before work |
| Vertical tabs in public | none | P | PROPOSED | project-discovery Q10 | - | - | Decide Q10 |
| Multi-window | `webviews.rs:259,307` deny `window.open`; `app.rs:589 Ev::NewWindow` opens a tab; one `Window` only | P | PROPOSED | none | - | L: single window by design | Decide with private-window shape (5.2) |
| Private window / incognito | none; only `temporary` session mode `ipc.rs NewTab`, `browser.rs drop_temporary:991` | P | PLANNED | P3-5, decision 5.2 | `temporary_session_gc_and_delete_session` (temp session only) | L: no window; temp tab is a tab-level session. S: needs isolation test + SR review | Specify shape (5.2) then implement |
| Split view | none | P | PROPOSED | Q-list | - | - | Defer |
| Workspaces (create/rename/delete/switch, per-ws active tab) | `browser.rs:724-797`; `app.rs:1225-1240`; UI only in `Sidebar.svelte` | DEV (UI) / P (state) | PARTIAL | TAB_MANAGEMENT | `workspace_switch_remembers_active` | L: state and IPC exist in public, no public UI (grep: only Sidebar uses workspace) | Decide public UI or hide IPC |
| Tab search / quick switcher | `ui/lib/QuickSwitcher.svelte`; Ctrl+Shift+A (`platform.rs:40`, `shortcuts.ts`) | P | BUILT | UI_DESIGN | none | L: searches tabs only | - |
| Tab suspension / sleep (LRU, idle, max live) | `browser.rs:806-902 suspend/wake/apply_suspension`; `app.rs:485 tick`, `:777` | P | NEEDS REVIEW | MEMORY | `suspension_lru_and_idle`, `switching_away_from_long_used_tab_does_not_suspend_it`; LIVE log | L: D-01 reload/blank on return, 60 s rule at `browser.rs:881` | Resolve 5.3, treat 90-byte snapshot as failure (A-3) |
| Idle-with-snapshot | `app/perfcmd.rs:282 idle_begin`, `perf.rs:260 restore_js` | P | NEEDS REVIEW | MEMORY | `snapshot_bounds`, `restore_script_embeds_snapshot_as_a_string_literal`; e2e_mem | L: log shows 90-byte snapshot ("~0 MB freed") | Validate snapshot size before commit |
| Memory saver (balanced/eco, playing-audio exemption, never-list) | `perf.rs`, `app/perfcmd.rs:209 saver_tick`, `platform.rs:269 IsDocumentPlayingAudio` | P | VERIFIED | MEMORY, EDITIONS | `eligibility_rules`, `never_list_matches_subdomains`, `stages`, `pressure`; `e2e_mem.rs memory_management`; LIVE (log) | P5-1: tick every 5 s spawns a thread | Idle CPU pass (P5-1) |
| Tab crash recovery (reload once, then fall back) | `browser.rs:970 set_crashed`, `:979 recover_crashed`; `platform.rs:136 ProcessFailed` hook | P | VERIFIED | MEMORY | `crashed_active_tab_reloads_once_then_falls_back` | L: D-08 four chrome-process failures logged 2026-11-30 | Trace D-08 |
| Session restore (tabs, groups, workspaces) after exit | `store.rs:65 save`, `main.rs` open+recovery, `browser.rs:563 restore_tab` | P | VERIFIED | SESSION_MANAGEMENT | store `roundtrip`, `migrations_*`, `v2_database_migrates_to_v3`; `e2e.rs session_isolation_and_restore` | L: no "restore previous session" prompt after a crash; no scroll/form state | Add crash-restore prompt |
| Tab drag out / URL drop | `ui/lib/drop.ts` (URL drops; internal drags use own MIME) | P | BUILT | - | none | S: drop URL validated by normalize_url | - |

### 2.2 Sessions and accounts (isolation)

| Feature | Source | Ed | Status | Docs | Tests | Notes | Improve |
|---|---|---|---|---|---|---|---|
| Per-session WebView2 profiles (isolation core) | `browser.rs:173-322`, `webviews.rs:382` profile per tab | P (default mode) / DEV (UI) | VERIFIED | SESSION_MANAGEMENT, SECURITY | `session_modes`, `temporary_session_gc_and_delete_session`; `e2e.rs session_isolation_and_restore` | L: public still defaults to `isolated` (D-10, `model.rs:386`), account wording in menus (D-06). Product rule says no isolation in public | P2-4 and migration P2-5 |
| Isolated/shared/temporary tab modes in public UI | `ipc.rs NewTab.mode`; `actions.ts:64-90`; `TopBar.svelte:25` | P | NEEDS IMPROVEMENT | CLAUDE.md rule | none | L: contradicts "no tab-isolated sessions" in public | Remove from public UI/IPC |
| Session create/update/delete/clear-data, colours | `app.rs:1162-1224`; `SessionDialog.svelte` | DEV (UI) / P (IPC) | BUILT | SESSION_MANAGEMENT | `session_modes` | S: IPC reachable in public build (not cfg-gated, `ipc.rs:117-137`) | Gate per P2-2 |
| Per-session UA / proxy | `browser.rs session_ua_and_proxy`; `app/netcmd.rs`; `webviews.rs proxy_args_and_dirs` | DEV | VERIFIED | NETWORK | `session_ua_and_proxy`, `proxy_args_and_dirs`, `emulation_presets_and_ua_precedence`; `e2e_io.rs` | L: proxy recreates tabs; S: proxy creds stay out of logs (unaudited) | SR check of proxy credential handling |
| Global proxy | `model.rs:228`; `main.rs` env creation | P | BUILT | NETWORK | `proxy_args_and_dirs` (args only) | L: restart required | - |
| Session export/import (`.flux-session`, encrypted) | `app/sessionio.rs`; `ipc.rs:252 SessionExport/Import`; `SessionIODialog.svelte`, `sessionio.ts` | P (IPC not gated) + DEV | VERIFIED | SESSION_IO | `envelope_roundtrip_and_failures`, `plaintext_envelope_roundtrip`, `secret_is_redacted_and_passphrase_rules`, `export_paths_are_validated`; `e2e_io.rs` | S: bearer credential; Argon2id+XChaCha20; plaintext opt-in. L: localStorage not exported. Public reachability conflicts with docs (see conflicts) | Confirm intended edition; SR review |
| Cookie import/export (Netscape, JSON) | `app/sessionio.rs`; `cookie.rs` | DEV | VERIFIED | SESSION_IO | `netscape_roundtrip`, `json_roundtrip_and_editthiscookie_input`, `host_only_cookies_set_by_url` | S: plaintext credentials | - |

### 2.3 Page, navigation and browser chrome capabilities

| Feature | Source | Ed | Status | Docs | Tests | Notes | Improve |
|---|---|---|---|---|---|---|---|
| Custom title bar, window controls, drag/resize, maximise | `ipc.rs WindowAction`; `platform.rs:441 WM_NCCALCSIZE`; `app.rs:981`; `TopBar.svelte` | P | BUILT | UI_DESIGN | none | - | Live-check snap/maximise |
| Fullscreen F11 | grep `fullscreen`/`F11`/`0x7A` in src: none | P | PLANNED | P3-3 | - | L: no HTML fullscreen (`ContainsFullScreenElement`) handling either | Implement P3-3 incl. page fullscreen |
| Find in page | `app.rs:1352` `window.find`; `FindBar.svelte`; Ctrl+F | P | NEEDS IMPROVEMENT | UI_DESIGN | none | L: no highlight/count (TODO at `app.rs:1353`, ICoreWebView2Find) | Use ICoreWebView2Find |
| Zoom (Ctrl +/-/0, per-site) | `apps/desktop/src/zoom.rs`; `app.rs` PageZoom, `apply_site_zoom`; `browser.rs set_site_zoom`; `TopBar.svelte` zoom chip; `shortcuts.ts` | P | BUILD_VERIFIED | none | `zoom::steps_through_levels_and_clamps`; `store.rs` site_zoom roundtrip | L: Ctrl+/- keys not live-verified (SendKeys blocked); `SetAreBrowserAcceleratorKeysEnabled(false)` (`platform.rs:238`) may block native zoom keys | Live-verify keys; add to MCP automation |
| Bookmarks (star, Library panel) | `browser.rs toggle_bookmark/remove_bookmark`; `store.rs` bookmarks table (v5); `Library.svelte`; `TopBar.svelte` star | P | BUILD_VERIFIED | PRIVACY | `browser.rs bookmark_history_tests`; `privacy_rule_tests`; `store.rs bookmark_store_tests` | L: temporary-session tabs refused; stored URL has userinfo stripped, query strings kept; no folders or import | Live-verify panel; decide query-string policy |
| History (recorded, search, clear by range) | `browser.rs record_visit/clear_history`; `store.rs` history table (v5, cap 2000); `Library.svelte` | P | BUILD_VERIFIED | PRIVACY | `browser.rs bookmark_history_tests`; `privacy_rule_tests` | L: private and temporary-session pages never recorded; query strings stored; "All" does not clear site zoom | Live-verify; decide query-string policy |
| Print / Save as PDF | none; browser accelerators disabled (`platform.rs:238`) | P | PROPOSED | none | - | L: Ctrl+P likely dead | Add Ctrl+P via ShowPrintUI |
| PDF viewing | `webviews.rs:97` disables only `msPdfOOUI` (PDF UI overlay) feature | P | NEEDS REVIEW | none | none | L: relies on WebView2 built-in viewer; untested | Open a PDF live |
| Downloads | `procs.rs:362 add_DownloadStarting`, `:407 StateChanged`, `unique_name`; toast in `app.rs` | P | IMPLEMENTED | IMPROVEMENT_PLAN P0-1 | `unique_name_never_overwrites` (helper only). Live 2026-12-25: file download with progress, finished message and list (`downloads.rs`, `DownloadsButton.svelte`) | L: open, show in folder and cancel not verified live. S: filename sanitising via `file_name()` only | CORE-5 |
| Picture-in-picture | none in src (only `Picture` snapshot wording) | P | PROPOSED | none | - | L: Chromium native PiP button may work in page | Live-check |
| Media controls / audio indicator / mute | `platform.rs:269 IsDocumentPlayingAudio` used only to exempt tabs from sleep | P | PARTIAL | MEMORY | `eligibility_rules` | L: no speaker icon, no mute, no media-key UI | Surface playing state in tab strip |
| Site permissions (camera, mic, location, notifications) | `permissions.rs`, `app.rs permission_views`, `SitePermissions.svelte` | P | LIVE_VERIFIED | IPC (`permissions_list`, `permission_set`) | Live 2026-12-25: permission set and list; question UI (section 2.3a) | S: lasting answers are WebView2's own, per profile | CORE-6 |
| Certificate / connection info | grep `certificate`: none | P | PROPOSED | none | - | L: no padlock info; `http://` colour only (AddressBar) | Add ServerCertificate display |
| External-protocol open with confirm | `app.rs:1003 OpenExternal`, `ipc.rs ConfirmExternal`, test `external_requests` | P | VERIFIED | SECURITY | `external_requests`, `rate_limit` | S: confirm required, url must match stored | - |
| New-window requests become tabs | `webviews.rs:259,307`; `app.rs:589` | P | BUILT | - | `nav_rules` | L: popup windows (OAuth) lose opener relationship | Test OAuth flows |
| Context menus | `ui/lib/Menu.svelte`, `MenuList.svelte` (chrome). Page menu: native items plus ours (`platform.rs` `hook_page_menu`) | P | LIVE_VERIFIED | UI_DESIGN | none | - | - |
| Chrome-UI-ready handshake | `app.rs:972 Cmd::Ready`, `ui/App.svelte` | P | BROKEN | backlog D-02 | none | L: 14/15 launches logged ready; no retry/timeout | A-2 |
| Freeze-frame overlay for menus | `app.rs:814 screenshot`, `:1031 Overlay`, `:1045 OverlayCommit` | P | VERIFIED | backlog 1.1 | none | P: 98 ms capture, 144 ms commit (log) | - |
| Screenshot (tabs) | `app.rs:842`, `ipc.rs Screenshot` | P | BUILT | IPC | none | - | - |
| Command palette | none; `QuickSwitcher` is tab-only; `focus_search` Ctrl+K opens address bar | P | PROPOSED | none | - | - | Extend QuickSwitcher with actions |
| Keyboard shortcuts (table + cheat sheet) | `platform.rs:27 map_shortcut`; `ui/lib/shortcuts.ts`, `ShortcutsDialog.svelte` | P | VERIFIED | UI_DESIGN | `shortcuts` (platform), `rate_limit` | L: Ctrl+B/Ctrl+Shift+B dead in public; "new_same/new_temp" account semantics | Clean public table (P5-5) |
| Focus mode | `ui.svelte.ts focus`; shortcuts.ts `focus_mode` (no key) | P | BUILT | - | none | L: no keybinding | - |
| Task manager (per-process memory/CPU, end process) | `procs.rs`, `app/perfcmd.rs`, `ui/lib/TaskManager.svelte`; Shift+Esc | P | VERIFIED | MEMORY | `tree_walk`, `pid_allow_list`, `rows_group_processes`; `e2e_mem.rs`; LIVE (log "ended process") | S: end_process allow-list tested. D-04 | - |
| Settings UI (theme, perf, search URL, privacy, cache, saver) | `ui/lib/Settings.svelte`; `model.rs:205 Settings`; `SettingsPatch` | P | PARTIAL | IPC | `presets_and_settings_patch`, `cache_and_saver_defaults_and_patch`, `developer_mode_model` | L: Dev Mode section missing (P1-3); still reads `dev_features` | P1-3/P1-4 |
| Search engines | single `search_url` string (`model.rs:214`, `browser.rs:1086 search`, Settings) | P | PARTIAL | - | `url_normalization` | L: one URL template, no engine list/keywords/suggestions | Add engine presets |
| Themes (system/light/dark) | `model.rs apply` validates; `app.css` | P | BUILT | UI_DESIGN | `presets_and_settings_patch` | - | - |
| Liquid glass look | `platform.rs set_glass, picture`; `app.rs apply_look, behind`; `app.css :root[data-glass]` | P | LIVE_VERIFIED | UI_DESIGN, IPC | none; seen live 2026-12-25 | L: needs Windows 11 22H2 | - |
| Toasts, dialogs | `Toasts.svelte`, `Dialog.svelte` | P | BUILT | UI_DESIGN | none | - | - |

### 2.3a Round of 2026-12-25

Listed here to keep one table. Status source "Run": the main session's report of a live run on 2026-12-25, passed to the
doc engineer. No screenshot or log line is stored in the repo, and nothing was re-run for this table. Paths are under
`apps/desktop/src` and `ui/src/lib`. These rows are not counted in section 1. Tasks: REGISTRY M6.

| Feature | Source | Ed | Status | Evidence | Notes |
|---|---|---|---|---|---|
| Ctrl+G group/ungroup; hover card with picture and memory | `actions.ts groupNow`, `shortcuts.ts`, `TabStrip.svelte`, `app/pagecmd.rs tab_shot, tab_mem` | P | LIVE_VERIFIED | Run | Memory is per process |
| Page menu as in Chrome; Inspect also with Developer Mode off | `platform.rs hook_page_menu`; `model.rs DeveloperSettings::public` | P | LIVE_VERIFIED | Run | OD-025 |
| DevTools docked right/bottom/left or window; element picker | `devdock.rs`, `Devtools.svelte` | P | LIVE_VERIFIED | Run; unit `only_devtools_windows_are_taken` | No debugging port |
| Permission question: until close / always / never | `permissions.rs`, `PermissionAsk.svelte` | P | LIVE_VERIFIED | Run | OD-025 |
| Extensions panel pin, on/off, remove; off ones hidden | `ExtBar.svelte` | P | LIVE_VERIFIED | Run | - |
| In-page "Add to Flux"; theme note | `app/pagecmd.rs`, `ext/mod.rs STORE_BUTTON_JS` | P | LIVE_VERIFIED | Run | OD-025 |
| Tab drag slide; F logo animation | `TabStrip.svelte`, `Logo.svelte` | P | LIVE_VERIFIED | Run | - |
| `view-source:` address; zoom icon in address bar | `browser.rs set_url`, `AddressBar.svelte` | P | LIVE_VERIFIED | Run | - |
| Tab sleep time and Stay active | `app/pagecmd.rs tab_sleep`, `browser.rs set_sleep_after` | P | LIVE_VERIFIED | Run | Private tabs not saved |
| Custom DNS over HTTPS | `dns.rs`, `Dns.svelte` | P | LIVE_VERIFIED | Run; unit tests in `dns.rs` | Applies after restart |
| User agents: templates, saved, all tabs, per site/path, per tab | `ua.rs`, `UserAgents.svelte` | P; per tab DM | LIVE_VERIFIED | Run; unit tests in `ua.rs` | OD-025 |
| Window settings: corners, bar height, tab size, buttons, reset | `model.rs InterfaceSettings`, `Settings.svelte`, `app.css` | P | LIVE_VERIFIED | Run; unit `interface_changes_only_to_known_values` | - |
| Six live wallpapers that react to the pointer | `live.ts`, `LiveWallpaper.svelte` | P | LIVE_VERIFIED | Run | CPU cost not measured |
| Request interceptor, UI | `app/intercept.rs`, `InterceptPanel.svelte` | DM | LIVE_VERIFIED | Run; unit tests in `intercept.rs` | OD-025 |
| Request interceptor, agent (`net_intercept`) | `app/intercept.rs`, `crates/flux-mcp/src/lib.rs` | DM | TEST_VERIFIED | e2e `agent_intercepts_headless` (`tests/e2e_net.rs`), headless, automation API | MCP tool itself not covered by that test |
| Sidebar redesign; numbered, coloured sessions | `Sidebar.svelte`, `browser.rs add_numbered_session` | DM | LIVE_VERIFIED | Run | - |
| Offline page game "Signal run" | `OfflineGame.svelte`, `ErrorPage.svelte` | P | LIVE_VERIFIED | Run | - |

### 2.4 Privacy and security

| Feature | Source | Ed | Status | Docs | Tests | Notes | Improve |
|---|---|---|---|---|---|---|---|
| Shields: ad/tracker blocking (Brave adblock engine, lists) | `shield.rs`, `shield/webview.rs`, `app/shieldcmd.rs`, `ShieldButton.svelte` | P | VERIFIED | PRIVACY | `engine_from_inline_list`, `shield_decisions_and_site_toggle`, `request_types`, `list_validation_and_settings`, `hosts`; `e2e_shield.rs`, `e2e_shield_real.rs` | L: no scriptlets/`$removeparam`/`$csp`; blocked reqs get 403. P: list build in background | - |
| Cosmetic filtering | `shield.rs`, `shield/webview.rs` | P | VERIFIED | PRIVACY | `cosmetic_generic_and_host`; e2e_shield | - | - |
| HTTPS upgrade, tracking-param stripping, GPC | `shield.rs` `https_rules`, `param_stripping`, `nav_pipeline` | P | VERIFIED | PRIVACY | `https_rules`, `param_stripping`, `nav_pipeline`; e2e_shield (GPC) | - | - |
| Per-site shield toggle, filter list update (24 h) | `shieldcmd.rs`; `ipc.rs ShieldSite/ShieldUpdateLists/ShieldSession` | P | VERIFIED | PRIVACY | `shield_decisions_and_site_toggle` | S: lists downloaded over network, validated | - |
| Tracking prevention level + autosave/autofill off | `shield/webview.rs`; log lines (LIVE per backlog) | P | VERIFIED | PRIVACY | none unit | - | Add unit test |
| Password manager | none (only "autosave off") | P | PROPOSED | Q9 UNDECIDED | - | - | Decide Q9 |
| Autofill | disabled by design (`general_autofill=false`) | P | PROPOSED | Q9 | - | - | - |
| Clear browsing data / clear cache keep logins | `platform.rs ClearBrowsingData`; `Cmd::ClearCacheKeepLogins` | P | VERIFIED | MEMORY | `e2e_cache.rs trim_frees_cache_but_keeps_logins` | L: no UI for full clear (cookies/history) | Add clear-data UI |
| Smart cache cleaning | `perf.rs`, `app/perfcmd.rs`; `CacheSettings` | P | VERIFIED | EDITIONS | `scan_counts_only_cache_dirs`, `dead_cache_sweep_keeps_live_and_default`; e2e_cache | - | - |
| IPC origin check, `deny_unknown_fields`, rate limit, log redaction | `ipc.rs:611`, `webviews.rs:185`, `app.rs:536,1378` | P | VERIFIED | IPC, SECURITY | `origin_check`, `parses_valid`, `rejects_bad`, `ipc_summary_hides_body`, `rate_limit`, `origin_log_drops_path_query_userinfo` | L: D-05 `webviews.rs:375,400` unaudited | A-5 |
| Public build rejects dev commands | `ipc.rs:592` | P | VERIFIED | EDITIONS | `general_rejects_dev_cmds` (only with `--no-dev` build) | - | - |
| Panic hook + log rotation | `main.rs:178`, `rotates_only_above_limit` | P | VERIFIED | - | `rotates_only_above_limit` | L: backlog G-8 says no panic hook/rotation: STALE, code has both | Fix backlog G-8 |
| Private-browsing persistence guarantee | none | P | PLANNED | 5.2 | - | - | See private window |

### 2.5 Extensions

| Feature | Source | Ed | Status | Docs | Tests | Notes | Improve |
|---|---|---|---|---|---|---|---|
| Web Store install (id/URL, CRX3 verify, theme reject) | `ext/mod.rs download_crx`, `ext/crx.rs`, `ext/manifest.rs`, `app/extcmd.rs` | P | NEEDS REVIEW | EXTENSIONS | `crx3_verifies_and_rejects_tampering`, `unzip_blocks_slip_and_streams`, `store_input_parsing`, `package_prepare_pins_id_and_rejects_bad`, `rejects_and_sanitizes`; `e2e_ext.rs store_ubo_lite_and_dark_reader` (not run) | L: backlog 1.1: no install recorded in log | Live-verify (P4-1) |
| `.crx`/`.zip` file install, Web Store `.crx` download interception | `procs.rs:381 crx_id` -> `Ev::ExtStore`; `ext/mod.rs` | P | NEEDS REVIEW | EXTENSIONS | `crx_id_accepts_store_file_names` | - | Live-verify (A-1) |
| Load unpacked | `ipc.rs ExtLoadUnpacked` `cfg(dev)`; `extcmd.rs` | DEV | VERIFIED | EXTENSIONS | `e2e_ext.rs unpacked_extension_lifecycle` | L: should be DM runtime (P4-2) | P4-2 |
| Per-profile sync, enable/disable/remove/pin/update, popup, options | `ext/wv.rs`, `app/extcmd.rs`, `ExtBar.svelte`, `ExtManager.svelte`, `ExtPrompt.svelte` | P | BUILT | EXTENSIONS | `compat_levels`, `versions_and_ids` | L: daily update check unlive; permission prompt UI `ExtPrompt` | P4-3/P4-4 |
| Extension compat analysis (manifest) | `ext/manifest.rs`, `extcompat.ts` | P | VERIFIED | EXTENSIONS | `compat_levels` | - | - |
| Extension worker wrapper (`tabs.query`, `windows.*`, `action.onClicked` for MV3 installs) | `ext/worker.rs`, `ext/mod.rs` `prepare` | P | IMPLEMENTED | EXTENSIONS | `worker.rs` unit tests; general 159 pass (main session run 2026-12-25). Live: Picture-in-Picture toolbar click delivered; Dark Reader popup names the site | Probe fixture for `tabs.query` not run (EXT-4) | EXT-4, EXT-8 |
| Web Store install with progress; Add to Flux | `ext/mod.rs`, `app/extcmd.rs`, downloads button | P | IMPLEMENTED | EXTENSIONS | Live 2026-12-25: Dark Reader and uBlock Origin Lite installed with progress. Cancel not verified live | Native messaging not verified | EXT-3 |
| Error pages (offline, connection errors, retry) | `ui/lib/ErrorPage.svelte`, browser-drawn page | P | IMPLEMENTED | UI_DESIGN | Live 2026-12-25: unknown host and refused connection shown; cleared on retry | No-IPC check and certificate errors not verified | CORE-12 |
| Start page (wallpapers, gradients, clock, bookmarks, most visited, recently closed); accent colours | `ui/lib/StartPage.svelte`, `Customise.svelte`, `background.ts`, `theme.ts` | P | IMPLEMENTED | UI_DESIGN Round 5 | Code only. Not re-run live in this pass | Visual check light and dark pending (UI-1, UI-3) | UI-1, UI-3 |

### 2.6 Developer features (old compile-time DEV; target DM switches, OD-021)

| Feature | Source | Ed | Status | Docs | Tests | Notes | Improve |
|---|---|---|---|---|---|---|---|
| Developer Mode setting + `effective()` | `model.rs:215-222,446`; `DeveloperSettings` | DM | PARTIAL | IMPROVEMENT_PLAN | `developer_mode_model` | L: no caller of `effective()` outside model (grep) (D-07). `#[allow(dead_code)]` at `model.rs:445` | P1-2b |
| Native DevTools (WebView2's own: Elements, Network, Console) | `app/pagecmd.rs devtools`, `devdock.rs`; `platform.rs` keys; dock button `DevDock.svelte` | P (OD-025) | LIVE_VERIFIED | EDITIONS | Docked and window modes: section 2.3a | Open from the dock button not separately reported | DEV-4, DEV-2 |
| Developer dock (Request rules, Conditions, Cookies) | `DevDock.svelte`, `dock.svelte.ts`, `dock.net.svelte.ts` | DEV | BUILD_VERIFIED | UI_DESIGN | general 159 and dev 169 tests pass (main session run 2026-12-25) | Live dock check not run | P3-4, DEV-2 |
| Network panel (capture, detail, HAR, replay, cURL) | REMOVED per OD-017. `NetworkPanel.svelte` and `NetDetailPane.svelte` deleted (git status). WebView2's DevTools Network tab replaces it | DEV | BUILD_VERIFIED | NETWORK | general 159 and dev 169 tests pass (main session run 2026-12-25). Backend tests (`lifecycle_and_ring`, `har_redaction`, ...) not re-checked in this pass | Backend in `net.rs` not reviewed for dead code | DEV-2 |
| Console panel | REMOVED per OD-017. `ConsolePanel.svelte` deleted. WebView2's DevTools Console replaces it | DEV | BUILD_VERIFIED | - | general 159 and dev 169 tests pass (main session run 2026-12-25). `net.rs` console ring not reviewed | Remove dead console backend if nothing uses it | DEV-2 |
| Request rules (block/mock/redirect/delay/modify headers) | `net.rs`, `RulesPanel.svelte`, SQLite `net_rules` (`store.rs:23`) | DEV | VERIFIED | NETWORK | `rule_precedence_and_scopes`, `rule_validation`, `glob`; `e2e_net.rs` | - | - |
| Network conditions / throttling | `net.rs`, `ConditionsPanel.svelte` | DEV | VERIFIED | NETWORK | `presets_and_conditions` | - | - |
| Cookie tools (list/set/delete) | `app/netcmd.rs`, `CookiesPanel.svelte` | DEV | BUILT | NETWORK | `e2e_io.rs` | S: values shown, treat as secrets | - |
| Device emulation / responsive toolbar | `app/netcmd.rs`, `DeviceBar.svelte`, `emu.ts`; `store.rs tab_emulation_persists` | DEV | VERIFIED | NETWORK | `emulation_presets_and_ua_precedence`, `tab_emulation_persists`; `e2e_io.rs` | - | P3-1 |
| Per-tab UA | `app/netcmd.rs`, `net.rs` | DEV | VERIFIED | NETWORK | `emulation_presets_and_ua_precedence`; e2e_io | - | - |
| Unpacked ext, isolated accounts, cookie tools as runtime DM | see 2.2/2.5 | DM | PLANNED | P2-2 | - | L: about 100 `cfg(dev)` sites (my grep: app.rs 34, ipc.rs 24, sessionio 20, main 13, platform 9, store 7, webviews 6, perfcmd 3, others) | P2-1 classification |

### 2.7 Automation and MCP (was compile-time dev only; OD-021: Agent control switch, `flux.exe --mcp`)

| Feature | Source | Ed | Status | Docs | Tests | Notes | Improve |
|---|---|---|---|---|---|---|---|
| Agent control API (127.0.0.1, token, audit log) | `automation.rs`, `app/agentcmd.rs` | DM | LIVE_VERIFIED | MCP | `refuses_self_escalation_and_dialogs`, `auth_and_parse`; live on/off run | Off by default; off = no listener or file (OD-021) | - |
| Page control over CDP (snapshot, locators, frames, dialogs, uploads, assertions) | `pagectl.rs`, `pagectl/` | DM | LIVE_VERIFIED | MCP | `pagectl::tests`; live MCP run | Speed table in MCP.md | Faster snapshot |
| MCP server (79 tools, `flux.exe --mcp`) | `crates/flux-mcp/src/lib.rs`, `browser_tools.rs` | DM | LIVE_VERIFIED | MCP.md | `rpc`, `unknown_arguments_are_named`; `e2e_mcp` | - | - |
| Controlled tab: lock, Take over, Give back | `app/agentcmd.rs`, `TabStrip.svelte`, `AddressBar.svelte` | DM | LIVE_VERIFIED | MCP | `refuses_self_escalation_and_dialogs`; live run with 11 refused routes | OD-023 | - |
| Headless and isolated runs | `main.rs`, `flux-mcp/src/lib.rs` | DM | LIVE_VERIFIED | MCP | `isolated_headless_run` | A real window outside every screen | - |
| Built-in and saved scripts, recording | `flux-mcp/src/scripts.rs` | DM | LIVE_VERIFIED | MCP | `scripts::tests`; live run | No video | - |
| MCP `launch_browser` | `crates/flux-mcp/src/lib.rs` | DM | LIVE_VERIFIED | MCP | live MCP run | - | - |
| Fixture server | `bin/fixture_server.rs` | DEV | BUILT | DEVELOPMENT | used by e2e | - | - |

### 2.8 Platform, release and tooling

| Feature | Source | Ed | Status | Docs | Tests | Notes | Improve |
|---|---|---|---|---|---|---|---|
| Installer (Inno Setup) | `installer/flux.iss`, `scripts/build-release.ps1` | P | BUILT | RELEASE | none | L: unsigned (G-4), no clean-machine test (G-3), two installers in `dist/` (5.10) | Clean-VM test |
| Auto-update (app) | grep `updater` or `auto_update`: none (extension update check exists, separate) | P | PLANNED | 5.7, DOC-10 | - | S: needs signed channel | Decide 5.7 |
| Code signing | none | P | PLANNED | 5.6 | - | - | Decide 5.6 |
| CI | `.github/workflows/ci.yml` (fmt, clippy both editions, tests, ui check/build, build job) | both | BUILT | DEVELOPMENT | - | L: e2e only via manual dispatch; README badge has `OWNER` placeholder. Backlog G-12 "no CI" is STALE | Fix backlog G-12, README badge |
| Crash capture (panic hook) | `main.rs:178` panic hook only | P | PARTIAL | - | none | L: no minidumps | - |
| Logging (`%LOCALAPPDATA%\Dotlane\logs`) with rotation | `main.rs`, `rotates_only_above_limit` | P | VERIFIED | - | `rotates_only_above_limit` | - | - |
| SQLite persistence (WAL, migrations v1-v3) | `store.rs` | P | VERIFIED | SPEC | `migrations_set_version_and_are_idempotent`, `roundtrip`, `v2_database_migrates_to_v3` | - | - |
| `flux://ui/` asset protocol | `assets.rs` | P | VERIFIED | SECURITY | `path_safety` | S: traversal tested | - |
| Benchmarks | `tests/bench.rs` | P | BUILT | PERFORMANCE | (itself) | `#[ignore]` | - |
| Import from other browsers, bookmarks, history, sync, PWA/app mode | none (grep) | P | PROPOSED | Q8, Q12 | - | - | Decide Q8/Q12 |

## 3. Not found in code (explicit list)

Password manager, autofill, split view, multi-window, DevTools / inspect element (Developer Mode), find-in-page highlighting, permissions UI, certificate info, command palette, PWA/install-as-app, certificate info, permission prompts handler, audio mute/media controls UI, PiP UI, import from browsers, app auto-update, code signing. Grep terms: `bookmark`, `history` (only `HistoryChanged` nav events, `ext/manifest.rs` permission names), `fullscreen`, `zoom`, `PermissionRequested`, `certificate`, `pwa`, `updater`.

## 4. Incomplete, abandoned, duplicated or experimental code

| Item | Where | Note |
|---|---|---|
| Developer Mode model unused | `model.rs:215-222,446`, `#[allow(dead_code)]` | No consumer; UI reads `dev_features` (`Settings.svelte:201`, `TopBar.svelte`) |
| Deprecated setting kept | `model.rs:215 dev_features` | Marked deprecated; migration only; DEPRECATED |
| Find is a stub | `app.rs:1353` | `window.find`, TODO for ICoreWebView2Find |
| Console panel uncontracted | `ui/lib/ConsolePanel.svelte` (deleted) | Resolved: panel removed (OD-017, DEV-2) |
| Mock layers in UI | `ui/lib/mock.ts`, `mock.impl.ts`, `mock.net.ts` | Browser-only dev mock of IPC; not in product path |
| Dead sidebar shortcut in public | `platform.rs:48`, `shortcuts.ts:toggle_sidebar` | P5-5 |
| Public UI shows account/session menus | `actions.ts:64-90`, `App.svelte:130`, `TopBar.svelte:25` | D-06 |
| Duplicated shortcut tables | `platform.rs:27` and `ui/lib/shortcuts.ts` | Two sources for keys (native accelerator map + UI table); kept in step by hand |
| Duplicated "net" UI state | `dock.svelte.ts`, `dock.net.svelte.ts`, `netopts.ts` | Possible overlap; not analysed |
| Two installers in dist | `dist/Flux-Setup-0.1.0.exe`, `FluxSetup-0.1.0.exe` | 5.10 |

## 5. Doc-vs-code conflicts

| # | Doc says | Code says |
|---|---|---|
| C-1 | README:45,123 MCP "21 tools"; PLAN:100 "39"; AGENTS:29 and CHANGELOG:43,48 "42" | 51 registered (`main.rs`, asserted by test) |
| C-2 | 2026-11-30-backlog-audit.md G-12: "No CI" | `.github/workflows/ci.yml` exists (fmt, clippy x2, tests x2, UI, build) |
| C-3 | 2026-11-30-backlog-audit.md G-8: "no panic hook, no rotation" | `main.rs:178` panic hook; `rotates_only_above_limit` test |
| C-4 | README:107 installer not done | `installer/flux.iss` and `dist/*.exe` exist |
| C-5 | EDITIONS.md:20 public has multi-account sessions | CLAUDE.md product rule says no; code still isolates by default (D-10) |
| C-6 | CLAUDE.md: Developer Mode is a runtime switch gating features | Gates are compile-time `cfg(dev)`; `effective()` unused (D-07) |
| C-7 | docs treat session export/import as dev-style tooling | `SessionExport/SessionImport` are not `cfg(dev)` in `ipc.rs:252` (reachable in public); only cookie export/import is gated |
| C-8 | project-discovery:210 "bookmarks/history: NEEDS CLARIFICATION" | Confirmed absent by grep |
| C-9 | `.claude/` listing in project-discovery 24.1 (`builder`, `reviewer`, `tester`) | Replaced (git status: deleted; new agents untracked) |
| C-10 | `CLAUDE.md` references `docs/INDEX.md`, `docs/FEATURE_CHECKLIST.md`, `docs/DECISIONS.md` | Absent in `docs/` (listing) |

## 6. Top findings

1. Developer Mode switch is dead code: no consumer of `effective()`; all dev gating still compile-time (~100 `cfg(dev)` sites).
2. Public build still defaults to isolated sessions and exposes account menus, against the product rule (D-06, D-10).
3. Session export/import IPC is reachable in the public binary (C-7); needs owner/SR confirmation.
4. Core browser basics absent: bookmarks, history, fullscreen, zoom, print, permissions, certificate info, password manager, private window.
5. MCP has 51 tools; four docs quote 21/39/42.
6. Find in page is a `window.find` stub.
7. Downloads handler exists with no UI, no live run, helper-only test.
8. Tab idle snapshot of 90 bytes (D-01) and missing "chrome UI ready" (D-02) are open reliability defects.
9. Backlog entries G-8 and G-12 are stale (CI and panic hook exist).
10. e2e coverage is broad (8 files) but all `#[ignore]`; none run in this audit.
