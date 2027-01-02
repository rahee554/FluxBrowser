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
  is launched. Settings can send `mailto:` to a website instead, or turn both off (OD-041): the website is the user's, a page only
  fills in one encoded place of its address, and only the tab in front may, once in 3 s. A page cannot register itself for such links (`NO_LINK_CLAIM`, `webviews.rs`).
  Rust launches a confirmed URL only with the short-lived id from that prompt (60 s, one use;
  `app.rs:71`, `app.rs:78-88`). Prompts are rate-limited to 1 per 3 s (`app.rs:204`, `ext_limit`). Declining sends nothing.
- **Popups** open as new tabs in the opener's session, rate-limited per tab.
- **Extensions** are signature-checked (CRX3, RSA/SHA-256, key must match the id), unzipped with zip-slip and size caps,
  and installed only after a permission review. Their pages, popups and windows get no IPC and run inside the account's profile.
  A window without an address bar opens only for a page of the extension itself. A package without a signature never gets the data
  of a signed one with the same id (OD-036).
- **Side panels** of extensions (OD-038) follow the rules of their windows: own pages only, no IPC, asked for with the secret key or from a
  frame of the same extension. None beside a private tab or behind a lock. Without a press of the user a panel gets no keyboard and
  covers no other one. Agents cannot place a panel and do not learn of one beside a tab of the secret profile.
- **Tabs that an extension opens** (behind the one in front, or drawn out of sight for 30 minutes, 4 hours at most without a look) need
  the secret key at the end of the address in a tab. A website that writes the marks itself gets a usual tab. Flux takes key and marks off before the address is used.
- **Shortcuts** of extensions never take the keys for editing text (also Ctrl with Insert, Delete, Home, End and the arrows), and only work where the extension runs.
  See [EXTENSIONS.md](EXTENSIONS.md).
- **Favicons** are filtered before they reach the UI.
- **Session isolation.** Each session is its own WebView2 profile. Cookies, storage, and cache do not cross
  sessions. Checked by the isolation e2e test (`cargo test -p flux --test e2e -- --ignored`).
- **Suspension exemptions.** Tabs that must stay live (for example, pinned tabs) are not suspended.
- **Persistence.** State writes are debounced. A corrupt database is moved aside (`flux.db.corrupt-<ts>`)
  and a fresh one is created. The chrome recovers after a crash.
- **No secrets in code or SQLite, with one exception.** Cookies stay in WebView2 profile storage. Saved passwords are
  sealed in `flux.db` (OD-031 amended rule; CLAUDE.md still says no secrets in SQLite, see the report). Everything else in
  SQLite is metadata or sealed (see [Encryption at rest](#encryption-at-rest-od-030)). `.env` is local and never committed.
- **Downloads** go to the user's Downloads folder. (Verified by the manual check in
  [DEVELOPMENT.md](DEVELOPMENT.md), not by automated test.)
- **Developer features** are in the public binary but off until Developer Mode and the matching toggle are on
  (`Cmd::dev_gate`, one dispatch point; refused commands are dropped and logged by name only). The exception is
  WebView2's own DevTools: with Developer Mode off they work, as in Chrome (OD-025). With Developer Mode on and the
  DevTools toggle off, F12 and Ctrl+Shift+I do nothing and WebView2 DevTools is disabled per view. Net capture, replay, HAR
  export, request rules and cookie tools refuse private (temporary) sessions; session export excludes private sessions
  and drops cookies unless cookie tools are on; session import ignores cookies unless cookie tools are on; CDP error
  payloads are never logged. The old `dev_features` setting is ignored (OD-021). Developer features are gated by
  their own switches under Developer Mode (`Settings::effective()`); see [EDITIONS.md](EDITIONS.md).

## Page-facing features (OD-025)

| Feature | Boundary | Code |
|---|---|---|
| Web Store "Add to Flux" button | Script in an isolated world the page cannot reach, on `chromewebstore.google.com` detail pages. No bridge: it only answers one CDP call. Counts only for the same active tab and address. The review dialog still comes first. | `app/pagecmd.rs` `store_refresh`, `store_answer` |
| Page menu | Our items act in Rust. The page never learns of them. | `platform.rs` `hook_page_menu` |
| Docked DevTools | WebView2's own window is moved into ours. No debugging port. | `devdock.rs` |
| Permission question | Flux's own. "Until I close this site" is kept in memory only. Private tabs save nothing. At most 8 open questions per tab. | `permissions.rs` |
| Which session to sign in with (OD-042) | Decided from the addresses of tabs, never from a page. Only the address where the sign-in began goes to the chosen session, without query, fragment, credentials and paths that could hold a key. The interface gets the host only. A session that was not offered is refused. Never for private, secret, profile and agent tabs, nor to a session with another proxy; agents cannot answer. | `signin.rs`, `app.rs` `sign_in_with` |
| Request interceptor | Interceptor switch (`developer.interceptor`). Refused in private tabs. Nothing written to disk except a file the user exports (Downloads; cookies and sign-in headers only if ticked; refused for private windows and the Secret profile). At most 200 wait. Requests held for an agent go on after 60 s. Headers are redacted for agents unless `include_secrets`. | `app/intercept.rs`, `app/netexport.rs` |
| API client | Developer Mode switch (`developer.api_client`). Sent from Flux, not from the page. Cookies only when ticked, and never with an unchecked certificate unless the address is this computer. Sign-in headers and cookies never follow a redirect to another site. Nothing of a request or answer is logged or stored. | `api.rs`, `app/toolcmd.rs` |
| JSON view | Developer Mode switch (`developer.json_view`). Runs in an isolated world the page cannot reach, only on pages of type JSON. | `app/toolcmd.rs` (`json_page`), `ui/src/lib/jsonview.js` |
| Custom DNS | `https://` only, no sign-in. No fall-back to another server. | `dns.rs` |
| Site user agents | Value and site are validated in Rust. | `ua.rs` |

## Debugging port (OD-022)

`developer.debug_port`, off by default, applies at start. WebView2 then listens on 127.0.0.1:9222 (or the next free port up
to 9231) without a password. Since 0.3.0 the switch is used up after one run unless `developer.debug_port_keep` ("Open it at every
start") is on (`app.rs:293-298`, `model.rs:575-577`).

- Any program on the computer can read and control every page in the main browser process, private tabs included.
- The interface (the only view with IPC) runs in a browser process of its own that has no port. Sessions with their own
  proxy have no port either.
- `--remote-allow-origins` is never set, so a web page cannot open a control connection (checked live). The port's plain
  list of open pages has no such check; an extension that may read every site can probably read it.
- Agents cannot change the switch. `FLUX_DEBUG_PORT=1` works only in a separate agent profile and is never saved.

## Links from other programs (OD-051)

Any program of the user can start `flux.exe --open-link <address>` or send the running window the same in a `WM_COPYDATA` message (`links.rs`).
Only `http` and `https` addresses of at most 32,000 characters count, without the interface's own host. They open as a tab of Main, never in a
profile, a private tab or behind the lock. Nothing that follows the address on the command line is read, so an address cannot bring `--mcp` or
`--headless` along. No address is logged. The address type of Flux (`FluxHTML`) is not a protocol of its own, so a website cannot start it by name.

## Files of this computer (OD-052)

- **Which:** a `.pdf` or `.svg` file that Windows hands over (`--open-file`, or the same `WM_COPYDATA` message) and the files that were open the last time.
  `links.rs` keeps the list; `allowed_nav` lets a tab go to a `file:` address only if it is on it. Websites, typed addresses, extensions, agents and imported
  session files add nothing to it.
- **What such a page can load:** pictures in its own folder and the folders there, and nothing else of the computer. The request hook (`shield/webview.rs`, `links::shut`) answers every other `file:`
  request with an empty 403, and every one to a server, pictures too: Windows would sign in there as the user. Frames to files are cancelled (`platform.rs`).
  Without the hook a file does not open.
- **Flux as administrator** takes no file on a server from another program.
- **Previews** (`crates/flux-shell`): Windows runs the DLL in a `dllhost.exe` and hands it the bytes. It opens no file and no address. Files above 64 MB get
  the icon; at most four are drawn at once, and Explorer waits 8 seconds.

## Encryption at rest (OD-030)

| Data | How | Who can read it |
|---|---|---|
| Private tabs | Nothing is written (InPrivate). | - |
| Secret profile folder | Sealed while locked (`vault.rs`): X25519 and ChaCha20-Poly1305. The private key is wrapped with Argon2id from the PIN, then DPAPI. **Not sealed while a tab of the profile runs after the lock** ("Stay active", or a messaging tab with "Notifications while it is locked", OD-045, OD-047): `profilecmd.rs:579-590`. A kept tab in a call may go on using the camera or microphone (known limit). After a restart nothing arrives until the PIN was entered once. | The PIN holder, as this Windows user; while such a tab runs, anyone who can read the folder. |
| Secret profile tab addresses in `flux.db` | Sealed to the same key. | As above. |
| `flux.db` rows: tabs, history, bookmarks, closed tabs, site zoom, settings | `crypt.rs`: ChaCha20-Poly1305, key wrapped by DPAPI. | Programs of this Windows user. |
| Saved passwords in `flux.db` | Sealed per login (`logins.rs`), with its own key wrapped by DPAPI. Also in a portable copy. | Programs of this Windows user. |
| Cookie values of ordinary profiles | By WebView2, key wrapped by DPAPI. | Programs of this Windows user. |
| Site storage, cache and history files of ordinary profiles | **Not encrypted by Flux.** WebView2 writes them and has no switch. ENC-3 is BLOCKED until the owner chooses. | Anyone who can read the folder. |

- A portable copy keeps the rows of `flux.db` plain, because a DPAPI key does not open on another computer. Saved passwords
  are the exception (their key is also DPAPI-wrapped, so they open only on the computer and for the user that saved them).
- "Only Flux can decrypt it" is not possible for data that opens without a password: every program of the same Windows
  user can ask Windows for the same key. The secret profile is the exception, because its key needs the PIN.
- A short PIN holds off a person at the keyboard, not a program. A longer password is the protection against that.
- While Flux runs, addresses of locked tabs are in memory. While the secret profile is unlocked its files are readable.
- Deleted plain files may be recovered with special tools. BitLocker or device encryption covers that.
- If Windows cannot open the database key (another user, a reset account), the file is kept under a new name and Flux
  starts empty and says so. An older Flux cannot read the encrypted `flux.db`.

Full reasoning and the open limits: [OD-030](decisions/OD-030-encryption-at-rest.md).

## Clearing one site (OD-044, 0.3.0)

- `site_clear` (history, stored data and answers of one website) acts on one session only (`site.rs`, `app/sitecmd.rs`). Seen
  in the running app on 2026-12-31 with two sessions on one site: the isolated one was signed out, the main one kept its cookie and
  its storage. A test in the repository for this (required by OD-044) is still missing.
- Agents are refused for it and for the history removals (`automation.rs:581`). Only the user's window can start it.
- Stored files that WebView2 keeps per site cannot be deleted one site at a time (OD-044, Limits).

## Pictures of tabs (OD-048)

`Browser::picture_of` decides what the picture of a tab may show: the rule of the tab, else `interface.private_picture` (default "hide") for
private tabs and the secret profile, else the page. A tab whose session is unknown counts as private. With "hide" no picture is made. With
"blur" Rust shrinks it to 24 pixels before the interface gets it. A picture that no longer fits the rule is dropped at once. Pictures are made in
memory; none is written to disk. Agents cannot change either rule.

## Extension data from Main (OD-049)

The one way data goes from a session to another: the user sends what an extension saved in Main to one session, after switching on
`ext_share` and answering a question. Never out of a profile, never into a private or locked one, never for an agent (command and setting
are both refused). The data passes through the memory of Flux; it is not written to a file or a log, and neither are script errors. In the secret profile it is
encrypted with the rest while locked.

## Page tools and run_script (OD-032)

- **Page tools** (`developer.page_tools`, Developer Mode; refused for locked tabs). `snippet_run` runs the user's own code in
  the page, as the DevTools console does (256 KB, 30 s). `page_check` reads the page in an isolated world. `site_reset`
  clears cookies, storage and service workers of one origin in this session. `local_servers` lists listening ports on this
  computer. Code: `app/toolcmd.rs`. Commands: [IPC](IPC.md#page-tools-switch-developerpage_tools-refused-for-locked-tabs).
- **`run_script`** (MCP). The script runs in a hidden helper view with an in-memory profile, no network, no IPC, no address
  bar, and no way to call Flux. The helper asks Flux for each step and cannot start one itself. Each step is an ordinary
  agent command, so the switches, refusals and private and secret tab rules apply. A run ends after 60 s (at most 300 s),
  and at once when the user pauses agents or turns agent control off. Settings, extensions, saved passwords, session
  export and import, and data deletion are not on the list. Code: `app/scriptcmd.rs`, `crates/flux-mcp/src/run.rs`.

## Automation API

Off by default. Turn it on with the AI Agent Control switch under Developer Mode (`developer.agent_control`). It runs in the
same binary, `flux.exe`. `FLUX_AUTOMATION=1` works only with `FLUX_DATA_DIR` set to another folder ([EDITIONS.md](EDITIONS.md), OD-021). When off there is no listener, no `automation.json`, and open connections are refused.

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
