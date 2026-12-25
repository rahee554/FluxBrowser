---
name: roundtable-review
description: Multi-agent critique of a significant Flux change or plan - pick the relevant reviewers, run them independently, consolidate verdicts, assign fixes, stop after a bounded number of cycles. Use before marking any security-sensitive, architectural, IPC, session, extension, or large UI change done.
---

# Roundtable review

**Purpose.** No implementer approves its own work. Independent reviewers, one consolidated decision.

**When to use.** Any task whose registry entry says "review: roundtable", or any change touching IPC, session/
profile code, extensions, automation/MCP, installer/updates, or more than ~200 changed lines. Small isolated
fixes need one reviewer (`code-reviewer`), not a roundtable.

**Panel (pick only what the change touches; 2-4 is normal, never more than the 10-agent ceiling).**
| Concern | Agent | Model override when critical |
|---|---|---|
| Correctness, regressions, maintainability, perf | `code-reviewer` | - |
| Architecture fit, unnecessary complexity | `architect` | - (already Opus) |
| Security, isolation, privacy | `security-reviewer` | `model: opus` for security-boundary changes |
| Tests and acceptance criteria | `test-runner` | - |
| UI/UX, accessibility | `ui-reviewer` | - |

**Workflow.**
1. Supervisor writes one brief: task ID, acceptance criteria, `git diff` scope (file list), what changed and why.
   Give every reviewer the same brief and the diff, not the implementer's opinion of it.
2. Launch reviewers in parallel (one message, several Agent calls). Read-only.
3. Each reviewer returns exactly: `DECISION:` one of APPROVED / APPROVED WITH MINOR ISSUES / CHANGES REQUIRED /
   REJECTED / ESCALATE TO OWNER; then findings `[severity] path:line - issue - fix`; then "not reviewed".
4. Supervisor consolidates: dedupe, mark conflicts between reviewers, decide (architect breaks technical ties;
   owner breaks product ties), and records the result in the task's "Review findings" field.
5. Fixes go back to the implementer as a new brief. Re-review only by the reviewers who asked for changes.
6. **Cycle limit: 3.** After the third CHANGES REQUIRED on the same issue, stop and escalate to the owner via
   `docs/decisions/` (see `owner-decisions` skill).

**Constraints.** Reviewers do not edit. A REJECTED or ESCALATE verdict blocks "done". Record verdicts; never
summarise a CHANGES REQUIRED as approved.

**Related.** `task-planning` · `owner-decisions` · docs/development/AGENT_ROSTER.md
