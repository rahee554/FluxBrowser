# Release and developer scripts

All scripts are PowerShell 5.1 compatible, idempotent, and accept `-Help`. Run from the repo root:
`powershell -ExecutionPolicy Bypass -File scripts\<name>.ps1`. They check prerequisites first
(rustc, cargo, Node >= 20, npm, WebView2 runtime) and fail with an actionable message.

| Script | Purpose |
|---|---|
| `scripts/setup.ps1` | Prereq check, `npm ci` in `ui/` (skipped if up to date), `cargo fetch --locked`. |
| `scripts/dev.ps1 [-Debug] [-Automation] [-DataDir <path>] [-Fixtures]` | Runs the browser: builds the UI, runs `npm run build -- --watch` in the background and the debug `flux.exe` (FLUX_UI_DIR=ui/dist, RUST_LOG=info). `-Automation` starts it with AI Agent Control on in a profile of its own (`target\agent-profile`, or `-DataDir`). `-Fixtures` also starts fixture-server on :8787. Children are killed on exit. Reload the chrome UI after a rebuild. |
| `scripts/ui-dev.ps1` | Vite dev server with the mock backend (design-only, no native shell). |
| `scripts/check.ps1 [-E2E]` | `cargo fmt --check`, one `clippy -D warnings` run, one `cargo test --workspace` run, svelte-check, ui build. `-E2E` adds the ignored real-app tests (e2e and MCP stdio). Non-zero exit on failure. |
| `scripts/build.ps1 [-Release] [-Installer]` | ui build + `cargo build` of `flux.exe`. `-Installer` runs the release pipeline. |
| `scripts/build-release.ps1 [-SkipInstaller]` | Release pipeline: one exe, one UI, one installer (below). |
| `scripts/proc-tree.ps1`, `scripts/machine-info.ps1` | Helpers used by the benchmark harness. |

## Building the installer

Prerequisite: Inno Setup 6 (`winget install JRSoftware.InnoSetup`; found via PATH or Program Files).

```powershell
powershell -ExecutionPolicy Bypass -File scripts\build-release.ps1
```

One build for everyone (OD-021):

| Item | Value |
|---|---|
| UI build | `npm run build` -> `ui\dist` |
| Cargo | `cargo build --release -p flux --bin flux` |
| Stage | `dist\stage`: `flux.exe` (copied from the release `flux.exe`), `ui\dist\`, icon |
| Installer | `dist\FluxBrowserSetup-<version>.exe` |
| Portable | `dist\FluxBrowser-<version>-portable-x64.zip`: the stage plus `portable.txt`, in a `Flux Browser` folder |
| Data dir (kept on uninstall unless asked) | `%LOCALAPPDATA%\FluxBrowser` (see the rename note under Installer behaviour) |

The version comes from `apps/desktop/Cargo.toml`. fixture-server is not shipped. The MCP server is not a separate
file: it is `flux.exe --mcp` (source build: `flux.exe --mcp`), and it needs Developer Mode and AI Agent Control on.

The release exe serves the UI from `ui\dist` next to it (see `apps/desktop/src/assets.rs`); nothing is read from the repo.
Release profile: fat LTO, codegen-units=1, opt-level 3, strip.

## Installer behaviour

- Per-user, no admin: installs to `%LOCALAPPDATA%\Programs\Flux Browser`; Start menu shortcut, desktop shortcut if ticked; 64-bit Windows 10 1809 or later; icon `assets/brand/app-icon.ico`.
- WebView2 runtime check (registry, machine and user). If missing, it asks, then downloads Microsoft's Evergreen bootstrapper and installs it for this user. A silent setup does not ask.
- Uninstall removes the program. User data (`%LOCALAPPDATA%\FluxBrowser`: tabs, sessions, cookies) is kept unless the user answers Yes to the prompt; a silent uninstall always keeps it.
- Silent/custom dir: `FluxBrowserSetup-<ver>.exe /VERYSILENT /SUPPRESSMSGBOXES /DIR=C:\path`; uninstall with `unins000.exe /VERYSILENT`.
- Rename note: the program was called DotLane before. If `%LOCALAPPDATA%\Dotlane` holds a database, that folder
  stays the data root (`user_root`, `apps/desktop/src/main.rs:340`). The new installer does not move it.
- Not signed. Windows SmartScreen will warn until the installer is code-signed (not set up).

## Publishing

- Public site: `.github/workflows/pages.yml` publishes `site/` to GitHub Pages on each push to `main` that changes `site/`.
- Tag release: pushing a tag such as `v0.2.0` runs `.github/workflows/release.yml`. It checks the tag against the version, runs
  the tests, builds the installer and a zip, and publishes both with SHA-256 checksums. Notes come from CHANGELOG.md. `site/changelog.html` shows the same text: change both.
- Published copies find the new release by themselves ([AUTO_UPDATE.md](AUTO_UPDATE.md)), so keep the names of the two files. Never replace a file of a published release.
- Releases are not code-signed (see Installer behaviour).

## Smoke test used for 0.1.0

Silent install to a temp dir, launch with a temp `FLUX_DATA_DIR`, alive after 6 s, silent uninstall (files and shortcut removed).

## Checks for 0.2.0 (2026-12-30)

| | Size |
|---|---|
| `FluxBrowserSetup-0.2.0.exe` | 7.4 MB (0.1.0: 6.5) |
| `FluxBrowser-0.2.0-portable-x64.zip` | 7.6 MB (0.1.0: 6.2) |
| `flux.exe` | 18.2 MB (0.1.0: 14.9) |

- The checks of `ci.yml` in a clean copy of the committed files, all real-app suites (`--ignored`), `cargo audit`, `npm audit`.
- A profile made by 0.1.0 opened with 0.2.0: tabs, bookmark, history and cookie are there; the database is encrypted, in the portable copy
  not (OD-030). The portable copy starts and keeps its data beside it. `flux.exe --mcp --headless` answers.
- Not done: installing on a clean computer, and the silent update from an installed 0.1.0.
