# Security

Status: most rules below are enforced in code and covered by tests. Items marked **(planned)** are not built.

## Threat model

- Web pages are untrusted. They run arbitrary script, can try to reach the native layer, and can try to
  escape their profile or session.
- The chrome UI is the only privileged view. It ships with the app, but it renders data that came from pages
  (titles, URLs, favicons), so it treats that data as text, never as markup or commands.
- Local attackers and other local processes are mostly out of scope. The automation API is the exception:
  it must be localhost-only and token-authenticated.

## Rules

- **Pages get no IPC.** No native bridge, no injected `window.ipc`, no page script that talks to Rust.
- **Chrome IPC is validated.** Messages must come from the chrome origin (`flux://ui/`). Any JSON that
  does not parse into the `Cmd` enum is dropped and logged (`deny_unknown_fields`). Unit tests cover parse
  and origin checks in `apps/desktop/src/ipc.rs`.
- **Opaque chrome.** The chrome CSP in `ui/index.html` is strict: `default-src 'self'`, `script-src 'self'`,
  `connect-src 'self'`. Page-derived strings are rendered as text.
- **Navigation allow-list.** Only the chrome origin and http(s) may load in the views; the chrome origin is
  blocked as a page target (`webviews.rs`).
- **External schemes need confirmation.** Only `mailto:` and `tel:` get a `confirm_external` prompt
  (`apps/desktop/src/app.rs:675-682`). Other schemes are blocked and a toast is shown (`app.rs:683-686`); nothing
  is launched. Rust launches a confirmed URL only with the short-lived id from that prompt (60 s, one use;
  `app.rs:71`, `app.rs:78-88`). Prompts are rate-limited to 1 per 3 s (`app.rs:204`, `ext_limit`). Declining sends nothing.
- **Popups** open as new tabs in the opener's session, rate-limited per tab.
- **Extensions** are signature-checked (CRX3, RSA/SHA-256, key must match the id), unzipped with zip-slip and size caps,
  and installed only after a permission review. Their pages and popups get no IPC and run inside the account's profile.
  See [EXTENSIONS.md](EXTENSIONS.md).
- **Favicons** are filtered before they reach the UI.
- **Session isolation.** Each session is its own WebView2 profile. Cookies, storage, and cache do not cross
  sessions. Checked by the isolation e2e test (`cargo test -p flux --test e2e -- --ignored`).
- **Suspension exemptions.** Tabs that must stay live (for example, pinned tabs) are not suspended.
- **Persistence.** State writes are debounced. A corrupt database is moved aside (`flux.db.corrupt-<ts>`)
  and a fresh one is created. The chrome recovers after a crash.
- **No secrets in code or SQLite.** Cookies and passwords stay in WebView2 profile storage. SQLite holds
  metadata only. `.env` is local and never committed.
- **Downloads** go to the user's Downloads folder. (Verified by the manual check in
  [DEVELOPMENT.md](DEVELOPMENT.md), not by automated test.)
- **Developer features** are in the public binary but off until Developer Mode and the matching toggle are on
  (`Cmd::dev_gate`, one dispatch point; refused commands are dropped and logged by name only). The exception is
  WebView2's own DevTools: with Developer Mode off they work, as in Chrome (OD-025). With Developer Mode on and the
  DevTools toggle off, F12 and Ctrl+Shift+I do nothing and WebView2 DevTools is disabled per view. Net capture, replay, HAR
  export, request rules and cookie tools refuse private (temporary) sessions; session export excludes private sessions
  and drops cookies unless cookie tools are on; session import ignores cookies unless cookie tools are on; CDP error
  payloads are never logged. The old `dev_features` setting is ignored (OD-021). Developer features are gated by
  their own switches under Developer Mode (`Settings::effective()`); see [EDITIONS.md](EDITIONS.md). Console capture status: [audit/FEATURE_INVENTORY.md](audit/FEATURE_INVENTORY.md).

## Page-facing features (OD-025)

| Feature | Boundary | Code |
|---|---|---|
| Web Store "Add to Flux" button | Script in an isolated world the page cannot reach, on `chromewebstore.google.com` detail pages. No bridge: it only answers one CDP call. Counts only for the same active tab and address. The review dialog still comes first. | `app/pagecmd.rs` `store_refresh`, `store_answer` |
| Page menu | Our items act in Rust. The page never learns of them. | `platform.rs` `hook_page_menu` |
| Docked DevTools | WebView2's own window is moved into ours. No debugging port. | `devdock.rs` |
| Permission question | Flux's own. "Until I close this site" is kept in memory only. Private tabs save nothing. At most 8 open questions per tab. | `permissions.rs` |
| Request interceptor | Request rules switch. Refused in private tabs. Nothing written to disk. At most 200 wait. Requests held for an agent go on after 60 s. Headers are redacted for agents unless `include_secrets`. | `app/intercept.rs` |
| Custom DNS | `https://` only, no sign-in. No fall-back to another server. | `dns.rs` |
| Site user agents | Value and site are validated in Rust. | `ua.rs` |

## Debugging port (OD-022)

`developer.debug_port`, off by default, applies at start. WebView2 then listens on 127.0.0.1:9222 (or the next free port up
to 9231) without a password.

- Any program on the computer can read and control every page in the main browser process, private tabs included.
- The interface (the only view with IPC) runs in a browser process of its own that has no port. Sessions with their own
  proxy have no port either.
- `--remote-allow-origins` is never set, so a web page cannot open a control connection (checked live). The port's plain
  list of open pages has no such check; an extension that may read every site can probably read it.
- Agents cannot change the switch. `FLUX_DEBUG_PORT=1` works only in a separate agent profile and is never saved.

## Automation API

Off by default. Turn it on with the Agent control switch under Developer Mode (`developer.agent_control`). It runs in the
same binary, `flux.exe`. `FLUX_AUTOMATION=1` works only with `FLUX_DATA_DIR` set to another folder (CLAUDE.md,
[EDITIONS.md](EDITIONS.md), OD-021). When off there is no listener, no `automation.json`, and open connections are refused.

- Binds 127.0.0.1 on a random port. Every request needs a per-run random token, compared in constant time.
- Port, token, and pid go in `<data root>\automation.json`, rewritten on each start. Anyone who can read
  that folder can drive the browser.
- Each command is written to `<data root>\logs\automation.log`: command name and tab id only, never scripts
  or the token.
- Requests are validated before they reach the event loop. The listener thread never touches WebViews.
- `eval_js` runs arbitrary JavaScript in a page, with that session's cookies and storage. Treat it as full
  access to logged-in sessions. Use throwaway sessions and a throwaway `FLUX_DATA_DIR` for testing.

Details: [MCP.md](MCP.md).

## Reporting

Report vulnerabilities privately through GitHub's private vulnerability reporting:
https://github.com/rahee554/FluxBrowser/security/advisories/new. Do not open a public issue for an unfixed vulnerability.
The root [SECURITY.md](../SECURITY.md) gives the same instructions.
