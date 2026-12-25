# Agent roster, model routing, and workflow

Date: 2026-12-05. Config facts verified against Claude Code docs (sub-agents, model-config, hooks, skills,
memory, settings) on this date.

## Verified platform facts

| Fact | Effect here |
|---|---|
| Agent frontmatter supports `model` (haiku/sonnet/opus/full id/inherit) and `effort` (low, medium, high, xhigh, max) | Set per agent below |
| Model precedence: per-call `model` param > agent `model:` > `CLAUDE_CODE_SUBAGENT_MODEL` > parent model | Gap G-2 closed: haiku agents really run on Haiku; env var only covers agents with no `model:` |
| `CLAUDE_CODE_MAX_CONCURRENT_SUBAGENTS` env var (no settings key) | Set to `10` in `.claude/settings.json` `env` |
| `.claude/rules/*.md` with `paths:` frontmatter load when matching files are touched | 3 path rules added |
| Skills load body on demand; only name + description are always in context | Domain detail lives in skills, not CLAUDE.md |
| `environment.json` is not read by Claude Code | Kept as a project manifest only |

## Roster (10 agents) and the requested roles they cover

The brief asked for ~45 specialists. Most overlap; separate agent files would cost context and add no
capability. Each requested role maps to one agent; the brief for a task names the role.

| Agent | Model / effort | Edits | Covers requested roles |
|---|---|---|---|
| main session | Opus | all, sole UI author | Chief Project Supervisor, UI/UX Director, Native Desktop UI Engineer, Task Dependency Manager, Git and Contribution Manager |
| `architect` | opus / low | none | Principal Software Architect, Architecture Critic, Technical Decision Moderator, Browser Architecture Engineer (design side), Cross-Platform Compatibility (design) |
| `security-reviewer` | sonnet / medium (call with `model: opus` for security-boundary changes) | none | Security Review Director, Security Auditor, Privacy and Tracker Protection (review) |
| `rust-engineer` | sonnet / low (raise to medium for concurrency, session, extension work) | Rust, tests | Rust Systems, Native WebView, Browser Session and Profile, Chrome Extension Compatibility, Memory Optimization, Concurrency and Async, Network and Traffic Inspection, Browser Automation, MCP Server, AI Integration, Developer Tools, Database and Storage, Auto-Update and Release, Build and Toolchain, Privacy implementation |
| `code-reviewer` | sonnet / medium | none | Code Reviewer, Performance Auditor, Regression review, Dependency Auditor (with `dependency-audit` skill) |
| `test-runner` | sonnet / high | tests only | Testing Engineer, Regression Testing Engineer, Browser Compatibility Tester |
| `ui-reviewer` | sonnet / medium | none | UI/UX Reviewer, Accessibility Reviewer |
| `researcher` | sonnet / low | docs/research only | Technical Research Agent |
| `doc-engineer` | haiku / medium | docs only | Documentation Engineer, registry/roadmap upkeep |
| `quick-fix` | haiku / medium | small Rust, docs, tests | routine focused implementation |
| `scout` | haiku / low | none | inspections, file location, usage tracing |

Requested-but-unsupported configurations: Opus at "Medium" is available via per-call override only when the
supervisor judges it necessary; Haiku "max" is valid but not assigned (no routine task needs it). Note: new agent files may need a moment (or a new session) before they appear as agent types. Scope limits are enforced by `protect-sensitive-files.ps1` per `agent_type` (researcher, doc-engineer, quick-fix deny; test-runner warns); read-only reviewers have Bash, so read-only there is prompt-enforced. `agent_type` reaching hooks was confirmed live 2026-12-05.

## Routing rules

1. Lowest sufficient model and effort. Haiku: find, read, small edits, docs. Sonnet: engineering and review.
   Opus: supervision, UI, architecture rulings, critical security review only - never routine implementation.
2. Trivial work (a few tool calls) stays in the main session; delegate only when it saves real work.
3. Ceiling 10 concurrent agents; typical is 1-4. Parallel implementers need disjoint files or `isolation: worktree`.
4. Brief = goal, files, constraints, done criteria. Report = changed files, real output, risks, unverified items.
5. Give agents file paths and audit summaries (docs/audit/), not the whole repo.

## Lifecycle (every task)

Registry entry (`task-planning`) → review existing code (`scout`) → research if needed (`researcher`) →
owner decision if gated (`owner-decisions`) → implement smallest diff → fmt/clippy/targeted tests →
independent review (`code-reviewer`; `roundtable-review` for significant changes) → fix → re-test → docs →
evidence in registry → status promoted. Review cycles cap at 3, then escalate to the owner.

## Hooks (in `.claude/settings.json`)

| Event | Script | Does |
|---|---|---|
| PreToolUse Edit/Write | `protect-sensitive-files.ps1` | Deny secrets/signing files; deny subagent UI edits; remind on IPC/security/installer files |
| PostToolUse Edit/Write | `post-edit-check.ps1` | Log changed file; suggest the scoped check (Rust / UI / IPC) - no builds |
| Stop | `session-summary.ps1` | Summarise changed files; require verified-vs-unverified statement |

Deliberately not hooked: full builds/tests after each edit (too slow; scope-based checks instead), auto-format
on save (would touch owner's uncommitted files). Candidates for later, need owner OK: a pre-commit git hook
running `cargo fmt --check` + secret grep; CI `cargo deny`.
