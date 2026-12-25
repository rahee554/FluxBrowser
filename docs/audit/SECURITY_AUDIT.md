# Flux security audit

Date: 2026-12-05. Scope: `apps/desktop/src`, `crates/flux-mcp`, `Cargo.toml`, `.github/workflows/ci.yml`, `ui/index.html` (CSP only).
Method: read-only source review plus grep. Nothing was built, run, or fuzzed. `cargo audit` was not run (no network use).
Findings from `docs/TASK_BACKLOG.md` (D-xx, G-xx, P-xx) are cited by ID instead of repeated.
Status vocabulary: findings are IMPLEMENTED-level observations (code read), not TEST_VERIFIED or LIVE_VERIFIED, unless stated.

## 1. Summary

| Severity | Count |
|---|---|
| Critical | 0 |
| High | 0 |
| Medium | 2 (SEC-01, SEC-02) |
| Low | 8 (SEC-03 to SEC-10) |
| Info | 6 (SEC-11 to SEC-16) |

No Critical or High finding was found. The core boundary (page WebViews have no native bridge; only the chrome origin gets IPC; strict `Cmd` parse) held up under review. The two Medium findings are a download/SmartScreen gap in the public binary and an unguarded prompt-injection path in the dev-only MCP server.

## 2. Findings

Confidence: High = read the exact code path; Medium = code read, behaviour not run; Low = plausible from code, needs a test.

### SEC-01 Medium: Downloads are saved without a prompt, SmartScreen is switched off, no dangerous-type handling (public build)
- File: `apps/desktop/src/webviews.rs:97`; `apps/desktop/src/procs.rs:362-440`.
- Evidence: `browser_args` starts with `--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection` for every environment. The `DownloadStarting` handler sets `SetResultFilePath` to `Downloads\<name>` and `SetHandled(true)` with no prompt, no file-type check, and no `.exe`/`.msi`/`.js` warning. Name collisions are handled by `unique_name` (never overwrites). Only the final component of the path is used, so a hostile filename cannot choose a directory.
- Risk: a page can drop an executable into Downloads with one navigation, and the reputation check that would normally warn is disabled. Whether Chromium still writes the Mark-of-the-Web (`Zone.Identifier`) when the path is overridden was not checked.
- Recommendation: (1) decide if turning SmartScreen off is intended (the flag also disables download reputation); if the reason was a startup or memory cost, measure and record it in `docs/DECISIONS.md`; (2) after one real download, check the file for the `Zone.Identifier` stream and add a test or documented manual check (P0-1 in `TASK_BACKLOG.md` already lacks a download test, A-1); (3) show the saved file name and an "open folder" action, and require confirmation for executable extensions.
- Confidence: Medium (flag and handler read; MOTW unverified).

### SEC-02 Medium: MCP server gives a model unguarded access to page text, cookies, eval and session export (dev binary only)
- File: `crates/flux-mcp/src/main.rs:307-309` (`eval_js`, `get_page_text`), `:488-493` (`cookies_export`), `:522-533` (`cookies_list`, `cookie_set`), `:356`, `:373` (`include_secrets`), `:620-653` (tool descriptions).
- Evidence: `get_page_text` and `snapshot` return raw page content to the model with no marker that it is untrusted. The same server exposes `eval_js` (full page context), `cookies_list` (values included), `cookie_set`, `cookies_export`, `session_export`, `net_get`/`net_export_har` with `include_secrets`, and `navigate`. Grep for "untrusted" or "injection" in the crate returns nothing. There is no per-tool consent step, no domain allow-list, and no way to turn the high-risk tools off. An injected instruction on a page can therefore read cookies and navigate to an attacker URL with them in the query string.
- Scope: compile-time `--features dev`; the public `flux` binary has no automation module (`main.rs:6-7`, `:114`, `:287-291`). This keeps it out of the public product, which is correct per CLAUDE.md.
- Recommendation: (1) wrap every tool result that carries page-derived text in a fixed untrusted-content envelope (and say so in the tool descriptions); (2) split tools into read-only and sensitive groups and make the sensitive group opt-in per MCP launch (env var or argument), at least `cookies_*`, `cookie_set`, `session_export`, `include_secrets`, `eval_js`; (3) document in `docs/MCP.md` that the dev data root should hold throwaway sessions only.
- Confidence: High for the exposure, Medium for exploitability (needs an LLM client that follows page text).

### SEC-03 Low: Temporary-session tabs are written to SQLite while the app runs
- File: `apps/desktop/src/store.rs:65-110` (`save` rewrites all sessions and tabs, including `temporary = 1` sessions and their tab URLs, titles, favicons, and `recently_closed`); cleanup is `apps/desktop/src/browser.rs:51-75` (discarded on next start) and `:990-995` (`drop_temporary` on exit).
- Evidence: tab URLs persist for the whole run and survive a crash or kill until the next start. URLs can carry one-time tokens (reset links, OAuth codes). CLAUDE.md says "no private-window content in SQLite". Today `temporary` is a tab mode, not a private window, so this is not yet a violation.
- Risk: blocks P3-5 (private window). Reusing `temporary` for a private window as-is would break the rule.
- Recommendation: before P3-5, make `Store::save` skip tabs and closed entries of temporary sessions (one filter), and add a test that a temporary session leaves no row in `tabs` or `recently_closed`. Also decide if URLs in `recently_closed` need query-stripping.
- Confidence: High (code read), Medium on crash behaviour (not run).

### SEC-04 Low: All `unsafe` blocks lack a SAFETY comment
- Evidence: 53 occurrences of the keyword in 5 files; grep for `SAFETY` across `apps/desktop/src` returns 0. CLAUDE.md requires a comment explaining soundness for every use. Section 3 lists each site.
- Soundness: no unsound pattern was found on inspection (COM calls through the `windows` crate, `GetProcessMemoryInfo` struct prefix cast, one `WM_NCCALCSIZE` subclass proc, one `IStream::Read` into a sized buffer). The finding is the missing documentation and review trail, not a bug.
- Recommendation: add a one-line `// SAFETY:` per block when each file is next touched; run `security-reviewer` on `platform.rs:433-452` (raw `NCCALCSIZE_PARAMS` pointer from `LPARAM`) and `procs.rs:209` first.
- Confidence: High.

### SEC-05 Low: `automation.json` holds a plaintext token, and a stale file stays after exit (dev only)
- File: `apps/desktop/src/automation.rs:354-376`; also G-11.
- Evidence: the 256-bit token (two UUIDv4, 244 random bits in practice) and port are written to `<data root>\automation.json` with default ACLs; the file is deleted at the next start, not at exit. The listener binds `127.0.0.1` only, compares tokens in constant time apart from length (`ct_eq`, `:152`), caps a line at 1 MiB, uses a 60 s read timeout, and logs command name and tab id only. `pick_file` is refused over automation.
- Risk: any process of the same user can read the token and drive the browser, including `eval` and cookie tools. A web page cannot: it would need the token, and the protocol is line-JSON (a `POST` request line is rejected as non-JSON).
- Recommendation: delete `automation.json` on shutdown; keep the file out of backups and synced folders (document). A named pipe or a per-user ACL would remove the same-user exposure but is not needed while this stays dev-only.
- Confidence: High.

### SEC-06 Low: HAR and cookie exports are plaintext files that are never cleaned up (dev only)
- File: `apps/desktop/src/app/netcmd.rs:646-656` (HAR to `<root>\exports\har-<tab>-<ms>.har`); `apps/desktop/src/app/sessionio.rs:137` and the `plaintext` flag (`:776`, `:791`), `NETSCAPE_HEAD` (`:215`).
- Evidence: HAR redacts `Cookie`, `Set-Cookie`, `Authorization`, `Proxy-Authorization` unless `include_secrets` (`net.rs:25`, `:625-640`, `:679-686`), so the default is safe. Session export is encrypted by default (Argon2id 64 MiB, 3 passes; XChaCha20-Poly1305; AAD binds the KDF parameters; import bounds the KDF parameters at `:185-195`; passphrase minimum 8 characters; `create_new` write so no overwrite; paths are absolute, exclude `..` and UNC, and are barred from the WebView2 data folder). Plaintext cookie exports are by explicit request and the header says so.
- Gap: HAR files with `include_secrets` and plaintext cookie exports have no retention or cleanup, and the `exports` folder sits next to the data root.
- Recommendation: list the `exports` folder in the UI with a delete action, and warn once when `include_secrets` is used. Low priority while dev-only.
- Confidence: High.

### SEC-07 Low: No dependency advisory check in CI; `rsa 0.9.10` carries a known advisory that is probably not reachable
- File: `.github/workflows/ci.yml` (fmt, clippy, tests, UI build only); `Cargo.lock` has `rsa 0.9.10`; `apps/desktop/Cargo.toml:47`.
- Evidence: `.github/dependabot.yml` exists. CI has no `cargo audit` or `cargo deny` step and the repo has no `deny.toml`. `rsa` 0.9 is affected by RUSTSEC-2023-0071 (Marvin timing attack on private-key operations); Flux only verifies signatures (`ext/crx.rs:129`) and never decrypts or signs, so the attack does not apply. This was not confirmed against the live advisory database. G-12 in the backlog says "no CI"; that is stale (a CI workflow exists).
- Recommendation: add `cargo audit` (or `cargo deny check advisories licenses bans`) to CI, record the `rsa` decision as an accepted risk with this reasoning, and run `npm audit` for `ui/`. New dependencies need the `dependency-audit` skill.
- Confidence: Medium.

### SEC-08 Low: Zip extraction does not special-case Windows device names or trailing dots
- File: `apps/desktop/src/ext/crx.rs:154-185`.
- Evidence: `enclosed_name()` blocks `..` and absolute paths, names containing `:` are refused (NTFS streams), file count is capped at 10,000, inflated size is capped at 200 MiB by bytes actually read, and no symlinks are ever created. Not handled: entries named `CON`, `NUL`, `COM1`, `x.` or `x ` (Windows aliases), and case-insensitive duplicate names. Impact is a failed or odd install, a hang on a device name, or a file overwritten by a later entry, not an escape from `dest`.
- Recommendation: reject components that match reserved device names or end in `.`/space. Add a unit test next to `unzip` tests.
- Confidence: Low (not reproduced).

### SEC-09 Low: Production code depends on a Chromium test switch
- File: `apps/desktop/src/shield.rs:242` (`--test-third-party-cookie-phaseout`).
- Evidence: used for the "block third-party cookies" option and checked by `tests/e2e_shield.rs`. Test-only switches can change or vanish with a WebView2 runtime update, which would turn a privacy setting into a silent no-op. The same function notes that `--force-webrtc-ip-handling-policy` is ignored by the runtime (a page shim is used instead).
- Recommendation: keep the e2e test in the release gate and add a startup self-check or a documented manual check after each WebView2 runtime bump. Prefer the supported `ICoreWebView2` cookie controls if they appear.
- Confidence: Medium.

### SEC-10 Low: Favicons are fetched by the chrome view, outside Shields and per-session proxies
- File: `ui/index.html:6` (`img-src 'self' data: https:`); `apps/desktop/src/browser.rs:1009-1013` (`favicon_ok`: https or `data:image/`, up to 256 KiB, persisted in SQLite).
- Evidence: the chrome view loads favicon `https:` URLs directly. Page requests go through Shield filtering and the per-session proxy; this request does not. A tracker-hosted favicon is therefore requested without Shields, and with a per-session proxy set (dev) the request bypasses it. The favicon filter itself is correct (no http, file, javascript, blob, or `data:text/html`).
- Recommendation: low priority. Either fetch favicons in Rust through the session's environment and hand the UI a `data:` URL, or accept and document the behaviour in `docs/PRIVACY.md`.
- Confidence: Medium.

### SEC-11 Info: Runtime Developer Mode gating is not wired (D-07); the compile-time gates are the real boundary today
- File: `apps/desktop/src/model.rs:445-458` (`effective()`, `#[allow(dead_code)]`).
- Evidence: 126 lines match `feature = "dev"` across 14 files (see `ARCHITECTURE_REVIEW.md` section 6). In the public binary the dev commands do not exist (`Cmd` variants such as `ExtLoadUnpacked`, `Devtools`, session I/O formats, proxy and UA setters are `cfg`-gated), which is stronger than the runtime check the product rules ask for.
- Risk: the planned P2-2 move to runtime gating weakens that boundary unless every moved command checks `Settings::effective()` on the Rust side, not in the UI. This is the highest-risk change on the roadmap.
- Recommendation: P1-2b first (test: a gated patch while `developer_mode` is off changes nothing); keep `automation` and `net.rs` compile-time; have `security-reviewer` sign off P2-2.
- Confidence: High.

### SEC-12 Info: Environment overrides are honoured in release builds
- File: `apps/desktop/src/main.rs:224` (`FLUX_DATA_DIR`), `:288` (`FLUX_AUTOMATION`, dev only), `crates/flux-mcp/src/main.rs:16`, `:77` (`FLUX_EXE`).
- Evidence: `assets.rs:27-30` correctly ignores `FLUX_UI_DIR` in release because it would let the environment replace the privileged UI. `FLUX_DATA_DIR` is still read in release; it only changes where profiles, SQLite, and logs go. The UI is loaded from the exe directory, not the data root. A process that can set the user's environment can already run code as the user, so this is Info.
- Confidence: High.

### SEC-13 Info: Extension trust chain (read in full, no defect found)
- File: `apps/desktop/src/ext/crx.rs:84-139`, `ext/mod.rs:276-330`, `ext/manifest.rs:93-130`, `app/extcmd.rs:270-300`, `:609-645`.
- Evidence: CRX3 only (CRX2 refused); the RSA-PKCS#1 v1.5 / SHA-256 proof must verify over `"CRX3 SignedData\0" | len | header | zip`, the key must hash to the declared `crx_id`, and for store installs the id must equal the requested id. Protobuf parsing is bounds-checked (header cap 1 MiB, varint shift limit). Themes are rejected (`manifest.rs`), `version` is restricted to digits and dots (it becomes a folder name), and manifest-relative paths pass `safe_rel`. The manifest `key` is rewritten to the verified key. New installs and any update that adds permissions or changes source go through the confirm prompt (`ExtConfirm` token). Updates with the same source and no new permission strings install silently. Unpacked-folder loading is `cfg(feature = "dev")`.
- Limits (accepted design, record in `docs/EXTENSIONS.md`): the Web Store publisher proof is not checked, so trust is TLS to `clients2.google.com` plus the developer key; the update `codebase` URL may be any `https://` host, which is safe only because the signature and id are checked after download (150 MiB cap held in memory); `.zip` installs are unsigned and always prompt.
- Isolation check: extensions are synced only to page profiles; the chrome view uses the `Default` profile and `valid_profile` rejects `Default` (`webviews.rs:666`). This matters because `http://flux.ui/` would match an `<all_urls>` content-script pattern. Keep a test for it.
- Confidence: High.

### SEC-14 Info: `chrome-extension://` navigation is allowed in page tabs
- File: `apps/desktop/src/webviews.rs:78-82`.
- Evidence: `allowed_nav` accepts `chrome-extension://<valid id>/...` for any id and relies on Chromium to refuse web-initiated navigations to non-accessible resources (the code comment says so). Not tested here. Risk is limited because extension pages get no IPC.
- Recommendation: add an e2e check that a page link to `chrome-extension://<installed id>/options.html` is refused when not user-initiated, or restrict to ids in the registry.
- Confidence: Low.

### SEC-15 Info: External protocol handling is confirmation-gated
- File: `apps/desktop/src/app.rs:675-687`, `:1003-1013`, `:71-92`.
- Evidence: only `mailto:` and `tel:` offer a prompt; every other non-http(s) scheme is blocked with a toast. Launch needs a single-use id from the prompt (60 s, max 8 pending), rate-limited, via `rundll32 url.dll,FileProtocolHandler <url>` where `<url>` comes from the stored request, not from the UI message. Residual: mail clients that honour `mailto:` parameters (for example `attach=`) are outside Flux's control. No finding.
- Confidence: High.

### SEC-16 Info: Log redaction (D-05) is resolved by reading the call sites
- File: `apps/desktop/src/webviews.rs:185, 192, 265, 375, 382, 400, 494, 576`; `apps/desktop/src/app.rs:536`, `:682`.
- Evidence: `:185` logs scheme and host only (`origin_for_log`); `app.rs:536` logs command name and size only (`ipc_summary`); `webviews.rs:375` logs a session name or a fixed string, `:400` logs a wry error (no URL); `app.rs:682` logs the scheme. `Secret` prints `[redacted]` (`sessionio.rs:27-35`); HAR and net detail redact by default; automation audit logs command and tab id only. Log rotation and a panic hook exist (`main.rs:170-205`), so G-8 in the backlog is stale on those two points. Panic messages could carry data in theory; none was found.
- Confidence: High for the listed lines; the whole tree was not traced.

## 3. `unsafe` inventory (every use, no SAFETY comment on any)

All 53 keyword occurrences: none has a `// SAFETY:` comment. Risk column is a quick read, not a proof.

| File:line(s) | What | Risk |
|---|---|---|
| `ext/wv.rs:52, 81, 85, 89, 102, 116, 158, 170, 178, 191, 201, 209` | WebView2 COM calls: profile and extension list, enable, add, remove; `GetAvailableCoreWebView2BrowserVersionString` (PWSTR freed via `take_pwstr`) | Low; closures run on the UI thread |
| `perf.rs:340` | WIC image decode: `CreateDecoderFromFilename` with a NUL-terminated wide path, then `IStream::Read` into a sized buffer (`:377`) | Low |
| `platform.rs:65` | `GetKeyState` | None |
| `platform.rs:76` | accelerator-key handler body (COM args) | Low |
| `platform.rs:191, 206, 235, 271, 282, 295, 304, 320, 357, 378, 387, 393` | COM calls on the chrome and page controllers: DevTools protocol receive, settings, `add_ProcessFailed`, `ParameterObjectAsJson` | Low |
| `platform.rs:433-452` | `edge_proc` window subclass: casts `LPARAM` to `*mut NCCALCSIZE_PARAMS` when `WM_NCCALCSIZE` and `wParam != 0` | Medium to review; correct per Win32 contract |
| `platform.rs:455, 478, 490, 502` | `SetWindowSubclass`, `SetWindowPos`, window rect helpers | Low |
| `platform.rs:544, 553` | `BrowserProcessId`, process helpers | Low |
| `procs.rs:179` | `CreateToolhelp32Snapshot` loop, `CloseHandle` | Low |
| `procs.rs:204-215` | `GetProcessMemoryInfo` with `PROCESS_MEMORY_COUNTERS_EX2` cast to the base struct pointer and `cb` set to the larger size | Low; prefix layout |
| `procs.rs:221, 240, 256` | `GetProcessTimes`, `OpenProcess`, `CloseHandle` | Low |
| `procs.rs:272` | `GlobalMemoryStatusEx` | None |
| `procs.rs:312-318` | `TerminateProcess` after `pid_allowed` (descendant check, protected set) | Medium: PID reuse between check and open is theoretically possible; `tree_pids()` is re-read right before |
| `procs.rs:351` | `AddScriptToExecuteOnDocumentCreated` and `DownloadStarting` hook | Low |
| `procs.rs:469, 492 (unsafe fn read_infos), 555` | process-info collection and frame-info iteration | Low |
| `shield/webview.rs:70, 122, 210, 222, 249, 290, 334, 363` | request filter, `AddScriptToExecuteOnDocumentCreated`, `ExecuteScript` with static strings or JSON-escaped CSS | Low |

Findings from the table: none is exploitable from page content; see SEC-04.

## 4. Areas reviewed with no defect found ("not found")

- **Chrome IPC origin check** (`webviews.rs:171-188`, `ipc.rs:423-431`): the handler checks `req.uri()` against `http://flux.ui` / `flux://ui` with a path boundary (test rejects `flux.ui.evil.com`, `flux.uix`, `https://flux.ui`); failures are dropped and logged with scheme+host only. Not found: a bypass.
- **Page WebViews get no native bridge**: no `with_ipc_handler` on `build_page` or `build_popup`; injected scripts (`perf::INIT_JS`, Shield `WEBRTC_JS`, `GPC_JS`, cosmetic CSS) never call `postMessage` or any host object; `AddHostObjectToScript` is not used anywhere. Not found: a page-to-Rust channel.
- **Chrome navigation lock**: `with_navigation_handler` on the chrome view allows only the chrome origin and `about:`; `with_new_window_req_handler` denies. Page views block `flux.ui` (all hosts spelled with a trailing dot or userinfo handled in `allowed_nav`) and allow only http(s), `blob:`, `about:blank`, and valid-id extension URLs. `data:`, `file:`, `javascript:` are refused. Not found: a route to the privileged origin.
- **`flux://` handler path traversal** (`assets.rs:50-75`, `:97-153`): `rel_path` rejects `\`, `:`, and any non-`Normal` component; test covers `..`, `a/../../b`, backslash, drive letters; SPA fallback only for extensionless paths; the handler is registered on the chrome view only. `FLUX_UI_DIR` ignored in release. The `/snapshot/<n>` route serves the last freeze-frame only to a matching counter. Not found: traversal. The handler sets no CSP header; the CSP is a `<meta>` in `ui/index.html:6` (`default-src 'self'; script-src 'self'; connect-src 'self'`; no `unsafe-inline` for scripts).
- **IPC validation** (`ipc.rs`): `Cmd` is `#[serde(tag = "cmd", deny_unknown_fields)]`; `Ready`, `Layout`, `Overlay` etc. are typed; `normalize_url` accepts http(s) and `about:blank` only and rejects control characters; proxies pass `valid_proxy` (no credentials, no path) and are fail-closed in `webviews.rs:362-378`. Layout values are clamped to finite non-negative. Not found: an unvalidated command path. The inbound channel to the UI is `evaluate_script` with a serde-serialized JSON literal (`app.rs:242-251`), which is a valid JS expression, so page-derived titles and URLs cannot break out of it.
- **WebView2 settings**: DevTools off in public (`webviews.rs:229`, `with_devtools(cfg!(feature = "dev"))`; chrome DevTools needs dev plus debug build or `dev_features`, `app.rs:177-180`); F12 and Ctrl+Shift+I swallowed in public (`platform.rs:90-97`); browser accelerator keys off for chrome (`platform.rs:238`); password autosave and general autofill off (backlog 1.1 LIVE_VERIFIED); extension popups have `with_devtools(false)` and pinned navigation. `AreHostObjectsAllowed` is left at the WebView2 default, harmless because no host object is ever registered. Not found: a debugging backdoor in the public build.
- **Session isolation**: one named profile per session in one shared environment; sessions with a proxy get a separate environment folder (`proxy-<fnv1a>`). Isolation e2e exists but was not run (G-9). FNV-1a is only a folder name, not a security boundary. Not re-verified here.
- **Automation bind address and auth** (dev): `127.0.0.1` only, random port by default, per-run token, constant-time compare, `deny_unknown_fields` on every payload, 1 MiB line cap. See SEC-05 for the file.
- **SQLite contents** (`store.rs:9-30`, `:65-145`): workspaces, groups, sessions (name, profile id, colour, UA, proxy without credentials, shields flag), tabs (URL, title, favicon, emulation JSON), recently closed (URL, title, session), settings JSON, net rules JSON, app_state key/value. No cookies, passwords, tokens, headers, or page bodies. Net rules can hold header values the user typed (dev). Parameters are bound (`params!`); the only `format!` into SQL is a fixed table-name list and the migration version integer. See SEC-03 for temporary sessions.
- **Logging of headers and cookies** (`net.rs`, `app/netcmd.rs`): `tracing` calls in the net code log CDP method and error only (`netcmd.rs:97, 116, 150`). Cookie values live in memory (`net.rs`, `cookie.rs`) and in exports on request. `net.rs`, `pagectl.rs` and `automation.rs` are compiled only with `--features dev` (`main.rs:6-16`).
- **Shield list updates** (`shield.rs:34-64`, `:745-760`): HTTPS list URLs, 48 MiB cap, list format sniffed before use. Lists are unsigned third-party text; the engine applies network rules and CSS-only cosmetic rules (no scriptlet resources found in the injected JS). A hostile list could hide page elements or block sites; it cannot run script. Not found: code execution via lists.
- **Updates**: no application updater exists (G-5). The only network fetches in the public binary are Web Store download and update checks, and Shield lists.
- **Dependencies of note** (no advisory scan run): `wry =0.57.1`, `tao =0.37.2` pinned; `webview2-com 0.39.1`; `windows 0.62`; `rusqlite 0.37` bundled SQLite; `ureq 3` (HTTPS); `adblock 0.13.5`; `argon2`, `chacha20poly1305`, `rsa 0.9.10`, `zip 2`. See SEC-07.

## 5. STRIDE threat model

Mitigation status words: IN PLACE (code read), TESTED (unit test present), E2E (e2e test exists, not run in this audit), GAP.

| Threat actor / asset | S | T | R | I | D | E | Existing mitigation | Gaps (finding) |
|---|---|---|---|---|---|---|---|---|
| **Untrusted web page** (script, iframe, redirect, popup) | Fake chrome origin: `allowed_nav` blocks `flux.ui`; IPC origin checked | Rewrite of other session's data: separate profile per session | Not applicable | Cross-session cookie or cache read: separate named profiles; session isolation e2e | Tab-bomb or popup flood: popup rate limit per tab, `ext_limit`, tab suspension | Reach Rust: no bridge on page views; IPC only for chrome; `deny_unknown_fields`; devtools off; external schemes confirm-gated; title/URL data rendered as text | Downloads straight to disk (SEC-01); favicon fetch outside Shields (SEC-10); `chrome-extension://` nav relies on Chromium (SEC-14) |
| **Compromised or malicious extension** | Fake id: CRX3 signature and id-to-key match; `key` rewritten to verified key | Overwrite files: staging then rename; zip-slip and size caps | Install trail: logged without secrets; confirm prompt | Reads cookies and pages of its profile: by design, per-profile sync; permission review shown; native messaging flagged in `Ext` | Large package: 150 MiB download and 200 MiB unpack caps | Extension page has no IPC; popup navigation pinned to its origin; themes rejected; unpacked folders dev-only | Silent update path when permissions are unchanged (accepted); no Web Store publisher proof (SEC-13); device-name zip entries (SEC-08); extension content script on `http://flux.ui` only if installed in `Default` (guarded, keep a test, SEC-13) |
| **Malicious download** | Misleading filename: only the final path component is used | Overwrite an existing file: `unique_name` never overwrites | Toast with saved name | Path leak: not applicable | Disk fill: no quota (Info) | Executable reaches Downloads and can be launched by the user | SmartScreen feature disabled, no type warning, MOTW unverified (SEC-01) |
| **Unauthorized automation client** (dev binary) | Other local process: per-run 256-bit token, constant-time compare, loopback only | Command injection: typed payloads with `deny_unknown_fields` | Audit log: command and tab id only | Token file readable by same user (SEC-05) | Connection flood: thread per connection, 60 s read timeout, 1 MiB cap, 30 s reply timeout; no connection limit (Info) | `eval`, `cdp`, cookie tools = full access to every session: dev compile-time only; `pick_file` refused | Token file and stale file (SEC-05); no per-client scoping |
| **Vulnerable updates** (no updater yet, G-5) | A future updater must authenticate the publisher | Update tampering: today the installer is unsigned (G-4) | Release provenance not recorded | Not applicable | Bad update bricks install: no rollback design | Installer runs per user | No update channel, no code signing; extension updates are the only live update path (SEC-13). Record decision 5.6 and 5.7 before shipping an updater |
| **Compromised dependency** (crates, npm, WebView2 runtime, filter lists) | Typosquat: Cargo.lock committed, wry/tao pinned with `=` | Malicious build script: not reviewed here | Not applicable | Data exfil from a crate: no network allow-list in-process | Runtime regression (test switch, SEC-09) | A crate runs with full user rights; `unsafe` only in the app crate | No `cargo audit` or `cargo deny` in CI (SEC-07); npm tree not audited here; filter lists unsigned text (cannot run script); WebView2 evergreen runtime is outside the repo |
| **AI prompt injection via MCP page content** (dev binary only) | Injected text poses as user instruction: no marker (SEC-02) | Model sets cookies or navigates: tools available | Audit log has command and tab id only (no result, by design) | Model reads cookies, headers, page text and sends them out via `navigate` or `eval_js` (SEC-02) | Loop or long waits: 30 s reply timeout, 60 s `net_wait_for` cap | Model drives `eval_js` and `cookie_set` with full session rights; no per-tool consent | SEC-02; keep MCP and automation out of the public binary (confirmed: compile-time only) |
| **Local attacker with same-user access** (out of scope per `docs/SECURITY.md`) | Not defended | SQLite, extension folders, `automation.json` are plain files | Not applicable | Profile data and exports readable | Not applicable | Can already run code as the user | Documented as out of scope; keep exports out of the data folder |

## 6. Doc and backlog corrections found during the audit

- `docs/TASK_BACKLOG.md` G-12 says no CI; `.github/workflows/ci.yml` exists (fmt, clippy both editions, tests both editions, UI check and build). It does not run e2e, `cargo audit`, or the `-E2E` flag.
- G-8 (no crash capture, no rotation) is partly stale: `main.rs:170-205` installs a panic hook and rotates `flux.log` once above a size cap. Dumps are still absent.
- `docs/SECURITY.md` says "Dev features can be disabled with the `dev_features` setting"; in code `dev_features` only matters for the dev binary (`app.rs:179`, `model.rs:454`), and the public binary has no such features at all. Update when P1-2b lands.
- `docs/SECURITY.md` says an external-scheme prompt appears for "a custom scheme". The code prompts for `mailto:` and `tel:` only and blocks others (`app.rs:677`). Fix the doc, not the code.
- `ARCHITECTURE.md` lists the Browser core, WebView manager, Store and Platform adapter twice (built and planned rows).

## 7. Suggested order of work

1. SEC-01: verify MOTW on a real download and decide on the SmartScreen flag.
2. SEC-03 before P3-5: filter temporary sessions out of `Store::save`, with a test.
3. SEC-11 / P1-2b: Rust-side enforcement test before any runtime-gating move.
4. SEC-02: untrusted-content envelope and opt-in sensitive tools in the MCP crate.
5. SEC-07: add `cargo audit` and `npm audit` to CI.
6. SEC-04 and SEC-08: SAFETY comments and reserved-name rejection while touching those files.

Unverified in this audit: any run behaviour (downloads, MOTW, e2e isolation), `cargo audit` results, UI source (`ui/src`), `installer/`, `scripts/`, and the full `net.rs` and `shield.rs` bodies beyond the cited lines.
