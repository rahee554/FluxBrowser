# Flux vs Chrome vs Brave benchmark

Setup (once): `cd bench && npm install` (only `playwright-core`; it downloads no browsers).
Build Flux: `cargo build -p flux --bin flux` and `cd ui && npm run build` (public build, `ui/dist`).
Run: `cd bench && node run.mjs` (options: `--runs 5`, `--only chrome,brave,flux`). Writes `bench/RESULTS.md`.

Do not touch other windows while it runs (windows open and steal focus). Every browser uses a throwaway profile
under the OS temp dir (`BENCH_TMP` overrides); only process trees the script started are killed (by pid).
Chrome/Brave: spawned with `--remote-debugging-port=9333` (close other instances using it). The test site is
generated into `bench/site/` and served on 127.0.0.1:8791.
Files: `run.mjs` (driver), `coldstart.ps1` (window-handle polling), `proctree.ps1` (process-tree working set).
Caveats: Flux runs as a debug build unless you edit `exe` in run.mjs; working-set sums double-count shared pages.
