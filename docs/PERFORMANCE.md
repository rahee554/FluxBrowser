# Performance

Status: first measured results recorded below (2026-11-03, one machine). Do not quote figures that are not in this file.

## Principles

- Don't load all tabs at startup. Metadata is restored; WebViews are created on activation.
- Don't recreate WebViews when regrouping or reordering.
- Don't block the event loop.
- No fabricated per-tab numbers. Tab memory (task manager, hover card) is per process and says when tabs share it.

## Policy presets (planned)

| Preset | Max live WebViews | Inactivity before suspend |
|---|---|---|
| eco | 3 | 5 min |
| balanced | 6 | 20 min |
| performance | 15 | off |

Pinned tabs are exempt from suspension. Suspension destroys the WebView and keeps tab metadata.

## Metrics panel (planned)

- App memory (MB)
- Browser process memory (MB)
- Live WebView count
- Tab and session counts

Metrics are app-wide. No per-tab memory figures are shown.

## Benchmark methodology (planned)

Record every result with:

1. Build: `cargo build --release`, commit hash, Wry/Tao/WebView2 runtime versions.
2. Machine: CPU, RAM, Windows build, display scale.
3. Scenario: number of tabs, number of sessions, URLs (local fixture server preferred), actions performed.
4. Procedure: fixed warm-up, N repeated runs, median and range reported, not single runs.
5. Measured values: startup to first paint, memory at idle with N live WebViews, time to activate a suspended tab.
6. Tool: a script or harness committed to the repo so the run can be repeated.

Claims in README, release notes, or UI copy must link to a recorded result.

## Results

Release build (fat LTO, codegen-units=1),
3 iterations, median (range), local fixture server, performance preset.

Machine: Intel Core i9-10850K (10C/20T), 31.9 GB RAM, Windows 11 Pro build 26300.9818, WebView2 runtime 156.0.4314.58.

| Metric | Median | Range |
|---|---|---|
| Cold start, spawn to automation API ready (empty data dir) | 1076 ms | 791-1086 |
| Cold start, spawn to first tab loaded | 1283 ms | 976-1300 |
| Warm start, spawn to API ready | 939 ms | 818-5490 (one slow outlier) |
| Warm start, spawn to first tab loaded | 1139 ms | 1003-5699 |
| Memory, 1 tab (flux + WebView2 process tree working set) | 425 MB, 8 processes | 422-471 |
| Memory, 10 tabs, 1 shared session | 945 MB, 17 processes | 941-1000 |
| Memory, 10 tabs, 10 isolated sessions | 995 MB, 17 processes | 995-996 |
| Tab switch (activate_tab round trip) | 33 ms | 2-39 |
| Idle CPU, 10 tabs, 10 s | 4.9 % of one core | 2.4-7.7 |
| Suspend wake (activate suspended tab to page loaded) | 228 ms | 153-272 |

Caveats: working set counts shared pages once per process, so the sums over-report real private memory. Wake time is for a
tiny local page. Tab-switch time includes the automation round trip. Not measured: comparison against Edge or other browsers,
real-world sites, battery/power. The app's own `metrics.browser_mem_mb` (same process-tree walk, in-process) tracks the
external measurement within about 6 percent (e.g. 399 vs 425 MB incl. the 26 MB host process at 1 tab).

Reproduce: `cargo test --release -p flux --test bench -- --ignored --nocapture` (`BENCH_ITERS` sets iterations; writes
`benchmarks/results/<date>.md`; needs a desktop session). Uses `scripts/proc-tree.ps1` and `scripts/machine-info.ps1`.

## Speed pass (2026-11-03): baseline vs after

Same machine, 3 iterations, median (range). Baseline = code before the speed changes (shortcut map and shield wait excepted).

| Metric | Baseline | After |
|---|---|---|
| Cold start, spawn to API ready | 944 ms (777-1142) | 895 ms (786-911) |
| Cold start, spawn to first tab loaded | 1124 ms (1047-1584) | 1213 ms (1088-1261) |
| Warm start, spawn to API ready | 491 ms (467-15025, one outlier) | 632 ms (443-945) |
| Warm start, spawn to first tab loaded | 794 ms (625-15523) | 886 ms (613-1279) |
| Memory, 1 tab | 446 MB | 447 MB |
| Memory, 10 tabs shared | 971 MB | 989 MB |
| Tab switch round trip | 23.5 ms | 18.9 ms |
| Idle CPU, 10 tabs | 5.6 % | 4.8 % |
| Suspend wake | 162 ms | 129 ms |

Reading: all differences are inside the run-to-run range (single machine, 3 iterations, other processes active); no speed claim
is made. Kept because they are free or correctness: `tab_patch` (replaces a full state JSON per title/loading event once the UI
opts in), immutable caching of hashed UI assets and a cached UI directory lookup, the bounded Shields engine wait.

Startup timeline (`startup:` lines in flux.log, ms since process start; cold / warm): state loaded 15 / 3, window created
46 / 31, first tab view created 486 / 386, chrome UI ready 554 / 422. About 350-440 ms of the budget is synchronous WebView2
environment + chrome view creation inside `App::new`; SQLite open + load is 3-15 ms, the profile sweep and the Shields engine
load already run on background threads. Nothing left to defer without touching WebView2 itself.

Shields on first load: the engine is deserialized from `shield/engine.bin` on a worker thread. Before this change a request issued
before it finished passed unfiltered. Now, while a cached engine is loading, the first request waits up to 2 s (typically a few
ms); with no cache (fresh install) or a failed load there is no wait, requests pass until the first list build completes.

Evaluated and dropped:
- Preconnect: WebView2 exposes no preconnect API; a `fetch` HEAD would leak a request to the origin outside the tab's session. Skipped.
- WebView2 browser-argument flags: none shown to help without weakening isolation or security, none added. Sandbox and site isolation untouched.
- Precompressed UI: assets are served from disk through a custom protocol (no network), so gzip saves nothing; sizes are
  index.js 200 KB, index.css 52 KB, html 0.7 KB (uncompressed).
- SQLite: already WAL + `synchronous=NORMAL`; saves are one transaction per 150 ms debounce window. No change.
- Tab switching: the live-tab policy is unchanged; no pre-warm added (needs UI hover signal).

## Startup (2026-12-25)

Release build, warm, headless, one computer, medians, ms since process start:

| | Window on screen | Chrome view | UI ready |
|---|---|---|---|
| Before | 45 | 304 | 334 |
| Now, empty profile | 41 | 295 | 322 |

- The speed is the same within noise. About 250 ms of it is WebView2 starting its processes, which Flux cannot shorten.
- What changed is what you see in that time. The window used to appear in a fixed dark colour and get its theme and glass at the end.
  Now it is made hidden, gets both, and is shown at once; the bars and the page then come in together (`opened` in `App.svelte`,
  `Views::held`: pages stay hidden until the interface has sent its first `layout`).
- Restart right after the program was killed: UI ready in 382-403 ms. Restart while the last run still closes: 607-619 ms, because the
  new process waits for the old one.
- One start in an old log of the owner took 5.5 s, 5.4 s of it creating the first view, after a run with no shutdown line. None of the
  restarts above reproduced it. Cause unknown.

A maximised window used to show at its normal size first; now its first frame fills the screen. A run without a window (agents) no longer
shows one for its first 0.4 s.

Tried and dropped:
- Starting the engine early from a second thread with a hidden view: the real view then never became ready.
- Engine switches: every variant was equal or slower.

## 0.2.0 against 0.1.0 (2026-12-30)

Release builds in turns on one computer, medians. All numbers: [results](../benchmarks/results/2026-12-30-0.2.0.md).

| | 0.1.0 | 0.2.0 |
|---|---|---|
| Warm start, window / interface ready | 28 / 308 ms | 23 / 315 ms |
| Agent opens a page and waits for it | 245 ms | 83 ms |
| Load at rest, 10 pages, an agent was at work | 172 ms per s | 31 ms per s |
| Memory, 10 pages (private) | 332.5 MB | 337.9 MB |

- The start is the same within noise: about 290 ms of it belong to WebView2.
- `wait_load` waited 150 ms for a page change that was over already. `page_info` now says that the load an agent asked for has begun
  (`asked_began`), and the look into the page for an error page is only made when no load was seen.
- An endless CSS animation in the bars costs about 140 ms of processor time per second. Movement there ends after a few beats
  (docs/UI_DESIGN.md).

## 0.3.0 work (2026-12-31, live runs, private bytes of the process tree)

Numbers from the owner's live runs reported by the main session. No benchmark file is stored for them yet.

| Case | Without | With |
|---|---|---|
| Six Wikipedia tabs, one session, "Share memory between tabs of one website" off / on | 538 MB (589 MB second run) | 380 MB (364 MB second run) |
| Bitwarden in six isolated sessions, extension on demand | 358 MB (it waits) | 895 MB (it runs in all six) |

- Unloading after one hour (default, `model.rs:806`) was checked with a one-minute setting only.
- Still open: the memory of each switched-off feature (R33-8), split-view memory and idle CPU (SPLIT-2), and the stress table
  (PERF-3).
- Rows: [REGISTRY](tasks/REGISTRY.md) R33-1, R33-4, R33-5, R33-9, R33-12.

### Shared processes, full-screen apps and the blocker (2027-01-01)

- Six Wikipedia tabs, debug build: 996 MB in 7 page processes apart, 639 MB in 2 shared.
- Step aside: the page in front ran again 434 ms after the full-screen window had closed (one run).
- Block lists as rules of the engine: numbers and the reason not to build it in [OD-050](decisions/OD-050-memory-that-adapts.md).

### Back and Forward from memory (`keep_page`)

Five public sites, 15 Backs, medians (live runs, 2026-12-31; no benchmark file stored yet):

| Case | First paint | Load | Page there |
|---|---|---|---|
| Visit (first time) | 636 ms | 1396 ms | - |
| Back | - | - | 11 ms |

- 11 of the 15 Backs came from memory. The Back on stackoverflow never did; the reason is not known.

Memory of the whole test browser after eight pages in one tab:

| Setting | Memory |
|---|---|
| Off | 179 MB |
| One page kept (0.3.0 default) | 206-214 MB |
| Two pages kept | 287-371 MB |
| Engine default (six pages) | about 497 MB |

Second visits, eight pages, medians:

| Visit | First paint | Load | From the network |
|---|---|---|---|
| First visit | 1096 ms | 1480 ms | 454 KB |
| Second visit | 408 ms | 834 ms | 36 KB |
| After a restart | 564 ms | 1072 ms | 32 KB |

Not measured: a second visit an hour later, 20 sites, and a comparison with 0.2.8. Steps 3 and 5 of OD-043 are not built.

### Restart

- "Restart now" and closing Flux: the window goes away at once (cloaked first, `platform.rs` `vanish`). Checked 3 of 3 with an
  engine that does not answer. The engine is ended after 15 seconds (CHANGELOG 0.3.0, Fixed).

## Cost of new visuals (2026-12-25, not measured)

- Live wallpapers (`LiveWallpaper.svelte`): reduced size, 30 frames a second, low-power WebGL. They stand still when Flux
  is not in front or Windows animations are off.
- Hover card pictures (`shots.svelte.ts`): small, in memory only.
- No CPU or memory figure is recorded for either.

## Editions, memory saver and cache (2026-11-04)

Release exe sizes (fat LTO, stripped, same machine): general `flux.exe` 10,185,728 bytes (9.71 MiB); Dev `flux-dev.exe`
10,809,344 bytes (10.31 MiB), i.e. the developer features cost about 0.6 MiB (+6 %). Dependencies dominate the size, so
compiling the dev features out mainly buys attack surface (no automation listener, no DevTools, no dev IPC), not megabytes.

Memory saver, 10 tabs of the fixture page in one shared session, `perf_mode=performance` (so the old discard policy stays out
of the way), process-tree working set (flux + msedgewebview2 descendants) right after switching the saver mode vs 120 s later
(`cargo test --release -p flux --features dev --test bench memory_saver -- --ignored --nocapture`, one run per mode):

| Mode | Before | After 120 s | Change | Tab states after |
|---|---|---|---|---|
| off | 962 MB | 996 MB | +35 MB (+4 %) | 1 active, 9 background |
| balanced (trim 30 s, freeze 5 min) | 970 MB | 619 MB | -351 MB (-36 %) | 1 active, 9 trimmed |
| max (trim 10 s, freeze 60 s) | 987 MB | 529 MB | -458 MB (-46 %) | 1 active, 9 frozen |

Single run per mode on one machine with other processes active: read the sizes as "roughly a third to a half", not as exact.
The fixture page is light (storage.html); heavy pages (video, big SPAs) trim more in absolute terms.

Smart cache cleaning (`e2e_cache`, 24 x 512 KB cacheable responses): HTTP cache 13.3 MB before a forced trim (keep 0 min), 2.6 MB
after; cookie, localStorage, IndexedDB and the fixture login unchanged.

Release benchmark after the edition split (`BENCH_ITERS=8`, dev build, `benchmarks/results/*-editions.md`): cold start to API ready
480 ms (459-581), to first tab loaded 747 ms; warm (relaunch, same data dir) 401 ms (388-462), to first tab 604 ms (525-714).
The earlier 15 s warm-start outliers did not recur in 8 iterations (worst warm start 462 ms); 10 tabs 970 MB (957-985), 1 tab
445 MB, tab switch 18 ms, idle CPU 3.4 %.
