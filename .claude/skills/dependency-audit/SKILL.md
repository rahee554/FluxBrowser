---
name: dependency-audit
description: Evaluate adding, upgrading, or removing a Rust crate or npm package in Flux. Use before any change to Cargo.toml, Cargo.lock, ui/package.json, or when checking for advisories.
---

# Dependency audit

**Purpose.** No new dependency without a reason (CLAUDE.md); every new dependency gets a security review.

**When to use.** Any edit to `Cargo.toml` / `ui/package.json`; periodic advisory checks.

**Steps.**
1. Justify: what it replaces, why existing code or std is not enough, size/compile-time cost.
2. Inspect: `cargo tree -p flux -i <crate>`, `cargo tree -d` (duplicates), maintenance (last release,
   owners), `unsafe` usage, network/crypto/FFI surface, licence (must be MIT/Apache-2.0 compatible).
3. Advisories: `cargo audit` / `cargo deny check` if installed (not installed by agents; ask the owner).
   `npm audit --omit=dev` in `ui/`.
4. One binary: a crate used only by Developer Mode still ships to everyone. Count its size, and check that it costs
   no memory while its switch is off (OD-020).
5. Record the result in docs/audit/DEPENDENCY_AUDIT.md; a significant new dependency needs an owner decision.

**Constraints.** Agents never edit lockfiles by hand. Upgrading Wry/Tao/webview2-com is an owner decision.

**Related.** `owner-decisions` · `security-reviewer` agent
