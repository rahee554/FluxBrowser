# Flux architecture review

Date: 2026-12-05. Scope: `apps/desktop/src` (28 files, 17,853 lines incl. tests in-file), `crates/flux-mcp`. Read-only; nothing built or run.
LOC = physical lines of the file (tests included; test start line noted where it matters). Backlog IDs (D-xx, G-xx, P-xx) refer to `docs/TASK_BACKLOG.md`.

## 1. Module map

| File | LOC | Responsibility |
|---|---|---|
| `main.rs` | 348 | Entry, `Ev` event enum, window, event loop, logging init (rotation, panic hook), startup marks, automation start (dev) |
| `app.rs` | 1410 | `App`: command dispatch (`Cmd`), event handling (`Ev`), view reconcile, persist, push state, toasts, external-link prompts |
| `app/cdp.rs` | 47 | Async CDP call on a tab view; completion via `Ev::CdpDone` |
| `app/extcmd.rs` | 698 | Extension IPC commands, per-profile sync, popup view, daily update check |
| `app/netcmd.rs` | 1047 | Network/console/cookie/rule tools wiring, HAR export, CDP plumbing (dev) |
| `app/perfcmd.rs` | 733 | Smart cache cleaning, memory saver, idle snapshot, task manager, end-process |
| `app/sessionio.rs` | 1209 | Session and cookie import/export, envelope crypto (Argon2id + XChaCha20-Poly1305), path checks |
| `app/shieldcmd.rs` | 283 | Shields settings to shared `Shield`, per-view hooks, IPC commands |
| `assets.rs` | 153 | `flux://ui/` protocol: serve `ui/dist` (or `dist-dev`), snapshot route, path safety |
| `automation.rs` | 435 | Localhost JSON-line API, token auth, audit log (dev only) |
| `bin/fixture_server.rs` | 362 | Test fixture HTTP server and forward proxy (test tooling) |
| `browser.rs` | 1495 | Pure state: workspaces, groups, tabs, sessions, lifecycle, suspension, URL normalisation (tests from line 1110) |
| `cookie.rs` | 43 | CDP cookie type and conversions |
| `ext/crx.rs` | 281 | CRX3 parse and RSA signature verify, zip-slip-safe unzip |
| `ext/manifest.rs` | 315 | Manifest read, theme rejection, compatibility analysis |
| `ext/mod.rs` | 447 | Extension registry types, Web Store download and update check, package preparation |
| `ext/wv.rs` | 247 | WebView2 extension install, enable, remove per profile (COM) |
| `ipc.rs` | 619 | `Cmd` (inbound) and `Msg` (outbound) wire types, `parse`, origin check (tests from 433) |
| `model.rs` | 681 | Serde data model: `State`, `Tab`, `Session`, `Settings`, `SettingsPatch`, `effective()` (tests from 639) |
| `net.rs` | 1369 | Pure network core: CDP events to entries, rules, HAR, cURL, throttling presets (dev; tests from 982) |
| `pagectl.rs` | 379 | Accessibility snapshot, click, type, wait over CDP for agents (dev) |
| `perf.rs` | 609 | Cache/memory policy helpers, idle facts, WIC thumbnail decode, RTC counter script |
| `platform.rs` | 626 | Win32/WebView2 adapter: shortcuts, process-failed hook, CDP receive, frameless edge resize |
| `procs.rs` | 703 | Process sampler, download hook, PID allow-list, terminate |
| `shield.rs` | 1210 | Shields engine (Brave `adblock`), list updater, URL rewrites, privacy args |
| `shield/webview.rs` | 370 | WebView2 side of Shields: request filter, GPC, cosmetic CSS |
| `store.rs` | 450 | SQLite persistence, migrations (`PRAGMA user_version`), corrupt-DB recovery support |
| `webviews.rs` | 668 | View manager: chrome, page, popup builders, reconcile (`sync`), navigation allow-list, profile sweep |
| `crates/flux-mcp/src/main.rs` | 725 | MCP stdio server; tool table; calls the automation API |

Tests outside `src`: `apps/desktop/tests/*.rs` (e2e, 8 files, about 2,900 lines, `#[ignore]`), `crates/flux-mcp/tests/stdio.rs` (213).

## 2. Data and control flow

```
chrome UI (Svelte, flux://ui/)
   | window.ipc.postMessage(JSON Cmd)
   v
webviews.rs ipc handler: origin check (ipc::is_chrome_origin)  -- other origins dropped + logged
   v  Ev::Ipc(body) via EventLoopProxy
main.rs event loop -> app.rs App::event -> ipc::parse (deny_unknown_fields) -> App::cmd
   v
browser.rs mutates state (pure, sets dirty)  [+ side effects: extcmd / netcmd / perfcmd / sessionio / shieldcmd]
   v
App::finish: delete profiles -> Views::sync (create/destroy/show views from tab.state)
             -> shield/perf/ext/net hooks on created views -> persist (store.save) -> push_state
   v  chrome.evaluate_script("window.__flux.receive(<json>)")
chrome UI renders
```

Page-side events flow the other way: WebView2 callbacks (title, load, navigation, new window, download, process failed) send `Ev::*` through the proxy; `App::event` updates `browser.rs` and calls `touch`/`touch_tab`.

Rules held in code: page views have no IPC handler; the chrome view only accepts the chrome origin; `Views` holds all `WebView` handles, `Browser` holds none.

## 3. How state reaches the UI (patch vs snapshot)

- Full snapshot: `Msg::State { state: &State }` from `push_state` (`app.rs:260`), sent by `finish()` after every structural change (tabs, sessions, groups, settings, layout, window flags).
- Patch: `Msg::TabPatch { id, fields }` for url, title, favicon, state, `can_go_back`, `can_go_forward` (`app.rs:336-353`), used only when the UI declared `Ready { patches: true }` and no full push is pending.
- Coalescing: `touch()` sets `full_due`; `touch_tab()` only records the tab id; both arm one `flush_due` timer (`FLUSH_EVERY`). `flush_if_due` sends patches when `patches && !full_due`, otherwise runs `finish()`. Other outbound messages are one-off: `PageSnapshot`, `Shortcut`, `Toast`, `ConfirmExternal`, `FilePicked`, `Processes`.
- Observation: `flush_patches` still calls `persist()`, and `Store::save` deletes and reinserts every row of five tables in one transaction (`store.rs:65-146`). Cost grows with tab count on every flush, including patch-only flushes. P5-1 and P5-4 in the backlog cover measurement; this is the likely hot path with 50+ tabs. No measurement was made here.
- Contract gap: `docs/IPC.md` is binding, but `tab_patch` field names are a literal list in `app.rs:339-346` rather than a typed struct, so adding a field means touching three places (Rust list, `Msg` doc, `ui/src/lib/types.ts`).

## 4. Threading model

- One UI thread (tao event loop) owns `App`, every `WebView`, and all COM calls. WebView2 callbacks run on it and only forward `Ev` values through `EventLoopProxy`.
- Background threads (all communicate by `Ev` or channels, none touches a WebView):
  - `app.rs:153`, `:493`: startup and per-tick work (browser memory sample each 5 s tick, spawns a thread each time, P5-1).
  - `app/extcmd.rs:373, 383, 426, 546`: extension download, file read, package prepare, update check.
  - `app/perfcmd.rs:24, 98`: folder-size scans.
  - `procs.rs:284, 305`: process sampler (Toolhelp, memory, CPU) and one-shot sample.
  - `shield.rs`: list updater and engine build thread; `Shield` is shared as `Arc<Shield>` with `RwLock`/`Mutex` inside.
  - `automation.rs:377-380` (dev): accept loop plus one thread per connection; requests go to the UI thread as `Ev::Auto` and wait on an `mpsc` channel (30 s timeout).
- Shared mutable statics: `assets::SNAP` (`Mutex`, latest freeze-frame, poison-tolerant), `assets::DIR` (`OnceLock`), `main::START`, `shield::EXTRA_ARGS` (`OnceLock`, set once before views exist).
- Observation: `sessionio` runs Argon2id (64 MiB, about 0.2 s) on the UI thread (documented in the file); acceptable for a rare action, visible as a hitch.

## 5. Persistence (SQLite schema summary)

`store.rs:9-30`, `PRAGMA user_version` migrations 1 to 6, WAL, one transaction per save.

| Table | Columns (summary) | Notes |
|---|---|---|
| `workspaces` | id, name, pos | |
| `groups` | id, workspace_id, name, color, collapsed, pos | |
| `sessions` | id, name, profile, color, temporary, created_at, last_used_at, pos; later: user_agent, proxy, shields | proxy holds no credentials (`valid_proxy`) |
| `tabs` | id, workspace_id, group_id, session_id, url, title, custom_title, favicon, pinned, last_active_at, pos; later: emulation (JSON) | full URLs and `data:` favicons; temporary sessions included (SEC-03) |
| `recently_closed` | pos, url, title, session_id | |
| `settings` | id = 1, json | whole `Settings` as JSON, `#[serde(default)]` for compatibility (33 default attributes in `model.rs`) |
| `app_state` | key, value | active ids, `pending_profile_deletes` (kv_set) |
| `net_rules` | id, pos, json | dev tools rules |

No cookies, passwords, or page content (cookies live in WebView2 profile folders). Corrupt DB: moved aside as `flux.db.corrupt-<ts>` and recreated (`main.rs` recovery, startup toast). Extension registry and Shield state are stored outside SQLite (extension registry via the app kv/`extensions` folder; not traced further here).

## 6. Edition gating (`feature = "dev"` sites)

Counted as lines matching `feature = "dev"` (attributes, `cfg!`, and `cfg(not(...))` all count). Total 126 in 14 files. `docs/TASK_BACKLOG.md` quotes about 102 by an earlier count; the numbers differ because this count includes `cfg!` expressions and `not(...)` lines and the code has moved.

| File | Sites |
|---|---|
| `app.rs` | 34 |
| `ipc.rs` | 24 |
| `app/sessionio.rs` | 20 |
| `main.rs` | 13 |
| `platform.rs` | 9 |
| `store.rs` | 7 |
| `webviews.rs` | 6 |
| `app/perfcmd.rs` | 3 |
| `app/extcmd.rs`, `app/shieldcmd.rs`, `browser.rs`, `model.rs` | 2 each |
| `assets.rs`, `ext/mod.rs` | 1 each |

Whole-module gates in `main.rs:6-16`: `automation`, `net`, `pagectl` compile only with `dev`. `app/netcmd.rs` has 0 gate lines but is only meaningful with `net` (it imports `crate::net`); how it compiles in the public build was not traced (it must be gated where `mod netcmd` is declared at `app.rs:29`, not shown in the lines read). Only two items are compile-time by product rule (automation, MCP); the other gates correspond to the planned runtime group (P2-1 classification, P2-2 move). Runtime path today: `Settings::effective()` exists and is unused outside tests (D-07, SEC-11).

## 7. Coupling hotspots

| File | LOC | Why it is a hotspot |
|---|---|---|
| `browser.rs` | 1495 (about 1110 code, 385 tests) | 45 pub fns on one `Browser` struct: tabs, groups, workspaces, sessions, suspension, URL rules, recently closed, profile deletion queue. Cohesive (pure, tested) but large. |
| `app.rs` | 1410 (about 1370 code) | `App` holds window, `Browser`, `Store`, `Views`, chrome view, perf, shield, ext, net, popup, rate-limiters; 76 `Cmd::` arms; 34 dev gates; every feature file is an `impl App` extension (`app/*.rs`) reaching `self.b`, `self.views`, `self.chrome`. Features cannot be tested without an `App`. |
| `net.rs` | 1369 (about 980 code) | Pure and unit-tested (good); size comes from HAR, rules, presets, filters in one file. Dev only, so it does not affect the public binary. |
| `app/sessionio.rs` | 1209 (about 1000 code, 20 gates) | Crypto envelope, path policy, cookie formats (Netscape, EditThisCookie JSON), CDP flows, and IPC types (`FileFilter`, `Include`, `PickPurpose`, `Secret` are imported by `ipc.rs`). `ipc.rs` depending on `app/sessionio` is a layering inversion: the wire types belong in `ipc.rs` or `model.rs`. |
| `shield.rs` | 1210 | Engine, list updater, URL rewrite, privacy args, settings; split exists (`shield/webview.rs`) but `shield.rs` is large. |
| `netcmd.rs` | 1047 | Largest `impl App` extension. |

## 8. Duplicated logic

- `webviews.rs:195-296`: `build_page` and `build_popup` repeat the proxy/environment selection (`sproxy.or(global_proxy)`, `pctx.entry(...).or_insert_with(WebContext::new(...))`, `browser_args`) and the builder options. A shared "environment for (proxy)" helper would remove about 15 lines.
- `webviews.rs:3 builders`: `.with_browser_extensions_enabled(true)` repeated three times; correct (environment options must match across views) but a comment lives in only one place.
- PWSTR to String helpers: `take_pwstr` (used by `procs.rs`, `ext/wv.rs`), `pwstr` (`shield/webview.rs:36`), `plain` (`ext/wv.rs:60`, path form). Three small variants of one idea.
- Cookie handling: `cookie.rs` (type) and `net.rs` (`pub use crate::cookie::Cookie`) are consolidated; sessionio and netcmd each carry format-specific cleaning (`clean` in sessionio).
- Proxy validity: `valid_proxy` lives in `model.rs:140` and is also called from `webviews.rs` and `sessionio.rs` (fine, single implementation). `proxy_dir` hashing is separate (FNV-1a in `webviews.rs:120`).
- Origin test: `ipc::is_chrome_origin` is reused by `procs.rs`; `allowed_nav` has its own host parser (`webviews.rs:73-92`), and `shield.rs:925` parses URLs a third way. A shared small URL-parts helper would reduce the risk of inconsistent host parsing (a security-relevant duplicate).
- Docs: `ARCHITECTURE.md` lists four components twice (built and "planned" rows); `docs/EDITIONS.md` still describes the old two-edition design (D-09).

## 9. Dead and suspicious code

- `model.rs:445` `Settings::effective()` carries `#[allow(dead_code)]`; no caller (D-07). `dev_features` remains in the model and UI (backlog 1.2).
- `assets.rs:4`: `ponytail` note about embedding `ui/dist` for release; the release folder layout depends on `ui/` next to the exe (`find_ui_dir`). Not dead, but a packaging risk.
- `ponytail` markers: 3 in Rust (`grep ponytail`), each an explicit trade-off note.
- `bin/fixture_server.rs` requires no feature but is test tooling shipped in the same package; `Cargo.toml` marks nine `[[test]]`/bin entries `required-features = ["dev"]`.
- `Ev::Cdp`, `Ev::FetchGo`, `Ev::Auto` exist only in dev builds, so the public `Ev` enum is smaller (fine).
- Dead sidebar shortcut in public (P5-5), account/session wording and isolated-tab commands still present in the public IPC (D-06, D-10); these are product-rule debt, not unreachable code.
- No `#[allow(dead_code)]` other than the one above and one `unused_variables` (`sessionio.rs:899`). A full dead-code scan needs `cargo +nightly udeps` or the compiler's warnings on both feature sets; not run.

## 10. Platform-independent core: how much is WebView-free

Measured by imports (`grep '^use'`), not by running.

- WebView-free today: `browser.rs` (1495), `model.rs` (681), `ipc.rs` (619; imports `app::sessionio` wire types only), `store.rs` (450), `net.rs` (1369), `pagectl.rs` (379), `cookie.rs` (43), `perf.rs` policy half (the WIC thumbnail at `perf.rs:340-380` is Windows), `shield.rs` engine (1210, pure plus `ureq` and `adblock`), `ext/crx.rs`, `ext/manifest.rs`, most of `ext/mod.rs`, `assets.rs` (uses `wry::http` types only), `automation.rs` (uses `tao` `EventLoopProxy` and `crate::Ev` only). `browser.rs` imports only `crate::model::*`; `model.rs` imports only `serde`. That is roughly 7,500 of the 17,850 lines (about 42 percent), and about 9,000 if `shield.rs`, `sessionio` crypto, and tests are counted by function.
- Windows-bound: `platform.rs` (626), `procs.rs` (703, Toolhelp, process handles, download hook), `ext/wv.rs` (247), `shield/webview.rs` (370), `webviews.rs` (668, wry plus WebView2 profile deletion), the WebView2-specific halves of `app/*.rs`, and `main.rs` window setup (`WS` frameless, `HWND`). About 3,300 lines are Win32/WebView2 specific, and about 6,500 more (`app.rs`, `app/*.rs`) mix `App` logic with WebView calls (`self.views`, `self.chrome`, `evaluate_script`).
- Dependencies that pin Windows: `windows`, `webview2-com`, `windows-core`, `winresource`, `rfd` (file dialogs; cross-platform crate), WebView2-only features (named profiles, `ICoreWebView2Profile7` extensions, `DownloadStarting`, `ProcessFailed`, CDP over `CallDevToolsProtocolMethod`). `wry` and `tao` already target macOS (WKWebView) and Linux (WebKitGTK), so window and event loop are not the blocker.

### What an adapter seam would look like (not a recommendation)

A trait (or a set of small traits) between `app.rs` and `webviews.rs`/`platform.rs`/`procs.rs`/`ext/wv.rs`, for example:

| Seam | Methods | WebView2 backing today | WKWebView / WebKitGTK reality |
|---|---|---|---|
| `PageView` | create(profile, bounds), load_url, eval_js, set_bounds, show/hide, destroy, can_go_back/forward | `build_page`, wry `WebView` | wry supports it; "profile" is `WKWebsiteDataStore` (macOS 14+ for named stores) or `WebKitWebContext` per profile (Linux), weaker than WebView2 named profiles, so the session-isolation invariant needs new tests |
| `NavigationPolicy` | navigation, new window, download, permission callbacks into `Ev` | wry handlers plus `platform.rs` hooks | wry exposes navigation and new-window; downloads and process-crash events differ or are missing |
| `Cdp` | call(method, params), event stream | `CallDevToolsProtocolMethod` | No CDP on WKWebView or WebKitGTK (WebKit Inspector protocol differs). `pagectl.rs`, `net.rs` capture, emulation, cookies via CDP, session export would not port (dev tools only) |
| `Extensions` | install/enable/remove per profile | `ICoreWebView2Profile7` | No Chrome extension runtime on WebKit; the extension feature would be dropped or reimplemented |
| `ProcessInfo` | sample, end process, renderer-to-tab map | Toolhelp, `ProcessExtendedInfo` | Different per OS; WKWebView hides its processes |
| `Shield hooks` | request filter, cosmetic CSS, GPC, HTTPS upgrade | `WebResourceRequested` | WKContentRuleList (compiled JSON, macOS) and WebKitGTK `UserContentFilter`: the `adblock` engine would need a rule translator or a different blocker |
| `Window` | frameless, edge resize, key handling | `platform.rs` | tao handles most; custom frame and accelerator handling are per OS |

### Rough cost (order of magnitude, from the line counts above)

- Extract the traits and move Windows code behind them on Windows only: about 1 to 2 weeks for one engineer; touches `app.rs` and every `app/*.rs` that calls `self.views.*` or `self.chrome.*` directly (about 6,500 lines read, a fraction edited). Risk: churn in the file that owns the most behaviour with no new user value.
- First non-Windows target (macOS, `wry` WKWebView): a minimal "browse, tabs, settings" product is perhaps 4 to 8 engineer-weeks; the isolation model, downloads, shortcuts, and chrome overlay positioning need rework. Features lost or redone: extensions, CDP-based dev tools, automation and MCP, Shields at parity, task manager, WebRTC shim, memory saver snapshots.
- Linux (WebKitGTK): similar again, with weaker support for profiles and a different packaging story; installer, signing, and updates are separate work.
- These are estimates from file sizes and API shape, not from a spike. A one-week spike building `browser.rs` plus a bare wry view on macOS would give a real number.
- Not recommended now: the product rules say Windows 10/11 x64 first; Developer Mode and extensions both lean on WebView2 and CDP. The existing split (`browser.rs` and `model.rs` WebView-free, `platform.rs` narrow) already keeps the option open at no cost; the one cheap step that preserves it is to stop adding wry/WebView types to `browser.rs`, `model.rs`, `ipc.rs` and to put new Windows-only code in `platform.rs`, `procs.rs`, or `ext/wv.rs`.

## 11. Top findings

| Id | Severity | Finding | Evidence |
|---|---|---|---|
| ARCH-01 | Medium | `App` is a god object: `app.rs` plus seven `impl App` files hold nearly all behaviour and talk straight to `self.views`/`self.chrome`; features cannot be unit-tested without a real window | `app.rs:94-130`, `app/*.rs` (about 5,100 lines) |
| ARCH-02 | Medium | Every flush rewrites the whole database, including patch-only flushes | `app.rs:317-364`, `store.rs:65-146` |
| ARCH-03 | Medium | Runtime gating is declared but not enforced (`effective()` unused); 126 compile-time sites remain, and the move to runtime is the riskiest planned change | D-07, `model.rs:445`, section 6; SEC-11 |
| ARCH-04 | Low | Layering inversion: `ipc.rs` imports wire types from `app/sessionio.rs`; `tab_patch` field list is a literal in `app.rs` | `ipc.rs:3-5`, `app.rs:339-346` |
| ARCH-05 | Low | Duplicated WebView environment and builder setup in `build_page`/`build_popup`; three host-parsers for URLs (`allowed_nav`, `shield.rs`, `normalize_url`) | `webviews.rs:195-296`, `:73-92`, `shield.rs:925` |
| ARCH-06 | Low | Doc drift: `ARCHITECTURE.md` duplicate rows, `docs/EDITIONS.md` old model, backlog G-8 and G-12 stale | D-09; `docs/audit/SECURITY_AUDIT.md` section 6 |
| ARCH-07 | Info | `browser.rs` and `model.rs` are WebView-free (import only `serde` and each other); about 42 percent of Rust lines are platform-neutral, which makes a later adapter seam cheap to keep open | section 10 |

Not verified: compile behaviour of `app/netcmd.rs` in the public build, `cargo check` warnings for dead code in both feature sets, runtime cost of full-table saves, and the `ui/src` side of the IPC contract.
