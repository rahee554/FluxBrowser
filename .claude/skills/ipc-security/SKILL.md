---
name: ipc-security
description: Flux IPC contract and trust boundaries - origin checks, command validation, session isolation, automation gating, logging redaction, security review checklist. Use when changing IPC, sessions/profiles, automation, extensions install, or anything security-sensitive, and for security audits.
---

# IPC and security

**Purpose.** Keep the trust boundaries intact while features change.

**When to use.** Any change to `ipc.rs`, `types.ts`, `docs/IPC.md`, `webviews.rs` origin checks, session or
profile code, `automation.rs`, `crates/flux-mcp`, extension install/verify, logging of request data; and
for audits.

**Required context.** docs/IPC.md (binding), docs/SECURITY.md, AGENTS.md invariants.

**Workflow (new or changed command).** docs/IPC.md first → `ipc.rs` variant (+ `parses_valid` and `rejects_bad`
cases) → `types.ts` (Opus) → handler in `app.rs` → state in `browser.rs` → isolation test if sessions are touched.

**Audit checklist.**
1. Only `flux://ui/` gets IPC; origin check and `deny_unknown_fields` intact.
2. No cookie/storage/cache/proxy-credential leak between sessions; private windows leave no data.
3. Automation/MCP: off unless `Settings::effective().agent_control`, 127.0.0.1, token, audit log, token never logged.
4. Extensions: CRX3 signature + id match, zip-slip-safe unpack, themes rejected, permissions shown first.
5. Logs/toasts: no cookies, tokens, auth headers, request bodies, private-window URLs. Known gaps:
   `webviews.rs:185` (rejected origin URI), `app.rs:535-542` (rejected body prefix).
6. Developer Mode gating enforced in Rust (`Settings::effective()`).
7. `unsafe` soundness; new dependencies justified.

**Constraints.** Never weaken a boundary to make AI automation easier.

**Verification.** Unit tests for parse/reject; e2e isolation test for session changes; security-reviewer
agent pass before reporting done.

**Related.** docs/IPC.md · docs/SECURITY.md · docs/PRIVACY.md · docs/MCP.md · docs/SESSION_IO.md
