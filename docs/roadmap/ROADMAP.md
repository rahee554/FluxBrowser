# Flux roadmap (summary of docs/tasks/REGISTRY.md)

Generated from the registry 2026-12-05. Do not add tasks here; add them to the registry.
Supersedes docs/ROADMAP.md and the phase list in PLAN.md for planning purposes.

```
M0 Foundation ──► M1 Stabilise ──► M2 One browser + runtime Developer Mode ──► M3 Core browser gaps ──► M4 Extensions, release, automation, AI
                     │                 ▲ needs OD-001, OD-003                  ▲ needs OD-006           ▲ needs OD-004, OD-005, OD-014
                     └─ perf baseline (PERF-1) informs every later milestone
```

| Milestone | Goal | Exit criteria | Owner gates |
|---|---|---|---|
| M0 Foundation | Agent environment, audits, roadmap | Foundation report accepted | - |
| **M1 Stabilise** (next) | Fix known reliability defects, close Medium security findings, measure | D-02/D-03 fixed and live-verified; D-01 diagnosed (fix after OD-007); public default fixed (P2-4a, needs OD-001 confirmation); P2-3 regression guard in check.ps1; SEC-01, SEC-03 fixed; baseline numbers for the full process tree vs Edge/Chrome/Brave | OD-007 |
| M2 One browser | Developer Mode as a runtime switch in the public binary; public defaults clean | `effective()` enforced with tests; no automation/MCP in `flux.exe`; no account UI in public | OD-001, OD-003, OD-008, OD-012 |
| M3 Core gaps | Expected browser basics | Fullscreen, zoom/print, find, history, bookmarks, downloads panel, private window, permissions | OD-006 |
| M4 Platform | Extensions compat, signed updates, MCP contract v1, AI design | Extension compat table; signed installer + updater; SEC-02 closed | OD-004, OD-005, OD-010, OD-013, OD-014 |

Performance targets (PROPOSED, to be set with PERF-1 numbers): docs/audit/PERF_TEST_BUILD_AUDIT.md.
