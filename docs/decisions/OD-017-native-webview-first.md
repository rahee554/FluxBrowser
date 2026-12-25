# OD-017 Use native WebView2 features before our own

Status: APPROVED (owner, chat, 2026-12-25). Only the owner sets this. Scope limited to the quoted request.
Date: 2026-12-25 · Raised by: docs-engineer session (coordinator request) · Blocks: DEV-2

## Problem

Flux has home-made developer panels (network, console) in the dev dock. WebView2 ships its own DevTools with
network and console. Maintaining our own panels costs code and memory, and gives less than the native tools.

## Current approach (with file refs)

- Dock network and console panels: `ui/src/lib/NetworkPanel.svelte`, `ui/src/lib/ConsolePanel.svelte` (files
  shown as deleted in the working tree on 2026-12-25 git status; not verified as removed).
- CLAUDE.md product rules list "network and console panels" under Developer Mode (lines 13-14). See Doc conflicts.

## Options

1. Keep home-made panels. Cons: duplicate code, more memory, less accurate than native.
2. Use native WebView2 DevTools for network and console; remove the home-made panels. Pros: less code and memory,
   native fidelity. Cons: one more UI path to own (dock opens native DevTools).

## Recommendation and why

Option 2, as the owner asked. Native first is a rule for any feature WebView2 already provides.

## Evidence

- Owner chat, 2026-12-25, quoted: "whatever things the webview provide natiely use the isntead of buildingown wheel"
- Owner chat, 2026-12-25, quoted: "the network tools the inspect elements stuff i am talking should be same if the
  webview provides it"
- Unverified: that WebView2 159 DevTools covers every case the panels covered. Check in DEV-2.

## Owner decision

APPROVED 2026-12-25 (owner chat, quoted above): native WebView2 features replace Flux's own versions where
WebView2 provides them. Consequence in scope of the quote: dock network and console panels are replaced by native
DevTools (task DEV-2).
