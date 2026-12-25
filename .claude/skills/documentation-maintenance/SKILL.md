---
name: documentation-maintenance
description: Keeping Flux docs accurate - authority order, which doc to update for which change, feature checklist statuses, conflict resolution. Use when a change affects architecture, IPC, settings, features, security or release steps, or when docs disagree.
---

# Documentation maintenance

**Purpose.** One source of truth per topic; docs that match the code.

**When to use.** Same change as any architecture, IPC, settings, feature, security or release change; when
two docs disagree.

**Authority order.** CLAUDE.md > AGENTS.md > project-discovery.md > ARCHITECTURE.md > docs/IPC.md >
docs/audit/FEATURE_INVENTORY.md > specialised docs. Fix the lower doc, or record the conflict in docs/decisions/README.md.

**What to update.**
| Change | Docs |
|---|---|
| IPC command/state | docs/IPC.md (first), AGENTS.md if workflow changes |
| Setting | docs/SETTINGS.md (planned), docs/DEVELOPER_MODE.md (planned) if developer-gated |
| Feature status | docs/audit/FEATURE_INVENTORY.md (status vocabulary), CHANGELOG.md |
| Edition split | docs/EDITIONS.md, AGENTS.md editions table |
| Logging/diagnostics | docs/LOGGING.md (planned), docs/DIAGNOSTICS.md (planned) |
| Release/installer | docs/RELEASE.md, docs/INSTALLER.md (planned) |
| Product decision | project-discovery.md, docs/decisions/README.md |

**Constraints.** Do not duplicate content across docs; link instead. Do not mark a feature done in a doc
without evidence. No machine-specific absolute paths, no personal data.

**Verification.** Links resolve; numbers (e.g. MCP tool count) match the code; docs/README.md lists new docs.

**Related.** docs/README.md · docs/decisions/README.md · docs/audit/FEATURE_INVENTORY.md
