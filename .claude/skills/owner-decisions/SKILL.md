---
name: owner-decisions
description: Write and track Flux owner decision records and architecture decision records in docs/decisions/. Use when a change needs owner approval (engine, UI framework, big dependency, breaking API, removing a feature, security boundary, licence, product direction, paid/external service, public release) or when reviewers disagree.
---

# Owner decisions and ADRs

**Purpose.** The owner decides direction; agents bring evidence. AI recommendations are never approvals.

**When to use.** Anything on the CLAUDE.md owner-decision list; unresolved reviewer conflicts after 3 cycles;
doc conflicts that need a ruling.

**File.** `docs/decisions/OD-NNN-short-slug.md` (owner decision) or `ADR-NNN-...` (technical record of an
approved choice). Add one line to `docs/decisions/README.md` index.

**Template.**
```
# OD-NNN Title
Status: PROPOSED | APPROVED | REJECTED | SUPERSEDED by OD-xxx   (only the owner sets APPROVED/REJECTED)
Date: YYYY-MM-DD · Raised by: <agent/session> · Blocks: <task IDs>
## Problem
## Current approach (with file refs)
## Options (each: summary, pros, cons, feasibility, security, performance, migration cost)
## Recommendation and why
## Evidence (measurements, docs, links; say what is unverified)
## Owner decision (left blank until the owner writes it)
```

**Rules.** One decision per file. Minor, reversible choices inside an approved task do not need a record; note
them in the task's review findings. Record assumptions you made while waiting.

**Related.** `task-planning` · `roundtable-review` · docs/decisions/README.md
