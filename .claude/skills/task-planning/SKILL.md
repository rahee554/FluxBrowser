---
name: task-planning
description: Create, update, and sequence Flux tasks in the single task registry (docs/tasks/REGISTRY.md) - task fields, dependency checks, agent and model assignment, status changes with evidence. Use when starting any work, splitting work for agents, or marking a task done.
---

# Task planning and dependencies

**Purpose.** Every change starts from one registry entry; nothing starts while its dependencies are open.

**When to use.** Before implementation; when parallelising; when a task changes status.

**Source of truth.** `docs/tasks/REGISTRY.md` only. `docs/roadmap/ROADMAP.md` summarises it; never track
status anywhere else (not in chat, not in a second list).

**Task entry fields.** ID · title · objective · context (files, current behaviour) · acceptance criteria ·
depends on · agent · reviewer(s) · model/effort · expected files · security notes · perf notes · tests required ·
status · review findings · owner approval needed (yes/no + decision ID) · evidence (command output, log line,
screenshot path).

**Status vocabulary (tasks).** PLANNED → IN_PROGRESS → IMPLEMENTED → BUILD_VERIFIED → TEST_VERIFIED →
LIVE_VERIFIED, or BLOCKED. (Feature inventory uses its own words; mapping in docs/audit/FEATURE_INVENTORY.md.)
No evidence, no promotion. Unverifiable work stays IMPLEMENTED with "unverified: <why>".

**Steps.**
1. Check dependencies: every `depends on` ID must be TEST_VERIFIED or better (or LIVE_VERIFIED for UI).
2. Check owner gates: if the task touches anything in CLAUDE.md "Owner decision boundaries", its decision record
   must be APPROVED.
3. Pick the agent and the lowest sufficient model/effort (docs/development/AGENT_ROSTER.md).
4. Parallelise only tasks with disjoint `expected files`; otherwise sequence them or use a worktree.
5. On completion: run the task's tests, record evidence, run the review the task names, then update status.

**Constraints.** IDs are permanent; never reuse. Closed tasks keep their evidence.

**Related.** `roundtable-review` · `owner-decisions` · `testing-and-verification`
