---
name: testing-and-verification
description: How to verify Flux work - unit, e2e, UI build, live app runs and screenshot checks, and how to record results with the status vocabulary. Use before reporting any task done, and when choosing which tests to run.
---

# Testing and verification

**Purpose.** Honest status: nothing is called working without evidence.

**When to use.** End of every task; when a test fails; when UI changed.

**Required context.** CLAUDE.md Verification; `scripts/check.ps1`; tests in `apps/desktop/tests` (all
`#[ignore]`, most need a desktop session).

**Levels.**
| Level | Command | Status reached |
|---|---|---|
| Build | `cargo build -p flux`, `cd ui && npm run build` | BUILD_VERIFIED |
| Unit/lint | `cargo test -p flux --bins`, clippy, `npm run check` | TEST_VERIFIED |
| Full | `scripts\check.ps1` | TEST_VERIFIED |
| E2E | `cargo test -p flux --test <name> -- --ignored` | TEST_VERIFIED |
| Live | `scripts\dev.ps1`, use the feature, read `flux.log` | LIVE_VERIFIED |

**Screenshot verification (UI).**
1. Build UI, run `scripts\dev.ps1`.
2. Capture the window (MCP `screenshot`/`snapshot` with agent control on, else a user screenshot or Windows
   capture). Check light and dark themes, 100% and 150% scaling, a narrow (~900 px) and wide window, and the
   responsive/device mode when Developer Mode is on.
3. Save failures as `screenshots/<date>-<feature>-<state>.png` in the scratchpad, not the repo.
4. Compare with docs/UI_DESIGN.md; note layout shifts, flicker, contrast.

**Constraints.** Test-runner never edits production code to pass a test. Report the real output; if a command
was not run, say so.

**Verification record.** For each command: what ran, date, pass/fail, failure text, environment.

**Related.** AGENTS.md "Verify before reporting done" · docs/DEVELOPMENT.md · tests/fixtures/isolation/README.md
