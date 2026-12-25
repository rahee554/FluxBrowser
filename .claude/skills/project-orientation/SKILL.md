---
name: project-orientation
description: Start-of-task orientation for Flux - which docs are authoritative, where code lives, edition and Developer Mode rules, and how to report status. Use at the start of any non-trivial Flux task or when unsure where something lives.
---

# Project orientation

**Purpose.** Get correct context fast and avoid acting on stale docs.

**When to use.** First step of any feature, bug, or doc task; when a doc and the code disagree.

**Required context.** CLAUDE.md (rules), AGENTS.md (repo map, invariants), project-discovery.md (product
decisions), docs/audit/FEATURE_INVENTORY.md (status), docs/AI_ENVIRONMENT_AUDIT.md (known conflicts).

**Workflow.**
1. Read the task; name the components it touches (Rust module, UI component, IPC, installer, docs).
2. Check AGENTS.md "Repo map" and "Editions and Developer Mode" for where it lives and which switch gates it.
3. Read the actual source; treat docs as claims until the code confirms them.
4. Decide: does it change the IPC contract, session/profile code, extensions, automation, or UI? Each has its
   own skill and rules.
5. Plan the smallest diff; pick the agent per CLAUDE.md "Agents and delegation" (UI stays with Opus).

**Constraints.** Product rules in CLAUDE.md are fixed. Agent control, MCP and tab-isolated sessions
exist only under Developer Mode, which is off by default. Never weaken page-WebView isolation.

**Verification.** Report status with the CLAUDE.md vocabulary; separate verified from unverified.

**Related.** CLAUDE.md · AGENTS.md · docs/README.md · docs/EDITIONS.md · docs/IMPROVEMENT_PLAN.md
