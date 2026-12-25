# Flux documentation map

One owner doc per topic. Update the owner; link from elsewhere. Authority order when docs disagree:
CLAUDE.md > AGENTS.md > project-discovery.md > ARCHITECTURE.md > docs/IPC.md > docs/audit/FEATURE_INVENTORY.md
> everything else. Conflicts are logged in [decisions/README.md](decisions/README.md).

Dated records (decisions, audits, reviews, research, test runs) may use the former name DotLane. The product is
Flux (Flux Browser). Their text is kept as written. Technical names did not change: `flux.exe`, `FLUX_*`,
`flux://ui/`, `flux.db`, `flux.log`.

| Topic | Owner doc |
|---|---|
| AI rules, product rules | [../CLAUDE.md](../CLAUDE.md) |
| Repo guide, invariants | [../AGENTS.md](../AGENTS.md) |
| Product decisions (history) | [../project-discovery.md](../project-discovery.md) |
| Public user README / Developer Mode README | [../README.md](../README.md) · [../README-dev.md](../README-dev.md) |
| Architecture | [../ARCHITECTURE.md](../ARCHITECTURE.md), review: [audit/ARCHITECTURE_REVIEW.md](audit/ARCHITECTURE_REVIEW.md) |
| IPC contract (binding) | [IPC.md](IPC.md) |
| **Feature status** | [audit/FEATURE_INVENTORY.md](audit/FEATURE_INVENTORY.md) |
| **Task status** | [tasks/REGISTRY.md](tasks/REGISTRY.md) (only place tasks are tracked) |
| Roadmap (summary of registry) | [roadmap/ROADMAP.md](roadmap/ROADMAP.md) |
| Owner decisions | [decisions/README.md](decisions/README.md) |
| Foundation report (2026-12-05) | [reviews/FOUNDATION_REPORT.md](reviews/FOUNDATION_REPORT.md) |
| Security audit + threat model | [audit/SECURITY_AUDIT.md](audit/SECURITY_AUDIT.md); policy [SECURITY.md](SECURITY.md); reporting [../SECURITY.md](../SECURITY.md) |
| Dependencies | [audit/DEPENDENCY_AUDIT.md](audit/DEPENDENCY_AUDIT.md) |
| Performance, tests, build audit | [audit/PERF_TEST_BUILD_AUDIT.md](audit/PERF_TEST_BUILD_AUDIT.md); design [PERFORMANCE.md](PERFORMANCE.md), [MEMORY.md](MEMORY.md) |
| Engine, extensions, automation research | [research/ENGINE_EXTENSIONS_AUTOMATION.md](research/ENGINE_EXTENSIONS_AUTOMATION.md) |
| Previous audit snapshot (defects D-xx, gaps G-xx) | [audit/2026-11-30-backlog-audit.md](audit/2026-11-30-backlog-audit.md) |
| Agents, models, hooks, workflow | [development/AGENT_ROSTER.md](development/AGENT_ROSTER.md); project manifest [../environment.json](../environment.json) |
| Dev setup and checks | [DEVELOPMENT.md](DEVELOPMENT.md) |
| Editions / Developer Mode | [EDITIONS.md](EDITIONS.md) (rewritten to the one-browser model; OD-003) |
| Extensions · Network · MCP · Privacy | [EXTENSIONS.md](EXTENSIONS.md) · [NETWORK.md](NETWORK.md) · [MCP.md](MCP.md) · [PRIVACY.md](PRIVACY.md) |
| Sessions · Session IO · Tabs | [SESSION_MANAGEMENT.md](SESSION_MANAGEMENT.md) · [SESSION_IO.md](SESSION_IO.md) · [TAB_MANAGEMENT.md](TAB_MANAGEMENT.md) |
| UI design | [UI_DESIGN.md](UI_DESIGN.md) |
| Release | [RELEASE.md](RELEASE.md) |
| Product spec (older) | [SPEC.md](SPEC.md), [../PLAN.md](../PLAN.md), [IMPROVEMENT_PLAN.md](IMPROVEMENT_PLAN.md), [ROADMAP.md](ROADMAP.md) (superseded by roadmap/ROADMAP.md) |
| Previous AI environment audit | [AI_ENVIRONMENT_AUDIT.md](AI_ENVIRONMENT_AUDIT.md) |
