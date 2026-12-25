# Live verification - 2026-12-05

Real runs of both builds on the owner's Windows 11 machine. The dev build was driven through the `flux` MCP
server (automation API). The public build has no automation by design, so it was driven with window-scoped
keyboard/mouse input, and each step was captured with PrintWindow (screenshots kept outside the repo, in the
session scratchpad). Debug builds from the current working tree, including the owner's uncommitted changes.

## Dev build (`--features dev`)

| Check | Result | Evidence |
|---|---|---|
| Launch, chrome UI | PASS | Window "Flux Dev"; startup marks in `FluxDev\logs\flux.log`, app ready 1110 ms |
| Automation API bind | PASS: 127.0.0.1 only | log: `automation API on 127.0.0.1:63930` |
| Navigate + page text | PASS | example.com text read |
| **Session isolation** (cookies + localStorage, 2 sessions, re-opened in new tabs) | **PASS** | alice `qa_c=9px8` / bob `qa_c=ebwk`; each kept its own value on 2nd run, never saw the other |
| Shields on cnn.com | PASS: ads blocked, page renders | doubleclick, adsafeprotected, stickyadstv, btloader → `ERR_BLOCKED_BY_CLIENT` |
| Network capture | PASS | 76 requests recorded, failure filter works |
| Console capture | PASS | errors read |
| Tab screenshot | PASS | PNG saved under `FluxDev\screenshots` |
| Main menu | PASS | Settings, Sidebar, Extensions, Task manager, Search tabs, Theme, Tab mode, Performance mode, Focus mode, Developer dock, Developer features |
| Settings (Ctrl+,) | PASS | opens |
| Settings → Developer | Old model only | two checkboxes "Developer features (DevTools)" and "Automation"; **no Developer Mode switch**; dock/device/sidebar visible regardless of the checkbox |

## Public build (no features)

| Check | Result | Evidence |
|---|---|---|
| Launch | PASS | Window "Flux"; `chrome UI ready at 1307.1 ms` (cold start, debug build) |
| Address bar → wikipedia.org | PASS | page loads; lock icon; favicon in tab |
| Ctrl+T new tab | PASS | second tab |
| Ctrl+F | UI PASS | find bar appears (search is a `window.find` stub per inventory) |
| F11 fullscreen | **ABSENT** | window size unchanged (as inventory said) |
| Settings → sections | Appearance, Tabs, Performance, Privacy & Shields, Network, Extensions, About | **No Developer section: Developer Mode cannot be enabled in the public build** |
| New-tab page | **Defect** | solid black `about:blank`, no new-tab content (new: LV-03) |
| Session chip "S" in toolbar | **Defect (D-06 confirmed)** | account UI visible in public |
| Shutdown | PASS | `shutdown took 335.9 ms (0 browser process(es) still alive)` |

## New findings

| ID | Sev | Finding | Evidence |
|---|---|---|---|
| LV-01 | High | `cargo build/test --features dev` rebuilds `target/debug/flux.exe` **as a dev binary** (same `src/main.rs` for both bins), so the public exe name can contain dev features (window title "Flux Dev", PID 48412). A release flow that runs a dev build after the public one could ship dev features | `apps/desktop/Cargo.toml` bins at lines 14-22; observed exe title |
| LV-02 | Medium | `flux-mcp` reads `automation.json` from `%LOCALAPPDATA%\Dotlane`, but the dev edition writes it to `FluxDev`, so `launch_browser` fails ("automation.json never became usable"); `.mcp.json` sets no `FLUX_DATA_DIR` | `crates/flux-mcp/src/main.rs:16-25`, `.mcp.json` |
| LV-03 | Medium | Public new tab is a black `about:blank` (no new-tab page) | screenshot pub-02, pub-k-ctrlF |
| LV-04 | Medium | Toolbar memory chip shows main process only: **64 MB shown vs 1,424 MB working set / 1,071 MB private** for the whole 16-process tree (7 tabs, 3 sessions, cnn.com) | process-tree measurement during run |
| LV-05 | Low | Shields counters disagree: toolbar badge 14 vs `shield_status.total_blocked` 6 at the same moment; network log shows more blocked requests than either | MCP output + screenshot |
| LV-06 | Info | Retracted: "no log written" was Windows not refreshing LastWriteTime on an open file; logs are written correctly | log contents |

Not tested live (needs owner or longer runs): extension install, downloads, tab sleeping after 20 min (D-01),
background-tab spinner (D-03), crash recovery, installer, 150% scaling.
