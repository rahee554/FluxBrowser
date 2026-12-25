# Foundation report - 2026-12-05

Owner handover for the foundation phase (master brief §30, phases 0-6). No browser features were implemented.
Everything below links to evidence; nothing is claimed without it.

## 1. Project health in one paragraph

Flux is a working early browser with a sound core. Rust owns state, only the chrome WebView talks to Rust,
and session isolation holds in a live test. Shields block real ads, and logging, startup marks and shutdown are
clean. Unit tests pass (67 public, 90 dev). The gaps are product shape and basics. The single-browser
Developer Mode the owner wants **does not exist yet**: the public build has no Developer section, and every
developer feature is compiled only into the dev build. Public still shows account UI, and common browser
basics (bookmarks, history, fullscreen, private window, zoom, print) are missing. No Critical or High security
finding was found.

## 2. Verification run (real output)

| Check | Result |
|---|---|
| `cargo test -p flux --bins` | PASS 67/67 |
| `cargo test -p flux --features dev --bins` | PASS 90/90 (flux and flux-dev) |
| `cargo test -p flux-mcp` | PASS 2/2 (stdio e2e not run) |
| `npm run check` / `npm run build` | PASS, 0 errors / built |
| `cargo clippy -p flux -- -D warnings` | PASS |
| `scripts\check.ps1` | **FAIL**: `cargo fmt --check` drift and clippy `items_after_test_module` (`main.rs:213`), both in uncommitted owner edits (task FMT-1) |
| Workspace tests | BLOCKED by a file lock from a running `flux-mcp.exe`; not re-run |
| e2e (`--ignored`) | not run |
| Live, both builds | [audit/LIVE_VERIFICATION_2026-12-05.md](../audit/LIVE_VERIFICATION_2026-12-05.md) |

## 3. Functionality

**Live-verified:** navigation; tabs (new, switch); Settings; main menu; session isolation of cookies and
localStorage (dev); Shields ad and tracker blocking on cnn.com; network and console capture, screenshots and
automation bound to 127.0.0.1 (dev); startup (~1.3 s debug cold start) and clean shutdown.
**Built, not verified live:** extension install (Web Store/CRX), downloads (no panel), tab sleeping (D-01
blank tab on return is suspected), task manager, session export/import.
**Missing:** Developer Mode switch, bookmarks, history, F11 fullscreen, private window, zoom, print, a real
find in page (stub), site permissions, certificate info, password manager, multi-window, split view,
new-tab page (LV-03), signed installer, auto-update.
Full matrix (96 rows): [audit/FEATURE_INVENTORY.md](../audit/FEATURE_INVENTORY.md).

## 4. Findings that matter most

| ID | Sev | Finding |
|---|---|---|
| LV-01 | High | Building with `--features dev` turns `target/debug/flux.exe` into a dev build (same `main.rs`); this could ship dev features under the public name |
| D-07 / OD-003 | High (product) | `Settings::effective()` has no callers; 126 `cfg(feature="dev")` lines; no Developer Mode in public |
| SEC-01 | Medium | Public build disables SmartScreen; downloads save without warning; Mark-of-the-Web unverified |
| SEC-02 | Medium (dev) | MCP exposes eval/cookie/session export to agents; page text not marked untrusted; no consent gate |
| LV-04 | Medium | Memory chip shows 64 MB (main process) while the real tree is 1,071 MB private / 1,424 MB working set |
| D-06/D-10 | Medium | Public shows account UI and defaults to isolated sessions, against the product rule |
| LV-02 | Medium | `flux-mcp` looks for `automation.json` in the wrong folder for dev builds (`launch_browser` fails) |
| D-02 | Medium | Chrome "ready" handshake can be lost (1 in 15 launches in the old log) |
| ARCH-01/02 | Medium | `App` god object; every flush rewrites all five tables (cost unmeasured) |
| SEC-08 | Low | 53 `unsafe` sites without SAFETY comments |

Security detail: [audit/SECURITY_AUDIT.md](../audit/SECURITY_AUDIT.md) (16 findings: 0 Critical, 0 High,
2 Medium, 8 Low, 6 Info, plus the threat model). Architecture: [audit/ARCHITECTURE_REVIEW.md](../audit/ARCHITECTURE_REVIEW.md).

## 5. Agent environment

- **Agents (10):** scout, quick-fix, doc-engineer (Haiku); rust-engineer, test-runner, code-reviewer,
  ui-reviewer, security-reviewer, researcher (Sonnet); architect (Opus). The ~45 roles in the brief map onto
  these agents ([development/AGENT_ROSTER.md](../development/AGENT_ROSTER.md)).
- **Skills (20):** 11 existing plus roundtable-review, task-planning, owner-decisions, repo-audit,
  session-isolation, automation-and-mcp, network-and-privacy, dependency-audit and git-workflow.
- **Rules (3):** path-scoped rules for security modules, UI source and docs.
- **Hooks:** the existing three, plus per-agent write scopes, tested with sample inputs. That `agent_type`
  reaches hooks was confirmed live.
- **Concurrency:** ceiling of 10 via `CLAUDE_CODE_MAX_CONCURRENT_SUBAGENTS`.
- **Config facts:** verified against Claude Code docs. `environment.json` is a project manifest only, not a
  Claude Code file.
- **Roundtable (phase 5):** architect APPROVED WITH MINOR ISSUES (13 findings, all applied); config review
  APPROVED WITH MINOR ISSUES (findings applied: dangling links, hook scopes, gitignore).
- **Known limit:** read-only reviewers have Bash, so their read-only scope is enforced by the prompt only.

## 6. Strategy (summaries; details in the docs)

- **Engine:** keep WebView2. CEF or another engine would cost months plus Chromium patch ownership. Windows
  only for v1 (OD-002). Keep `browser.rs` and `model.rs` WebView-free.
- **Extensions:** WebView2 loads unpacked extensions only and publishes no API list. Measure compatibility
  per extension (EXT-1) and promise a tested list, not "all Chrome extensions". Get a legal read on Web Store
  CRX downloads (OD-005). See [research/ENGINE_EXTENSIONS_AUTOMATION.md](../research/ENGINE_EXTENSIONS_AUTOMATION.md).
- **Automation and AI:** CDP via WebView2 covers Network, Input, DOM, Accessibility and Screenshot. MCP stays
  stdio and local, page content is labelled untrusted, and sensitive tools require consent (SEC-02, MCP-1).
  AI features wait for a design doc (OD-014).
- **Performance:** measure the full process tree with private bytes, for both builds, against Edge, Chrome
  and Brave on the same machine (PERF-1) before setting targets.

## 7. Decisions for the owner

Open records are listed in [decisions/README.md](../decisions/README.md). The ones that block the next work:

1. **OD-001:** confirm option A (public has no isolated tab accounts; they live in Developer Mode). This
   unblocks fixing the public defaults (P2-4a).
2. **OD-003 defaults:** which Developer Mode sub-settings start on. Shape is decided: one browser with a
   Settings switch.
3. **OD-007:** idle tab behaviour (blocks the D-01 fix).
4. **FMT-1:** may agents run `cargo fmt` and move one test module in your uncommitted files to turn the
   gate green?
5. Later: OD-004 (signing and updates), OD-005 (Web Store legal), OD-013 (cargo-deny in CI; cargo-deny and
   cargo-audit are already installed locally).

## 8. Recommended first implementation milestone

**M1 Stabilise (short), then straight into M2 "one browser".**
M1 covers FMT-1, LV-01 (build separation, a safety issue), P2-3 (guard: no automation in `flux.exe`),
LV-02, D-02, D-03, SEC-01, SEC-03, P2-4a (once OD-001 is confirmed), LV-04 and PERF-1.
M2 then delivers the owner's model: P2-1 (classify the 126 gates), P1-2b (enforce `effective()` with
tests), the Settings → Developer Mode switch (P1-3/P1-4), and moving the runtime-group features (P2-2).
Sequence and dependencies: [tasks/REGISTRY.md](../tasks/REGISTRY.md) · [roadmap/ROADMAP.md](../roadmap/ROADMAP.md).

Foundation phase stops here. No feature implementation starts without the owner's go-ahead.
