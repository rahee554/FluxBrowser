# Owner decisions

Process: `.claude/skills/owner-decisions/SKILL.md`. Only the owner sets APPROVED or REJECTED. An AI
recommendation is never an approval. Earlier open questions from `docs/audit/2026-11-30-backlog-audit.md`
section 5 are carried here with their old numbers.

## Open decisions

| ID | Question | Recommendation (AI, not approved) | Blocks | Status |
|---|---|---|---|---|
| [OD-001](OD-001-public-session-isolation.md) | The 2026-12 master brief wants per-tab isolated sessions as a headline feature; CLAUDE.md product rule says public has none | Keep rule; offer isolated "containers" in public only after private window ships and memory per profile is measured | P2-4, P2-5, P3-5 | PROPOSED |
| [OD-002](OD-002-platform-scope.md) | macOS/Linux in scope? (brief: yes; CLAUDE.md: Windows only) | Windows-only for v1; keep `browser.rs`/`model.rs` WebView-free so an adapter seam stays cheap | arch work | PROPOSED |
| [OD-003](OD-003-developer-mode-shape.md) | Developer Mode defaults (old 5.1) and whether `flux-dev` folds into `flux` (old 5.8) | One public binary with runtime Developer Mode; keep `flux-dev` only for automation/MCP | P1-2b, P1-3, P2-x | Shape APPROVED by owner 2026-12-05 (single browser, Settings switch); defaults PROPOSED |
| [OD-004](OD-004-signing-and-updates.md) | Code signing source, update channels, update host (old 5.6, 5.7) | Sign before any public release; signed manifest + signed installer, stable/beta channels; WebView2 updates stay with Evergreen | release, G-4, G-5 | PROPOSED |
| [OD-005](OD-005-web-store-install.md) | Keep direct Chrome Web Store CRX download? (unofficial endpoint, ToS risk) | Keep signature-verified CRX/ZIP install; get legal read before marketing Web Store install | P4-1 | PROPOSED |
| OD-006 | Private window shape (old 5.2): own OS window vs private tab; what it shares | Own window, temporary in-private profile, extensions off by default, deleted on close | P3-5 | PROPOSED |
| OD-007 | Idle tab behaviour (old 5.3, defect D-01) | Keep suspension; raise Balanced to 30 min; never suspend tabs with media/forms; show "sleeping" state instead of blank snapshot | A-3 | PROPOSED |
| OD-008 | Existing users' sessions when public drops isolation (old 5.4) | Keep data readable; move them under Developer Mode, do not delete | P2-5 | PROPOSED |
| OD-009 | Activity log scope (old 5.5) | Developer Mode only, local, 7-day retention, redacted | ACT-1 | PROPOSED |
| OD-010 | MCP tool contract freeze (old 5.9): code has 51 tools, docs say 21/39/42 | Document 51, version the contract (v1), add capability discovery | MCP docs | PROPOSED |
| OD-011 | Which installer in `dist/` is canonical (old 5.10) | Rebuild from a clean tagged commit; delete both old builds | release | PROPOSED |
| OD-012 | `SessionExport`/`SessionImport` reachable in the public binary (`ipc.rs:252`) | Allow in public (user data portability) but exclude cookies unless Developer Mode; security review first | security | PROPOSED |
| OD-013 | Adopt `cargo-deny` in CI (advisories, licences, duplicates) | Yes, non-blocking first month | CI | PROPOSED |
| OD-014 | AI features: providers, data boundaries, local vs remote | Defer until core browser gaps (bookmarks, history, fullscreen, private window) close; design doc first | AI roadmap | PROPOSED |
| OD-016 | Workspaces in the public UI (state exists, UI dev-only) | Yes, after M3 basics; workspaces never isolate sessions | CORE-8 | PROPOSED |
| OD-015 | Status vocabulary: brief's feature statuses (BUILT/VERIFIED/...) vs CLAUDE.md task statuses | Both: feature statuses in inventory, task statuses in registry, mapping in inventory | docs | PROPOSED |
| [OD-017](OD-017-native-webview-first.md) | Use native WebView2 features before our own; dock network and console panels replaced by native DevTools | Owner chat 2026-12-25 (quoted in the record) | DEV-2 | APPROVED 2026-12-25 (owner chat) |
| [OD-018](OD-018-website-notifications.md) | Website notifications like Chrome; click opens the site | Owner chat 2026-12-25 (quoted) | NOTIF-1, CORE-6 | APPROVED 2026-12-25 (owner chat) |
| [OD-019](OD-019-developer-mode-default-off.md) | Developer Mode off by default; no indicator when off | Owner chat 2026-12-25 (quoted) | P1-3, P1-4, DEV-2 | APPROVED 2026-12-25 (owner chat); sets the default OD-003 left PROPOSED |
| [OD-020](OD-020-disabled-features-no-memory.md) | Disabled features use no memory | Owner chat 2026-12-25 (quoted) | PERF-2, P2-2 | APPROVED 2026-12-25 (owner chat) |
| [OD-021](OD-021-one-browser-agent-control.md) | One browser: agent control and MCP inside `flux.exe`, under Developer Mode, each feature with its own switch | Owner chat 2026-12-25 (quoted in the record) | DEV-3, MCP-3, MCP-4 | APPROVED 2026-12-25 (owner chat) |
| [OD-022](OD-022-debugging-port.md) | A debugging port for outside Playwright scripts, a switch of its own, off by default | Owner chat 2026-12-25 (quoted in the record) | MCP-5 | APPROVED 2026-12-25 (owner chat) |
| [OD-023](OD-023-controlled-tabs-headless.md) | Controlled tabs are locked with a take-over; headless and isolated agent runs | Owner chat 2026-12-25 (quoted in the record) | MCP-6 | APPROVED 2026-12-25 (owner chat) |
| [OD-024](OD-024-flux-browser-public-release.md) | Flux Browser: new name and logo, public repository, release 0.1.0 | Owner chat 2026-12-25 (quoted in the record) | REL-1 | APPROVED 2026-12-25 |
| [OD-025](OD-025-browser-control-round.md) | DevTools docked and Inspect for everyone, own permission prompt, button on the store page, DNS, user agent rules, request interceptor, owner pushes to `main` | Owner chat 2026-12-25 (quoted in the record) | UI-5 | APPROVED 2026-12-25 |
| [OD-026](OD-026-updates-and-portable.md) | Automatic updates from GitHub releases and a portable copy, before code signing | Owner chat 2026-12-25 (quoted) | REL-8 | APPROVED 2026-12-25 (owner chat); signing stays open in OD-004 |
| [OD-027](OD-027-private-and-tab-dns.md) | Private tabs use WebView2 InPrivate; DNS server per tab; answer headers and resending in the interceptor | Owner chat 2026-12-25 (quoted) | SES-9, NET-2, DEV-6 | APPROVED 2026-12-25 (owner chat) |
| [OD-028](OD-028-profiles.md) | Profiles, and a secret profile behind a PIN | Owner chat 2026-12-29 (quoted) | PROF-1..4 | APPROVED 2026-12-29 (owner chat) |
| [OD-029](OD-029-tor-windows.md) | Private windows over Tor, as in Brave | Run `tor.exe` as a child process, downloaded on first use; only if the leak test TOR-1 passes | TOR-1..7 | PROPOSED: owner asked 2026-12-29 (chat) to plan it for later |
| [OD-030](OD-030-encryption-at-rest.md) | Encryption of browsing data on disk | Owner chat 2026-12-29 (quoted) | ENC-1..4 | APPROVED 2026-12-29 (owner chat); means chosen by the implementer |
| [OD-031](OD-031-password-manager.md) | Password manager of its own | Owner chat 2026-12-29 (quoted) | PWD-1..6 | APPROVED 2026-12-29 (owner chat); defaults open to change |
| [OD-032](OD-032-agent-scripts.md) | Scripts for agents: one tool runs a whole test in a hidden helper, each step an ordinary agent command | Owner chat 2026-12-29 (quoted in the record) | SCR-1..4 | APPROVED 2026-12-29 as a feature; security review before release |
| [OD-033](OD-033-tools-for-agents-and-people.md) | Seven tools for people who build with AI agents | Owner chat 2026-12-30 (quoted in the record) | AIT-1..7 | APPROVED 2026-12-30 (owner chat); means chosen by the implementer |

## Doc conflicts (fix the lower-authority doc)

| Conflict | Resolution |
|---|---|
| CLAUDE.md links `docs/INDEX.md`, `FEATURE_CHECKLIST.md`, `DECISIONS.md` (never existed) | Replaced by `docs/README.md`, `docs/audit/FEATURE_INVENTORY.md`, `docs/decisions/README.md` (CLAUDE.md updated) |
| CLAUDE.md "both builds write ui/dist" vs `assets.rs` dev uses `dist-dev` | Code wins; CLAUDE.md corrected |
| MCP tool count 21/39/42 in README, PLAN, AGENTS, CHANGELOG vs 51 in code | Pending OD-010; code is the fact |
| README says installer not done; `installer/flux.iss` and built installers exist | README updated |
| `docs/EDITIONS.md` says public has multi-account sessions | CLOSED 2026-12-05 by DOC-12: EDITIONS rewritten to the one-browser model (CLAUDE.md product rule). Public account UI removal stays planned (P2-4) |
| Backlog G-8 (no panic hook / rotation) and G-12 (no CI) are stale: `main.rs:178` panic hook, `.github/workflows/ci.yml` exists | Closed in the registry |
| `docs/SECURITY.md` says `mailto:`, `tel:`, or any custom scheme prompts for confirmation | CLOSED 2026-12-05 by DOC-12: code prompts only for `mailto:`/`tel:`; other schemes are blocked (`app.rs:675-686`). SECURITY.md corrected |
| `docs/SECURITY.md` says `dev_features` disables DevTools, screenshots, export; console capture planned | CLOSED 2026-12-05 by DOC-12: `dev_features` is deprecated and only affects the dev build's DevTools (`app.rs:179`, `model.rs:215`). Console capture status points to FEATURE_INVENTORY. SECURITY.md corrected |
| `ARCHITECTURE.md` lists four components twice (built rows and "planned" rows) | CLOSED 2026-12-05 by DOC-12: duplicate "planned" rows removed. Built rows kept |
| `docs/EDITIONS.md` (old) describes a two-edition build with dev-only features | CLOSED 2026-12-05 by DOC-12: EDITIONS now follows OD-003 (owner-approved shape). Sub-setting defaults remain PROPOSED |
| Registry has `P2-3` twice: M1 (regression guard, `REGISTRY.md:32`) and M2 (re-run guard after P2-2, `REGISTRY.md:59`) | OPEN. Needs renumbering by the registry owner. Not changed by DOC-12 |
| OD-003 says dock is default-on; `DeveloperSettings` derives `Default` (all off) and test `model.rs:678` asserts `dock` on | OPEN until OD-003 defaults are approved and P1-2b lands |
| Gate count: OD-003 says 126 `cfg(feature="dev")` lines; `FEATURE_INVENTORY.md` and the backlog say about 100 | OPEN. P2-1 counts them and resolves the number |
| OD-003 lists per-tab UA/proxy as a Developer Mode sub-setting, but `DeveloperSettings` has no UA or proxy field (`model.rs:245-253`) | OPEN. Add the field under P2-2 or amend OD-003 |
| CLAUDE.md "Developer Mode adds ... network and console panels" (lines 13-14) vs OD-017 (native DevTools replace the panels, DEV-2) | RESOLVED 2026-12-25 (doc-engineer): CLAUDE.md lines 13-14 now say native DevTools (WebView2's own Elements, Network, Console) and the dock tabs. OD-017 is the owner decision (chat, 2026-12-25) |
| Research says `action.onClicked` never fires, `tabs.query` returns the popup, `windows` are `popup` (`docs/research/extension-compat-2026-12.md`) vs the worker wrapper (`ext/worker.rs`, MV3 installs) and live checks 2026-12-25 | OPEN. Research is measured before the wrapper and has not been re-measured. `docs/EXTENSIONS.md` says so. EXT-4 and EXT-8 use the live checks; the probe-ext tests are still to run. Research owner to re-measure |
| EXT-4 and EXT-8 marked IMPLEMENTED / LIVE_VERIFIED while their dependency EXT-1 is PLANNED; DEV-2 marked BUILD_VERIFIED while P2-2 is PLANNED | OPEN. Owner ruling needed on whether status may be set while a dependency is open (same question as the row below) |
| FEATURE_INVENTORY.md: most rows still use older labels (BUILT, PARTIAL, NEEDS REVIEW, VERIFIED). Rows updated 2026-12-25 use the registry vocabulary | OPEN. Convert the rest when the inventory is next audited |
| Owner decisions dated 2025-12-25 (OD-017..OD-020) | Checked 2026-12-25: all four are already dated 2026-12-25 in this file. Nothing to change. The decision status words are not changed by docs |
| OD-003 defaults "PROPOSED" vs OD-019 "off by default" (owner chat 2026-12-25) | OPEN. OD-019 governs the default. OD-003 defaults line to be updated by the main session |
| `docs/EXTENSIONS.md` limits vs `docs/research/extension-compat-2026-12.md` ("mostly wrong for this runtime") | OPEN. Research is measured, not decided. Correct EXTENSIONS.md once EXT-4..EXT-9 have evidence (doc-engineer) |
| Two roadmap files: `docs/ROADMAP.md` and `docs/roadmap/ROADMAP.md` | OPEN. Registry says the roadmap is generated from REGISTRY. One file must be removed or redirected (doc-engineer) |
| "Add to Flux" on Web Store pages (owner request) would need a script in the store page, which CLAUDE.md forbids for page WebViews | RESOLVED in plan: EXT-3 acceptance requires Flux chrome UI driven by a Rust URL match and no script in the page. Implementation must follow it |
| MCP tool count: owner target 66 (MCP-2) vs MCP-1 and DOC-13 "document 51" and OD-010 PROPOSED | OPEN. MCP-2 raises the count. Docs must state the count the build reports. OD-010 still needs the owner |
| Tasks set IN_PROGRESS while a dependency is still open (owner asked to start now): CORE-5 and EXT-3 (SEC-01, EXT-1, P4-1), NOTIF-1 (CORE-6), DEV-2 and PERF-2 (P2-2), DATA-4 (ARCH-02), EXT-2 and EXT-3 (CORE-5), UI-3 (LV-03 is IMPLEMENTED, not TEST_VERIFIED), NOTIF-2 and UI-2 (UI-1) | OPEN. task-planning step 1 says wait for dependencies. Owner ruling needed on whether these may run in parallel. 2026-12-25: DEV-2 is now BUILD_VERIFIED and NOTIF-1 IMPLEMENTED, with dependencies still open (see the rows above) |
| Compile-time split: `IPC.md` "compile-time `dev`", `MCP.md` (`flux-dev`, `flux-mcp.exe`, `--features dev`), `DEVELOPMENT.md`, `PLAN.md`, `REGISTRY` LV-02, `AI_ENVIRONMENT_AUDIT.md`. OD-003's "keep `flux-dev` only for automation/MCP" recommendation. `.claude/rules/rust-security-modules.md` ("automation/MCP stay `cfg(feature = "dev")`"). `.claude/rules/ui-source.md` ("DEV is only for compile-time automation/MCP", `npm run build:dev`) | RESOLVED 2026-12-25 by [OD-021](OD-021-one-browser-agent-control.md) (APPROVED, owner chat): one program `flux.exe`, agent control is a runtime switch under Developer Mode, MCP is `flux.exe --mcp`. Fixed in `MCP.md`, `IPC.md`, `DEVELOPMENT.md`, `PLAN.md`, `UI_DESIGN.md`, `REGISTRY` (text only, no status changed), and a status note on `AI_ENVIRONMENT_AUDIT.md`. The `.claude/` rules, skills and agents were updated on 2026-12-25. OD-003 row unchanged (owner record) |
| MCP tool count. Code: 73 (`crates/flux-mcp/src/lib.rs:1123` asserts 73; `core_tools` 58 + `browser_tools` 15). MCP-2 target is 66; OD-010 PROPOSED says 51 | OPEN. `MCP.md` states 73, the count the build reports. The MCP-2 target of 66 and OD-010 need the owner. Code is the fact |
| `docs/UI_DESIGN.md` described Chrome-like tabs (rounded tops, concave feet) while `ui/src/lib/TabStrip.svelte` has floating pills (radius 8, `--surface`/`--surface-3` active) | RESOLVED 2026-12-25 (doc-engineer): the Tab strip section follows `TabStrip.svelte` and the 2026-12-25 tab design request. Round 5 tab bullet points to it |
| `docs/IPC.md` Settings listed `dev_features` and `automation` (retired by the one-build change); `State` had no `agent` | RESOLVED 2026-12-25 (doc-engineer): IPC.md now lists `developer_mode`, `developer` (with `agent_control`) and `State.agent`, matching `ui/src/lib/types.ts` and `apps/desktop/src/model.rs` |
