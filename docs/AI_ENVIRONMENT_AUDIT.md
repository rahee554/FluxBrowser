# AI Environment Audit (Phase 1)

Date: 2026-11-30 · Scope: read-only inspection of the repository, Claude Code configuration, scripts, installer, logging, automation, tests and documentation. Nothing outside this file was changed in Phase 1.

Method: four read-only scout passes (Claude config; scripts/installer/environment; logging/automation/MCP/tests; documentation), plus supervisor checks for anything the scouts could not run (tool versions, file sizes, live app log). Every finding cites a file; statements without a citation are marked as inference.

> **Status note (2026-12-25).** This is the 2026-11-30 record, kept as history. The build split it describes is gone
> under [OD-021](decisions/OD-021-one-browser-agent-control.md): there is one program, `flux.exe`. No `flux-dev`,
> `dist-dev`, Cargo feature `dev`, `build:dev` or separate `flux-mcp.exe`. Agent control is a Settings switch, and
> the MCP server is `flux.exe --mcp`. Current facts: [MCP.md](MCP.md) and [DEVELOPMENT.md](DEVELOPMENT.md).
> The scripts, CI and tool counts below were not re-checked for this note.

## 0. Summary

| Area | State | Most important finding |
|---|---|---|
| Git | **No commits.** Every file is untracked on `master`. | Nothing is reversible until a baseline commit exists. Needs approval (§9). |
| Claude config | 4 agents, no skills, no hooks, minimal permissions. | `CLAUDE.md` still says Opus never writes code; the new brief makes Opus the UI owner. Agent names differ from the target set. |
| Scripts | Solid and safe. `dev.ps1` kills only PIDs it started. | No log capture in `dev.ps1`; the app log lives in `%LOCALAPPDATA%`, not the console. |
| Installer | Inno Setup script exists and builds per-user installers. | Unsigned; WebView2 missing aborts setup; docs disagree on whether the installer exists. |
| Logging | One append-only file, no rotation, no panic hook, no crash dumps. | Two log lines can leak request content (§5.2). |
| Automation / MCP | Localhost, 64-hex token, constant-time check, audit log, dev-only. | Docs state 21 / 39 / 42 tools; the code registers **51**. Token stored in plaintext JSON. |
| Errors | `String` errors throughout, ~237 `unwrap`/`expect` (incl. tests). | No typed errors, no panic capture. |
| Tests | 62 unit tests pass; e2e tests are `#[ignore]` and mostly need `--features dev`. | Feature requirement is only in ignore messages, not enforced. |
| Docs | 29 Markdown files; 14 of the 24 target docs missing. | Several direct contradictions (§7). |

## 1. Environment (verified on this machine)

| Tool | Version / state | Source |
|---|---|---|
| Claude Code | 2.1.302 | `claude --version` |
| Rust / Cargo | 1.99.1 / 1.99.1, clippy and rustfmt installed | `rustc --version`, `rustup component list` |
| Node / npm | v26.8.1 / 12.2.0 | `node --version` |
| Git | 2.49.0.windows.1 | `git --version` |
| VS Code | 1.133.0 | `code --version` |
| PowerShell 7 | **Not installed** (Windows PowerShell 5.1 only) | `pwsh` not found |
| Inno Setup 6 | Installed: `C:\Program Files (x86)\Inno Setup 6\ISCC.exe` | file check |
| WebView2 Runtime | 158.0.4370.45 | `scripts/dev.ps1` prereq output |
| `.vscode/` | **Does not exist** | Glob |

## 2. Claude Code configuration

### 2.1 Files
- `.claude/settings.json`: `model: "opus"`; `env.CLAUDE_CODE_SUBAGENT_MODEL = "sonnet"`; `permissions.allow`: `npm run *`, `npm test*`, `npx tsc*`, `git status*`, `git diff*`, `git log*`; `permissions.deny`: read/edit `.env`, `.env.*`, edit `package-lock.json`, `pnpm-lock.yaml`. No hooks, no `ask` list. No secrets or machine paths.
- `.claude/settings.local.json`: absent.
- `.claude/agents/`: `scout` (haiku; Read, Grep, Glob, WebFetch, WebSearch), `builder` (sonnet; Read, Write, Edit, Grep, Glob, Bash), `tester` (sonnet; same as builder), `reviewer` (sonnet; Read, Grep, Glob, Bash). Frontmatter keys: `name`, `description`, `model`, `tools`. **No `effort` key** on any agent.
- `.claude/skills/`: absent. Hooks: none.
- `.mcp.json`: one server `flux` → `cargo run -q -p flux-mcp`, env `FLUX_EXE=target/debug/flux.exe`. No tokens.

### 2.2 Problems
1. **Policy conflict with the new brief.** `CLAUDE.md` (Model policy) says Opus does not write feature code. The new governance brief makes Opus the sole owner and implementer of UI files. Phase 2 must rewrite this section; until then the two disagree.
2. **Electron wording.** `CLAUDE.md` Conventions ("contextIsolation on, nodeIntegration off"), `builder.md` and `reviewer.md` ("Electron security") describe Electron, not Wry/WebView2. Misleading to agents.
3. **Model routing ambiguity.** `CLAUDE_CODE_SUBAGENT_MODEL=sonnet` is a default for agents without a model; per-agent frontmatter (`scout: haiku`) should take precedence. TECHNICAL VALIDATION REQUIRED: confirm on 2.1.302 by spawning `scout` and checking the model in its transcript.
4. **Tool scope vs rule.** `tester.md` says "do not modify production code" but grants Write/Edit. Rules are not enforced by tools.
5. **Agent set differs from the target.** Existing: scout, builder, tester, reviewer. Target: scout, quick-fix, test-runner, rust-engineer, security-reviewer. Mapping proposal in §8.
6. **Verification commands disagree.** `CLAUDE.md` uses `cargo test` / `cargo clippy -- -D warnings` / `npm run build`; `AGENTS.md` uses `--workspace`, `--all-targets`, and `npm run check`. `scripts/check.ps1` and CI match `AGENTS.md`.
7. **`CLAUDE.md` calls the UI "Phase 1+ / once created".** It exists (`ui/src`). Stale.

## 3. Scripts and build

- `scripts/_common.ps1`: `Test-Prereqs` (rustc, cargo, node ≥20, npm, WebView2 via EdgeUpdate registry), `Install-Ui` (`npm ci` when the lockfile is newer). No process killing.
- `scripts/dev.ps1` [`-Automation`, `-DataDir`, `-Fixtures`]: builds UI and Rust, starts UI watch, optional fixture server, then `flux.exe`; on exit `taskkill /T /F` **only on PIDs it started** (line ~33). Safe. Gaps: does not detect an already-running instance; does not surface `flux.log`; a watch rebuild can race the app's first load (observed earlier this session, not proven).
- `scripts/check.ps1` [`-E2E`]: fmt check, clippy (general and `--features dev`), `cargo test --workspace` (both), `npm run check`, `npm run build`; `-E2E` runs ignored e2e tests. Matches CI.
- `scripts/build.ps1`, `scripts/build-release.ps1` [`-Edition general|dev|both`]: version from `apps/desktop/Cargo.toml`; ISCC lookup in PATH and standard folders; stages into `dist\stage-<edition>` (deleted with `-Recurse -Force` before staging; scoped to `dist\`).
- `scripts/ui-dev.ps1`, `machine-info.ps1`, `proc-tree.ps1`: read-only helpers.
- Cargo: workspace `apps/desktop` + `crates/flux-mcp`; release profile fat LTO, `codegen-units=1`, `strip`. `apps/desktop/Cargo.toml` defines bins `flux` and `flux-dev` **both at `src/main.rs`** (source of the recurring cargo warning) and `fixture-server`. Feature `dev = ["wry/devtools"]`. Pinned `wry =0.57.1`, `tao =0.37.2`.
- `ui/package.json` scripts: `dev`, `build`, `build:dev`, `dev:dev`, `check` (`svelte-check`). Svelte ^5.57, Vite ^8.3, TypeScript ^6.0.
- CI (`.github/workflows/ci.yml`): fmt, clippy, tests (general and dev), UI check and build, release builds, artifacts; e2e only on manual dispatch.

## 4. Installer and release

- `installer/flux.iss` (only file): `AppTitle` "Flux" / "Flux Dev"; version from `/DAppVersion`; publisher "Flux"; separate `AppId` GUIDs per edition; per-user install to `{localappdata}\Programs\{AppTitle}` (`PrivilegesRequired=lowest`); one Start-menu shortcut, **no desktop shortcut option**; `CloseApplications=yes`.
- Uninstall (`flux.iss` ~79-85): interactive uninstall asks "Also delete your data?" default **No**; silent uninstall keeps data. Meets the "never delete profiles without explicit choice" rule.
- WebView2: detected via EdgeUpdate registry; if missing, setup offers the Evergreen bootstrapper link and **aborts**. Not bundled, not chained.
- Signing: none (`docs/RELEASE.md:49`).
- `dist/`: `FluxBrowserSetup-0.1.0.exe` (5.5 MB), `FluxDevSetup-0.1.0.exe` (5.7 MB), **`Flux-Setup-0.1.0.exe` (4.1 MB, hyphenated name the build script does not produce: likely stale)**, plus `stage`, `stage-general`, `stage-dev`. `dist\stage\` contains `flux-mcp.exe` next to the general `flux.exe` (stale staging; the current script stages MCP only for dev).
- Auto-update: none exists; no design doc.

## 5. Logging, diagnostics, crash handling

### 5.1 Current design
- `apps/desktop/src/main.rs:164-183`: log at `<data>\logs\flux.log` (data = `FLUX_DATA_DIR`, else `%LOCALAPPDATA%\FluxBrowser`, `FluxDev` for dev), create+append, tee to stderr; filter `RUST_LOG` default `info,wry=warn`.
- **No rotation, size limit, retention, or separate error file.**
- **No panic hook** (`set_hook`/`catch_unwind` absent); release is `windows_subsystem = "windows"`, so panics in release go nowhere.
- **No minidumps or crash reports.**
- Chrome view crash: `platform.rs:233-266` logs kind/reason/exit code (added this session) and `app.rs:633-636` reloads the UI. Page crash: `platform.rs:148-162` (no logging) → toast "A page process crashed".
- Startup timeline (`startup:` lines) already exists and is useful.

### 5.2 Privacy risks in current log lines
- `webviews.rs:185` logs the full rejected IPC origin URI (may include query string).
- `app.rs:535-542` logs the first 200 chars of a rejected IPC body; only bodies containing `passphrase` are redacted. A rejected cookie-import body would be logged.
- `netcmd.rs:97,116` (debug) log CDP method and error text.

### 5.3 Session finding (live-verified)
The blank-window bug was a WebView2 **browser-process access violation (0xC0000005)** triggered when a Chrome **theme** extension was pushed to WebView2 at startup. Fixed by rejecting themes in `ext/manifest.rs` and filtering invalid registry entries in `extcmd.rs` `ext_sync_profile`. LIVE_VERIFIED: no `ProcessFailed` since the 12:33 launch; `ext synced` runs again. Lesson: crash diagnostics needed the exit code; it was being dropped before this session.

## 6. Automation, MCP, errors, tests

- **Automation API** (`apps/desktop/src/automation.rs`): binds `127.0.0.1` (line 364), ephemeral port by default; token = 64 hex chars from two UUIDv4 (365-369) — adequate entropy but not a dedicated CSPRNG token; stored **plaintext** in `<data>\automation.json` with port and pid (371-374); token never logged; constant-time compare (155-157); unauthenticated requests are not audited; audit log `logs\automation.log` (command and tab id only). Gated by `#[cfg(feature="dev")]` (`main.rs:6-7`) **and** `settings.automation` or `FLUX_AUTOMATION=1`. The MCP launcher sets that env var (`crates/flux-mcp/src/main.rs:88`).
- **MCP tool count:** the code registers **51 tools** (`crates/flux-mcp/src/main.rs:598-655`, asserted by a unit test at ~722). Docs claim 21 (`README.md:45,123`), 39 (`PLAN.md:100`), 42 (`AGENTS.md:29`, `CHANGELOG.md:43,48`). All four are wrong.
- **Errors:** no custom error types; `Result<T, String>` reported to toasts (`app.rs:694-698`); ~237 `unwrap`/`expect` in `apps/desktop/src` across 23 files (test code included; not separated).
- **Tests:** 62 unit tests pass (`cargo test -p flux --bins`, this session). E2E files in `apps/desktop/tests` are all `#[ignore]`; most need `--features dev`, stated only in ignore messages. `crates/flux-mcp/tests/stdio.rs` ignored (needs desktop session). `tests/` holds fixtures only.

## 7. Documentation

### 7.1 Inventory
Root: AGENTS.md (114), ARCHITECTURE.md (124), CHANGELOG.md (59), CLAUDE.md (51), CODE_OF_CONDUCT.md, CONTRIBUTING.md, PLAN.md (126), README.md (166), SECURITY.md (20), project-discovery.md (520). `docs/`: DEVELOPMENT, EDITIONS, EXTENSIONS, IMPROVEMENT_PLAN, IPC (194), MCP, MEMORY, NETWORK, PERFORMANCE, POC_FINDINGS, PRIVACY, RELEASE, ROADMAP, SECURITY, SESSION_IO, SESSION_MANAGEMENT, SPEC, TAB_MANAGEMENT, UI_DESIGN, and this file.

### 7.2 Target docs missing (14)
INDEX, PROJECT_OVERVIEW, DEVELOPER_MODE, SETTINGS, AI_DEVELOPMENT, TESTING, DIAGNOSTICS, LOGGING, FEATURE_CHECKLIST, INSTALLER, AUTO_UPDATE, TROUBLESHOOTING, DECISIONS, and a `docs/ARCHITECTURE.md` (exists at root only; proposal: keep root, link from INDEX rather than duplicate). `CHANGELOG.md` exists at root (same proposal).

### 7.3 Contradictions to resolve
| # | Topic | Side A | Side B | Truth (from code / decisions) |
|---|---|---|---|---|
| D1 | Product name | "Flux" (CLAUDE.md:1, IMPROVEMENT_PLAN.md:1, project-discovery.md:1) | "Flux" (README.md:14, ARCHITECTURE.md:1, PLAN.md:1, EDITIONS.md:1, installer AppTitle) | **NEEDS USER DECISION.** Code and installer use "Flux". |
| D2 | Accounts in public | EDITIONS.md:21, README.md:89 (general has accounts) | IMPROVEMENT_PLAN.md:16,122; user decision | Decision: dev-only. Code still exposes some public account UI (P2-4 not done). |
| D3 | State updates | PLAN.md:13,124; IPC.md:56 (full snapshot) | PLAN.md:77; CHANGELOG.md:31; IPC.md:170-180 (`tab_patch` deltas) | Both exist: snapshots plus opt-in `tab_patch`. Docs must say so once. |
| D4 | ARCHITECTURE.md | rows 15-19 (built) | rows 21-24 duplicate, marked "(planned)" | Remove the duplicate planned rows. |
| D5 | Installer status | README.md:107, PLAN.md:91, ROADMAP.md:53 (not done) | RELEASE.md:17-49 and `dist/` setup files | Unsigned installer exists; "not production-ready" is the accurate wording. |
| D6 | MCP tool count | 21 / 39 / 42 | code: 51 | 51. |
| D7 | Local paths | docs/MCP.md:16-17 hard-code `G:\...\target\debug\...` | — | Replace with relative or placeholder paths. |
| D8 | Placeholders | README.md:8,12; SECURITY.md:8; CODE_OF_CONDUCT.md:51; ROADMAP.md:58 (OWNER/TODO) | — | Need owner/contact values from the user. |
| D9 | IMPROVEMENT_PLAN header | "Nothing below is built yet" (line 3) | project-discovery.md §23 (several items DONE-UNVERIFIED) | Header is stale. |

### 7.4 Stray files
`git status` at session start listed `j.headers['sec-gpc']` and `{pc.close()` in the repo root. They are **no longer present** (checked 2026-11-30). No action.

## 8. Gap analysis against the governance brief

| Brief item | Exists | Gap / note |
|---|---|---|
| CLAUDE.md constitution | Partial | Rewrite: Opus UI ownership, Wry/WebView2 wording, status vocabulary, definition of done, verification commands matching `check.ps1`. |
| AGENTS.md repo guide | Yes, good | Update MCP count, editions, Developer Mode; remove items now in CLAUDE.md. |
| Agents | 4 | Proposed mapping: `scout` → keep (haiku, add `effort: low`); `builder` → split into `rust-engineer` (sonnet) and `quick-fix` (haiku); `tester` → `test-runner` (haiku per brief; **note**: haiku for diagnosing failing Rust/WebView2 tests is a capability risk, flag for user); `reviewer` → `security-reviewer` (sonnet, read-only). Remove Edit/Write from read-only roles so rules are enforced by tools. |
| Effort per agent | No | Agent frontmatter `effort` is described by the Agent tool on this version; TECHNICAL VALIDATION REQUIRED: confirm 2.1.302 honours it. |
| Skills | None | 16 requested. Proposal: start with the 8 that encode real project knowledge (orientation, rust, webview2, ipc-security, svelte-ui + design system merged, testing + screenshot merged, debugging/diagnostics, installer-release); merge the rest into those to avoid thin duplicates. |
| Hooks | None | Use only documented events (PreToolUse, PostToolUse, Stop). Keep fast: sensitive-file guard (PreToolUse on Edit/Write), changed-file log and format reminder (PostToolUse), unverified-change reminder (Stop). PowerShell 5.1 only on this machine. |
| Permissions | Minimal | Add read-only git, cargo build/test/clippy/fmt, `scripts\check.ps1`, `scripts\dev.ps1`; keep deletes, installs, git reset/push, global config as ask/deny. |
| .vscode | None | Create workspace recommendations (rust-analyzer, svelte, TOML, PowerShell) and tasks; no personal settings. |
| setup/check/dev scripts | Yes | Improve dev.ps1: detect running instance, print log path and tail; setup.ps1: report ISCC, clippy/rustfmt, pwsh. |
| Structured logging | Partial | Rotation, size cap, panic hook, separate errors log, redaction fixes (§5.2). These are **Rust changes**, not infrastructure: need user approval as feature work. |
| Diagnostics panel / export | No | Design doc first; implementation is feature work. |
| Screenshot workflow | Partial | MCP has `screenshot`/`snapshot` (dev build). Document the flow; public build cannot be driven by MCP (by design). |
| Feature checklist | `PLAN.md` | Create `docs/FEATURE_CHECKLIST.md` with IDs and the status vocabulary; make PLAN.md point to it. |
| Installer docs/script | Partial | `scripts/build-release.ps1` already compiles ISCC; a separate `build-installer.ps1` would duplicate it. Proposal: document and keep one script. |
| Auto-update | No | Design doc only (per brief). |

## 9. Decisions needed from the user before Phase 2

1. **Baseline commit.** The repository has no commits. Recommend one commit of the current tree (excluding `target/`, `node_modules/`, `dist/`, `.env`) before any governance edits, so every later change is a reviewable diff. Not done without approval.
2. **Product name:** "Flux" or "Flux" (D1).
3. **test-runner on Haiku:** the brief assigns Haiku at high effort. Recommendation: keep Sonnet for diagnosing Rust/WebView2 test failures, or accept Haiku for running tests and reporting only.
4. **Skill count:** 16 requested; recommend 8 merged skills (§8). Confirm.
5. **Logging and crash-capture code changes** (rotation, panic hook, redaction) are Rust feature work outside the "infrastructure only" scope. Confirm they are in scope.
6. **Owner/contact values** for README, SECURITY, CODE_OF_CONDUCT placeholders (D8), or leave as TODO.
7. **Stale `dist/Flux-Setup-0.1.0.exe` and `dist/stage/`:** remove, or leave (deletion needs approval).

## 9a. Decisions recorded (2026-11-30)

Baseline commit: approved and made (`2ab9155`). Product name: **Flux**. `test-runner`: **Sonnet**. Logging
and crash-capture Rust changes: **in scope**. Skills: 16 requested, merged set per §8 (pending review).

## 10. Status vocabulary used in this audit
PLANNED · IN_PROGRESS · IMPLEMENTED · BUILD_VERIFIED · TEST_VERIFIED · LIVE_VERIFIED · BLOCKED. Only the theme crash fix (§5.3) is LIVE_VERIFIED in this audit.
