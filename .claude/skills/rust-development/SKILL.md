---
name: rust-development
description: Flux Rust conventions - module responsibilities, state ownership, error handling, settings compatibility, tests and clippy. Use when writing or reviewing Rust in apps/desktop or crates/.
---

# Rust development

**Purpose.** Consistent, testable Rust that keeps state logic pure and WebView code contained.

**When to use.** Any change under `apps/desktop/src/**` or `crates/**`.

**Required context.** AGENTS.md repo map; `browser.rs` (state), `app.rs` (command loop), `model.rs` (Settings).

**Workflow.**
1. State logic → `browser.rs`, no WebView types, with `#[cfg(test)]` tests.
2. Commands → `app.rs` `fn cmd`; then reconcile views (`finish()`), persist, push state.
3. WebView2 specifics → `platform.rs` / `webviews.rs` (see webview2-development skill).
4. Settings fields: `#[serde(default)]`, a `Default`, a `SettingsPatch` field, and old-file load test.
   Developer features read `Settings::effective()`, never raw fields.
5. Errors: `Result<T, String>` today; surface user-facing failures via `report()`/toasts; log context, never
   secrets. Prefer `?` over `unwrap()` in non-test code.
6. There is no `dev` Cargo feature. Every Developer Mode feature, agent control included, is gated at runtime.

**Constraints.** No new dependency without a reason. `unsafe` needs a soundness comment and review. Keep
`deny_unknown_fields` on IPC enums. Large enum variants → `Box` (clippy `large_enum_variant`).

**Verification.** `cargo test -p flux --bins`, `cargo clippy -p flux -- -D warnings`;
`scripts\check.ps1` before reporting a feature done.
LNK1104 = a running flux.exe or another cargo holds the exe.

**Related.** ARCHITECTURE.md · docs/IPC.md · docs/PERFORMANCE.md · docs/MEMORY.md
