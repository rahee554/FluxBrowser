# OD-018 Website notifications work like Chrome

Status: APPROVED (owner, chat, 2026-12-25). Only the owner sets this. Scope limited to the quoted request.
Date: 2026-12-25 · Raised by: docs-engineer session (coordinator request) · Blocks: NOTIF-1, CORE-6

## Problem

Websites ask to show notifications. Flux needs the same behaviour as Chrome: the notification looks native and
a click opens the site that sent it.

## Current approach (with file refs)

- No notification handling in Flux. Site permissions are planned in CORE-6 (`docs/tasks/REGISTRY.md`).
- Extension notifications are shown by WebView2 (`docs/research/extension-compat-2026-12.md`, notifications row).

## Options

1. Block notifications. Cons: sites that need them break.
2. Allow them through WebView2 native notification events, shown as Windows toasts; click focuses Flux and
   opens the site's tab. Pros: Chrome-like, uses native code. Cons: needs permission handling (CORE-6) and
   security review (SR).
3. Own notification drawing. Cons: against OD-017.

## Recommendation and why

Option 2. It matches the owner request and OD-017.

## Evidence

- Owner chat, 2026-12-25, quoted: "make sure the push notificaitons are same as chrome onCLick will open the site of
  notificaiton"
- Unverified: WebView2 event names and click path. Check in NOTIF-1.

## Owner decision

APPROVED 2026-12-25 (owner chat, quoted above): website notifications behave like Chrome; clicking one opens the
site that sent it. Permission rules stay in CORE-6.
