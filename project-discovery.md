# Project Discovery: Flux Browser

Briefing for an AI reader with no prior context. Written 2026-11-30 from repo state and decisions recorded in the working session.
Discovery status: IN PROGRESS. Product direction is mostly decided (section 18). Audience, performance targets, platforms, business
model and several feature scopes are not (section 20).

## Status legend

| Label | Meaning |
|---|---|
| CONFIRMED | The product owner explicitly said it (or a file records it as confirmed). |
| PROPOSED | A suggestion or request not yet accepted or verified. |
| UNDECIDED | The product owner has not decided yet. |
| NEEDS CLARIFICATION | The sources conflict or are unclear; a follow-up is required. |
| TECHNICAL VALIDATION REQUIRED | Feasibility or behaviour must be measured or tested before it can be decided. |

Implementation labels used in tables: **VERIFIED** (build, test or recorded manual check exists), **UNVERIFIED** (code written, not run in the live app), **PLANNED** (not built).

## How to use this document

- This file is a map, not the source of truth. Read the files below for detail; when this file and a source disagree, the source wins, except for product decisions in section 18, which supersede older docs.
- Authoritative sources, in order:
  1. `CLAUDE.md`: model policy, stack, conventions (binding for agents working in the repo).
  2. `AGENTS.md`: repo map, invariants, definition of done.
  3. `docs/IPC.md`: chrome-UI to Rust contract (binding; change the doc before code).
  4. `PLAN.md`: what is built and verified (only verified items are checked off). `docs/ROADMAP.md`: open items derived from it.
  5. `docs/EDITIONS.md`: one browser with Developer Mode (OD-021). `docs/IMPROVEMENT_PLAN.md`: the Developer Mode plan and its confirmed decisions.
  6. `ARCHITECTURE.md`, `docs/EXTENSIONS.md`, `docs/PRIVACY.md`, `docs/SESSION_IO.md`, `docs/MEMORY.md`, `docs/NETWORK.md`, `docs/SECURITY.md`.
- Known stale or conflicting docs (do not trust without checking code): see "Document conflicts" in section 20.
- Rules for this document: no claim is marked working unless VERIFIED. Items not run in the live app say UNVERIFIED. This file does not choose engines, libraries or architecture; it records what exists and what is open.
- The user is referred to as "the product owner". No personal details are recorded here.

---

## 1. Project Overview

- **What it is:** Flux (also "Flux") is a Windows browser. Rust application using Wry/Tao and WebView2; the browser chrome (tabs, address bar, menus, settings) is a Svelte 5 + TypeScript + Vite app in `ui/`; metadata is stored in SQLite; each session is a named WebView2 profile `s-<uuid>` in one shared user-data directory. Sources: `README.md`, `ARCHITECTURE.md`, `CLAUDE.md`. CONFIRMED (documented).
- **Original positioning in the repo:** "Every Tab. Every Session. Under Control." A browser for people working across many sessions with isolated cookies, storage and IndexedDB (`README.md`). The product owner has since stated the public build should be one simple browser and that multi-session features are developer-only (section 18).
- **Status:** early development (`README.md`). Session isolation, chrome UI and the automation API work and are tested; many planned features are not built (`README.md`, `PLAN.md`).
- **Layout:** a full-window chrome WebView (`flux://ui/`, the only view with IPC) plus native page WebViews positioned by Rust. Page content is untrusted and gets no native bridge (`ARCHITECTURE.md`, `PLAN.md` decisions log).
- **Licence:** MIT OR Apache-2.0 (`README.md`).
- **Repo state:** git status at session start shows all files untracked and no commits (NEEDS CLARIFICATION: whether the project has been committed or published; `README.md` still has `OWNER` placeholders).

## 2. Product Vision

- **Stated by the product owner:** make the smoothest and fastest browser; the public build is the main product. CONFIRMED (2026-11-30).
- Public build = one simple browser. Developer Mode (a Settings switch) adds developer capability on top, in the same binary. CONFIRMED (2026-11-30).
- Older vision text in the repo (session-centric, multi-account, AI-drivable) lives in `README.md` and `docs/SPEC.md`; it now describes the Dev edition and Developer Mode more than the public product. NEEDS CLARIFICATION: whether `README.md` and `docs/SPEC.md` will be rewritten around the new direction (`docs/IMPROVEMENT_PLAN.md` task P6 plans this).
- Wider vision (long-term roadmap, brand promise beyond "smooth and fast"): UNDECIDED.

## 3. Target Audience

- Public build: "everyday users" (`docs/EDITIONS.md`). Developer Mode (same browser): developers, QA, testers (`docs/EDITIONS.md`).
- Which audience gets priority, and how the product is described to each: UNDECIDED (see section 20, Q1). The product owner stated public is the main product, so everyday users are the implied primary audience (inference from a CONFIRMED statement, not stated as such).

## 4. Product Goals

| Goal | Status | Source |
|---|---|---|
| Smoothest and fastest browser; public is the main product | CONFIRMED 2026-11-30 | product owner |
| Public build simple: one browser, no tab-based sessions | CONFIRMED 2026-11-30 | product owner |
| Developer Mode as a superset switch, off by default | CONFIRMED 2026-11-30 | product owner; `docs/IMPROVEMENT_PLAN.md` section 7 |
| Session isolation never leaks (core invariant, Dev/Developer Mode) | CONFIRMED (project rule) | `CLAUDE.md`, `AGENTS.md` |
| Measurable speed and memory targets | UNDECIDED | section 20, Q3 |

## 5. Problems We Want to Solve

Stated in the repo (not re-confirmed this session):
- Testing multi-user flows in a normal browser means juggling profiles, incognito windows and extensions (`README.md`). Flux makes the session the unit of work.
- A "Download Interrupted" problem in the live app: believed caused by WebView2's default download flyout (`docs/IMPROVEMENT_PLAN.md` P0-1). Fix implemented, UNVERIFIED (section 2 of this file, "Recent work").
- Web Store "Add to Chrome" did not install extensions because the page-initiated `.crx` fetch fails inside WebView2 (`apps/desktop/src/procs.rs` comment near `crx_id`). Fix implemented, UNVERIFIED.
- Spinner kept running after the page was usable, tab strip flicker on layout changes: both addressed in code, UNVERIFIED.
- Public-user problems beyond these (what everyday users want that other browsers do not give them): UNDECIDED.

## 6. Competitive References

- `docs/PRIVACY.md` compares Flux with Brave on privacy features (same blocking engine `adblock-rust`; no fingerprint farbling, no Tor windows, uses the system WebView2 runtime rather than own Chromium builds; per-session isolated profiles with own proxy are Flux-only). That comparison is factual, not a positioning decision.
- Whether Brave (or Chrome, Edge, Arc, Vivaldi, Firefox) is a competitive target, and what Flux's differentiator is for the public build: UNDECIDED (section 20, Q2).
- Edge and WebView2 share the Chromium engine; Flux's engine security depends on Microsoft's WebView2 runtime updates (`docs/PRIVACY.md`). Whether to keep this engine is NOT being decided here.

## 7. Performance Requirements

No numeric targets exist. Measures and mechanisms that already exist:

| Item | Status | Source |
|---|---|---|
| Lazy start: WebView created only on first activation; restored tabs are `unloaded` | documented, partly PLANNED in `PLAN.md` Phase 6 | `ARCHITECTURE.md`, `PLAN.md` |
| Perf presets eco (3 live, 5 min), balanced (6 live, 20 min), performance (15 live, suspension off) | VERIFIED (checked in `PLAN.md`) | `PLAN.md` |
| Memory saver: background tabs trimmed (MemoryUsageTargetLevel Low) then frozen (TrySuspend); modes off/balanced/max/custom | implemented per doc | `docs/EDITIONS.md`, `CHANGELOG.md`, `docs/MEMORY.md` |
| Idle-with-snapshot (sleep hidden tab, restore scroll/forms), RAM cap, low-RAM pressure | implemented per doc | `CHANGELOG.md`, `PLAN.md` Phase 6 |
| Task manager (Shift+Esc), per-tab memory | implemented per doc | `CHANGELOG.md` |
| Smart cache cleaning (10 min trim, 30 min keep, 512 MB cap defaults) | implemented per doc; e2e test `e2e_cache` | `docs/EDITIONS.md` |
| Benchmark harness and recorded results | VERIFIED (`PLAN.md`); results in `docs/PERFORMANCE.md` (not read here) | `PLAN.md` |
| General-edition JS budget target under 120 KB | stated target | `docs/EDITIONS.md` |
| Tab flicker fix: `set_bounds` only when layout changes | implemented, UNVERIFIED | `apps/desktop/src/webviews.rs` (`Views::sync`, `relayout`, `Entry.at`) |
| Spinner stops at DOMContentLoaded | implemented, UNVERIFIED | `main.rs`, `platform.rs`, `app.rs` |

Open: RAM and CPU targets, startup time, new-tab time, idle CPU, behaviour with many tabs (UNDECIDED, section 20 Q3; measurements under section 21).

## 8. Browser Features

### Feature status (current code, both editions unless noted)

| Feature | Public | Dev / Developer Mode | Verification | Source |
|---|---|---|---|---|
| Tabs (open, close, reorder, groups, pin, restore after restart) | yes | yes | tab restore VERIFIED; other tab items partly unchecked in `PLAN.md` Phases 3-5 | `PLAN.md` |
| Tab display modes: normal, compact, dots | yes | yes | VERIFIED (screenshots) | `PLAN.md` |
| Address bar with search-or-URL normalisation | yes | yes | VERIFIED (`normalize_url`) | `PLAN.md` |
| Sessions / "Accounts" (isolated WebView2 profiles) | currently present in public code (see conflict, section 20) | yes | isolation e2e VERIFIED | `PLAN.md`, `docs/EDITIONS.md` |
| Shields: ad/tracker blocking, cosmetic filters, tracking-parameter stripping, HTTPS upgrade, GPC, strict tracking prevention, third-party-cookie phase-out arg, WebRTC IP shim | yes | yes | e2e per `docs/PRIVACY.md` | `docs/PRIVACY.md` |
| Extensions: Web Store link/id install, local `.crx`/`.zip`, review dialog, toolbar puzzle button, per-account switches | yes | yes | unit + dev e2e `e2e_ext` exist; live Web Store flow UNVERIFIED after recent change | `docs/EXTENSIONS.md` |
| Extensions: "Load unpacked" | no | yes | e2e (dev) | `docs/EXTENSIONS.md` |
| Session backup (`.flux-session`, Argon2id + XChaCha20-Poly1305), "Back up / restore account" in public | yes | yes + cookies.txt/JSON | crypto/formats unit-tested; e2e `e2e_io` | `docs/SESSION_IO.md`, `docs/EDITIONS.md` |
| Smart cache cleaning | yes | yes | e2e `e2e_cache` (dev feature) | `docs/EDITIONS.md` |
| Memory saver, idle sleep, task manager | yes | yes | e2e `e2e_mem` per changelog | `CHANGELOG.md` |
| Settings modal (theme, tab mode, default session mode, perf preset) | yes | yes | "full verification pending" | `PLAN.md` Phase 8 |
| Page screenshots (simple) | yes | + bulk/automation | VERIFIED | `PLAN.md`, `docs/EDITIONS.md` |
| Download handling (save to Downloads, unique names, toasts) | yes | yes | implemented, UNVERIFIED | `apps/desktop/src/procs.rs`, `app.rs` |
| Developer dock (network log, rules, conditions, cookies, console) | no | yes | core + MCP VERIFIED; network panel UI unchecked in `PLAN.md` Phase 10 | `PLAN.md` |
| Native DevTools, F12 / Ctrl+Shift+I | no | yes | not verified (`PLAN.md` Phase 7 unchecked) | `docs/EDITIONS.md` |
| Device emulation, per-tab presets, UA overrides, per-session proxy | no | yes | e2e `e2e_io`, `e2e_net` | `PLAN.md` |
| Cookie import/export | no | yes | e2e `e2e_io` | `docs/SESSION_IO.md` |
| Automation API + MCP server (`flux-mcp`) | no (off by default, Developer Mode + Agent control switches) | yes, same binary (OD-021) | e2e `stdio` test was VERIFIED in `PLAN.md` Phase 9 for the old dev binary; re-verification pending the OD-021 change (IN_PROGRESS) | `docs/MCP.md` |
| Sidebar (workspaces, groups, sessions, tabs, recently closed) | hidden (see Recent work) | yes | not verified in the running app | `docs/EDITIONS.md` |
| F11 fullscreen | decided basic, in both editions | both | PLANNED (`docs/IMPROVEMENT_PLAN.md` P3-3); not found as implemented | `docs/IMPROVEMENT_PLAN.md` |
| Private window | decided for public | | PLANNED (P3-5) | `docs/IMPROVEMENT_PLAN.md` |

### Not built (from `PLAN.md`, unchecked)
Window rect persistence; session rename/recolour/duplicate/delete UX; clear data per session; group and workspace CRUD polish; drag/multi-select; tab rename, pin/mute polish; installer, signing, versioned releases, WebView2 presence check; bulk navigate and compare tools; recorded test workflows.

### Not decided
Bookmarks, history, password manager, sync, vertical tabs, split screen (section 20 Q4-Q12). `docs/PRIVACY.md` records that password save and autofill are off by default (`privacy.password_save`); this is a privacy default, not a password-manager decision.

## 9. Developer Experience

Two meanings: developer features inside the product, and the repo developer experience.

**Product (Developer Mode, one browser per OD-021):** developer dock with network capture, rules (block, mock, modify_headers, redirect, delay), conditions (offline, slow3g), HAR export, cookies and console panels; native DevTools; device emulation and responsive mode; per-session UA and proxy; cookie import/export; unpacked extensions; automation API and MCP server (42 tools per `AGENTS.md` and `CHANGELOG.md`; `README.md` says 21 and `PLAN.md` says 39: NEEDS CLARIFICATION, count the tools in `crates/flux-mcp/src/main.rs`).

**Developer Mode switch (backend only):** `apps/desktop/src/model.rs` defines `developer_mode: bool` (default false), `DeveloperSettings { responsive_toolbar, devtools_shortcut, dock, network_console_panels, isolated_accounts, cookie_tools, load_unpacked_extensions }` (all default false), `Settings::effective()` (returns all-false unless `developer_mode` is on), a migration of the legacy `dev_features` flag (turns Developer Mode on in the dev binary only), and `SettingsPatch`/`DeveloperPatch` fields. A unit test `developer_mode_model` exists in `model.rs`. Settings UI for it is NOT built. The UI toolbar still reads the old `dev_features` flag and build-time `DEV` (`ui/src/lib/TopBar.svelte`).

**Repo workflow:** `scripts/dev.ps1` runs the browser (debug build, UI watcher `npm run build -- --watch`); `-Automation` starts it with agent control on in a profile of its own (`target\agent-profile`, or `-DataDir`); `-Fixtures` and `-Debug` also exist; child processes are killed on exit. Other scripts: `setup.ps1`, `check.ps1`, `build.ps1`, `build-release.ps1`, `ui-dev.ps1`. No dev build variant (OD-021).

**Agent policy (`CLAUDE.md`):** the main Opus session supervises only; `scout` (haiku), `builder`, `tester`, `reviewer` (sonnet) execute. Smallest working diff; session-touching changes need a test.

## 10. Privacy Requirements

Implemented defaults (`docs/PRIVACY.md`, VERIFIED by e2e per that doc unless noted): Shields (EasyList, EasyPrivacy, uBlock filters, Peter Lowe; lists download on first run, refresh every 24 h, nothing bundled); tracking-parameter stripping; HTTPS upgrade with documented exceptions; Global Privacy Control; strict tracking prevention; third-party cookies blocked via an undocumented Chromium switch (`--test-third-party-cookie-phaseout`, may change with the runtime); WebRTC IP protection shim (breaks peer-to-peer calls without TURN); password save and general autofill off by default.

Limits recorded in `docs/PRIVACY.md`: no scriptlets or procedural cosmetic filters, no `$removeparam`/`$csp`, no fingerprint farbling, no referrer trimming, blocked requests get an empty 403.

Secrets rule: cookies and passwords never go in SQLite or source (`AGENTS.md`). Session export files are bearer credentials (`docs/SESSION_IO.md`).

Not decided: telemetry or analytics policy, a privacy promise for the public product, Private window behaviour details beyond "like other browsers" (section 20).

## 11. Security Expectations

- Only the chrome WebView gets IPC; origin check plus serde `deny_unknown_fields` on every command (`ARCHITECTURE.md`, `AGENTS.md`). CONFIRMED (project rule).
- Strict CSP in `ui/index.html`; page-derived strings rendered as text (`AGENTS.md`).
- Automation API: 127.0.0.1 only, per-run token, audit log, off by default (`docs/MCP.md`). Decision (OD-021, 2026-12-25): one binary; agent control is a switch under Developer Mode. It replaces the old compile-time-only rule (section 18).
- In the general build, dev-only IPC variants are compiled out, so a compromised chrome cannot send them (`docs/EDITIONS.md`).
- Extensions: CRX3 signature check (RSA proof must match the id), zip-slip protections, size caps, review dialog before every install, popups pinned to their own origin (`docs/EXTENSIONS.md`). Web Store publisher proof is not checked. The Web Store download endpoint is unofficial and may be changed or blocked by Google (`docs/EXTENSIONS.md`).
- Engine security depends on Microsoft's WebView2 runtime updates (`docs/PRIVACY.md`).
- Threat model detail: `docs/SECURITY.md` (not read for this briefing). Planned work: check the public binary has no automation or MCP symbols (`docs/IMPROVEMENT_PLAN.md` P2-3).
- Installer, code signing: not done (`README.md`, `PLAN.md` Phase 8).

## 12. UI/UX Requirements

**Layout (as built):** frameless window; one top bar row with tab strip and window controls; a toolbar row with Back, Forward, Reload/Stop, address bar, Shields button, extension bar, optional memory chip, session chip, optional developer buttons, main menu (`ui/src/lib/TabStrip.svelte`, `ui/src/lib/TopBar.svelte`). Light and dark themes; keyboard shortcuts forwarded from the page; focus mode; quick switcher (Ctrl+Shift+A).

**Confirmed or requested this session:**

| Item | Status |
|---|---|
| Public build hides the sidebar | implemented in `ui/src/App.svelte` (sidebar renders only when `DEV`), `ui/src/lib/ui.svelte.ts` (`toggleSidebar` is a no-op outside the dev edition; initial state false), `TopBar.svelte`, `TabStrip.svelte` (toggle button only for `DEV`). UNVERIFIED in the running app |
| Session colour dot hidden in public | implemented in `TabStrip.svelte` (`Dot` shown only when `DEV`). UNVERIFIED |
| Public tab strip shows one "New tab" button | implemented in `TabStrip.svelte` (`{:else}` branch; dev keeps two buttons). UNVERIFIED |
| Loader shown in the tab favicon area, not the address bar | PROPOSED (requested). `TabStrip.svelte` has a `fav-spin` element in the favicon slot for normal mode; whether the address bar spinner was removed is NEEDS CLARIFICATION (`AddressBar.svelte` not read) |
| Address bar: `https://` in a softer colour; `http://` in a lighter red | PROPOSED (requested); implementation state NEEDS CLARIFICATION (`AddressBar.svelte` not read); UNVERIFIED |
| Settings "Developer Mode" section (one switch, sub-settings only when on) | PLANNED (`docs/IMPROVEMENT_PLAN.md` P1-3); not built |
| Responsive/device button (mobile icon) | exists behind build-time `DEV` in `TopBar.svelte`; to move to runtime `responsive_toolbar` (PLANNED, P3-1) |

**Known UI inconsistencies with the confirmed public direction (code state, not fixed):**
- `TopBar.svelte` still shows the session chip and its menu (New tab in new account, Choose account, Private (temporary)) in every edition.
- `ui/src/App.svelte` empty state shows "New account tab" and "More..." for the public build and still lists `Ctrl+B sidebar` in the hints line.
- Public wording uses "Account" (`ui/src/lib/edition.ts`: `acct` is "account" when not dev).
These conflict with "no tab-based sessions in public" (section 18). NEEDS CLARIFICATION whether they are meant to be removed in P2-4 (`docs/IMPROVEMENT_PLAN.md`); it plans removing the isolated/existing/temporary modes from the public UI and IPC.

Visual design system, brand assets and colour tokens: `docs/UI_DESIGN.md` and `assets/brand/` (not read for this briefing).

## 13. Platform Requirements

- Windows 10/11 x64 only, WebView2 runtime required (`README.md`, `CLAUDE.md`, `ARCHITECTURE.md` "Windows only").
- Rust stable (MSVC), Node.js LTS for the UI (`docs/DEVELOPMENT.md`).
- Linux, macOS, mobile, ARM64: no decision. Treated as out of scope until decided (section 17).
- Minimum WebView2 runtime version, installer-time runtime check: PLANNED, not done (`PLAN.md` Phase 8).

## 14. Customization Requirements

Existing settings (`apps/desktop/src/model.rs` `Settings`): theme (system/light/dark), tab mode (normal/compact/dots), default session mode, performance mode, max live WebViews, suspend after N minutes, dot size, group line thickness, search URL, global proxy (restart needed), user agent, Shields and privacy sub-settings, cache settings (smart clean on, keep 30 min, cap 512 MB), memory saver settings, automation flag, developer mode and sub-settings.

Extensions can be pinned to the toolbar and switched on/off per account (`docs/EXTENSIONS.md`). Themes beyond light/dark, toolbar customisation, search engine picker, new-tab page: not documented (UNDECIDED).

## 15. Data Storage and Synchronization Expectations

- Local data root `%LOCALAPPDATA%\FluxBrowser` (one root for all modes; an old `FluxDev` folder is not used); override with `FLUX_DATA_DIR` (`docs/DEVELOPMENT.md`, `docs/EDITIONS.md`). Holds the SQLite DB (`flux.db`), WebView2 profiles, logs, screenshots, extensions, exports.
- SQLite: metadata only, WAL, versioned migrations via `PRAGMA user_version`, corrupt-DB recovery (`ARCHITECTURE.md`).
- Cookies and storage live in WebView2 profile directories, not SQLite.
- Manual session transfer: `.flux-session` encrypted file (cookies, tab URLs, UA, proxy name; no localStorage) (`docs/SESSION_IO.md`).
- Cloud sync, account system, cross-device sync: no documentation found. UNDECIDED (section 20 Q8). Bookmarks and history storage: not found in the docs read here (NEEDS CLARIFICATION: whether either exists; grep for them was not run).

## 16. Distribution and Business Model

- Licence MIT OR Apache-2.0 (`README.md`). Repo URL and owner are placeholders (`README.md`, `docs/ROADMAP.md`).
- Installers exist as build scripts and names (`FluxBrowserSetup-x.y.z.exe`, `scripts/build-release.ps1`; one installer per OD-021); `README.md` says installer, signing and versioned releases are not done; `docs/RELEASE.md` exists (not read). NEEDS CLARIFICATION: actual state of installers.
- Pricing, free vs paid, store distribution (Microsoft Store, winget), auto-update mechanism, branding of the public vs Dev edition: UNDECIDED (section 20 Q7). Note the Dev edition is currently a separate binary and installer (`docs/EDITIONS.md`); how this squares with "one install, Developer Mode in Settings" (`docs/IMPROVEMENT_PLAN.md` section 1: binaries `flux` and `flux-dev`) is described there but not final.

## 17. Priorities (Must Have / Should Have / Nice to Have / Out of Scope)

**Must Have** (all CONFIRMED 2026-11-30, plus the tasks that deliver them in `docs/IMPROVEMENT_PLAN.md`):
- Public build is one browser: no tab-based sessions in public UI or IPC (P2-4).
- Developer Mode switch in Settings, off by default, superset of public (P1-1 to P1-4; backend done, UI not built).
- Developer features gated by Developer Mode: responsive/device mode, DevTools, developer dock, network/console panels, device emulation, isolated tab-accounts, cookie import/export, unpacked extensions, developer shortcuts (P2-2, P3-1, P3-2, P3-4, P4-2).
- Automation API and MCP server in the one binary, off by default, under Developer Mode and Agent control switches (OD-021).
- Private window in public (P3-5).
- F11 fullscreen in both editions (P3-3).
- Extensions in both editions; Web Store install working end to end (P4-1, P0-2).
- Downloads work with success and failure feedback (P0-1).
- Speed and smoothness as the top product goal (P5 tasks, measured).

**Should Have** (from `docs/IMPROVEMENT_PLAN.md` and `docs/ROADMAP.md`; priority not confirmed by the product owner, so PROPOSED):
- P5-1 idle CPU reduction; P5-2 new-tab cost measurement; P5-3 many-tab strip check; P5-4 IPC patches on hot paths; P5-5 remove the dead sidebar shortcut in public (`shortcuts.ts`, `platform.rs`).
- P4-3 extension management in Settings readable in both modes.
- P6 documentation rewrite (`EDITIONS.md`, `README.md`, `EXTENSIONS.md`, `CHANGELOG.md`).
- ROADMAP basics: window rect persistence, shortcuts while a page has focus, tab context menus, hover tooltip, scaling checks at 125 to 200 percent.
- Installer, code signing, WebView2 runtime check, release notes (`PLAN.md` Phase 8).

**Nice to Have** (PROPOSED):
- Activity/diagnostics log, warm-up new tab, tab virtualisation (section 19).
- Session rename/recolour/duplicate/delete/clear/archive (Dev edition scope); workspace and group templates; layout JSON export/import.
- Bulk navigate and compare tools; recorded test workflows (`PLAN.md`).
- Per-site/localStorage export (not done per `PLAN.md`).

**Out of Scope (for now):**
- Linux and macOS, until a decision is made (section 20 Q6). Status: UNDECIDED, treated as out of scope.
- Tab-isolated accounts in the public build. CONFIRMED.
- Automation API or MCP server in the public build. CONFIRMED.
- Any native bridge for page WebViews. CONFIRMED (project rule).
- Choosing or replacing the browser engine: not under discussion in this briefing.

## 18. Confirmed Decisions

All dated 2026-11-30, recorded from the product owner's statements in the working session; items 2, 3, 7 to 9 also appear in `docs/IMPROVEMENT_PLAN.md` sections 1 and 7.

| # | Decision | Status |
|---|---|---|
| 1 | Public build = one browser, no tab-based sessions. Isolated, shared and temporary tab modes are developer-only. | CONFIRMED 2026-11-30 |
| 2 | Developer Mode is a Settings switch, OFF by default; turning it on adds developer features. | CONFIRMED 2026-11-30 |
| 3 | Developer features: responsive/device mode (mobile icon), DevTools, developer dock, network and console panels, device emulation, isolated tab-accounts, cookie import/export, unpacked extension loading, developer shortcuts. | CONFIRMED 2026-11-30 |
| 4 | Automation API and MCP server stay compile-time only (dev binary), never in public. | CONFIRMED 2026-11-30; SUPERSEDED 2026-12-25 by OD-021 (one binary, agent control under Developer Mode) |
| 5 | Tab-isolated accounts: Developer Mode only. | CONFIRMED 2026-11-30 |
| 6 | Public has a Private window, like other browsers. | CONFIRMED 2026-11-30 |
| 7 | F11 fullscreen is basic, in both editions. | CONFIRMED 2026-11-30 |
| 8 | Everything in public also works in Developer Mode; Developer Mode is a superset and never removes a public feature. | CONFIRMED 2026-11-30 |
| 9 | Extensions supported in both editions; "Load unpacked" is Developer Mode only. | CONFIRMED 2026-11-30 |
| 10 | Goal: smoothest and fastest browser; public is the main product. | CONFIRMED 2026-11-30 |
| 11 | Address bar: `https://` in a softer colour, `http://` in a lighter red. | PROPOSED (requested; not verified) |
| 12 | Loader shown in the tab favicon area, not in the address bar. | PROPOSED (requested; not verified) |

Project-level rules that are also fixed (`CLAUDE.md`, `AGENTS.md`): session isolation invariant; IPC contract binding; groups and workspaces never change a tab's session; secrets never in code or SQLite; smallest working diff.

### Recent work (2026-11-30 session): implementation facts

| Work item | Files | Status |
|---|---|---|
| Sidebar hidden in the public build | `ui/src/App.svelte`, `ui/src/lib/ui.svelte.ts`, `TopBar.svelte`, `TabStrip.svelte` | implemented, UNVERIFIED in running app (code check: sidebar gated by `DEV`; toggle no-op outside dev) |
| Session colour dot hidden in public | `TabStrip.svelte` | implemented (code check: `Dot` only when `DEV`); UNVERIFIED visually |
| Spinner ends at DOMContentLoaded | `main.rs` (comment: "the spinner stops here, not at the later full load"), `platform.rs` (`add_DOMContentLoaded`), `app.rs` | implemented, UNVERIFIED in running app. `IMPROVEMENT_PLAN.md` P0-3 says revert to `Finished` if wrong |
| Download handling: handles `DownloadStarting`, saves to Downloads with unique names, toasts on success/failure | `apps/desktop/src/procs.rs` (`hook_view`), `app.rs` | implemented, UNVERIFIED in running app |
| Web Store install: `.crx` download from a tab is cancelled and routed to the app installer by filename match (`crx_id`, lowercase match; unit test `crx_id_accepts_store_file_names`); empty-body (204) response gives a clear error | `procs.rs` (`crx_id`), `ext/mod.rs` (`download_crx`) | implemented, UNVERIFIED end to end |
| Tab flicker: `set_bounds` only when layout changes | `webviews.rs` (`Views::sync`, `relayout`, `Entry.at`) | implemented, UNVERIFIED in running app |
| Public tab strip shows one "New tab" button | `TabStrip.svelte` | implemented, UNVERIFIED |
| Developer Mode settings model | `model.rs` (`developer_mode`, `DeveloperSettings`, `effective()`, migration of `dev_features`, `SettingsPatch`/`DeveloperPatch`) | backend implemented (code present, unit test `developer_mode_model` present); Settings UI NOT built; toolbar still reads `dev_features` |
| Tests | `cargo test -p flux --bins`: 62 passing; `cargo clippy -D warnings` clean | as last recorded by the working session; NOT re-run for this document |

`app.rs:179` (per `IMPROVEMENT_PLAN.md`) still ANDs the legacy `dev_features` with the compile-time feature; this was seen in a grep and not re-read in full.

## 19. Proposed Ideas

All PROPOSED (not accepted unless noted in section 18).

| Idea | Notes |
|---|---|
| Activity / diagnostics log: downloads, installs and errors in one list | Requested by the product owner; PROPOSED. No design exists. |
| Private window (public) | Decision confirmed (section 18 #6); design, storage and exact behaviour PROPOSED. `IMPROVEMENT_PLAN.md` P3-5 suggests a one-off temporary profile. |
| Developer Mode Settings UI | One top-of-Settings switch, sub-settings collapsed when off (`IMPROVEMENT_PLAN.md` P1-3). Backend exists. |
| Responsive toolbar button (mobile icon), runtime gated | `IMPROVEMENT_PLAN.md` P3-1; currently build-time `DEV` gated. |
| DevTools shortcut (F12, Ctrl+Shift+I) and fullscreen (F11) | P3-2 (Developer Mode), P3-3 (both editions). General build currently swallows F12 and Ctrl+Shift+I (`docs/EDITIONS.md`). |
| Warm-up new tab (keep a pre-created view ready) | Measure first (`IMPROVEMENT_PLAN.md` P5-2); no decision. |
| Idle CPU reduction: one worker thread, 15 to 30 s cadence when unfocused, skip `finish()` when nothing is dirty | P5-1. |
| Tab virtualisation / throttled re-render for 50+ tabs | P5-3. |
| IPC hot-path patches instead of full snapshots | P5-4; `tab_patch` deltas already exist for title/url/loading/favicon/nav (`CHANGELOG.md`), but `PLAN.md` decisions log still says full-state snapshots. |
| Rewrite README/SPEC/EDITIONS around "one browser plus Developer Mode" | P6. |

## 20. Unresolved Questions

All UNDECIDED unless noted. These came from the original discovery prompt and have no recorded answer.

| # | Question | Status |
|---|---|---|
| Q1 | Target audience emphasis: everyday users first, developers first, or equal? Any named segments (power users, privacy-minded, multi-account workers, QA)? | UNDECIDED |
| Q2 | Competitive positioning versus Brave (and Chrome, Edge, Arc, Vivaldi, Firefox): which ones, and what is the one-line differentiator for the public build? | UNDECIDED |
| Q3 | Performance targets: RAM per tab and total, idle CPU, cold start time, new-tab time, behaviour at 50 or 100+ tabs. Which hardware is the reference machine? | UNDECIDED |
| Q4 | Background-tab behaviour: should Memory saver defaults be on/aggressive for public (present docs say balanced: trim 30 s, freeze 5 min)? Is auto-discarding a loaded tab acceptable to the product owner? | UNDECIDED |
| Q5 | Hardware support: GPU acceleration expectations, low-end machines, battery life, high DPI and multi-monitor, touch/pen. | UNDECIDED |
| Q6 | Platforms beyond Windows (Linux, macOS, Windows on ARM, mobile). Out of scope until decided. | UNDECIDED |
| Q7 | Distribution and pricing: free/paid, Microsoft Store/winget/own installer, auto-update, code signing, whether public and Dev stay as two installers or one with Developer Mode. | UNDECIDED |
| Q8 | Sync: any account system or cross-device sync (bookmarks, history, tabs, settings, passwords)? Self-hosted or none? | UNDECIDED |
| Q9 | Password manager: build one, rely on extensions, or none? (Autosave and autofill are currently off by default.) | UNDECIDED |
| Q10 | Vertical tabs: wanted? (A sidebar exists in the Dev edition but is hidden in public.) | UNDECIDED |
| Q11 | Split screen / side-by-side view: wanted for public? (Side-by-side session control is a Dev/original-product idea in `CLAUDE.md`.) | UNDECIDED |
| Q12 | Bookmarks and history scope: needed for public v1? Import from other browsers? | UNDECIDED |
| Q13 | New-tab page content; search engine options; default browser registration. | UNDECIDED |
| Q14 | Telemetry/analytics and crash reporting policy. | UNDECIDED |
| Q15 | Private window details: separate window or temporary tab, what is kept, extension availability, relation to existing "temporary" sessions. | UNDECIDED |
| Q16 | Product name. Answered 2026-12-25: Flux Browser (OD-024). | NEEDS CLARIFICATION |

### Document conflicts and stale items to resolve

| Item | Conflict | Status |
|---|---|---|
| `docs/EDITIONS.md` feature matrix lists "isolated / same-account / private" accounts and the "Accounts" UI for the general edition | Contradicts decision #1 (no tab-based sessions in public) | NEEDS CLARIFICATION; P2-4/P6 intend to fix |
| `docs/IMPROVEMENT_PLAN.md` header says "Status: proposed. Nothing below is built yet" | Section 7 of the same file records confirmed decisions, and some work (model.rs, downloads) is already implemented | stale header; trust the code |
| `docs/IMPROVEMENT_PLAN.md` section 2 says the public UI "has the sidebar and session dot hidden already" | Before this session the code did not (changes made in this session) | resolved by recent work, UNVERIFIED |
| MCP tool count: 21 (`README.md`), 39 (`PLAN.md`), 42 (`AGENTS.md`, `CHANGELOG.md`) | Inconsistent | NEEDS CLARIFICATION |
| `PLAN.md` decisions log: "IPC = full-state snapshot ... UI does not patch incrementally" | `CHANGELOG.md` records `tab_patch` deltas | NEEDS CLARIFICATION |
| `ARCHITECTURE.md` components table lists Browser state core, WebView manager and Store twice (built and "planned") | Duplicate rows | stale |
| `docs/MCP.md` Claude Desktop example contains a hard-coded local path | Machine-specific content in docs | NEEDS CLARIFICATION |
| `PLAN.md` Phase 8 "Settings UI ... dev features" | Predates Developer Mode | stale |

## 21. Technical Validation Required

All TECHNICAL VALIDATION REQUIRED. Nothing below has been run in the live app by the author of this document.

| # | Item | What to check | Source |
|---|---|---|---|
| V1 | WebView2 download behaviour in the live app | A file download completes in both binaries, saves to Downloads with a unique name, shows a toast on success and failure; no "Download Interrupted" flyout. | `procs.rs`, `IMPROVEMENT_PLAN.md` P0-1 |
| V2 | Web Store extension install in the live app | "Add to Chrome" on a Web Store page is cancelled and installs through the app; extension runs on a test page; update check passes. | `procs.rs`, `ext/mod.rs`, P0-2, P4-1 |
| V3 | Web Store 204 responses | Whether some extensions get an empty (204) reply (removed/unlisted, or needing a newer browser per the code comment) and whether the error message is shown correctly; whether this affects extensions that should install. | `ext/mod.rs` `download_crx` |
| V4 | Spinner at DOMContentLoaded | Stops at the right time on heavy pages (ads, images); no tab looks finished while still loading. Revert to `Finished` if wrong. | P0-3 |
| V5 | Tab flicker fix | No flicker on tab switch, resize, sidebar/dock toggle. | `webviews.rs` |
| V6 | Public UI | Sidebar, session dot and second new-tab button hidden; no account UI visible (see UI conflicts in section 12). | `ui/src/*` |
| V7 | Idle CPU | Measure idle CPU in Task Manager before and after P5-1 (5 s `tick()` spawns a thread each time, per the plan). | P5-1 |
| V8 | New-tab cost | Measure time to a ready new tab before changing WebView2 flags or adding a warm view. | P5-2 |
| V9 | Many tabs | Tab strip with 50+ tabs: scroll and switch smoothness; whether virtualisation is needed. | P5-3 |
| V10 | `cfg(feature = "dev")` split | About 100 sites to classify as compile-only (automation, MCP) or runtime (DevTools, emulation, dock, net/console, unpacked extensions, cookie tools, isolated accounts); then check the public binary has no automation/MCP symbols (`cargo tree` and symbol check). The count of about 100 comes from the plan and was not recounted. | `IMPROVEMENT_PLAN.md` P2-1 to P2-3 |
| V11 | Session isolation after gating changes | Re-run `cargo test -p flux --test e2e -- --ignored` after P2-4 and P1-4 (no feature flag, OD-021). | `IMPROVEMENT_PLAN.md` section 5 |
| V12 | Unofficial Web Store endpoint | Google could change or block the `clients2.google.com` update endpoint (documented risk). | `docs/EXTENSIONS.md` |
| V13 | Third-party cookie blocking | Uses an undocumented Chromium switch; may change with the WebView2 runtime. | `docs/PRIVACY.md` |
| V14 | Re-run current tests | `cargo test -p flux --bins` (62 last recorded), `cargo clippy -- -D warnings`, `cd ui && npm run check && npm run build`. | `CLAUDE.md`, `AGENTS.md` |

## 22. Discovery Change Log

| Date | Change |
|---|---|
| 2026-11-30 | Rewritten from repo state and session decisions. Previous version was an empty template (all sections "Undecided"). Sections 1 to 22 filled from README, ARCHITECTURE, PLAN, CHANGELOG, AGENTS, CLAUDE, docs/EDITIONS, EXTENSIONS, PRIVACY, SESSION_IO, DEVELOPMENT, MCP, ROADMAP, IMPROVEMENT_PLAN, `model.rs`, `ui/src/lib/edition.ts`, `TabStrip.svelte`, `TopBar.svelte`, `scripts/dev.ps1`, plus spot checks of `procs.rs`, `ext/mod.rs`, `webviews.rs`, `App.svelte`, `ui.svelte.ts`. Sections 23 (work status) and 24 (code structure) appended. |

---

## 23. Current Work Status (as of 2026-11-30)

Status values: DONE-VERIFIED, DONE-UNVERIFIED (code written, not run in the live app), IN PROGRESS, NOT STARTED. Task ids are from `docs/IMPROVEMENT_PLAN.md`. Items without an id were requested in the session.

**Last recorded results (from the working session, not re-run for this document):** `cargo test -p flux --bins` 62 passing; `cargo clippy -- -D warnings` clean; both UI builds (`npm run build`, `npm run build:dev`) pass. No live-app run is recorded for any item below, so every behavioural claim is UNVERIFIED.
**To test:** relaunch the app with `scripts\dev.ps1` from the project root (builds the UI, builds `flux`, runs `target\debug\flux.exe`, the general edition).

| Task | What it is | Status | Files touched | Verification done |
|---|---|---|---|---|
| P0-1 | Handle WebView2 `DownloadStarting`: save to Downloads with unique names, toast on success/failure | DONE-UNVERIFIED | `apps/desktop/src/procs.rs` (`hook_view`), `apps/desktop/src/app.rs` | unit tests, build, clippy only; not run in live app. The plan's "test added" criterion: NEEDS CLARIFICATION (only a unique-name helper was seen near `procs.rs` line 330) |
| P0-2 | Web Store `.crx` from a tab is cancelled and routed to our installer by filename (`crx_id`, case-insensitive after the uppercase-filename fix) | DONE-UNVERIFIED | `procs.rs` (`crx_id`, test `crx_id_accepts_store_file_names`), `app/extcmd.rs` | unit test; not run end to end |
| (none) | Empty 204 from the store gives a clear error "The Web Store has no downloadable package for this extension" | DONE-UNVERIFIED | `apps/desktop/src/ext/mod.rs` (`download_crx`) | code read only; whether it affects extensions that should install is open (section 21 V3) |
| P0-3 | Spinner ends at DOMContentLoaded instead of full load | DONE-UNVERIFIED | `main.rs`, `platform.rs`, `app.rs` | build only; revert to `Finished` if wrong on heavy pages |
| (none) | Tab flicker: `set_bounds` only when layout changes | DONE-UNVERIFIED (code-read only) | `apps/desktop/src/webviews.rs` (`Views::sync`, `relayout`, `Entry.at`) | code read; not run |
| (none) | Address bar scheme colours (`https://` softer, `http://` lighter red) | DONE-UNVERIFIED | `ui/src/lib/AddressBar.svelte` (not read by the author of this doc; state taken from the coordinator) | UI builds pass; not seen in app |
| (none) | Loader in the tab favicon area | DONE-UNVERIFIED | `ui/src/lib/TabStrip.svelte` (`fav-spin`, seen) | UI builds pass; not seen in app |
| (none) | Sidebar hidden, session dot hidden, single "New tab" button in public | DONE-UNVERIFIED | `ui/src/App.svelte`, `ui/src/lib/ui.svelte.ts`, `TopBar.svelte`, `TabStrip.svelte` | code read; UI builds pass; not seen in app |
| P1-1 | `developer_mode`, `DeveloperSettings`, migration from `dev_features`, serde defaults | DONE-UNVERIFIED | `apps/desktop/src/model.rs` | unit test `developer_mode_model`; in the 62-test run |
| P1-2 | Patch fields in `SettingsPatch`/`DeveloperPatch`; "developer_mode off disables all sub-settings" enforced in Rust (`effective()`) | DONE-UNVERIFIED | `model.rs`; whether the IPC handler path uses `effective()`: NEEDS CLARIFICATION | unit test only |
| P1-3 | Settings UI "Developer Mode" section | NOT STARTED | (`ui/src/lib/Settings.svelte` would change) | none |
| P1-4 | Replace build-time `DEV` checks with runtime `developer_mode` in the UI | NOT STARTED | `TopBar.svelte` still reads `dev_features` and `DEV` | none |
| P2-1 | Classify about 100 `cfg(feature = "dev")` sites; write list to `docs/EDITIONS.md` | NOT STARTED | none | none |
| P2-2 | Move runtime-group sites to runtime `developer_mode` checks | NOT STARTED | none | none |
| P2-3 | Keep automation/MCP behind `cfg(feature = "dev")`; check public binary symbols | NOT STARTED (already compile-gated today per `docs/EDITIONS.md`; symbol check not done) | none | none |
| P2-4 | Remove isolated/existing/temporary tab modes from public UI and IPC | NOT STARTED | none | none |
| P3-1 | Responsive toolbar button, runtime gated | NOT STARTED (button exists behind build-time `DEV` in `TopBar.svelte`) | none | none |
| P3-2 | DevTools shortcut when `devtools_shortcut` is on | NOT STARTED | none | none |
| P3-3 | F11 fullscreen in both editions | NOT STARTED | none | none |
| P3-4 | Dock and network/console panels behind sub-settings, lazy-loaded | NOT STARTED (dock already lazy-loaded behind `DEV` in `App.svelte`) | none | none |
| P3-5 | Private window in public | NOT STARTED | none | none |
| P4-1 | Web Store install and update in both binaries | DONE-UNVERIFIED in part (see P0-2); update path untested live | see P0-2 | none live |
| P4-2 | "Load unpacked" behind `load_unpacked_extensions` | NOT STARTED (currently dev-binary only) | none | none |
| P4-3 | Extension management in Settings, readable in both modes | NOT STARTED (`ExtManager.svelte` exists; readability not assessed) | none | none |
| P5-1 | Idle CPU reduction | NOT STARTED | none | none |
| P5-2 | Measure new-tab cost | NOT STARTED | none | none |
| P5-3 | 50+ tab strip check | NOT STARTED | none | none |
| P5-4 | IPC patches on hot paths | NOT STARTED (`tab_patch` exists per `CHANGELOG.md`; coverage not audited) | none | none |
| P5-5 | Remove dead sidebar shortcut in public (`shortcuts.ts`, `platform.rs`) | NOT STARTED | none | none |
| P6 | Documentation rewrite (EDITIONS, README, EXTENSIONS, CHANGELOG) | NOT STARTED (this file is the only doc rewritten) | `project-discovery.md` | n/a |
| (none) | Private window, activity / diagnostics log | NOT STARTED (activity log is PROPOSED) | none | none |

## 24. Code and File Structure

Factual walk of the repo on 2026-11-30. One-line purposes come from each file's top doc comment or the docs cited.

### 24.1 Root

| Path | What it is |
|---|---|
| `Cargo.toml` | Workspace: members `apps/desktop`, `crates/flux-mcp`; release profile (fat LTO, strip); opt-level 3 for crypto crates in debug |
| `Cargo.lock` | Lockfile |
| `apps/desktop/` | The browser (crate `flux`) |
| `crates/flux-mcp/` | MCP stdio server crate |
| `ui/` | Svelte 5 + TS + Vite chrome UI. Source in `ui/src`; `ui/dist` is build output, not source; `ui/node_modules` is installed deps; `ui/shots` screenshots; `ui/public` static files |
| `scripts/` | PowerShell helpers: `setup.ps1`, `dev.ps1`, `ui-dev.ps1`, `check.ps1`, `build.ps1`, `build-release.ps1`, `_common.ps1`, `machine-info.ps1`, `proc-tree.ps1` |
| `docs/` | Spec, IPC contract, MCP, editions, extensions, privacy, memory, network, performance, release, security, session, tab docs, roadmap, improvement plan, UI design |
| `tests/fixtures/` | Static pages `isolation/`, `shield/`, `ext/` for manual and e2e tests (not a Rust test dir) |
| `installer/flux.iss` | Installer script (tool: NEEDS CLARIFICATION; `.iss` is the Inno Setup extension) |
| `dist/` | Release output: `Flux-Setup-0.1.0.exe`, `FluxBrowserSetup-0.1.0.exe`, `stage*` folders. Dev installer removed (OD-021). Build output. Conflicts with `README.md` "installer ... not done yet" (NEEDS CLARIFICATION) |
| `target/` | Cargo build output, not source |
| `benchmarks/results/` | Recorded benchmark output (`docs/PERFORMANCE.md`) |
| `assets/brand/` | Logo and app icons |
| `.claude/` | `settings.json` and `agents/` (`builder.md`, `reviewer.md`, `scout.md`, `tester.md`): subagent definitions used by the `CLAUDE.md` model policy |
| `.mcp.json` | Registers the `flux` MCP server: `cargo run -q -p flux-mcp`, env `FLUX_EXE=target/debug/flux.exe` |
| Root docs | `README.md`, `ARCHITECTURE.md`, `PLAN.md`, `CHANGELOG.md`, `CLAUDE.md`, `AGENTS.md`, `CONTRIBUTING.md`, `CODE_OF_CONDUCT.md`, `SECURITY.md`, `llms.txt`, `project-discovery.md`, two licence files |

### 24.2 Build targets and the edition split

| Target | Defined in | Notes |
|---|---|---|
| `flux` (public/general) | `apps/desktop/Cargo.toml` `[[bin]]` path `src/main.rs`; `default-run = "flux"` | Built without feature `dev`. UI from `ui/dist` (`npm run build`) |
| `fixture-server` | `[[bin]]` `src/bin/fixture_server.rs` | Static server for `tests/fixtures/isolation`, default `127.0.0.1:8787` |
| `flux-mcp` | `crates/flux-mcp` library, called by `main.rs` on `flux.exe --mcp` | MCP server bridging to the automation API |

- **One build (OD-021):** no Cargo feature `dev`, no `flux-dev`, no `ui/dist-dev`. Developer features are runtime switches (`Settings::effective()`), agent control included. Target state; code change in progress.
- **UI:** one build, `npm run build` to `ui/dist`. Whether `ui/src/lib/edition.ts` (`DEV`) is removed is part of the in-progress change.
- **Runtime Developer Mode:** `model.rs` fields only; the UI does not use them yet (section 23).

### 24.3 `apps/desktop/` (crate `flux`)

Also: `build.rs` (winresource: version resource and icon, per `Cargo.toml` build-dependency; contents not read), `tests/` (below).

| Module in `apps/desktop/src/` | Purpose |
|---|---|
| `main.rs` | Core: window, Tao event loop, per-edition identity (data root, title), logging, store open and recovery |
| `app.rs` | Glue: dispatches UI commands and webview events onto `Browser`, reconciles views, persists, pushes a full state snapshot to the chrome view |
| `ipc.rs` | UI to Rust wire types (`Cmd`, `deny_unknown_fields`), `parse`, chrome-origin check (`docs/IPC.md`) |
| `browser.rs` | Pure browser state logic (workspaces, groups, tabs, sessions, lifecycle, URL normalisation); no WebView types |
| `model.rs` | Data model sent to the UI: `State`, `Tab`, `Session`, `Settings` (incl. Developer Mode), `PerfMode` |
| `webviews.rs` | Owns all wry WebViews: chrome view and one page view per live tab; lazy create, destroy on suspend/close; `sync` reconciles |
| `platform.rs` | Narrow WebView2/Win32 adapter for what wry does not expose; accelerator map (unit-tested); DOMContentLoaded hook |
| `procs.rs` | Process sampler for the task manager; also download tracking and Web Store `.crx` interception (`hook_view`, `crx_id`) |
| `store.rs` | SQLite persistence (WAL, versioned migrations via `PRAGMA user_version`) |
| `assets.rs` | `flux://ui/` custom protocol serving the built UI from disk |
| `shield.rs` | Shields: ad/tracker blocking (Brave `adblock` engine), cosmetic filtering, URL rewrites, privacy settings |
| `shield/webview.rs` | WebView2 side of Shields: request filtering, GPC header, navigation rewrites, cosmetic CSS, per-profile privacy |
| `perf.rs` | Smart cache cleaning and memory saver state (pure helpers) |
| `net.rs` | Network tools core: CDP events to entries, rules, HAR, cURL (pure, unit-tested) |
| `pagectl.rs` | Playwright-style page control over CDP for agents (a11y snapshot, click, type, press_key, wait_for) |
| `automation.rs` | Local automation API: off by default, 127.0.0.1, per-run token, audit log |
| `cookie.rs` | Cookie type exchanged with CDP; used by encrypted session backup |
| `ext/mod.rs` | Extension support: registry, Web Store download and update check (`download_crx`, `check_update`), unpack |
| `ext/crx.rs` | CRX3 parsing and signature check; zip-slip-safe unzip |
| `ext/manifest.rs` | Manifest reading and WebView2 compatibility analysis |
| `ext/wv.rs` | WebView2 side of extensions: per-profile install/enable/remove, popup view hooks |
| `app/cdp.rs` | Async CDP calls on a tab's view (session backup in both editions, dev tools) |
| `app/extcmd.rs` | Extensions wiring: IPC commands, per-profile sync, popup view, daily update check |
| `app/netcmd.rs` | Network tools wiring: CDP plumbing, IPC commands and automation handlers |
| `app/perfcmd.rs` | Cache cleaning, memory saver, idle snapshot and task manager wiring, driven from `tick` (~5 s) |
| `app/sessionio.rs` | Session and cookie import/export wiring |
| `app/shieldcmd.rs` | Shields wiring: settings to shared `Shield`, per-view hooks, events, IPC commands |
| `bin/fixture_server.rs` | The `fixture-server` binary |

**`apps/desktop/tests/`** (real-app tests, mostly `#[ignore]`d; no feature flag needed): `e2e.rs` (isolation), `e2e_cache.rs`, `e2e_ext.rs`, `e2e_io.rs`, `e2e_mem.rs`, `e2e_net.rs`, `e2e_shield.rs`, `e2e_shield_real.rs`, `bench.rs`. Unit tests are inline (`#[cfg(test)]`).

### 24.4 `crates/`

Only `crates/flux-mcp`: `src/main.rs` (hand-rolled MCP JSON-RPC 2.0 over stdio, no async runtime, no Node) and `tests/stdio.rs` (ignored end-to-end test). Useful only against a running `flux.exe` with agent control on.

### 24.5 `ui/src` and `ui/src/lib`

Entry: `ui/index.html` (strict CSP per `AGENTS.md`), `ui/src/main.ts`, `ui/src/App.svelte` (layout; lazy-loads dock and device bar only when `DEV`), `ui/src/app.css`. Config: `vite.config.ts`, `svelte.config.js`, `tsconfig.json`, `package.json` (scripts `build`, `check`, `dev`; `build:dev` removed, OD-021).

**Dev-only (imported or rendered only under `DEV`):** `DevDock.svelte` (imported by `App.svelte` only when `DEV`; it is the only importer of `NetworkPanel`/`RulesPanel` per a grep), `DeviceBar.svelte` (responsive/emulation bar), `dock.net.svelte.ts` (network/console/cookie messages; "Dev edition only" per its first comment), `Sidebar.svelte` (rendered only if `DEV && ui.sidebar`), `mock.net.ts`. The other panels (`NetDetailPane`, `ConditionsPanel`, `ConsolePanel`, `CookiesPanel`, `RulesPanel`, `NetworkPanel`) are presumed dock children; import graph not fully traced. Files with `DEV` branches that ship in both editions: `TopBar`, `TabStrip`, `App`, `actions.ts`, `Settings`, `SessionDialog`, `SessionIODialog`, `ExtManager`, `BulkBar`, `Dialog`, `TaskManager`, `shortcuts.ts`, `sessionio.ts`, `mock.impl.ts`.

| File | Purpose |
|---|---|
| `store.svelte.ts` | Single source of truth: replaced wholesale by each `state` snapshot from Rust |
| `ipc.svelte.ts` | Send commands to Rust, or to the in-memory mock in a plain browser |
| `ui.svelte.ts` | UI-only state (sidebar, settings modal, selection, menus, task manager) |
| `types.ts` | TypeScript mirror of the IPC types (must match `docs/IPC.md`) |
| `edition.ts` | `DEV` constant and account/session wording |
| `TopBar.svelte` | Toolbar: back/forward/reload, address bar, Shields, extensions, session chip, dev buttons, main menu |
| `TabStrip.svelte` | Tab strip: groups, drag and drop, tooltip, window controls, new-tab buttons |
| `AddressBar.svelte` | URL/search input |
| `ShieldButton.svelte` | Shields button and popover |
| `ExtBar.svelte`, `ExtManager.svelte`, `ExtPrompt.svelte`, `extcompat.ts` | Extension toolbar, manager, install review dialog, compatibility helpers |
| `Settings.svelte` | Settings modal (no Developer Mode section yet) |
| `Dialog.svelte`, `Menu.svelte`, `MenuList.svelte`, `Toasts.svelte` | Shared dialog, menus, toasts |
| `SessionDialog.svelte`, `SessionIODialog.svelte`, `sessionio.ts` | Session editing, backup/restore dialogs, native file-picker helper |
| `QuickSwitcher.svelte`, `FindBar.svelte`, `BulkBar.svelte`, `ShortcutsDialog.svelte`, `TaskManager.svelte` | Tab search, find in page, bulk actions, shortcut list, task manager |
| `Dot.svelte`, `Icon.svelte`, `Logo.svelte` | Visual primitives |
| `actions.ts`, `shortcuts.ts`, `drop.ts`, `emu.ts`, `netopts.ts` | Tab/menu actions, keyboard handling, drag MIME helpers, device presets, proxy validation mirror |
| `dock.svelte.ts` | Developer dock UI state (small, shared by chrome) |
| `mock.ts`, `mock.impl.ts`, `mock.net.ts` | Mock backend used only when `window.ipc` is missing (plain-browser `vite dev`) |

### 24.6 Open points raised by the structure

- `TopBar.svelte` imports `dock.svelte` unconditionally; whether that small module ships in the public bundle: TECHNICAL VALIDATION REQUIRED (compare `ui/dist` chunks).
- Root `dist/` installers: when and from which source they were built: NEEDS CLARIFICATION (the repo has no commits).
