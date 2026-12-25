# Developer Mode in one browser

Owner decisions: [OD-021](decisions/OD-021-one-browser-agent-control.md) (one browser, agent control and MCP under
Developer Mode, approved 2026-12-25) and [OD-003](decisions/OD-003-developer-mode-shape.md) (Developer Mode is a
Settings switch; its automation part is superseded by OD-021). Product rules: [CLAUDE.md](../CLAUDE.md)
("Product rules").

This file is the owner of the Developer Mode model. It says what the target is. Feature status lives only in
[audit/FEATURE_INVENTORY.md](audit/FEATURE_INVENTORY.md). Task status lives only in [tasks/REGISTRY.md](tasks/REGISTRY.md).
Anything not built yet is marked **planned** with its registry ID. A row marked "(built)" has code; its runtime
Developer Mode switch may still be planned (see the registry).

## Model

- **One browser.** The installer ships it as `flux.exe` (source build: `flux.exe`). One data folder
  (`%LOCALAPPDATA%\FluxBrowser`), one installer, one UI build (`npm run build` writes `ui/dist`). There is no separate dev build.
- **Public features** are always on. Turning Developer Mode on never removes or changes a public feature (CLAUDE.md).
- **Developer Mode** is a Settings switch, off by default. Under it every developer feature has its own switch.
  Switches are off by default.
- **Developer Mode menu:** when Developer Mode is on, a **Dev** button at the right of the tab strip opens a menu with
  all the switches and **Turn off Developer Mode**.
- **Agent control** is one of the developer switches (`settings.developer.agent_control`, default off). See below.
- **Runtime gating:** `Settings::effective()` in `apps/desktop/src/model.rs` returns every developer setting as off
  while Developer Mode is off, except WebView2's own DevTools (`DeveloperSettings::public()`, OD-025). Rust enforces it;
  the UI only hides controls.

## Public vs Developer Mode

| Area | Public | Developer Mode (own switch) | Task |
|---|---|---|---|
| Tabs, groups, shortcuts | yes | yes | see FEATURE_INVENTORY |
| Workspaces | state exists; UI is dev-only today | yes | OD-016, CORE-8 (planned) |
| Accounts (sessions) | no tab-isolated sessions (product rule). Public account UI is removed in P2-4 | Isolated sessions (one per tab if wanted) | P2-4, P2-5, OD-001, OD-008 (planned) |
| Private window | yes | yes | P3-5, OD-006 (planned) |
| F11 fullscreen | yes | yes | P3-3 (built; Esc and key press not yet live-checked) |
| Shields, smart cache cleaning, memory saver | yes | yes | [PERFORMANCE.md](PERFORMANCE.md), [MEMORY.md](MEMORY.md) |
| Extensions (Web Store, .crx/.zip) | yes | yes | [EXTENSIONS.md](EXTENSIONS.md), OD-005 |
| Load unpacked extensions | no | Load unpacked extensions | P4-2 (planned) |
| Session backup and restore | yes; cookies excluded unless Developer Mode (OD-012, PROPOSED) | yes, cookies included | SEC-12, OD-012 (planned) |
| Native DevTools (Inspect, F12, shortcuts), docked or in a window | yes (OD-025; `DeveloperSettings::public()` in `model.rs`) | DevTools switch, on by default; turning it off disables them | DEV-4 |
| Page right-click menu, Inspect included | yes (OD-025) | yes | UI-5 |
| User agent: overall, saved, per site or path | yes (Settings; OD-025) | per tab and per session | UA-1 |
| DNS over HTTPS server of your choice (after restart) | yes (OD-025) | yes | NET-1 |
| "Add to Flux" button in the Chrome Web Store page | yes (OD-025) | yes | EXT-10 |
| Request interceptor (hold, change, answer requests) | no | Request rules switch; also for agents (OD-025) | DEV-5 |
| Responsive toolbar (device mode) | no | Device mode | P3-1 (planned) |
| Developer dock | no | Developer dock | P3-4 (planned) |
| Network and Console | no | in WebView2's own DevTools; Flux has no panels of its own | [OD-017](decisions/OD-017-native-webview-first.md) |
| Cookie tools | no | Cookie tools | P2-2 (planned) |
| Device emulation, per-tab User-Agent, per-session proxy | no. Only a global proxy in Settings (user agents: see above) | User agent per tab (and proxy) | P2-2 (planned) |
| Request rules and conditions | no | Request rules | P2-2 (planned) |
| Automation API and MCP server | no; off by default | Agent control | OD-021; MCP-3, MCP-4 |
| Debugging port for outside Playwright scripts | no; off by default | Debugging port | OD-022; MCP-5 |

Defaults: every switch is off. OD-003 proposed other defaults for some switches; OD-021 does not change the
"off by default" rule.

## Agent control and MCP (OD-021)

- **Agent control** is `settings.developer.agent_control`, default off.
- **On:** the browser starts the local automation API on `127.0.0.1` on a random port. Each run gets a new random
  token, written to `<data root>\automation.json`.
- **Off:** no listener, no `automation.json`, no extra memory. Open connections are refused at once. No restart
  needed.
- Agents cannot change `developer_mode` or any developer switch.
- **MCP server:** the same exe, `flux.exe --mcp` (stdio). Settings > Developer shows the setup command with a
  Copy button. Code: `crates/flux-mcp` (library), called from `apps/desktop/src/main.rs`.
- **Playwright:** Flux has its own Playwright-style engine (MCP-4). Outside Playwright and Puppeteer scripts can attach
  through a separate switch, `developer.debug_port`, off by default (OD-022, [MCP.md](MCP.md#playwright-and-puppeteer-scripts)).

## Settings keys

| Key | What it does now |
|---|---|
| `developer_mode` | Developer Mode switch. Off by default. |
| `developer.*` | One switch per developer feature. All off by default. Names: see `apps/desktop/src/model.rs`. |
| `Settings::effective()` | Returns developer settings when `developer_mode` is on, else `public()` (only the DevTools switch on). |
| `dev_features` | Ignored. Old settings files still load. |
| `automation` | Ignored. Old settings files still load. Agent control is `developer.agent_control`. |

Settings files stay backward compatible: new keys use `#[serde(default)]`.

## Test profile

`FLUX_DATA_DIR` moves the data root. `FLUX_AUTOMATION=1` works only together with `FLUX_DATA_DIR` pointing at
another folder than the normal one. That profile starts with Developer Mode and Agent control on. The normal profile
ignores it. An old `%LOCALAPPDATA%\DotlaneDev` folder is not used.

Installers and release steps: [RELEASE.md](RELEASE.md).

## Checks

- `scripts\check.ps1`: fmt, one clippy run, one test run, svelte-check, UI build.
- `scripts\check.ps1 -E2E`: plus real-app tests (`cargo test -p flux --test e2e -- --ignored`, no features).
- A unit test checks that agent control is off by default and only turns on under Developer Mode.
- `scripts\dev.ps1`: debug build with the UI watcher. `-Automation` starts it with agent control on and needs
  `-DataDir`.
