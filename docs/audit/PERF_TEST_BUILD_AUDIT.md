# Performance, test and build audit

Date: 2026-12-05. Read-only audit; nothing built or run. Existing task IDs are from `docs/audit/2026-11-30-backlog-audit.md` (D-xx defects, A-x tasks). Figures quoted are from `docs/PERFORMANCE.md` and `benchmarks/results/`, not re-measured.

## (a) Performance

### a1. Existing measurement code

| Code | What it measures | Full WebView2 tree? |
|---|---|---|
| `apps/desktop/tests/bench.rs` (`benchmarks`, `memory_saver`; `#[ignore]`, needs `--features dev`, release, desktop session) | Cold/warm start (spawn to automation API ready, to first tab loaded), memory at 1 and 10 tabs, tab switch round trip via `activate_tab`, idle CPU 10 s, suspend wake. Writes `benchmarks/results/<date>.md` | Yes: `tree(pid)` plus `scripts/proc-tree.ps1` sums working set and CPU over the root and all descendants, and `mem()` also reads the app's own metric |
| `scripts/proc-tree.ps1` | JSON `{n, ws_mb, cpu_s}` over a root PID and all children (CIM parent walk) | Yes, but working set, not private bytes |
| `scripts/machine-info.ps1` | CPU, RAM, Windows build, WebView2 runtime version | n/a |
| `apps/desktop/src/procs.rs` (task manager sampler, docs/MEMORY.md) | Toolhelp walk, private working set (`PROCESS_MEMORY_COUNTERS_EX2`), CPU times, renderer-to-tab mapping, `end_process` allow-list | Yes (all WebView2 descendants), private working set, off the UI thread |
| `apps/desktop/src/perf.rs` | Pure policy: memory-saver stages Normal/Low/Suspended (`target_stage`), `TRIM_EVERY` 600 s, `SCAN_EVERY` 60 s, cache cleaning helpers | Policy only, no measurement |
| `platform::app_mem_mb`, `platform::browser_mem_mb` (called from `app.rs:tick`) | Live metrics shown in UI (`metrics.browser_mem_mb`) | Tree walk in-process; PERFORMANCE.md says it tracks the external figure within about 6 percent |
| `apps/desktop/tests/e2e_mem.rs` | Real-app memory behaviour test (needs dev feature and desktop; ignored) | Via automation API; not a benchmark |
| `startup:` log marks (`main.rs:51`, `app.rs:971`) | ms since process start per phase | n/a |

Caveats already recorded: working set double-counts shared pages (over-reports); no comparison against other browsers; local fixture pages only; no battery or real-world sites; wake time is for a tiny page. Benchmarks use the dev binary (automation API), so the figures are dev-edition numbers, not `flux.exe`. Not measured anywhere: install size on disk (only exe size), disk I/O, GPU, per-process private memory in the benchmark.

### a2. Recorded numbers (`benchmarks/results/`: `2026-11-03.md`, `-baseline.md`, `-after.md`, `2026-11-04-editions.md`)

One machine (i9-10850K, 31.9 GB, Win11 26300, WebView2 156.0.4314.58), 3 iterations, median:
cold start to API ready 1076 ms, to first tab 1283 ms; warm 939 / 1139 ms (outlier 5.5 s); 1 tab 425 MB / 8 processes; 10 tabs shared session 945 MB / 17 processes; tab switch 33 ms (2-39); idle CPU 10 tabs 4.9 percent of one core (2.4-7.7); suspend wake 228 ms. Release exe: `flux.exe` 9.71 MiB, `flux-dev.exe` 10.31 MiB. The "after" pass concluded all deltas were inside run-to-run noise. Startup timeline: chrome UI ready about 420-550 ms after process start; 350-440 ms is synchronous WebView2 environment plus chrome view creation in `App::new`.

Note the app log shows launches where "chrome UI ready" never appears (D-02), so cold-start numbers do not cover that failure mode.

### a3. Idle work (event loop, `main.rs:295-329`, `app.rs:485`)

- Loop is `ControlFlow::WaitUntil(min(next 5 s tick, flush_due))`: no busy polling. Flush debounce 150 ms (`FLUSH_EVERY`) only when dirty.
- Every 5 s `tick()` does: `apply_suspension` (pure state), `platform::app_mem_mb()`, spawns a new OS thread per tick to walk the process tree (`platform::browser_mem_mb`, Toolhelp snapshot of all system processes), `perf_tick`, `ext_tick`, `save_window`, `finish` (state push). That is a thread spawn plus full system process snapshot every 5 s even when the window is hidden or idle. Candidate: sample only when the task manager or metrics UI is visible, or every 30 s (PROPOSED, not measured).
- Idle CPU 4.9 percent of one core with 10 tabs is mostly WebView2 renderers, but the share attributable to the tick is unmeasured. A measurement with 0 tabs after a blank page would separate them.

### a4. Suspension design

Three-stage memory saver (`perf.rs`: Normal, Low after `trim_s`, Suspended after `freeze_s`) on top of the older `apply_suspension` (`browser.rs:869`): presets eco (3 live, 5 min), balanced (6 live, 20 min), performance (15, off); pinned and playing tabs are exempt; a tab can be suspended after 60 s idle when live count exceeds the cap (`browser.rs:881,889`). Suspend destroys the WebView and keeps metadata; wake recreates from the stored URL (page state lost by design; D-01). Memory pressure path suspends on demand (`app/perfcmd.rs`). Open issue: idle snapshot of 90 bytes freed about 0 MB (D-01 evidence). Policy values exist in code, but the docs still say "planned" in places (PERFORMANCE.md presets table).

### a5. Proposed measurable targets (PROPOSED, no target is confirmed by the owner)

Method for all rows: release build of the public `flux.exe` (not dev), same machine, same Windows build and WebView2 runtime, no other apps, 1 warm-up plus 10 runs, report median and range, machine-info header, commit hash. For comparison run Edge, Chrome and Brave with a fresh profile, default settings, same URLs (local fixture server first, then a fixed list of 5 real sites), whole process tree from the launcher PID plus any processes sharing the profile or `--user-data-dir`. Prefer private working set (as `procs.rs`) and also report working set for continuity with old results.

| Metric | PROPOSED target | How to measure | Comparison |
|---|---|---|---|
| Cold start (first launch after reboot or cache flush) to window visible and to chrome UI ready | UI ready below 800 ms, no failed launches in 20 | `startup:` log marks plus an external stopwatch from `Start-Process` to first window via `Win32 EnumWindows` poll; needs a public-build hook-free method (log marks only) | Time to first window paint, others measured by UI Automation window appearance |
| Warm start (second launch) | Below 600 ms to UI ready | Same, repeated | Same |
| Idle CPU, window open, 1 blank tab, 60 s | Below 0.5 percent of one core for the whole tree | `proc-tree.ps1` cpu_s delta over 60 s, divided by wall time | Same on each browser |
| Idle CPU 10 tabs, 60 s | Below 3 percent | Same | Same |
| Memory, 1 tab (about:blank and one fixed page), whole tree, private WS | Below 300 MB private, at or below Edge | `proc-tree.ps1` extended with private bytes, after 30 s settle | Whole tree for each browser |
| Memory, 10 tabs, whole tree | At or below Edge/Chrome with default settings | Same, 10 fixed URLs, 60 s settle | Same; record process counts |
| Memory after 10 tabs idle 10 min (memory saver on) | At least 30 percent below the 10-tab figure | Same, with perf preset recorded | Edge sleeping tabs, Chrome Memory Saver |
| Tab create latency | p95 below 150 ms to first paint of blank page | Add a native timer around create to `NavigationCompleted` (log); bench via automation | Chrome DevTools protocol timing (best-effort) |
| Tab switch latency | p95 below 50 ms for live tabs, below 400 ms for a suspended wake | Existing bench (`activate_tab`), plus public-build log timer | Not directly comparable; report as own trend |
| Install size | Installer under 15 MB, installed under 40 MB excluding WebView2 | `dist/FluxSetup-*.exe` size; `Get-ChildItem` sum of install dir | Edge/Chrome/Brave installed sizes from disk |

Gaps to close first: the benchmark harness requires the dev binary, so a public-build measurement path (log marks or an external UI Automation probe) is missing; no private-bytes column in `proc-tree.ps1`; no comparison harness at all.

## (b) Tests

### b1. Rust unit tests (`#[test]` counts from grep; includes tests in the same file as code)

apps/desktop/src: browser.rs 13, net.rs 12, perf.rs 8, shield.rs 8, app/sessionio.rs 7, ipc.rs 6, procs.rs 5, webviews.rs 5, pagectl.rs 4, store.rs 4, app.rs 3, ext/mod.rs 3, ext/crx.rs 2, ext/manifest.rs 2, model.rs 2, platform.rs 2, app/netcmd.rs 1, app/shieldcmd.rs 1, assets.rs 1, automation.rs 1, main.rs 1. Total about 92 in src (backlog doc says 62 as of an earlier run; recount differs because grep counts every attribute, including `#[ignore]`d ones and may miss helper generators; not re-run). No tests: `cookie.rs`, `ext/wv.rs`, `shield/webview.rs`, `app/perfcmd.rs`, `app/extcmd.rs`, large parts of `platform.rs` and `webviews.rs` (WebView2-bound).

### b2. Integration and e2e (`apps/desktop/tests`, all `required-features = ["dev"]`, all `#[ignore]` or desktop-bound)

| File | Tests | Needs |
|---|---|---|
| e2e.rs | 1 (large, session isolation scenarios) | dev build, `ui/dist-dev`, desktop session, WebView2, fixture server |
| e2e_io.rs | 1 | same; session export/import round trip |
| e2e_net.rs | 1 | same; network capture, rules, HAR |
| e2e_shield.rs | 1 | same; Shields with fixture lists |
| e2e_shield_real.rs | 1 | same plus internet (real filter lists) |
| e2e_cache.rs | 1 | same; cache cleaning |
| e2e_ext.rs | 2 | same; extension load/sync, fixtures in `tests/fixtures` |
| e2e_mem.rs | 1 | same; memory saver behaviour |
| bench.rs | 2 (`benchmarks`, `memory_saver`) | release build, desktop |

Each e2e function bundles many scenarios, so a failure gives coarse localisation. None runs in CI by default (`ci.yml` e2e job is manual `workflow_dispatch`, and only runs `--test e2e`, not the other seven).

### b3. Other crates and UI

`crates/flux-mcp`: 2 unit tests in `src/main.rs`, 1 stdio integration test (`tests/stdio.rs`, needs the dev app). UI: no test runner or test files (`ui/package.json` has only dev, build, build:dev, dev:dev, check); `svelte-check` is the only gate.

### b4. Gaps by risk

1. High: public (non-dev) build has no automated real-app test at all; all e2e use the dev binary and automation API. Chrome-UI-ready failure (D-02), idle-reload (D-01), background spinner (D-03) have no test.
2. High: session isolation e2e exists but is not in CI; CLAUDE.md says any session code needs a test.
3. High: untrusted-input parsers (`zip` extraction path traversal, CRX3 verify, `ico`, adblock list parse) have only 2-3 unit tests each in `ext/*`; no malformed-input or fuzz cases visible.
4. Medium: downloads handler (P0-1) has no test; `cookie.rs` untested; IPC origin/shape validation has 6 tests in `ipc.rs` against many commands.
5. Medium: no UI unit or component tests; mock backend (`ui/src/lib/mock.impl.ts`) can drift from `types.ts`/`docs/IPC.md`.
6. Low: `bench.rs` skips (does not fail) in debug, so a CI run proves nothing about performance; no regression threshold anywhere.

## (c) Build and release

### c1. Scripts (`scripts/`)

- `_common.ps1`: shared helpers (`Fail`, `Step`, `Run`, `Test-Prereqs`, `Install-Ui`).
- `setup.ps1`: check prerequisites, `npm ci` in `ui/`, `cargo fetch --locked`.
- `build.ps1`: ui build plus cargo build (debug; `-Release`; `-Installer` calls build-release).
- `build-release.ps1`: per-edition release pipeline (ui build, `cargo build --release`, stage in `dist\stage-<edition>`, Inno Setup installer into `dist\`); `-Edition general|dev|both`, `-SkipInstaller`.
- `check.ps1`: gate: fmt, clippy (general and dev, `-D warnings`), tests (both), svelte-check, ui build; `-E2E` adds ignored e2e and MCP stdio tests.
- `dev.ps1`: runs ui watch build plus the app; `-Automation`, `-DataDir`, `-Fixtures`; cleans up child processes.
- `ui-dev.ps1`: Vite dev server with mock backend (design only, no native shell).
- `machine-info.ps1`: machine spec Markdown bullets for benchmark reports.
- `proc-tree.ps1`: JSON process-tree totals (WS, CPU) for a root PID.

### c2. Installer, profiles, CI, signing, update

- `installer/flux.iss` (Inno Setup 6): per-user install to `{localappdata}\Programs\<Title>`, `PrivilegesRequired=lowest`, lzma2 solid, x64 only, two editions with separate AppId and data dir, checks WebView2 runtime via registry (`[Code]`), `CloseApplications=yes`. Output `dist\FluxSetup-0.1.0.exe` exists (Nov 4). `AppPublisher=Flux`.
- Cargo release profile: `lto = "fat"`, `codegen-units = 1`, `opt-level = 3`, `strip = true`; no `panic = "abort"` (unwinding kept; possible small size and speed gain, owner/engineer call). Dev profile: argon2/blake2/chacha20/poly1305 at opt-level 3 only.
- CI `.github/workflows/ci.yml` (windows-latest): rust job (fmt, clippy general and dev, tests general and dev), ui job (`npm ci`, `check`, `build`), build job (release builds of `flux`, `flux-dev`, `flux-mcp`, uploads artifacts, no installer), manual e2e job (only `--test e2e`). Plus `dependabot.yml`. No release workflow, no dependency audit, no benchmark job, no tag-triggered publish. `repository` in Cargo.toml is `OWNER/flux` placeholder.
- Signing: none. No `signtool` or `SignTool=` in the `.iss` or `build-release.ps1` (confirmed by 2026-11-30-backlog-audit.md 1.1). Unsigned installer triggers SmartScreen. Release signing material must never enter the repo (CLAUDE.md); needs a CI secret or manual local signing step: owner decision.
- Auto-update: none. No updater code, no update channel, no update check. WebView2 runtime is evergreen and updated by the system; the app binary is not. `README.md:107` still says the installer is not done (D-09).
- UI asset delivery: `assets.rs` reads `ui/dist` (`dist-dev` for dev edition) from disk next to the exe, no embedding ("ponytail" comment). `FLUX_UI_DIR` override works in debug only.

### c3. Hot-reload story

- `scripts\ui-dev.ps1` (`npm run dev`): Vite with HMR in a normal browser using `mock.ts` / `mock.impl.ts` as backend. Gives instant feedback for layout and styling only; no native behaviour, no real IPC, no WebView2.
- `scripts\dev.ps1`: Vite build in watch mode writes `ui/dist`, app serves it from disk through `flux://ui/`. UI changes need a rebuild (automatic in watch mode) and a chrome-view reload or app restart; no HMR in the real shell.
- Rust changes (`apps/desktop/src/**`, `Cargo.toml`): need `cargo build` and an app restart; no Rust hot reload.
- IPC contract change: doc `docs/IPC.md`, then `ui/src/lib/types.ts` and `apps/desktop/src/ipc.rs`: needs both a UI rebuild and a Rust rebuild and restart; mock backend must be updated by hand.
- Edition switch: `npm run build` vs `npm run build:dev` both write different folders (`dist` vs `dist-dev`) per `assets.rs`; CLAUDE.md quick-loop note says "both write `ui/dist`", which conflicts with `assets.rs:12` (dist-dev for dev). Doc inconsistency to resolve.
- Settings file changes: need app restart (loaded at start; `#[serde(default)]` keeps old files valid).

## Top findings

1. The 5-second tick spawns a thread plus a full system process snapshot even when idle (candidate idle-CPU/wakeup saving, unmeasured).
2. Benchmarks use the dev binary and working set only; no public-build, private-memory or cross-browser harness exists.
3. No e2e or benchmark runs in CI; only the manual job runs `e2e`, none of the other seven e2e files.
4. No signing, no auto-update, no release workflow, no cargo-deny/audit; `rsa` 0.9 advisory likely.
5. Doc conflicts: CLAUDE.md `ui/dist` vs `dist-dev`; README installer status; PERFORMANCE.md presets still labelled planned.
