---
name: performance-and-memory
description: Measuring and improving Flux speed, idle CPU, RAM, tab suspension, memory saver and cache. Use before claiming any performance improvement or changing tick/suspend/WebView lifecycle code.
---

# Performance and memory

**Purpose.** Improvements backed by numbers, not impressions.

**When to use.** Startup, tab switch, new tab, idle CPU, memory saver, suspension, cache cleaning, tab strip
rendering with many tabs.

**Required context.** docs/PERFORMANCE.md, docs/MEMORY.md, benchmarks/results/*.md, `perf.rs`,
`app/perfcmd.rs`, `app.rs` `tick()` (every 5 s; spawns a thread for memory), startup timeline log lines.

**Workflow.**
1. Measure first: startup timeline (`startup:` lines in flux.log), `scripts\proc-tree.ps1 -RootPid <pid>`
   for working set and CPU, `cargo test -p flux --release --test bench -- --ignored` (desktop session).
2. Record machine info (`scripts\machine-info.ps1`) with every result.
3. Change one thing; re-measure the same scenario 3 times; report median.
4. Save results to `benchmarks/results/<date>-<topic>.md`.

**Constraints.** No unrealistic claims. Never trade isolation or security for speed. Do not add browser
arguments without measurement.

**Verification.** Before/after table with the same scenario, machine, and build profile (release for numbers).

**Related.** docs/PERFORMANCE.md · docs/MEMORY.md · docs/IMPROVEMENT_PLAN.md P5
