# Flux

Fast, minimal Windows browser. One product, two modes: the **public browser** (default) and **Developer Mode**
(a Settings switch, off by default, a strict superset of public). Repository guide: [AGENTS.md](AGENTS.md).
Product decisions: [project-discovery.md](project-discovery.md). Doc map: [docs/README.md](docs/README.md).
Tasks: [docs/tasks/REGISTRY.md](docs/tasks/REGISTRY.md) · Features: [docs/audit/FEATURE_INVENTORY.md](docs/audit/FEATURE_INVENTORY.md)
· Decisions: [docs/decisions/README.md](docs/decisions/README.md) · Agents: [docs/development/AGENT_ROSTER.md](docs/development/AGENT_ROSTER.md).

## Product rules (confirmed, do not change without the product owner)

- Public: normal tabs, extensions (Chrome Web Store, .crx/.zip), private windows, F11 fullscreen, standard
  shortcuts. No tab-isolated sessions. Speed and smoothness come first.
- Developer Mode adds: responsive/device mode, emulation, native DevTools (WebView2's own Elements, Network and
  Console; no Flux copies), developer dock (request rules, conditions, cookies), isolated tab accounts, per-tab UA/proxy, load unpacked extensions.
  It never removes or changes a public feature.
- Agent control (local automation API) and the MCP server live in the one binary `flux.exe` (`flux.exe --mcp`).
  Both are off by default and exist only under Developer Mode (OD-021). Never start the listener while its switch is off.

## Stack (verified)

Rust 1.99 (MSVC) · Wry 0.57.1 / Tao 0.37.2 · WebView2 (Windows 10/11 x64) · Svelte 5 + TypeScript + Vite in `ui/`
· SQLite (rusqlite, WAL) · PowerShell 5.1 scripts in `scripts/` · Inno Setup 6 (`installer/flux.iss`).
Each session is a named WebView2 profile in one shared environment.

## Architecture rules

- **Rust owns state.** `browser.rs` holds pure state logic (no WebView types); `app.rs` runs commands, reconciles
  views, persists, and pushes state; `webviews.rs` and `platform.rs` own WebView2. The UI renders state and
  sends commands; it never owns browser state.
- **IPC contract is binding:** [docs/IPC.md](docs/IPC.md). Change the doc first, keep `ui/src/lib/types.ts` and
  `apps/desktop/src/ipc.rs` in step, keep `deny_unknown_fields`.
- **Only the chrome WebView (`flux://ui/`) gets IPC.** Page WebViews never get a native bridge or an
  injected script that talks to Rust. Never weaken this to make automation easier.
- **Session isolation is the core invariant.** No cookie, storage, cache, or proxy-credential leak between
  sessions. Any change to session, profile, or partition code needs a test.
- **One browser:** there is no separate dev build. Every Developer Mode feature, agent control included, is gated
  at runtime by `Settings::effective()` (`apps/desktop/src/model.rs`), which returns everything off while
  Developer Mode is off. No Cargo feature `dev`; the UI has one build.
- Extensions: verify CRX3 signatures, reject themes (they crash WebView2's browser process), sync per profile.

## Development rules

Smallest working diff · reuse existing patterns · no new dependency without a reason · no speculative
abstractions or refactors · no duplicate implementations · keep backward compatibility of settings files
(`#[serde(default)]`) · never bypass Rust-side validation.

## Security rules

- Validate every IPC message (origin and shape); drop and log failures without logging secrets.
- No secrets in code, SQLite, or logs (cookies, passwords, tokens, auth headers, private-window content).
- `.env` is never committed or edited by agents. Release signing material never enters the repo.
- `unsafe` only with a comment explaining why it is sound, and a security review.
- Do not disable a security feature for convenience. New dependencies get a security review.

## UI ownership

**The main Opus session is the only author of UI source** (`ui/src/**`, `ui/index.html`). Subagents may read
UI code, report bugs, propose diffs in text, and run UI builds and screenshots, but must not edit those files.
Opus keeps visual consistency with [docs/UI_DESIGN.md](docs/UI_DESIGN.md) and the tokens in `ui/src/app.css`.

## Agents and delegation

The main session (Opus) plans, owns UI, reviews every delegated diff, and integrates. It delegates when it
saves real work; trivial tasks stay in the main session. One agent per task; independent tasks run in parallel.

| Agent | Model / effort | Use for | Edits |
|---|---|---|---|
| `scout` | haiku / low | find files, trace usage, summarise | none |
| `quick-fix` | haiku / medium | small isolated Rust, docs, test fixes | Rust, docs, tests |
| `test-runner` | sonnet / high | run tests, diagnose failures, verify acceptance | tests only |
| `rust-engineer` | sonnet / low | Rust features, WebView2, IPC, SQLite, performance | Rust, tests |
| `security-reviewer` | sonnet / medium (opus per call for security-boundary changes) | IPC, isolation, extension, dependency review | none |
| `code-reviewer` | sonnet / medium | independent diff review: correctness, regressions, perf | none |
| `ui-reviewer` | sonnet / medium | UI/UX and accessibility review, proposes diffs in text | none |
| `architect` | opus / low | architecture rulings, reviewer tie-breaks, high-risk final review | none |
| `researcher` | sonnet / low | sourced platform/API research | docs/research |
| `doc-engineer` | haiku / medium | docs, registry, roadmap, changelog | docs |

Every brief states: goal, files, constraints, done criteria. Every report returns: changed files, real test
output, risks, what is unverified. Agent definitions: `.claude/agents/`. Skills: `.claude/skills/` (loaded on
demand). Path rules: `.claude/rules/`. Role mapping and routing: docs/development/AGENT_ROSTER.md.

- **Routing:** lowest sufficient model and effort. Opus never for routine implementation.
- **Concurrency:** at most 10 subagents at once (`CLAUDE_CODE_MAX_CONCURRENT_SUBAGENTS`); usually 1-4.
  Parallel implementers need disjoint files. Give each agent an explicit file list and a "may edit ONLY" line,
  and run them in the main tree. Do not use `isolation: "worktree"`: the harness refuses worktrees under
  `.claude/worktrees` ("resolves to ... a checkout discovered above it"). If files must overlap, create a
  worktree outside the repo (`git worktree add <Temp>\flux-wt\<task> HEAD`), and give its path to the agent.
  Worktrees from HEAD do not carry uncommitted work.
- **Tokens:** give agents file paths and audit summaries, not the repo; reuse docs/audit and docs/research;
  structured short reports; targeted tests before full suites.
- **Workflow:** every change starts from a task in docs/tasks/REGISTRY.md (skill `task-planning`); no task
  starts while a dependency is open; implementers never approve their own work (`code-reviewer`, or
  `roundtable-review` for significant changes; max 3 review cycles, then escalate).

## Continuous work loop (standing instruction from the owner)

- Do not stop at the end of a task. Keep working through `docs/tasks/REGISTRY.md` in order of dependency and
  priority until no unblocked `PLANNED` task remains or every remaining one needs an owner decision.
- Every ~10 minutes (self-paced wakeup, `ScheduleWakeup` with the autonomous-loop sentinel), check: live app log
  (`%LOCALAPPDATA%\FluxBrowser\logs\flux.log`), `git status`, test and clippy state, and the registry. If there is a
  gap (a failing check, an unverified `IMPLEMENTED` row, an unblocked `PLANNED` task, a doc that disagrees with the
  code), start subagents for it: one agent per task, disjoint files, routed to the cheapest sufficient model.
- Subagent results are reviewed by the main session (or `code-reviewer`) before they count as done. Nothing is
  marked `LIVE_VERIFIED` without a run.
- Stop the loop and report to the owner only when: an owner decision is needed (the boundaries below), a security
  boundary is touched, a required external tool is unavailable (for example the dev MCP needs `/mcp` reconnect),
  or the same failure repeats after 3 review cycles.
- Never commit, push, or delete without the owner asking. Never edit `.env*`. Never publish outside the repo.

## Owner decision boundaries

Needs an owner-approved record in docs/decisions/ (skill `owner-decisions`) before work starts: engine or UI
framework change, significant new dependency, breaking IPC/automation API change, removing a working feature,
security-boundary change, licence, product direction, external services or paid infrastructure, public release.
Agents may make minor reversible choices inside an approved task and must note them. AI recommendations are
never approvals.

## Verification

Never claim something works without running it. Status vocabulary (use exactly):
`PLANNED` · `IN_PROGRESS` · `IMPLEMENTED` · `BUILD_VERIFIED` · `TEST_VERIFIED` · `LIVE_VERIFIED` · `BLOCKED`.

```
scripts\check.ps1            # fmt, clippy, tests, svelte-check, UI build
scripts\check.ps1 -E2E       # plus real-app e2e tests (desktop session + WebView2)
scripts\dev.ps1              # run the browser (debug build + UI watcher); app log: %LOCALAPPDATA%\FluxBrowser\logs\flux.log
```

Quick loop: `cargo test -p flux --bins` · `cargo clippy -p flux -- -D warnings` ·
`cd ui && npm run build` (writes `ui/dist`).
UI changes are not done until seen in the running app (screenshot or user confirmation).

## Documentation rules

Update docs in the same change when architecture, IPC, settings, features, security, or release steps change.
Authority: CLAUDE.md (AI rules) > AGENTS.md (repo guide, invariants) > project-discovery.md (product decisions)
> ARCHITECTURE.md > docs/IPC.md (binding contract) > docs/audit/FEATURE_INVENTORY.md (status) > others.
When two docs disagree, fix the lower one or record the conflict in docs/decisions/README.md.

## Definition of done

1. Implemented. 2. Relevant tests pass (real output quoted). 3. UI verified in the running app when UI changed.
4. Security implications reviewed. 5. Errors handled and logged without secrets. 6. Docs updated.
7. docs/audit/FEATURE_INVENTORY.md updated with the real status. 8. No known regression left unreported.

## Git safety

No commits, pushes, resets, or branch deletion without the user asking. Preserve untracked files. Keep diffs
focused. Never commit `.env*`, `target/`, `dist/`, `ui/dist/`, `node_modules/`, `*.db`, `*.log`, `automation.json`.
