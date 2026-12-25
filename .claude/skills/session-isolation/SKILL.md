---
name: session-isolation
description: Rules and tests for Flux sessions, WebView2 profiles, private windows, and per-session UA/proxy. Use for any change to session, profile, partition, cookie, storage, cache, or proxy-credential code.
---

# Session and profile isolation

**Purpose.** Protect the core invariant: no cookie, storage, cache, service-worker, or proxy-credential leak
between sessions.

**When to use.** Changes in `browser.rs` session state, `webviews.rs` profile creation, `cookie.rs`,
`app/sessionio.rs`, `net.rs` proxy handling, private window work, any new session type.

**Facts.** One WebView2 environment; each session = one named WebView2 profile (separate cookies, storage,
cache, service workers). Private = profile with in-private mode / deleted on close. Profiles cost memory: share a
profile across tabs of the same session; never create a profile per tab by default. Product rule: isolated tab
accounts are Developer Mode only; public has one profile plus private windows (CLAUDE.md).

**Checklist.**
1. New session code path has a test (unit in `browser.rs`, plus `apps/desktop/tests/e2e.rs` isolation run with
   `cargo test -p flux --test e2e -- --ignored` when a desktop session is available).
2. Session deletion removes the profile folder and its SQLite rows; private data never reaches SQLite or logs.
3. Proxy credentials and UA are per profile; never set globally on the environment.
4. Export/import (`sessionio`) never includes another session's data; exported cookies are opt-in and marked
   sensitive.
5. `security-reviewer` pass on every change (roundtable for new session types).

**Related.** `webview2-development` · `ipc-security` · docs/SESSION_MANAGEMENT.md · tests/fixtures/isolation/
