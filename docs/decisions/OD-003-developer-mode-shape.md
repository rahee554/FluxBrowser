# OD-003 Developer Mode defaults and the dev binary

> Note (2026-12-25): the automation part of this record is superseded by [OD-021](OD-021-one-browser-agent-control.md). There is no separate dev binary; agent control and MCP are switches under Developer Mode in `flux.exe`.

Status: PARTLY APPROVED (binary shape by owner; defaults PROPOSED) · Date: 2026-12-05 · Blocks: P1-2b, P1-3, P1-4, P2-1..P2-3

## Problem
Developer Mode exists only as a model (`model.rs:444` `effective()`, `#[allow(dead_code)]`, no callers). All
developer features are still compile-time gated (126 `cfg(feature="dev")` lines in 14 files, docs/audit/ARCHITECTURE_REVIEW.md ARCH-03). Two questions:
1. When the switch is turned on, which sub-settings default on? (plan says `responsive_toolbar`,
   `devtools_shortcut` on; model test asserts `dock` on - inconsistent).
2. Does `flux-dev` remain a separate installer?

## Recommendation
- Defaults when switched on: DevTools shortcut, responsive toolbar, dock, network/console panels ON; cookie
  tools, isolated tab accounts, unpacked extensions, per-tab UA/proxy OFF (each is a sharper tool).
- One shipped binary (`flux`) with runtime Developer Mode. `flux-dev` stays a developer-only build for
  automation + MCP and is not distributed publicly.
- Turning the switch on changes no public behaviour; only sub-toggles add tools (CLAUDE.md superset rule).
- Developer Mode is not blanket authorization: separate toggles for DevTools, network capture, and (dev
  binary) automation access.

## Owner decision
Partly decided - owner, 2026-12-05 (chat): "this will be single browser ... having dev mode built in; when enabled from settings then dev mode features enabled". So: one public binary, Developer Mode is a runtime Settings switch. Still open: sub-setting defaults, and whether automation/MCP stay compile-time only (CLAUDE.md rule, unchanged unless the owner says otherwise).

User agent split - owner, 2026-12-06 (chat): "in the public overall useragent and in dev mode each tab based option will be enabled and we can set for each tab". So: public build gets one global user agent (Settings); Developer Mode adds a per-tab user agent. This changes the per-tab UA default in the Recommendation above from OFF to ON once Developer Mode is on. Not yet implemented: the public `SetUserAgent` IPC is still `cfg(feature="dev")` (needs a security-reviewer pass).

Live check 2026-12-05: the public build has no Developer section in Settings (docs/audit/LIVE_VERIFICATION_2026-12-05.md).
