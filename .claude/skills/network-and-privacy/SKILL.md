---
name: network-and-privacy
description: Flux network inspection, request rules, HAR export, Shields (ad/tracker blocking), user-agent and privacy controls. Use for net.rs, app/netcmd.rs, shield.rs, shield/webview.rs, cookie tools, UA settings, or any data-logging change.
---

# Network inspection and privacy

**Purpose.** Developer-grade visibility without leaking secrets or weakening TLS.

**When to use.** Changes to `net.rs`, `app/netcmd.rs`, `shield.rs`, `shield/webview.rs`, `app/shieldcmd.rs`,
cookie panels, UA/proxy settings.

**Rules.**
1. Capture is off until the user opens the panel / starts capture; buffers are bounded (count and bytes).
2. Redact by default: `Cookie`, `Set-Cookie`, `Authorization`, `Proxy-Authorization`, tokens in query strings.
   Bodies are captured only when explicitly enabled. Nothing captured goes to the app log or SQLite.
3. HAR/cookie export is an explicit user action with a warning that it contains secrets.
4. Never intercept TLS, never disable certificate errors, never add a root CA.
5. Private-window traffic is never captured or persisted.
6. UA overrides: show the effective UA; reset restores the native default; keep Client Hints consistent or
   document the mismatch. Never market UA changes as anonymity.
7. Shields lists: verify source and size limits on update; failures leave the previous list active.

**Verify.** Unit tests in `net.rs`/`shield.rs`; e2e `e2e_net.rs`, `e2e_shield.rs` (desktop
session). Security-reviewer pass for anything touching redaction.

**Related.** `ipc-security` · docs/NETWORK.md · docs/PRIVACY.md
