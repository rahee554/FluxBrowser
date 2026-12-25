---
name: extension-development
description: Chrome extension support in Flux - Web Store install, CRX3 verification, manifest analysis, registry, per-profile WebView2 sync, popups, updates. Use when touching apps/desktop/src/ext/ or app/extcmd.rs, or debugging an install failure.
---

# Extension development

**Purpose.** Safe, working extension installs in both modes.

**When to use.** `ext/` (crx, manifest, wv, mod), `app/extcmd.rs`, `ExtManager.svelte` review, install bugs.

**Required context.** docs/EXTENSIONS.md. Paths: download (`ext::download_crx`, Google update endpoint, 150 MB
cap, 204 = no package) → verify (`crx.rs`, RSA proof must hash to the id; ECDSA publisher proof ignored) →
`prepare_package` (zip-slip-safe unzip, manifest checks) → prompt → registry → `ext_sync_profile`.

**Workflow.**
1. Reproduce: Settings > Extensions with a store link or id, and the store page "Add to Chrome" path.
2. Read `flux.log` (`ext synced`, install errors) and the toast text.
3. Fix the narrowest step; add a unit test (generated CRX via `make_crx` test helper).

**Constraints.** Themes are rejected (crash WebView2's browser process). Load unpacked = Developer Mode only.
Never skip signature or id checks. Extension pages get no access to Flux IPC.

**Verification.** `cargo test -p flux --bins` (crx/manifest tests); `cargo test -p flux
--test e2e_ext -- --ignored` (desktop session, some need internet); live install in the running app.

**Related.** docs/EXTENSIONS.md · webview2-development skill
