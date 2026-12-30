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

### Where the build output goes

`cargo` builds into `target/`, as usual. A computer with a shared Rust folder (`RUST_SHARED_ROOT`, else `Z:\RUST`)
builds there instead: every script in `scripts/` writes `.cargo/config.toml` the first time it runs (ignored by git,
never overwritten), so plain `cargo` and the editor build into `<shared>\builds\flux` too, with sccache if it is
installed. To go back to `target/`, delete that file and set `RUST_SHARED_ROOT` to `none`. Set `CARGO_TARGET_DIR` to choose another folder for one run.

## Data root

All app data lives in one root: `%LOCALAPPDATA%\FluxBrowser` by default. Data from the former name (`%LOCALAPPDATA%\Dotlane`,
`dotlane.db`) moves to the new names at the first start (`apps/desktop/src/oldname.rs`, OD-034). If something is in the way,
it stays where it is and the next start tries again (`settle` and `user_root` in `crates/flux-mcp/src/lib.rs`). The root holds the SQLite database
(`flux.db`), WebView2 profiles, logs (`logs\flux.log`, `logs\automation.log`), screenshots, and
`automation.json` (port, token, pid, written while automation is on).

Set `FLUX_DATA_DIR` to use another folder. Use this for tests so they don't touch your real profiles.
The MCP server must use the same value as the running app.

## AI Agent Control switch

AI Agent Control (the local automation API and the MCP server) is off by default. It sits under Developer Mode:
Settings > Developer > AI Agent Control. Turn Developer Mode on first. For a test profile of its own, see
"Separate test profile" in [MCP.md](MCP.md). `FLUX_AUTOMATION=1` only works with a `FLUX_DATA_DIR` that is not
the default one. See [MCP.md](MCP.md) for the security model.

## Start without a window

`flux.exe --headless`, or `FLUX_HEADLESS=1`. It works only with AI Agent Control on; without it a normal window opens.
For a throwaway browser for an agent use `flux.exe --mcp --isolated --headless`. Details: [MCP.md](MCP.md#without-a-window-or-in-a-browser-of-its-own).

In such a test profile, `FLUX_AGENT_RULES` sets the agent rules at the start, as JSON: `{"only":true,"sites":["127.0.0.1:8080"],"ask":false,
"signed_in":false,"sessions":[]}`. Tests need it, because no program can change the rules. In any other data folder it is ignored.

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
| The others: `e2e_agent`, `e2e_cache`, `e2e_ext`, `e2e_io`, `e2e_mem`, `e2e_net`, `e2e_shield`, `e2e_shield_real` | `cargo test -p flux --test <name> -- --ignored --test-threads=1` | the same; `e2e_ext` and `e2e_shield_real` also the internet |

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

Record the date, commit, and outcome in the PR.

## Conventions

- Smallest working diff. No speculative abstractions.
- Read [CONTRIBUTING.md](../CONTRIBUTING.md) and [IPC.md](IPC.md) before changing IPC.
- Don't commit `.env`, `target/`, `ui/node_modules/`, `ui/dist/`, `*.db`, or `automation.json`.
