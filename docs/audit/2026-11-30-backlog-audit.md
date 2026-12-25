# Flux task backlog and audit

Date: 2026-11-30. Method: read of the docs listed in the brief, then grep and read of the code for each claim; the app log `%LOCALAPPDATA%\Dotlane\logs\flux.log` was read directly. Nothing was built or run for this audit: no cargo, no UI build, no live app. Test counts quoted below come from `project-discovery.md` section 23 and were not re-run.

Status words follow CLAUDE.md: PLANNED, IN_PROGRESS, IMPLEMENTED, BUILD_VERIFIED, TEST_VERIFIED, LIVE_VERIFIED, BLOCKED. LIVE_VERIFIED is used only where the app log proves the behaviour. BUILD_VERIFIED and TEST_VERIFIED rest on the 62-test / clippy / UI-build run recorded in `project-discovery.md:23`, not on a re-run today.

## 1. Status snapshot

### 1.1 Public build (`flux`, no `dev` feature)

| Area | Status | Evidence |
|---|---|---|
| Startup, window, first tab, chrome UI | LIVE_VERIFIED (14 of 15 launches, see D-02) | log lines `startup: ... chrome UI ready at 645.3 ms` (13:01:04); 15 `app ready` marks, 14 `chrome UI ready` marks. Startup mark code: `apps/desktop/src/main.rs:51`, `app.rs:971` |
| Tab create / switch / close, page WebViews per tab, one WebView2 profile per session | LIVE_VERIFIED | `webview created tab=... profile=...` many times in the log; `webviews.rs:382` |
| Shields (tracking prevention level, autosave off) | LIVE_VERIFIED | `tracking prevention level set=3 read back=3`, `password autosave/general autofill set to false` on every view creation; code `apps/desktop/src/shield/webview.rs` |
| Freeze-frame overlay for menus | LIVE_VERIFIED | `page snapshot captured after 98 ms` / `overlay committed after 144 ms`; `app.rs:814`, `app.rs:1047` |
| Tab suspension and memory pressure handling | LIVE_VERIFIED (runs); correctness open (D-01) | `suspended 2 tab(s)` 13:02:25; `memory pressure: need ~613 MB` 13:06:35; `app.rs:485`, `browser.rs:869`, `app/perfcmd.rs` |
| Idle snapshot of sleeping tab | LIVE_VERIFIED (runs); result suspicious | `tab 8d10ea8a... idle (snapshot 90 bytes, ~0 MB freed)` 13:07:40; `app/perfcmd.rs:422` |
| Extensions, Web Store install | IMPLEMENTED | `ext/mod.rs`, `ext/crx.rs`, `app/extcmd.rs`, `procs.rs` `crx_id`. Log shows only `ext synced ...: [] added=false`; no install recorded. `project-discovery.md:23` rows P0-2, P4-1 say not run end to end |
| Downloads (`DownloadStarting` handler, toasts) | IMPLEMENTED | `procs.rs` `hook_view` per `project-discovery.md:23` row P0-1. No download in the log. No test added, although IMPROVEMENT_PLAN P0-1 requires one |
| Spinner ends at DOMContentLoaded | IMPLEMENTED | `app.rs:545-562` (`Ev::Loading`, `Ev::Ready`), `platform.rs`. Unverified on heavy pages (P0-3) |
| Settings model: `developer_mode`, `DeveloperSettings`, `effective()`, migration, patch fields | TEST_VERIFIED (unit test only) | `model.rs:215-220`, `model.rs:444-458`, `model.rs:507`, test `developer_mode_model` at `model.rs:666`. Not wired to UI or to IPC handlers (see 1.3) |
| Account/session wording and isolated tab modes | IMPLEMENTED (should be removed, P2-4) | `ui/src/lib/actions.ts:64,85-88`, `TabStrip.svelte:283-287`, `App.svelte:134` |
| F11 fullscreen | PLANNED (not implemented) | grep for `f11` / `fullscreen` over `apps/desktop/src` and `ui/src` returns nothing |
| Private window | PLANNED (not implemented) | `ipc.rs:114` has only a `temporary` tab mode; no window concept |
| Installer (unsigned) | IMPLEMENTED | `installer/flux.iss`; built files `dist/FluxSetup-0.1.0.exe` (Nov 4). No signing step: grep for `signtool` / `Sign` in `installer/flux.iss` and `scripts/build-release.ps1` finds nothing. README says installer not done (`README.md:107`): doc conflict |

### 1.2 Developer Mode and dev binary (`flux-dev`, `--features dev`)

| Area | Status | Evidence |
|---|---|---|
| Developer dock, network, console, cookies, rules | IMPLEMENTED (dev binary only) | `ui/src/lib/DevDock.svelte`, `NetworkPanel.svelte`, `app/netcmd.rs`; gated by build-time `DEV` (`ui/src/lib/edition.ts`) and `cfg(feature = "dev")`. Not run in this audit. The log has an older dev run (automation API on 127.0.0.1, 2026-11-03, line 8) |
| Native DevTools | IMPLEMENTED, compile-time gated | `app.rs:1326` `#[cfg(feature = "dev")] Cmd::Devtools`; F12 and Ctrl+Shift+I swallowed in public at `platform.rs:90-97` |
| Device emulation, per-session UA and proxy | IMPLEMENTED, compile-time gated | `ui/src/lib/DeviceBar.svelte`, `emu.ts`; Rust side `app/netcmd.rs` |
| Automation API, MCP server | IMPLEMENTED, compile-time only (correct per CLAUDE.md) | `apps/desktop/src/automation.rs`, `crates/flux-mcp/`; docs say 21/39/42 tools, code registers 51 per `docs/AI_ENVIRONMENT_AUDIT.md:19` (not recounted here) |
| Runtime Developer Mode switch | IMPLEMENTED in Rust, NOT in UI | UI still reads `dev_features`: `ui/src/lib/actions.ts:72`, `Settings.svelte:201`, `TopBar.svelte:53,82`, `types.ts:30`. grep for `developer_mode` in `ui/src` returns nothing |
| Runtime gating of dev features | PLANNED | About 102 `cfg(feature = "dev")` sites remain (grep count by file: app.rs 28, ipc.rs 23, sessionio.rs 15, main.rs 10, platform.rs 7, store.rs 7, webviews.rs 4, perfcmd.rs 2, browser.rs 2, extcmd/shieldcmd/ext-mod/model 1 each) |
| Session isolation e2e | IMPLEMENTED, not run | `apps/desktop/tests/e2e.rs` (`#[ignore]`, needs `--features dev`) |

### 1.3 Facts that change task scope

- `Settings::effective()` exists but no caller outside `model.rs` uses it: grep for `effective()` and `developer_mode` in `app.rs`, `ipc.rs`, `app/*.rs` finds nothing. P1-2's "enforced in Rust" is only true inside the model unit test. See D-07.
- No security-reviewer classification of the `cfg(feature = "dev")` sites exists in the repo (grep of `docs/` and `.claude/` finds only the agent definition and plan text). P2-1 is therefore still needed in full.
- `docs/EDITIONS.md` still describes the old two-edition design and says the general edition has multi-account sessions (`docs/EDITIONS.md:20`), which conflicts with the confirmed product rule "no tab-isolated sessions in public" (`CLAUDE.md`).

## 2. Open defects

Severity: High = data or session loss, security, or frequent visible failure. Medium = visible but recoverable. Low = cosmetic or doc.

| Id | Symptom | Where | Suspected cause | Sev | Evidence |
|---|---|---|---|---|---|
| D-01 | Returning to a tab after idle reloads it or shows a blank page | `browser.rs:869-895` (`apply_suspension`), `app.rs:485-490` (`tick`), `app.rs:777-783` (wake), `app/perfcmd.rs:404-422` (idle snapshot) | The tab view is destroyed (suspend) after `suspend_after_min`; default Balanced is 20 min, Eco 5 (`model.rs:186-191`). Wake recreates the view from the stored URL, so page state is lost (reload by design). Blank case: the idle snapshot can be tiny. Not yet proven which of the two paths the user hit | High | Log: `suspended 2 tab(s)` 13:02:25, `suspended 1 tab(s)` 13:06:25 and 13:06:30. `tab 8d10ea8a... idle (snapshot 90 bytes, ~0 MB freed)` 13:07:40: a 90-byte snapshot is not a real image, so a freeze-frame or placeholder shown on return would be blank. Tabs can also be suspended after only 60 s idle when `live > max_live_webviews` (`browser.rs:881,889`). Reproduction not run |
| D-02 | Chrome UI sometimes does not report "chrome UI ready" on launch | `app.rs:971` (`Cmd::Ready`), `ui/src/App.svelte:83-84` (sender), `webviews.rs:185` (origin check) | Not determined. The `ready` message is sent once from `onMount`; if it is dropped (IPC origin or timing before the bridge exists) Rust never sets `patches` and never clears `views.overlay`. No retry or timeout exists | High | Log: 15 `startup: app ready, event loop starting` marks vs 14 `chrome UI ready` marks. The launch at 12:58:33 has `app ready` (line after 12:58:33.579) and a first view load but no `chrome UI ready`, and the next start is 13:01:04. Not LIVE-reproduced under a debugger |
| D-03 | Background tabs show no loading indicator until activated | `ui/src/lib/TabStrip.svelte:267,270` (dot only under `DEV`; spinner only when `mode === "normal"`), `ui/src/lib/store.svelte.ts:29-30` (`isBusy`), `browser.rs:909-922` (`set_loading` sets Loading only if `state.is_live()`), `app.rs:545-562` | Two candidates: (1) Rust never gets `Ev::Loading` for a hidden view or `set_loading` ignores it for non-live state; (2) UI hides the spinner for tabs whose state is not `loading` or `unloaded`. `isBusy` also requires `url !== "about:blank"`, so a background tab opened by link shows nothing until its URL commits | Medium | Code read only; no reproduction. Needs a run with a link opened in a background tab and the log at debug level |
| D-04 | Chrome process failure `kind=6 reason=2 exit 0x1` at 12:49:50 | `platform.rs:240-262` (`hook_chrome`), `app/perfcmd.rs` (task manager "ended process") | Per the WebView2 enum, kind 6 is the GPU process and reason 2 is TERMINATED, so a GPU process was killed externally. It followed `ended process 2728` by 84 ms, which is the task manager's end-process command. Probably a user action, not a crash. Which PID 2728 was is not recorded | Low (probably expected) | Log lines 565-566 in `flux.log`: `ended process 2728` then `chrome ProcessFailed: kind=6 reason=2 exit_code=0x1`. Handler reloads the chrome only for kinds 1 and 0 (`platform.rs:262`), so no reload followed; the app kept working (log continues). Earlier real failures: 12:24:00, 12:27:12, 12:28:29 (`chrome process failed; reloading UI`) and `kind=0 reason=0 exit_code=0xc0000005` at 12:31:28 (access violation in the browser process), so D-08 |
| D-05 | Log lines in `webviews.rs` and `app.rs` need re-check after the redaction change | `webviews.rs:185`, `:192`, `:265`, `:375`, `:400`, `:494`; `app.rs:536`, `:682`, `:1004` | Not a confirmed leak. Checked: `webviews.rs:185` uses `origin_for_log` (scheme and host only, test at `app.rs:601`); `app.rs:536` uses `ipc_summary` (cmd name and length only, test at `app.rs:1376`). Not safe by inspection: `webviews.rs:375` logs `{msg}` and `:400` logs `{e}` (error text may include a URL or path); `app.rs:682` logs the scheme only (fine); `app.rs:1004` logs a fixed string. `webviews.rs:382` logs tab id and profile id (internal ids, fine) | Medium | Read of the listed lines. The `{msg}` and `{e}` contents were not traced to their sources |
| D-06 | Public build still shows account/session wording in the new-tab menu and the new-tab page | `ui/src/lib/actions.ts:82-90` (`newTabModeItems`: "New tab in new account", "Same account", "Choose account", "Private (temporary)"), `actions.ts:64` ("New tab in same {acct}"), `ui/src/App.svelte:130-135` (new-tab page: "New account tab", "More...", explanatory text), `ui/src/lib/TopBar.svelte:25-26` ("Choose account") | Menus were relabelled with `acct`, not removed. The tab-strip session "+" button is `{#if DEV}`-gated in source (`TabStrip.svelte:283-287`; public gets one "New tab" button at line 289), so a session "+" seen in the public app means a stale `ui/dist` or the dev binary; not confirmed in the running app. The right-click menu is bound only to the DEV buttons | Medium | Code read; contradicts CLAUDE.md "No tab-isolated sessions" in public. Fix is P2-4 |
| D-07 | `Settings::effective()` not enforced anywhere at runtime | `model.rs:444`; no callers in `app.rs`, `ipc.rs`, `app/*.rs` | P1-2 wrote the model but the IPC handlers and the dev command gates were not switched to it | Medium | grep for `developer_mode` and `effective()` across `apps/desktop/src` finds only `model.rs` |
| D-08 | Earlier browser-process crash `0xc0000005` and repeated chrome reloads | `platform.rs:240-262`, `app.rs:626-628` | Unknown. Four chrome-process failures within 8 minutes on 2026-11-30 (12:24, 12:27, 12:28, 12:31). Possibly related to the extension or theme crash noted in CLAUDE.md, or to development builds being killed | Medium | Log lines 482, 492, 502, 512-513 |
| D-09 | Docs disagree with code | `README.md:107` (installer not done) vs `dist/FluxSetup-0.1.0.exe`; `docs/EDITIONS.md:20` (public has accounts); `docs/AI_ENVIRONMENT_AUDIT.md:19` (51 tools) vs `docs/MCP.md` (counts) | Docs not updated | Low | Files cited |
| D-10 | `new_tab`, `tab_mode`, `default_session_mode` defaults still isolate in the public model | `model.rs` `Default for Settings` (`default_session_mode: "isolated"`) | P2-4 not done; the public build opens a new session per tab by default | Medium | `model.rs:386-389` |

Count: 10 defects (D-04 is probably expected behaviour and D-05 is unconfirmed).

## 3. Remaining plan tasks (dependency order)

Owners: RE = rust-engineer, QF = quick-fix, UI = Opus UI session (only author of `ui/src/**`), TR = test-runner, SR = security-reviewer. Every task is done only with real test or measurement output and the status word recorded in `docs/FEATURE_CHECKLIST.md`.

### Stage A: verify what is already written (no new design)

| Id | Title | Edition | Owner | Depends on | Done when |
|---|---|---|---|---|---|
| A-1 | Live-verify P0-1, P0-2, P0-3 (download, `.crx` route, spinner) | both | TR (then UI/Opus runs the app) | none | Log or screenshot recorded; a download unit test added (plan P0-1 requires a test) |
| A-2 | Reproduce and fix D-02 (missing "chrome UI ready") | public | RE (Rust timeout/retry) + UI (sender) | none | 20 consecutive launches all log `chrome UI ready`; failure path logged without secrets |
| A-3 | Diagnose D-01 (idle reload/blank) and decide behaviour | public | RE | none; needs product decision 5.3 | Reproduction with log; either scroll/form state kept or a clear "tab was sleeping" UI; snapshot of 90 bytes treated as failure |
| A-4 | Diagnose D-03 (background loading indicator) | both | RE (event path) then UI (spinner) | none | Background tab opened by link shows spinner; Rust test for `set_loading` on background tab |
| A-5 | Re-check log redaction (D-05) | both | SR | none | Report listing every `tracing` call in `webviews.rs`, `app.rs` with source of its arguments; any leak fixed with a test |
| A-6 | Trace the browser-process failures (D-08) | public | TR / RE | none | Cause recorded or marked unreproducible |

### Stage B: settings and Developer Mode (plan P1)

| Id | Title | Edition | Owner | Depends on | Done when |
|---|---|---|---|---|---|
| P1-3 | Settings "Developer Mode" section: one switch, collapsible sub-settings, nothing dev-visible when off | both | UI | D-07 fix (P1-2b below) | Settings screenshot in both states; `ui/src/lib/types.ts` matches `docs/IPC.md` |
| P1-2b | Enforce `effective()` in the IPC handlers and every runtime-gated command (finish P1-2) | both | RE | none | Test: a sub-setting patch while `developer_mode` is off changes nothing observable through IPC |
| P1-4 | Replace UI reads of `dev_features` and of `DEV` (for runtime features) with `developer_mode` / `effective` | both | UI | P1-2b, P1-3 | grep of `ui/src` finds no developer feature reading `DEV` alone or `dev_features` |

### Stage C: gating refactor (plan P2)

| Id | Title | Edition | Owner | Depends on | Done when |
|---|---|---|---|---|---|
| P2-1 | Classify the roughly 102 `cfg(feature = "dev")` sites as compile-only vs runtime, write to `docs/EDITIONS.md`. No security-reviewer report exists in the repo, so this is needed in full | both | SR | none | Written list, every site named by file:line, reviewed by the owner |
| P2-2 | Move runtime-group sites (DevTools, emulation, dock, net/console, unpacked extensions, cookie tools, isolated accounts) to runtime checks | both | RE (UI part: UI) | P2-1, P1-2b | Both binaries build; `cargo test -p flux --bins` and `--features dev` pass; clippy clean |
| P2-3 | Keep automation and MCP behind `cfg(feature = "dev")`; symbol check of `flux.exe` | dev | RE, SR | P2-2 | Documented symbol/string check shows no automation or MCP in the public binary; `cargo tree` for the public build |
| P2-4 | Remove isolated/existing/temporary tab modes and account wording from the public UI and IPC; public `new_tab` always opens a normal tab in the single profile | public | RE (IPC, model default D-10) + UI (menus D-06) | P2-2 | Public UI has no account menu; isolation e2e still passes in dev (`cargo test -p flux --features dev --test e2e -- --ignored`); IPC doc updated first |
| P2-5 | Public settings migration: stored sessions and `default_session_mode` handled for existing users | public | RE | P2-4; product decision 5.4 | Old settings file loads; test added |

### Stage D: public features and Developer Mode features (plan P3, P4)

| Id | Title | Edition | Owner | Depends on | Done when |
|---|---|---|---|---|---|
| P3-3 | F11 fullscreen and Esc exit (no code exists today) | both | RE (platform + app) + UI (chrome hides) | none | F11 toggles; Esc exits; recorded in the running app |
| P3-5 | Private window (a window with a temporary profile, wiped on close) | public | RE (profile lifecycle, needs isolation test per CLAUDE.md) + UI | P2-4; product decision 5.2 | Window opens with its own profile; closing deletes the profile folder; cookie-leak test between normal and private windows; SR review |
| P3-1 | Responsive/device toolbar, runtime gated | both when on | UI | P1-3, P2-2 | Icon appears only when the sub-setting is on; width/height change the page |
| P3-2 | DevTools shortcut (F12, Ctrl+Shift+I) when `devtools_shortcut` is on. Public `platform.rs:90-97` currently swallows both keys; this must become a runtime check | both when on | RE | P2-2 | Shortcut opens DevTools only in Developer Mode |
| P3-4 | Dock and network/console panels behind sub-settings, lazy-loaded | both when on | UI | P1-3, P2-2 | Public bundle in `ui/dist` has no dock or net chunk; check `TopBar.svelte` import of `dock.svelte` (`project-discovery.md:24.6`) |
| ACT-1 | Activity log (diagnostics view of what the browser did; proposed in `project-discovery.md:23`, no spec) | both | RE (store, redaction) + UI | product decision 5.5; docs/LOGGING.md | Entries carry no URLs with queries, cookies or tokens; retention limit; test |
| P4-1 | Web Store install and update verified in both binaries | both | TR / RE | A-1 | Extension runs on a test page; update check passes; theme rejected |
| P4-2 | "Load unpacked" behind `load_unpacked_extensions` | both when on | RE + UI | P2-2 | Button hidden when off; works when on |
| P4-3 | Extension management in Settings, readable in both modes | both | UI | P4-1 | Enable, disable, remove, update tested live |
| P4-4 | Extension security review: CRX3 signature path, zip-slip, manifest permissions, per-profile sync | both | SR | P4-1 | Written review; findings fixed |

### Stage E: speed and smoothness (plan P5)

| Id | Title | Edition | Owner | Depends on | Done when |
|---|---|---|---|---|---|
| P5-1 | Idle CPU: `tick` runs every 5 s (`main.rs:295`), spawns a thread for browser memory each tick (`app.rs:493-497`), then runs perf, ext, window save and `finish()` | both | RE | none (measure first per `.claude/skills/performance-and-memory`) | Before/after idle CPU numbers; one worker thread; slower cadence when unfocused; skip `finish()` when clean |
| P5-2 | Measure new-tab cost before changing WebView2 flags or adding a warm view | public | RE | none | Timing recorded; decision in `docs/DECISIONS.md` |
| P5-3 | Tab strip with 50+ tabs: virtualise or throttle re-renders | both | UI | none | No dropped frames while scrolling and switching (measurement recorded) |
| P5-4 | Confirm hot-path state updates are `tab_patch`, not full snapshots (`app.rs:293` exists) | both | RE | none | Log shows patch messages in normal use |
| P5-5 | Remove the dead sidebar shortcut in public (`platform.rs:46-47`; `ui/src/lib/shortcuts.ts`). The `platform.rs` entry is already `cfg(feature="dev")`; check the UI side | public | UI | none | Shortcut does nothing in public; works in dev |

### Stage F: documentation (plan Phase 6)

None of these files exist today (`docs/` listing checked 2026-11-30). Owner is QF unless noted; each is written in the same change as the feature it describes (CLAUDE.md documentation rules).

| Id | File | Edition | Depends on | Done when |
|---|---|---|---|---|
| DOC-1 | `docs/INDEX.md` (doc map, referenced by CLAUDE.md) | both | none | Every doc in `docs/` listed with its authority level |
| DOC-2 | `docs/FEATURE_CHECKLIST.md` (status per feature, referenced by CLAUDE.md) | both | Section 1 of this file | Every row uses the status vocabulary and cites evidence |
| DOC-3 | `docs/DECISIONS.md` (doc conflicts, product decisions) | both | Section 5 | Records D-09 conflicts and each decision once made |
| DOC-4 | `docs/DEVELOPER_MODE.md` | dev | P1-3, P2-2 | Lists each sub-setting and what it gates |
| DOC-5 | `docs/SETTINGS.md` | both | P1-4 | Every field in `model.rs` Settings with default and edition |
| DOC-6 | `docs/LOGGING.md` | both | A-5, ACT-1 | Log locations, redaction rules, what must never be logged |
| DOC-7 | `docs/DIAGNOSTICS.md` | both | A-2, D-04 | Startup marks, ProcessFailed kinds and reasons, how to read the log |
| DOC-8 | `docs/TESTING.md` | both | none | Quick loop, e2e needs, status vocabulary |
| DOC-9 | `docs/INSTALLER.md` | both | G-3 | Per-user install, WebView2 prerequisite, upgrade, uninstall |
| DOC-10 | `docs/AUTO_UPDATE.md` | both | product decision 5.7 | Mechanism or "not offered" |
| DOC-11 | `docs/TROUBLESHOOTING.md` | both | DOC-7 | Blank tab, UI not loading, extension install fail |
| DOC-12 | Rewrite `docs/EDITIONS.md` around one browser plus Developer Mode; fix `README.md:107`, `docs/EXTENSIONS.md`, `CHANGELOG.md` | both | P2-1 | No doc says public has accounts (D-09) |

## 4. Governance gaps still open

In place (verified by listing): 5 agents in `.claude/agents/` (quick-fix, rust-engineer, scout, security-reviewer, test-runner), 11 skills in `.claude/skills/`, 3 hooks in `.claude/hooks/` wired in `.claude/settings.json` (PreToolUse protect-sensitive-files, PostToolUse post-edit-check, Stop session-summary), permission allow/ask/deny lists.

| Id | Gap | Evidence | Status |
|---|---|---|---|
| G-1 | Agent frontmatter `effort:` key: set on all five agents (`.claude/agents/*.md` line 5) but whether this Claude Code version honours it is unverified; `CLAUDE.md` assumes it | grep of `effort` in `.claude/agents` | Unverified |
| G-2 | `.claude/settings.json` sets `CLAUDE_CODE_SUBAGENT_MODEL=sonnet`, which may override the per-agent `model: haiku` for scout and quick-fix in `CLAUDE.md`'s table | `.claude/settings.json:4` | Unverified |
| G-3 | No clean-machine installer test (install, run, upgrade, uninstall, missing WebView2). Existing installers in `dist/` were built Nov 3-4 from an uncommitted tree | `dist/*.exe` timestamps; `docs/AI_ENVIRONMENT_AUDIT.md` | Open |
| G-4 | No code signing; no signing step in `scripts/build-release.ps1` or `installer/flux.iss` | grep for `signtool` / `Sign` finds nothing | Open (also decision 5.6) |
| G-5 | No auto-update mechanism or doc | no `AUTO_UPDATE.md`; no updater module in `apps/desktop/src` | Open |
| G-6 | Hooks never run end to end in this audit; `.claude/session-changes.log.prev` exists untracked | `.claude/` listing | Unverified |
| G-7 | Git: one baseline commit; `git status` shows many staged deletions of old agent files and modified docs/code not committed | git status snapshot in session context | Needs owner action (CLAUDE.md: no commits without being asked) |
| G-8 | No crash capture: no panic hook, no dumps, one append-only log with no rotation | `docs/AI_ENVIRONMENT_AUDIT.md` section 0 (Logging row); not re-checked in code | Open, not re-verified |
| G-9 | e2e tests (`apps/desktop/tests/*.rs`) are `#[ignore]` and need `--features dev` and a desktop session; they are not part of `scripts\check.ps1` without `-E2E`. None was run in this audit | `project-discovery.md:24.3` | Unverified |
| G-10 | The 62 unit tests, clippy and UI builds quoted in `project-discovery.md:23` were not re-run by this audit | n/a | Run `scripts\check.ps1` before relying on BUILD_VERIFIED / TEST_VERIFIED |
| G-11 | Automation token stored as plaintext JSON (`automation.json`, dev only) | `docs/AI_ENVIRONMENT_AUDIT.md` section 0 | Open, dev only |
| G-12 | No CI. Nothing runs `scripts\check.ps1` automatically | no `.github/workflows` listing was found in this audit's file lists | Unverified (not searched exhaustively) |

## 5. Decisions the product owner must still make

Not decided here.

1. 5.1 Developer Mode default scope: are `dock`, `network_console_panels`, `cookie_tools` default off or on once Developer Mode is switched on? The plan (`docs/IMPROVEMENT_PLAN.md` section 3) gives `responsive_toolbar` and `devtools_shortcut` default true, the rest false; the model test asserts `dock` true (`model.rs:678`) and `responsive_toolbar` false when the switch is off, so the intended defaults need one written answer.
2. 5.2 Private window: separate OS window or a private tab, what it shares (extensions, Shields settings, downloads), and whether it persists nothing at all. Plan decision 2 says it is in scope but gives no shape.
3. 5.3 Idle tab behaviour (D-01): keep suspending after 20 min (Balanced) with a reload on return, or keep scroll and form state, or raise the limit; and the 60 s `live > max` rule at `browser.rs:881`.
4. 5.4 What happens to existing users' multiple sessions and isolated tabs when the public build drops them (P2-5): hide, merge, or keep readable.
5. 5.5 Activity log: what it records, who sees it, retention, whether it is in public or Developer Mode only.
6. 5.6 Code signing: certificate source, who holds it, whether releases may ship unsigned for now (SmartScreen warning).
7. 5.7 Auto-update: in scope for v1, what channel, who hosts.
8. 5.8 Fate of the dev binary's isolated-account UI once Developer Mode exists in the public binary: keep `flux-dev` as a separate installer or fold the non-automation features into `flux`.
9. 5.9 Whether MCP tool count (21 / 39 / 42 / 51) and automation scope are to be frozen, and which count is documented.
10. 5.10 `Flux-Setup-0.1.0.exe` (Nov 3) and `FluxSetup-0.1.0.exe` (Nov 4) in `dist/`: which is canonical; the other should be removed from the repo tree (outside this task).

## 6. Counts

Defects by edition (D-04 is probably expected behaviour, counted separately): public 6 (D-01, D-02, D-06, D-08, D-09, D-10), both 3 (D-03, D-05, D-07), dev 0, expected-behaviour 1 (D-04). Total 10.

Tasks by edition (A-1 to A-6, P1-2b, P1-3, P1-4, P2-1 to P2-5, P3-1 to P3-5, ACT-1, P4-1 to P4-4, P5-1 to P5-5, DOC-1 to DOC-12 = 41): public 8 (A-2, A-3, A-6, P2-4, P2-5, P3-5, P5-2, P5-5), dev 2 (P2-3, DOC-4), both 31 (includes the "both when on" Developer Mode items P3-1, P3-2, P3-4, P4-2).
