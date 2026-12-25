# OD-020 Disabled features use no memory

Status: APPROVED (owner, chat, 2026-12-25). Only the owner sets this. Scope limited to the quoted request.
Date: 2026-12-25 · Raised by: docs-engineer session (coordinator request) · Blocks: PERF-2, P2-2

## Problem

Features the user has turned off (for example Developer Mode features) must not cost memory. Today a disabled
feature may still load its code, UI, or webview.

## Current approach (with file refs)

- Runtime gating via `Settings::effective()` (`apps/desktop/src/model.rs`, CLAUDE.md edition split). Not every
  disabled feature is gated yet (P2-1, P2-2).
- Memory baseline and per-tab cost: PERF-1 (`docs/tasks/REGISTRY.md`), not yet measured for disabled features.

## Options

1. Load everything, hide in UI. Cons: memory used for nothing.
2. Create no webview, JS or process for disabled features; load on enable. Pros: memory saved. Cons: enable path
   must be fast.

## Recommendation and why

Option 2, as the owner asked. It also fits the native-first rule (OD-017).

## Evidence

- Owner chat, 2026-12-25, quoted: "the features we disabled means that we are not using so in that case that features
  will not consume memory"
- Unverified: current memory of disabled features. Measure in PERF-2.

## Owner decision

APPROVED 2026-12-25 (owner chat, quoted above): a disabled feature consumes no memory.
