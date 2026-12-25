# Run: public build, smoke and static UI check (2026-12-05)

Build: `target\debug\flux.exe`, rebuilt from current source (public, no dev features).
Scope: what this session could verify. Interaction tests were NOT run (see Blockers).

## Automated results

| Suite | Command | Result |
|---|---|---|
| Public unit tests | `cargo test -p flux --bins` | 97 passed, 0 failed |
| Dev unit tests | `cargo test -p flux --features dev --bins` | 120 passed, 0 failed (two test binaries) |
| MCP tests | `CARGO_TARGET_DIR=target/mcp cargo test -p flux-mcp` | 3 passed, 0 failed, 1 ignored (needs desktop + WebView2) |
| Clippy public | `cargo clippy -p flux -- -D warnings` | 0 errors |
| Clippy dev | `cargo clippy -p flux --features dev -- -D warnings` | 0 errors |
| UI type check | `npm run check` in `ui/` | 212 files, 0 errors, 0 warnings |
| UI builds | `npm run build:dev`, then `npm run build` | both OK |

The UI has no unit tests, so the UI result is type-checking only.

## Static UI check (screenshots, app idle)

Evidence: `C:\Users\<user>\AppData\Local\Temp\claude\s\752869580894\scratchpad\ui-01-launch.png`

- Tab strip renders with 4 tabs (one page title "Wikipedia", three "New tab"); the active tab is highlighted.
- Top bar, left to right: back (disabled), forward (disabled), reload, address bar showing `about:blank`, bookmark star (disabled on a non-web page), shield, extensions badge, menu.
- New tab page: title, hint line, and the three shortcut rows (Ctrl+T, Ctrl+Shift+A, Ctrl+,) render with their shortcut labels.
- No zoom chip shown at 100 %, as designed.

## Blockers (why interaction tests did not run)

1. **Keyboard input refused.** `SendKeys` returns "Access is denied" from this process.
2. **Mouse clicks do not reach the app.** `SetForegroundWindow` returns False, so the app never becomes the foreground window and synthetic clicks go to another window. Result: menu, star, shield and Settings card clicks had no visible effect.
3. **Dev build crashes.** The dev build's chrome WebView exits with `0xc0000005` about 13 s after launch (A-6 in REGISTRY). Live MCP tests cannot run until this is fixed.

## Not verified in this run

Every interaction item in `docs/testing/LIVE_TEST_WORKFLOW.md` sections 3.2–3.13, and all of section 4 (Developer Mode). Each stays untested until a run passes with evidence.

## Next

Run the interaction checklist by hand from the foreground desktop, or fix A-6 and use the dev MCP. Record each result in a new run file.
