# Agent onboarding: Flux

How the repository works. AI behaviour rules, agent roles and the definition of done are in
[CLAUDE.md](CLAUDE.md); this file does not repeat them.

## Read first

1. [CLAUDE.md](CLAUDE.md): product rules, UI ownership, agents, verification statuses.
2. [docs/SPEC.md](docs/SPEC.md): product scope.
3. [docs/IPC.md](docs/IPC.md): the chrome UI and Rust contract. Binding.
4. [PLAN.md](PLAN.md): what is built and verified. [ARCHITECTURE.md](ARCHITECTURE.md): components.

## Repo map

| Path | Responsibility |
|---|---|
| `apps/desktop/src/main.rs` | Entry point: window, event loop, data root, logging, store open and recovery. |
| `apps/desktop/src/app.rs` | Glue: runs UI commands and webview events against `Browser`, reconciles views, persists, pushes state. |
| `apps/desktop/src/ipc.rs` | Wire types: `Cmd` enum (`deny_unknown_fields`), `parse`, `is_chrome_origin`. Unit tests. |
| `apps/desktop/src/browser.rs` | Pure state logic, no WebView types: workspaces, groups, tabs, sessions, lifecycle, URL normalization. Most unit tests. |
| `apps/desktop/src/model.rs` | Data model sent to the UI: `State`, `Tab`, `Session`, `Settings`, `PerfMode`. |
| `apps/desktop/src/webviews.rs` | Creates, positions, shows, hides, and destroys page WebViews. Navigation allow-list. |
| `apps/desktop/src/platform.rs` | Wry, Tao, and WebView2 specifics: profiles, accelerators, screenshots. |
| `apps/desktop/src/store.rs` | SQLite metadata. WAL. Migrations tracked by `PRAGMA user_version`. |
| `apps/desktop/src/ext/`, `app/extcmd.rs` | Chrome extensions: CRX3 verify + unzip, manifest compat, registry, WebView2 per-profile sync, popup (docs/EXTENSIONS.md). |
| `apps/desktop/src/automation.rs` | Localhost automation API. Off by default. Authenticates, forwards to the event loop, writes the audit log. |
| `apps/desktop/src/assets.rs` | `flux://ui/` protocol: serves `ui/dist` from disk. |
| `apps/desktop/src/bin/fixture_server.rs` | Static server for `tests/fixtures/isolation`. For manual isolation checks. |
| `apps/desktop/tests/e2e.rs` | Real-app isolation test (ignored by default). |
| `crates/flux-mcp/src/lib.rs`, `browser_tools.rs` | MCP stdio server, 79 tools (asserted by its unit test), bridges to the automation API. Runs as `flux.exe --mcp` (stdio); needs Developer Mode and Agent control on. Test: `crates/flux-mcp/tests/stdio.rs`. |
| `ui/src/lib/types.ts` | TypeScript mirror of the IPC types. |
| `ui/src/lib/ipc.svelte.ts`, `store.svelte.ts` | Send commands; hold the last state snapshot from Rust. |
| `ui/src/lib/*.svelte` | Chrome components: TopBar, TabStrip, AddressBar, Sidebar, Settings, Dialog, Menu, QuickSwitcher, and more. |
| `ui/src/lib/mock.ts` | Mock state for UI work without Rust. |
| `assets/brand/` | Logo and app icon. |
| `installer/flux.iss`, `scripts/build-release.ps1` | Inno Setup installer per edition; per-user install; WebView2 check. |
| `docs/` | Spec, IPC, MCP, security, development, and design docs. Index: `docs/README.md`. |

## Editions and Developer Mode

One binary, `flux.exe`, one data dir `%LOCALAPPDATA%\FluxBrowser`, one installer. Developer Mode is a Settings
switch, off by default. Under it each developer feature has its own switch, and agent control (local automation API
+ MCP server) is one of them. Runtime gating: `Settings::effective()` in `apps/desktop/src/model.rs` returns every
developer setting as off while `developer_mode` is off. Rust enforces it; the UI only hides controls. Details:
`docs/EDITIONS.md` (decision: `docs/decisions/OD-021-one-browser-agent-control.md`).

## File ownership

| Files | Who edits |
|---|---|
| `ui/src/**`, `ui/index.html` | Main Opus session only |
| `apps/desktop/src/**`, `crates/**` | `rust-engineer`, `quick-fix` (small), main session |
| `apps/desktop/tests/**`, `tests/**` | `test-runner`, `rust-engineer` |
| `CLAUDE.md`, `AGENTS.md`, `.claude/**`, `docs/**` | Main session (`quick-fix` for small doc fixes on request) |
| `.env*`, signing material | Nobody (never committed, never edited by agents) |

## Invariants (do not break)

- **Session isolation.** Cookies, storage, cache, and proxy credentials never leak between sessions.
  Any change touching session or profile code needs a test.
- **No IPC in pages.** Only the chrome WebView (`flux://ui/`) has IPC. Do not inject a bridge or a page
  script that talks to Rust.
- **The IPC contract is binding.** Commands and messages are defined in `docs/IPC.md`. Change the doc first
  and get it approved. Keep `deny_unknown_fields` on command enums.
- **Opaque chrome.** Chrome renders page-derived strings (titles, URLs) as text, never as markup or commands.
  Keep the CSP in `ui/index.html` strict.
- **Validate every IPC message** (origin and shape). Drop and log what fails.
- **Groups and workspaces never change a tab's session.** Deleting one never deletes a session.
- **Secrets stay out of code and SQLite.** `.env` is never committed or edited by agents.
- **Automation stays local and gated.** 127.0.0.1 only, per-run token, audit log, off by default.

## Add an IPC command, end to end

1. Propose the change in `docs/IPC.md` (the `Cmd` variant, plus any `State` field). Get it approved before code.
2. `ui/src/lib/types.ts`: add the variant to the `Cmd` union.
3. `apps/desktop/src/ipc.rs`: add the variant to `Cmd`, with the same serde attributes as its neighbors.
   Add a case to `parses_valid` and a rejection case to `rejects_bad`.
4. `apps/desktop/src/app.rs`: handle it in `fn cmd(&mut self, cmd: Cmd)`. Reconcile views and push state after the change.
5. `apps/desktop/src/browser.rs`: put the state logic here. No WebView types. Add `#[cfg(test)]` unit tests.
6. Touches sessions or profiles? Add or extend a test in `apps/desktop/tests/e2e.rs`.
7. Update `docs/IPC.md` to match what shipped. Keep it in sync with `types.ts`.
8. Run the verification below.

## Verify before reporting done

From the repo root:

```
scripts\check.ps1
```

It runs, and reports each separately: `cargo fmt --all -- --check`; `cargo clippy --workspace --all-targets
-- -D warnings`; `cargo test --workspace`; `cd ui && npm run check && npm run build`.

Real-app tests. These need a desktop session and WebView2. Run them when you touch session, webview, or MCP code:

```
cargo test -p flux --test e2e -- --ignored
cargo test -p flux-mcp --test stdio -- --ignored
```

Build the UI (`cd ui && npm run build`) before running the app. Report the real output. If you did not run a command, say so.

## Drive the real app to test it

**Option 1: MCP (preferred).** Same exe: `flux.exe --mcp` (stdio). Claude Code setup:
`claude mcp add flux -- "<path>\flux.exe" --mcp` (installed build; a source build uses `flux.exe`). Turn on Developer Mode and Agent control in Settings first.
Main tools: `launch_browser`, `open_tab` (session: `isolated`, `shared`, `temporary`, or a session id), `navigate`,
`eval_js`, `get_page_text`, `screenshot`, `snapshot`, `console_logs`, `multi_session_test`.
Set `FLUX_DATA_DIR` to a throwaway folder to keep test data apart (`FLUX_AUTOMATION=1` with it starts that
profile with Developer Mode and Agent control on).

**Option 2: raw automation API.** When Agent control is on, read `<data root>/automation.json` for the port and token.
Send one JSON line per request with `token` and `cmd`. Every command is logged to `<data root>/logs/automation.log`.

**Isolation fixtures.** `cargo run -p flux --bin fixture-server` serves `tests/fixtures/isolation` on
`http://127.0.0.1:8787`. Steps: [tests/fixtures/isolation/README.md](tests/fixtures/isolation/README.md).

## Definition of done

- Builds. fmt, clippy (`-D warnings`), and unit tests pass.
- Session, profile, or webview changes have an isolation test or a recorded e2e run.
- IPC changes match `docs/IPC.md` and `ui/src/lib/types.ts`.
- `PLAN.md` changes only for items you built and verified. Say what you ran.
- Smallest working diff. No new dependency unless it is needed.

## Don't

- Don't add IPC to page WebViews, or inject `window.ipc` into pages.
- Don't add, rename, or change an IPC command without updating `docs/IPC.md` first.
- Don't loosen the chrome CSP, the origin check, or `deny_unknown_fields`.
- Don't store cookies, passwords, or tokens in SQLite or source.
- Don't commit `.env`, `target/`, `ui/node_modules/`, `ui/dist/`, `*.db`, or `automation.json`.
- Don't mark `PLAN.md` items done without a build, test, or recorded manual check.
- Don't claim a feature works or a test passes unless you ran it.
- Don't add speculative abstractions, config, or doc files nobody asked for.
