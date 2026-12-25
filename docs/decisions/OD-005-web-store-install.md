# OD-005 Installing extensions from the Chrome Web Store

Status: PROPOSED · Date: 2026-12-05 · Blocks: P4-1, extension roadmap

## Problem
Flux downloads CRX files directly (`ext/crx.rs`, `app/extcmd.rs`). The CRX download endpoint is not a
documented public API and Web Store terms may restrict non-Chrome clients (research doc §2, UNCONFIRMED -
needs a legal read). WebView2 itself loads only unpacked extensions and publishes no list of supported
`chrome.*` APIs, so compatibility must be measured per extension.

## Options
A. Keep direct Web Store install with CRX3 signature verification (current). B. Local CRX/ZIP install only;
user downloads the file. C. Curated list of tested extensions with per-extension status.

## Recommendation
Keep A technically, add C as the user-facing promise ("tested: works / partial / unsupported"), and get a legal
read of the Web Store terms before P4-1 can be marked verified, not only before marketing. Never claim universal compatibility.

## Owner decision
(blank)
