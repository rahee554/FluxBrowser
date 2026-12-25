> Older planning record (2026-12-05). Current status: [tasks/REGISTRY.md](tasks/REGISTRY.md) and [audit/FEATURE_INVENTORY.md](audit/FEATURE_INVENTORY.md).

# Flux plan v2: one browser, Developer Mode in Settings

Status: proposed (supervisor plan, Opus). Nothing below is built yet. Work is split into tasks for builder → tester → reviewer, one task per agent, small diffs.

## 1. Product decisions

| Topic | Decision | Why |
|---|---|---|
| Public build | One browser. Single profile, normal tabs, Chrome Web Store extensions, Shields, privacy defaults. No tab-based sessions. | Requested. Keeps the public UI simple and fast. |
| Developer Mode | A Settings switch, **off by default**. Turning it on reveals developer features in the same binary. | Requested. One install, no second app. |
| Developer features | Responsive/device mode (mobile icon), DevTools, developer dock (network and console: native DevTools since OD-017), device emulation, per-tab-session (isolated) accounts, cookie import/export, fullscreen and developer shortcuts. | Requested list, plus what the audit found. |
| Extensions | Supported in both modes. "Load unpacked" stays in Developer Mode only. | Requested. |
| Automation API and MCP server | **Compile-time only** (`dev` feature). Not in the public binary at all. | Security: these let a local process drive the browser. A runtime switch would ship that surface to every public user. |
| Binaries | SUPERSEDED by OD-021 (2026-12-25): one binary `flux.exe`. Agent control and MCP are switches under Developer Mode. There is no `flux-dev`. | The attack surface is kept small by switches that are off by default and by the listener being absent while off. |

**Assumption to confirm:** tab-isolated accounts ("Isolated / Shared / Temporary" tab modes) are a Developer Mode feature. Public has no account switching, only normal tabs. If you want a simple "private window" in public, that is a separate, small task (P3-5).

## 2. Current state (from code)

- `Settings` (`apps/desktop/src/model.rs:205`) already has `dev_features: bool`, but it is only a no-op flag ANDed with the compile-time feature (`app.rs:179`). It does not gate anything in the public build.
- About 100 `cfg(feature = "dev")` sites gate IPC variants, net, automation, unpacked extensions and emulation. Those are the sites that must be split (see P2).
- The UI gates on `DEV` (`ui/src/lib/edition.ts`), a build-time constant from `VITE_EDITION`. The public UI has the sidebar and session dot hidden already.
- Settings UI: `ui/src/lib/Settings.svelte`, with sections and a `ui.settingsSec` deep link.

## 3. Settings model (target)

New, in `model.rs`, all `#[serde(default)]` so old files load:

```text
Settings
  developer_mode: bool            default false   (replaces dev_features)
  developer: DeveloperSettings
    responsive_toolbar: bool      default true when developer_mode is on
    devtools_shortcut: bool       default true when developer_mode is on
    dock: bool                    default false
    network_console_panels: bool  default false
    isolated_accounts: bool       default false   (tab-isolated sessions)
    cookie_tools: bool            default false   (import/export)
    load_unpacked_extensions: bool default false
```

Rules:
- `developer_mode = false` disables every developer sub-setting, whatever its stored value. The UI and the Rust side both check this.
- Migration (superseded by OD-021): `dev_features` and `automation` are ignored. Old settings files still load.
- Settings UI: one "Developer Mode" section at the top of Settings with a single switch. Sub-settings appear below it only when it is on. Off = the section collapses and nothing dev-only is visible.
- The IPC patch (`SettingsPatch`) gets the same fields. The public binary's patch type has no automation or MCP fields.

## 4. Tasks

### P0: blockers (do first)
| # | Task | Edition | Done when |
|---|---|---|---|
| P0-1 | Handle `DownloadStarting` in the app: set `ResultFilePath` to the Downloads folder, `Handled = true`, show progress and failures as toasts. This is the likely source of "Download Interrupted" (WebView2's default flyout). | both | A file download completes in both binaries; a failed one shows a toast. Test added. |
| P0-2 | Confirm Web Store `.crx` installs go through `ext::download_crx`, not the download path. Fix if not. | both | Install from the Extensions panel works in the running app. |
| P0-3 | Verify the spinner fix in the running app on a heavy page (ads, images). Revert to `Finished` if it is wrong. | both | Spinner stops with the page. Recorded. |

### P1: Settings and Developer Mode (core of this plan)
| # | Task | Edition | Done when |
|---|---|---|---|
| P1-1 | Add `developer_mode` and `DeveloperSettings` to `model.rs` with serde defaults. Replace `dev_features` with a one-time migration. Unit test: old file loads, new defaults are off. | both | `cargo test -p flux` passes; old settings file loads. |
| P1-2 | Add the matching patch fields in `SettingsPatch` and the IPC handler. Enforce "developer_mode off disables all sub-settings" in Rust, not only in the UI. | both | Test: setting a sub-setting while Developer Mode is off has no effect. |
| P1-3 | Build the Settings "Developer Mode" section with one switch and the collapsible sub-settings. Keep it readable: no dev controls shown when off. | both | UI build passes; Settings screenshot checked in both modes. |
| P1-4 | Replace the build-time `DEV` checks in the UI for developer features with the runtime `developer_mode` setting. Keep `DEV` only for things that must not exist in the public binary (automation, MCP). | both | `grep` of UI: no developer feature reads `DEV` alone. |

### P2: gating refactor (Rust)
| # | Task | Edition | Done when |
|---|---|---|---|
| P2-1 | Classify the ~100 `cfg(feature = "dev")` sites into two groups: **compile-only** (automation, MCP, anything that exposes control to a local process) and **runtime** (DevTools, emulation, dock, net/console, unpacked extensions, cookie tools, isolated accounts). Write the list to `docs/EDITIONS.md`. | both | List reviewed by reviewer agent. |
| P2-2 | Move runtime-group sites from `cfg(feature="dev")` to a runtime check on `developer_mode` / the sub-setting. The code is compiled into both binaries. | both | Public and dev both build; tests pass; no automation or MCP code in the public build (checked with `cargo tree` and symbol check). |
| P2-3 | Keep the compile-only group behind `cfg(feature="dev")`. | dev | `flux` binary has no automation or MCP symbols. |
| P2-4 | Remove the `isolated`/`existing`/`temporary` tab modes from the public UI and IPC. Public `new_tab` always opens a normal tab in the single profile. | public | Public UI shows no account switching; isolation test still passes in dev. |

### P3: Developer Mode features
| # | Task | Edition | Done when |
|---|---|---|---|
| P3-1 | Responsive / device toolbar button (mobile icon) in the top bar, shown only when `responsive_toolbar` is on. Reuses the existing `DeviceBar` and emulation. | both (when on) | Icon toggles a responsive viewport; width and height change the page; off = icon hidden. |
| P3-2 | DevTools shortcut (F12 and Ctrl+Shift+I) when `devtools_shortcut` is on. Opens the native DevTools for the active tab. | both (when on) | Shortcut opens DevTools only in developer mode. |
| P3-3 | Fullscreen shortcut (F11) and toggle. Available in both modes (it is not a developer feature). | both | F11 toggles fullscreen; Esc exits. |
| P3-4 | Developer dock behind its sub-setting (its network and console panels were removed later, OD-017). Lazy-loaded so the chunk is absent when off. | both (when on) | `ui/dist` public bundle contains no dock or net chunk; dev bundle does. |
| P3-5 | Optional: a "Private window" in public (one-off temporary profile). Only if you want it; not in scope otherwise. | public | Confirm with user first. |

### P4: extensions
| # | Task | Edition | Done when |
|---|---|---|---|
| P4-1 | Web Store install and update works in both binaries (depends on P0-1, P0-2). | both | Installed extension runs on a test page; update check passes. |
| P4-2 | "Load unpacked" behind `load_unpacked_extensions` (Developer Mode only). | both (when on) | Button hidden when off; works when on. |
| P4-3 | Extension management in Settings → Extensions, readable in both modes. | both | Enable, disable, remove, update tested. |

### P5: speed and smoothness
| # | Task | Edition | Done when |
|---|---|---|---|
| P5-1 | Stop per-tick work while idle. `tick()` runs every 5 s and spawns a thread for memory each time. Use one worker thread and a 15–30 s cadence when unfocused; skip `finish()` when nothing is dirty. | both | Idle CPU lower in Task Manager; perf tests still pass. |
| P5-2 | Measure new-tab cost before changing WebView2 flags or adding a warm view. | public | Timing recorded; decision logged. |
| P5-3 | Check the tab strip with 50+ tabs; virtualise or throttle re-renders if slow. | both | No dropped frames while scrolling and switching. |
| P5-4 | Confirm IPC state updates are patches on hot paths, not full snapshots. | both | Log shows patch messages during normal use. |
| P5-5 | Remove dead sidebar shortcut from the public build (`shortcuts.ts:47`, `platform.rs:47`). | public | Shortcut does nothing in public; works in dev. |

### P6: documentation
- `docs/EDITIONS.md`: rewrite around one browser plus Developer Mode, with the compile-only group listed.
- `README.md`: public feature list and a "Developer Mode" section.
- `docs/EXTENSIONS.md`: both modes; unpacked loading is Developer Mode only.
- `CHANGELOG.md`: one entry per shipped task.
- Keep this file's status column current as tasks close.

## 5. Testing gates

- Every task: builder change → tester run (`cargo test -p flux`, `cargo clippy -- -D warnings`, UI build) → reviewer read.
- Session isolation (`cargo test -p flux --test e2e -- --ignored`) runs after any change that touches sessions or profiles (P2-4, P1-4).
- Public binary check after P2-3: no automation or MCP symbols in `flux.exe`.
- A task is done only with a test, a measurement, or a recorded manual check. Opus verifies the diff before marking it done.

## 6. Order and dependencies

1. P0-1, P0-2, P0-3 (blockers; extensions depend on them).
2. P1-1 → P1-2 → P1-3 → P1-4 (settings and switch).
3. P2-1 (classification) → P2-2 → P2-3 → P2-4.
4. P3-1 … P3-4 and P4-1 … P4-3 (features, in parallel after P2-2).
5. P5 (speed), then P6 (docs).

## 7. Decisions (confirmed by user)

1. Tab-isolated accounts are **Developer Mode only**.
2. Public **has a Private window**, like other browsers (P3-5 is now in scope).
3. **F11 fullscreen is basic**: in both editions, always on.
4. **Everything in public also works in Developer Mode.** Developer Mode is a superset: turning it on never removes or changes a public feature.
