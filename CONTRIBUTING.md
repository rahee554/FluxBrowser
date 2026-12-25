# Contributing to Flux Browser

Thanks for helping. Please follow the [Code of Conduct](CODE_OF_CONDUCT.md). Report vulnerabilities
privately per [SECURITY.md](SECURITY.md), not in public issues.

## Ways to help

- **Report a bug** with the [bug form](https://github.com/rahee554/FluxBrowser/issues/new/choose). Say which Windows version you
  use, and what you did just before.
- **Suggest a feature.** Say what you want to get done. Flux stays small, so not every idea fits.
- **Test extensions and sites**, and tell us which ones break.
- **Send a pull request.** For anything larger than a small fix, open an issue first.

## How a change gets in

Contributors open pull requests. The owner pushes to `main` directly.

1. Fork the repository and make a branch from `main`.
2. Make the change, with tests, and run `scripts\check.ps1`.
3. Open a pull request to `main`. Contributors cannot push to `main` directly, and the CI checks must pass.

## Dev setup

Windows 10/11 x64, Rust stable (MSVC), Node.js LTS, WebView2 runtime.

```powershell
scripts\setup.ps1   # prerequisites + UI dependencies
scripts\dev.ps1     # build UI and run the browser
scripts\ui-dev.ps1  # chrome UI only, in a normal browser, with the mock backend
scripts\check.ps1   # everything CI runs
```

Details: [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md).

## Project layout

See the repo map in [AGENTS.md](AGENTS.md) and the tree in the [README](README.md#how-it-is-built).
Pure state logic lives in `apps/desktop/src/browser.rs` (no WebView types); WebView specifics live in
`platform.rs` and `webviews.rs`; the Svelte chrome lives in `ui/src/lib/`.

## Coding standards

- Rust: `cargo fmt --all`, `cargo clippy --all-targets -- -D warnings` clean.
- UI: Svelte 5 + TypeScript; `npm run check` (svelte-check) must pass, plain CSS tokens.
- Few dependencies. Say in the PR why a new crate or npm package is needed.
- Small, focused diffs. No drive-by refactors.
- Chrome renders page-derived strings (titles, URLs) as text, never markup.

## Invariants (do not break)

- **Session isolation.** Cookies, storage, cache, and proxy credentials never leak between sessions.
- **No IPC in page webviews.** Only the chrome WebView (`flux://ui/`) has IPC.
- **The IPC contract in [docs/IPC.md](docs/IPC.md) is binding.** Change the doc first and get it
  agreed in the issue/PR before writing code. Keep `deny_unknown_fields` on command enums.
- Groups and workspaces never change a tab's session.
- Automation stays local (127.0.0.1), token-gated, audited, and off by default.
- Never commit secrets or `.env`.

## Add an IPC command end to end

1. Propose the change in `docs/IPC.md` (the `Cmd` variant and any `State` field).
2. `ui/src/lib/types.ts`: add the variant to the `Cmd` union.
3. `apps/desktop/src/ipc.rs`: add the variant to `Cmd`; extend `parses_valid` and `rejects_bad`.
4. `apps/desktop/src/app.rs`: handle it in `fn cmd`, reconcile views, push state.
5. `apps/desktop/src/browser.rs`: state logic, with `#[cfg(test)]` unit tests.
6. Touches sessions or profiles? Add or extend a test in `apps/desktop/tests/e2e.rs`.
7. Update `docs/IPC.md` to match what shipped; keep it in sync with `types.ts`.
8. Run `scripts\check.ps1`.

## Testing requirements

- Unit tests for new logic (`browser.rs` and `ipc.rs` are the main homes).
- Any change to session, profile, or webview code needs an e2e test:
  `cargo test -p flux --test e2e -- --ignored` (needs WebView2 and a desktop session; run it locally).
- MCP changes: `cargo test -p flux-mcp --test stdio -- --ignored`.

## Commits and PRs

Use [Conventional Commits](https://www.conventionalcommits.org): `feat:`, `fix:`, `docs:`, `refactor:`,
`test:`, `chore:`, with an optional scope (`feat(ui): ...`).

PR checklist (also in the PR template):

- [ ] `scripts\check.ps1` passes
- [ ] Tests added/updated; e2e run if sessions/webviews/MCP were touched
- [ ] `docs/IPC.md`, `CHANGELOG.md` and the README updated where relevant
- [ ] Invariants above hold

## AI-assisted contributions

Allowed. You are responsible for every line you submit: review it, understand it, and run
`scripts\check.ps1` before opening the PR. Point your agent at [AGENTS.md](AGENTS.md) and
[llms.txt](llms.txt) first; they contain the repo map, invariants, and verification steps.
Unreviewed, bulk-generated PRs will be closed.

## Releases

Maintainers cut releases: set the version in `apps/desktop/Cargo.toml`, update [CHANGELOG.md](CHANGELOG.md), then push a tag such
as `v0.1.0`. GitHub Actions builds the installer and publishes the release with checksums. Release tags are protected: they cannot
be moved or deleted. Details: [docs/RELEASE.md](docs/RELEASE.md).

## License

By contributing you agree your work is licensed under MIT OR Apache-2.0, as in [README](README.md#license).
