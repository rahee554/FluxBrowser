# Dependency audit

Date: 2026-12-05. Method: read of `Cargo.toml` files, `cargo tree -p flux --features dev --depth 1`, `cargo tree -d`, `npm ls --depth=0`. No builds, no installs, no network. Versions are from `Cargo.lock` resolution. Licence and maintenance notes are from general knowledge of the crates and were not re-checked against registries today (UNVERIFIED).

## 1. Rust workspace

Members: `apps/desktop` (crate `flux`, bins `flux`, `flux-dev`, `fixture-server`), `crates/flux-mcp`. Project licence MIT OR Apache-2.0. `flux-dev` is the same source with `--features dev` (feature `dev = ["wry/devtools"]`). The only compile-time dev dependency effect is `wry/devtools`; no crate is optional per feature.

### 1.1 crate `flux` (runtime dependencies)

| Crate | Resolved | Purpose | Dev-only | Risk notes |
|---|---|---|---|---|
| wry | =0.57.1 (pinned) | WebView host over WebView2 | no (`devtools` feature only in dev) | Core; unsafe-heavy FFI inside; pinned exactly, so security updates are manual |
| tao | =0.37.2 (pinned) | Window and event loop | no | Same as wry; unsafe Win32 inside |
| webview2-com | 0.39.1 | WebView2 COM bindings (profiles, handlers) | no | Generated COM bindings, unsafe by nature; our `platform.rs`, `procs.rs`, `webviews.rs` call it |
| windows | 0.62.2 | Win32 (Toolhelp, process memory, shell, input) | no | Large generated crate; feature list is already trimmed. Duplicate `windows-sys` 0.59 and 0.61 come from transitives |
| windows-core | 0.62.2 | COM support | no | As above |
| serde, serde_json | 1.x (1.0.229, 1.0.154) | IPC and settings (de)serialization | no | Mature; IPC uses `deny_unknown_fields` |
| rusqlite | 0.37.0, `bundled` | SQLite state store (WAL) | no | Compiles SQLite C source (C code, unsafe FFI). `bundled` means SQLite CVEs need a crate bump, not an OS update |
| uuid | 1.29.0 (v4) | Ids | no | Low |
| dirs | 6.0.0 | Data and local app dirs | no | Low |
| tracing, tracing-subscriber | 0.1.44, 0.3.23 (fmt, env-filter, std) | Logging | no | Log content must stay secret-free (see 2026-11-30-backlog-audit.md D-05) |
| ico | 0.4.0 | Favicon/icon decode | no | Parses untrusted image data (favicons): attack surface; small crate, low activity (UNVERIFIED) |
| adblock | 0.13.5 (Brave engine, MPL-2.0) | Shields filter engine | no | MPL-2.0 file-level copyleft; large regex engine; parses downloaded filter lists (untrusted input) |
| ureq | 3.5.1 | HTTP client (filter lists, Web Store/CRX download) | no | Network egress; pulls TLS stack (rustls/ring or similar, check `cargo tree` full) and `webpki` roots. Crypto transitively |
| rsa | 0.9.10 (sha2, std) | CRX3 signature verification | no | Crypto. rsa 0.9 has the known Marvin timing side channel advisory (RUSTSEC-2023-0071, no fix released as of my knowledge). Here it is used only for signature verification of public data, so exposure is low, but cargo-audit would flag it |
| sha2 | 0.10.9 | CRX hash, session export | no | Mature |
| zip | 2.6.1 (deflate) | Unpack `.crx`/`.zip` extensions | no | Parses untrusted archives: path traversal and zip-bomb checks must be ours; recheck in security review |
| argon2 | 0.5.3 | Session export KDF (64 MiB x3) | no | Crypto; RustCrypto, not externally audited as a whole |
| chacha20poly1305 | 0.10.1 | Session export AEAD | no | Crypto; RustCrypto |
| base64 | 0.22.1 | Encoding | no | Duplicate: 0.23.1 also in tree (transitive) |
| rfd | 0.15.4 (default-features=false) | Native file dialogs | no | COM/Win32 unsafe inside |

Build dependency: `winresource` 0.1.34 (exe icon/version resource; needs `rc.exe` at build time). Dev dependency: `rand` 0.8.8 (tests). Dev profile compiles argon2/blake2/chacha20/poly1305 at opt-level 3 (workspace `Cargo.toml`).

### 1.2 crate `flux-mcp`

| Crate | Purpose | Dev-only | Notes |
|---|---|---|---|
| serde_json 1 | JSON-RPC over stdio to the automation API | yes (binary only built with the dev edition by CI and docs; never part of `flux`) | Minimal; tests in `tests/stdio.rs` |

### 1.3 Duplicate versions (`cargo tree -d`)

base64 0.22.1 / 0.23.1; bitflags 1.3.2 / 2.13.2; getrandom 0.2.17 / 0.4.3; hashbrown 0.15.5 / 0.17.1; miniz_oxide 0.8.9 / 0.9.1; syn 2.0.119 / 3.0.9 (build-time); thiserror and thiserror-impl 1.0.69 / 2.0.21; windows-sys 0.59.0 / 0.61.2; serde_core 1.0.229 listed twice (same version, different feature sets). All are transitive; none is a direct duplicate. Cost is compile time and a few hundred KB at most. Release exe is 9.71 MiB (general) per PERFORMANCE.md; dependencies dominate size. No action needed unless a size budget is set.

## 2. npm (`ui/`, all devDependencies, nothing ships as runtime npm code)

| Package | Version | Purpose |
|---|---|---|
| svelte | 5.57.3 | UI compiler; output bundled into `ui/dist` (about 200 KB JS, 52 KB CSS) |
| vite | 8.3.5 | Build and dev server |
| @sveltejs/vite-plugin-svelte | 7.3.1 | Vite integration |
| typescript | 6.0.3 | Types |
| svelte-check | 4.7.8 | `npm run check` |

No runtime npm dependencies, so no npm supply-chain code reaches the browser besides the compiled Svelte runtime. `package-lock.json` is used by CI (`npm ci`). `npm audit` was not run (needs network).

## 3. Licence notes

Project: MIT OR Apache-2.0. Direct deps are overwhelmingly MIT/Apache-2.0. Known exceptions: `adblock` is MPL-2.0 (comment in `Cargo.toml`); `rusqlite` MIT with SQLite public domain; webview2-com / windows are MIT/Apache. Ship the third-party notice for MPL-2.0 and the WebView2 runtime terms in the installer. A machine-checked licence list does not exist (see recommendation).

## 4. Hygiene findings

1. No `deny.toml`, no `cargo audit`/`cargo deny` step in `.github/workflows/ci.yml`. Only `.github/dependabot.yml` exists (not opened here).
2. `wry`/`tao` pinned with `=`: Dependabot will propose bumps, but there is no routine for WebView2-binding upgrades.
3. `rsa` 0.9 advisory above is the most likely first hit from cargo-audit.
4. Untrusted-input parsers (`zip`, `ico`, `adblock`, `ureq` responses, CRX) are the real attack surface; each should have a fuzz or malformed-input unit test (see PERF_TEST_BUILD_AUDIT section b gaps).
5. Direct unsafe code in our own crate: platform.rs 21 mentions, procs.rs 11, ext/wv.rs 12, shield/webview.rs 8, perf.rs 1 (`grep -c unsafe`, includes comments). CLAUDE.md requires a safety comment and security review for each.

## 5. Recommendation (owner decision)

Adopt both, cheaply, in CI as non-blocking first:
- `cargo-deny` with `deny.toml` (advisories, licences allow-list MIT/Apache-2.0/MPL-2.0/BSD/ISC/Unicode, `bans.multiple-versions = "warn"`, sources restricted to crates.io). One tool covers audit, licences and duplicates.
- `cargo-audit` is then redundant (deny reads the same RustSec DB); keep only one unless the owner wants the separate report.
- `npm audit --omit=dev` is moot (no runtime deps); run `npm audit` occasionally for the build chain.
Cost: one CI job, about a minute. Risk: advisory noise (rsa Marvin) needs a documented `ignore` with reason. Install is an owner step; nothing was installed here.
