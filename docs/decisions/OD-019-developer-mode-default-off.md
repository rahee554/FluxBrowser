# OD-019 Developer Mode is off by default and not shown when off

Status: APPROVED (owner, chat, 2026-12-25). Only the owner sets this. Scope limited to the quoted request.
Date: 2026-12-25 · Raised by: docs-engineer session (coordinator request) · Blocks: P1-3, P1-4, P2-2, DEV-2

## Problem

Developer Mode is a Settings switch (CLAUDE.md). The default and any visible sign of it must be set. The owner
does not want an indicator for the public user.

## Current approach (with file refs)

- OD-003 (`docs/decisions/OD-003-developer-mode-shape.md`): shape approved 2026-12-05; defaults PROPOSED.
- `DeveloperSettings` derives `Default` (all off), `apps/desktop/src/model.rs:245-253`. Test `model.rs:678` asserts
  dock on (already listed in the Doc conflicts table).

## Options

1. Developer Mode on by default. Cons: public user sees dev features; against "strict superset of public" intent.
2. Off by default; no indicator when off. Pros: clean public UI. Cons: the user must find the switch in Settings.
3. Off by default; small indicator when off. Rejected by the owner request.

## Recommendation and why

Option 2, as the owner asked.

## Evidence

- Owner chat, 2026-12-25, quoted: "dev.on to be off by default and should not be visible on the tab at the top right"
- Unverified: current tab-bar indicator position in code. Check under P1-3 / P1-4.

## Owner decision

APPROVED 2026-12-25 (owner chat, quoted above): Developer Mode is off by default, and no Developer Mode indicator
is shown in the tab bar (top right) while it is off. This sets the default that OD-003 left PROPOSED.
