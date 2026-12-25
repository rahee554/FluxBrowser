# Benchmark results

Run: 2026-12-05T20:07:51.808Z on Windows_NT 10.0.26300, Intel(R) Core(TM) i9-10850K CPU @ 3.60GHz, 32 GB RAM. Temp profiles: C:\Users\<user>\AppData\Local\Temp\dlbench-okJb8o

| Browser | Task | Value | Runs | Notes |
|---|---|---|---|---|
| Chrome | Cold start to visible window | 537 ms | 3/3 | Median. Start-Process to Process.MainWindowHandle != 0, 5 ms polling, fresh temp profile, about:blank. Includes first-run profile creation. |
| Chrome | Idle memory after start | 535.5 MB | 3/3 | Process-tree working set 2 s after window appears (WorkingSetSize summed over descendants; shared pages double-counted). |
| Chrome | Page load: index | 15.8 ms | 3/3 | Median of Navigation Timing loadEventEnd - startTime via CDP; localhost, no-store, unique query per run. |
| Chrome | Page load: heavy | 29.8 ms | 3/3 | Median of Navigation Timing loadEventEnd - startTime via CDP; localhost, no-store, unique query per run. |
| Chrome | Page load: image | 37.4 ms | 3/3 | Median of Navigation Timing loadEventEnd - startTime via CDP; localhost, no-store, unique query per run. |
| Chrome | Tab switch latency (10 tabs) | 26.5 ms | 20 switches | Median. CDP Target.activateTarget until target fires visibilitychange to visible (includes CDP round-trip + Playwright eval wake-up). |
| Chrome | Memory, 10 local pages open | 1563.7 MB | 1 session | Process-tree working set (25 procs); about 58.6 MB per tab over the 977.9 MB one-tab baseline. 5 index + 5 heavy pages. |
| Chrome | Menu/overlay open latency | not measured | - | Native browser menus are not drivable through CDP; no equivalent method. |
| Brave | Cold start to visible window | 466 ms | 3/3 | Median. Start-Process to Process.MainWindowHandle != 0, 5 ms polling, fresh temp profile, about:blank. Includes first-run profile creation. |
| Brave | Idle memory after start | 347.3 MB | 3/3 | Process-tree working set 2 s after window appears (WorkingSetSize summed over descendants; shared pages double-counted). |
| Brave | Page load: index | 32.8 ms | 3/3 | Median of Navigation Timing loadEventEnd - startTime via CDP; localhost, no-store, unique query per run. |
| Brave | Page load: heavy | 49.9 ms | 3/3 | Median of Navigation Timing loadEventEnd - startTime via CDP; localhost, no-store, unique query per run. |
| Brave | Page load: image | 77.6 ms | 3/3 | Median of Navigation Timing loadEventEnd - startTime via CDP; localhost, no-store, unique query per run. |
| Brave | Tab switch latency (10 tabs) | 14.2 ms | 20 switches | Median. CDP Target.activateTarget until target fires visibilitychange to visible (includes CDP round-trip + Playwright eval wake-up). |
| Brave | Memory, 10 local pages open | 1452.8 MB | 1 session | Process-tree working set (21 procs); about 64.1 MB per tab over the 811.5 MB one-tab baseline. 5 index + 5 heavy pages. |
| Brave | Menu/overlay open latency | not measured | - | Native browser menus are not drivable through CDP; no equivalent method. |
| Flux | Cold start to visible window | 671 ms | 3/3 | Same method as Chrome/Brave. DEBUG build (target\debug), so slower than a release build; temp FLUX_DATA_DIR, public UI dist. |
| Flux | Idle memory after start | 387.3 MB | 3/3 | Process-tree working set 3 s after window appears; includes WebView2 msedgewebview2 children (descendants of flux.exe). |
| Flux | App-internal startup: chrome ready | 461 ms | 3 samples | Median of `bench: startup_chrome_ready` log lines in flux.log (app-internal timing, not externally comparable). |
| Flux | Tab switch latency (internal, idle public build) | not available | 0 | no `bench: tab_activate` line in flux.log (instrumentation absent, or the action needs UI interaction that is not scripted). |
| Flux | Menu/overlay open latency (internal) | not available | 0 | no `bench: overlay_open` line in flux.log (instrumentation absent, or the action needs UI interaction that is not scripted). |
| Flux | Memory (internal process_tree_mb) | not available | 0 | no `bench: process_tree_mb` line in flux.log (instrumentation absent, or the action needs UI interaction that is not scripted). |
| Flux | Page load / 10-page memory / scripted tab switch (public build) | not measured | - | Public build has no automation API (compile-time only); see the dev-build rows below. |
| Flux (dev build) | Page load: index | 24.6 ms | 3/3 | Median Navigation Timing loadEventEnd - startTime, read via automation eval; same site, no-store, shared session. |
| Flux (dev build) | Page load: heavy | 30.2 ms | 3/3 | Median Navigation Timing loadEventEnd - startTime, read via automation eval; same site, no-store, shared session. |
| Flux (dev build) | Page load: image | 67.5 ms | 3/3 | Median Navigation Timing loadEventEnd - startTime, read via automation eval; same site, no-store, shared session. |
| Flux (dev build) | Tab switch latency (10 tabs), external round trip | 22.1 ms | 20 switches | Median wall time of automation activate_tab request until reply (includes localhost TCP + event-loop hop; app reconciles the native show before replying). Not identical to Chrome CDP method. |
| Flux (dev build) | Tab switch latency (10 tabs), internal | not available | 0 samples | Median of `bench: tab_activate` log lines during the same switches. |
| Flux (dev build) | Memory, 10 local pages open | 1121.4 MB | 1 session | Process-tree working set (18 procs); about 66.7 MB per tab over the 454.2 MB start baseline. 5 index + 5 heavy. Dev build, debug profile; same proctree.ps1 method as Chrome/Brave. |
| Flux (dev build) | Menu/overlay open latency (internal) | not available | 0 samples | automation `overlay` did not produce a `bench: overlay_open` line (UI did not commit, or the page snapshot path was not taken). |
