---
name: repo-audit
description: Audit part or all of the Flux repo (features, architecture, security, dependencies, tests, docs) without redoing past audits. Use when asked to audit, inventory features, or re-check a status claim.
---

# Repository audit

**Purpose.** Accurate, evidence-backed status; no rework of audits that already exist.

**When to use.** Before planning a milestone; when a doc and the code disagree; when a status claim is doubted.

**Start from existing audits (read, then update only the deltas).**
- `docs/audit/FEATURE_INVENTORY.md` - features and status
- `docs/audit/SECURITY_AUDIT.md`, `ARCHITECTURE_REVIEW.md`, `DEPENDENCY_AUDIT.md`, `PERF_TEST_BUILD_AUDIT.md`
- `docs/audit/2026-11-30-backlog-audit.md` - defects D-xx and gaps G-xx
- `docs/research/` - engine, extension, automation facts

**Method.**
1. Scope narrowly (one area). Use `scout` (haiku) for location, a sonnet agent for judgement.
2. Every claim cites `path:line` or command output. Code existing = BUILT, never VERIFIED.
3. Absence claims need the grep that proved it.
4. Do not mark a feature missing because docs are silent; do not mark it verified because docs say so.
5. Date the update; keep finding IDs stable (SEC-nn, D-nn, G-nn, ARC-nn).

**Output.** Edit the relevant audit file in place and add new tasks to `docs/tasks/REGISTRY.md`.

**Related.** `task-planning` · `dependency-audit` · `testing-and-verification`
