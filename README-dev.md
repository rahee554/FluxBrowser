# Flux: Developer Mode and AI Agent Control

For the public browser, see [README.md](README.md). There is one browser: `flux.exe`. Developer Mode is a Settings
switch, off by default. It never removes or changes a public feature. Decision: [OD-021](docs/decisions/OD-021-one-browser-agent-control.md).

## Turn it on

1. Open Settings > Developer. Turn on **Developer Mode**.
2. A **Dev** button appears at the right of the tab strip. It opens a menu with every developer switch and
   **Turn off Developer Mode**.
3. Turn on the features you need, one by one. Each feature has its own switch.

Turning Developer Mode off turns every developer feature off.

## Developer switches

Each switch is off by default. `Settings::effective()` in `apps/desktop/src/model.rs` returns all of them off while
Developer Mode is off.

| Switch | What it does |
|---|---|
| DevTools | Native WebView2 DevTools (Elements, Network, Console). No Flux copy. |
| Developer dock | Dock with request rules, conditions and cookies. |
| Device mode | Responsive and device emulation bar. |
| Request rules | Network request rules. |
| Cookie tools | Cookie tools for a tab's session. |
| User agent per tab | Per-tab user agent and proxy. |
| DNS server per tab | One tab asks another DNS server, with cookies of its own. |
| Isolated sessions | A tab with its own cookies, storage and sign-ins (each session is its own WebView2 profile). |
| Load unpacked extensions | Load an unpacked extension folder. |
| AI Agent Control | Local automation API and MCP access. See below. |

Settings keys for each switch: see `apps/desktop/src/model.rs`.

## AI Agent Control

AI Agent Control is `developer.agent_control`. It is off by default.

- **On:** the browser starts a local automation API on `127.0.0.1` on a random port. Each run gets a new random
  token. The port and token are written to `<data root>\automation.json`. Every command is logged once (no values)
  to `<data root>\logs\automation.log`.
- **Off:** no listener, no `automation.json`, no extra memory. Open connections are refused at once. No restart
  needed.
- Agents cannot turn on Developer Mode or any developer switch. Only the owner does that in Settings.
- The API accepts connections from this PC only. Never bind it beyond `127.0.0.1`.

## MCP server (for AI agents)

The MCP server is the same exe, run with `--mcp` (stdio). It is a thin bridge to the automation API.
AI Agent Control must be on first.

Claude Code setup:

```powershell
claude mcp add flux -- "<path>\flux.exe" --mcp
```

Use `flux.exe` from the installer. From a source build, use `target\...\flux.exe` instead (same program,
same flags). Settings > Developer shows this command with a **Copy** button.

Tools include: `launch_browser`, `open_tab`, `navigate`, `eval_js`, `get_page_text`, `screenshot`, `snapshot`,
`console_logs`, `multi_session_test`. Full list: [docs/MCP.md](docs/MCP.md). The MCP code is a library in
`crates/flux-mcp`, called from `apps/desktop/src/main.rs`.

Security: `eval_js` runs with that session's cookies and storage. It has full access to logged-in sessions.
Page content returned to an agent is untrusted data.

## Test with a separate profile

`FLUX_DATA_DIR` moves the data folder. Use a throwaway folder for tests or separate agent profiles.

```powershell
$env:FLUX_DATA_DIR = "C:\temp\flux-test"
$env:FLUX_AUTOMATION = "1"    # this profile starts with Developer Mode and AI Agent Control on
flux.exe
```

`FLUX_AUTOMATION=1` is ignored for the normal profile (`%LOCALAPPDATA%\FluxBrowser`).

An old `%LOCALAPPDATA%\DotlaneDev` folder from the earlier two-build setup is not used. Leave it alone.

## Build and run

```powershell
scripts\dev.ps1                 # debug build and UI watcher
scripts\dev.ps1 -Automation -DataDir <folder>   # AI Agent Control on, separate data folder
cd ui; npm run build; cd ..     # UI build to ui/dist
```

## Tests

```powershell
scripts\check.ps1                                              # fmt, clippy, tests, svelte-check, UI build
scripts\check.ps1 -E2E                                         # plus real-app tests
cargo test -p flux --test e2e -- --ignored                  # session isolation
cargo test -p flux-mcp --test stdio -- --ignored            # MCP end to end
```

The `--ignored` tests launch the real app. They need WebView2 and an interactive desktop session.

## More

- Doc map: [docs/README.md](docs/README.md)
- Editions (one browser): [docs/EDITIONS.md](docs/EDITIONS.md)
- Network panel: [docs/NETWORK.md](docs/NETWORK.md) · MCP: [docs/MCP.md](docs/MCP.md)
