# Development

## Prerequisites

- Windows 10 or 11, x64
- Rust stable (`rustup`), MSVC toolchain
- Node.js LTS (for the chrome UI in `ui/`)
- WebView2 runtime (preinstalled on most Windows 11 machines; install the Evergreen runtime otherwise)

## Build and run

```
cd ui
npm install
npm run build
cd ..
cargo run -p flux
```

The UI build must run first. The app serves the built chrome from `ui/dist` through `flux://ui/`.
Rebuild `ui/` after UI changes; Rust changes need `cargo run` again.

There is one program. A source build makes `flux.exe`; the installer ships the same program as `flux.exe`.
The MCP server for AI agents is the same exe with `--mcp` (no second build). Details: [MCP.md](MCP.md).

## Data root

All app data lives in one root: `%LOCALAPPDATA%\FluxBrowser` by default. A profile from before the rename stays in
`%LOCALAPPDATA%\Dotlane` if that folder holds a database (`user_root` in `crates/flux-mcp/src/lib.rs`). It holds the SQLite database
(`flux.db`), WebView2 profiles, logs (`logs\flux.log`, `logs\automation.log`), screenshots, and
`automation.json` (port, token, pid, written while automation is on).

Set `FLUX_DATA_DIR` to use another folder. Use this for tests so they don't touch your real profiles.
The MCP server must use the same value as the running app.

## Agent control switch

Agent control (the local automation API and the MCP server) is off by default. It sits under Developer Mode:
Settings > Developer > Agent control. Turn Developer Mode on first. For a test profile of its own, see
"Separate test profile" in [MCP.md](MCP.md). `FLUX_AUTOMATION=1` only works with a `FLUX_DATA_DIR` that is not
the default one. See [MCP.md](MCP.md) for the security model.

## Checks

From the repo root:

```
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test --workspace
```

UI:

```
cd ui
npm run check
npm run build
```

## Tests

| Test | Command | Needs |
|---|---|---|
| Unit tests (state logic, IPC parsing, origin check, store, migrations) | `cargo test --workspace` | nothing |
| Isolation e2e: cookies, localStorage, IndexedDB across isolated, shared, and temporary sessions, plus restart | `cargo test -p flux --test e2e -- --ignored` | desktop session, WebView2 |
| MCP stdio: JSON-RPC over the real app | `cargo test -p flux --test e2e_mcp -- --ignored` | desktop session, WebView2 |

Any change touching session or profile code needs an isolation test. Add it to the e2e suite
or record the manual check below.

## Manual isolation check

Fixtures live in `tests/fixtures/isolation`. Full steps: [tests/fixtures/isolation/README.md](../tests/fixtures/isolation/README.md).

1. Start the fixture server: `cargo run -p flux --bin fixture-server`. It serves
   `http://localhost:8787` (127.0.0.1 only).
2. Start Flux: `cargo run -p flux`.
3. In tab A (isolated session 1), open `http://localhost:8787/cookie.html` and set a value.
4. New tab B in mode **isolated**: the same URL should show `(empty)`. Repeat with `storage.html`,
   `idb.html`, and `login.html` (log in as alice in A and bob in B; `/whoami` shows each cookie).
5. New tab C in mode **shared** (or existing session 1): it should show A's values.
6. `popup.html`: the popup opens as a new tab in the opener's session.
7. Temporary session: set a cookie, close the tab, open a new temporary tab. Expect empty.
8. `download.html`: the file lands in Downloads.
9. Clear session data on session 1: A and C empty, B keeps its values. Delete a session: its tabs close and
   its profile folder is removed (immediately, or on next start if locked; see `logs\flux.log`).

Record the date, commit, and outcome in the PR, or in the verification note in [PLAN.md](../PLAN.md).

## Conventions

- Smallest working diff. No speculative abstractions.
- Read [AGENTS.md](../AGENTS.md) and [IPC.md](IPC.md) before changing IPC.
- Don't commit `.env`, `target/`, `ui/node_modules/`, `ui/dist/`, `*.db`, or `automation.json`.
