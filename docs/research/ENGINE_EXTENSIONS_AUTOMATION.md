# Research: engine, extensions, cross-platform, automation

Date: 2026-12-05. Status: research notes, not a decision. Confidence tags: **[C]** confirmed in a primary source fetched
for this note (URL inline), **[R]** recalled from prior knowledge or from reading the repo, not re-verified now,
**[?]** unconfirmed, needs a spike. The Microsoft Learn extension pages returned 404 or truncated text during this
research, so most extension API claims below are **[R]/[?]**.

Repo context read: `docs/EXTENSIONS.md`, `docs/POC_FINDINGS.md`, `docs/SESSION_MANAGEMENT.md`. Already used in
`apps/desktop/src` (grep): `with_profile_name`, `with_additional_browser_args`, `AddBrowserExtension` (+ `GetBrowserExtensions`
via `ICoreWebView2Profile7`), `CallDevToolsProtocolMethod`, `WebResourceRequested` (+ filter with request source kinds),
`DownloadStarting`, `ProcessFailed`, `TrySuspend`, `MemoryUsageTargetLevel`. Not used: `IsInPrivateModeEnabled`
(`CreateCoreWebView2ControllerOptions`), permission events, PiP handling.

## 1. WebView2 capability facts

| Topic | Fact | Source / tag |
|---|---|---|
| Process model | One browser process per user data folder (UDF); the process group also holds renderers, GPU, audio helpers. Environments configured identically on the same UDF share that group; a differently configured one fails to create views. | [C] https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/process-model |
| Renderer sharing | A renderer is not tied to one WebView2; it can serve frames of several views on the same UDF, governed by Chromium site isolation. A new view with a different site usually starts a new renderer. | [C] same page |
| Profiles | Multiple profiles inside one environment/UDF via `ProfileName` on controller options (Wry: `with_profile_name`). Same environment, so one browser process; separate cookie/cache/storage per profile. Profile data lives under the UDF. Delete via `CoreWebView2Profile.Delete`. | [R]; Flux already relies on it (POC_FINDINGS) |
| InPrivate | `CreateCoreWebView2ControllerOptions.IsInPrivateModeEnabled` gives an in-memory profile (no disk). Not exposed by Wry 0.57 builder as far as we use it; needs raw controller options or `with_environment`. | [R] [?] for Wry exposure |
| Memory cost | No official per-profile number found. Expect each profile with a live view to add its own network/storage state in the shared browser process plus at least one renderer per distinct site/profile (renderers are not shared across profiles [?]). Measure, do not assume (see section 5). | [?] |
| Memory control | `MemoryUsageTargetLevel` (Low/Normal) on `ICoreWebView2_19`; `TrySuspend`/`Resume` on `ICoreWebView2_3` (view must be hidden; suspends timers and throttles renderer). Both already wired. | [R] https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/overview-features-apis |
| Failures | `ProcessFailed` (browser exit, render exit, unresponsive, frame render exit, utility/sandbox/GPU/PPAPI kinds); also `FrameCreated`/frame events. Browser-process failure kills every view in the environment. | [C] process-model page names `ProcessFailed`; kinds [R] |
| Runtime updates | Evergreen runtime updates itself independent of the app (Chromium security fixes arrive without a Flux release); Fixed Version bundles the runtime and then Flux owns security patching. App must tolerate newer runtime and feature-detect APIs by interface QI. | [R] https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/distribution |
| CDP | `CallDevToolsProtocolMethod(method, jsonParams)` and `GetDevToolsProtocolEventReceiver(event).add_DevToolsProtocolEventReceived` on the **default** frame target only. Recommended by Microsoft for features WebView2 lacks. Domains available are those of Edge's CDP: Network, Fetch, Emulation, Input, DOM, Runtime, Page (`captureScreenshot`), Accessibility, Log, Target (auto-attach for iframes/workers [?]). `Browser.*` and `Target.createTarget` are not useful. `CapturePreview` is the native screenshot alternative. | [C] CDP recommended per https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/overview-features-apis; domain list [R] |
| WebResourceRequested | Filter by URI pattern + resource context + request source kind (document, shared worker, service worker). Can inspect and replace request/response (headers, body stream). Limits: response body for network passthrough is not a stream you can tee cheaply; cannot see WebSocket frames; service-worker and shared-worker traffic needs the explicit source-kind filter; modifying response bodies disables some caching/streaming optimisations. Extension requests are not delivered [?]. For full network observation prefer CDP `Network` (+ `Fetch` for interception). | [R] |
| Downloads | `DownloadStarting` (cancel, set path, hide default UI, `Handled`), `BytesReceivedChanged`, `StateChanged`; Profile `DefaultDownloadFolderPath`. | [C] DefaultDownloadFolderPath on CoreWebView2Profile per features page; rest [R] |
| Print / PDF | `PrintToPdf`, `PrintToPdfStream`, `ShowPrintUI` (browser/system dialog), `Print` (with settings). PDF viewing is Edge's built-in viewer; the built-in PDF toolbar can be switched off by settings. | [R] |
| Fullscreen | `ContainsFullScreenElementChanged` event; the host must resize the view to the window/monitor (Wry gives no auto-fullscreen). F11 is host-owned. | [R] |
| Permissions | `PermissionRequested` (camera, mic, geolocation, notifications, clipboard, etc.) with `Allow/Deny/Default`; `Profile.PreferredTrackingPreventionLevel`; saved-permission UI via `ICoreWebView2_?`/`ShowSaveAs`... not needed. Without a handler the default Edge prompt shows. | [R] |
| PiP | Chromium PiP works inside a WebView2 as a separate top-level window; there is no dedicated host API [?]. Document PiP (`documentPictureInPicture`) likewise [?]. Spike before promising. | [?] |
| Features page | Lists extensions, profiles, memory target, CDP, InPrivate etc. in one place. | [C] https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/overview-features-apis |

Implication: **no per-view process control.** The only process-level knobs are environment/UDF (separate browser
process, higher cost), `MemoryUsageTargetLevel`, `TrySuspend`, and closing views.

## 2. Extensions in WebView2

### 2.1 What Microsoft documents

- Extensions are off by default; `AreBrowserExtensionsEnabled` is an environment option. With it off, `AddBrowserExtension`
  fails with `ERROR_NOT_SUPPORTED` and listing returns nothing. [C]
  https://github.com/MicrosoftEdge/WebView2Feedback/blob/main/specs/Extensions.md
- `AddBrowserExtension(extensionFolderPath)` takes an **unpacked folder** containing `manifest.json` (no CRX/ZIP entry
  point); missing manifest gives `ERROR_FILE_NOT_FOUND`; folders starting with `_` give `E_ACCESSDENIED`; files are **not
  copied** into the UDF (editing or deleting the folder removes the extension); same id twice keeps the later one;
  enabled state persists per profile; `Remove` twice throws; apps sharing a profile must coordinate removal. [C] same
  spec; API: https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/win32/icorewebview2profile7
  (interface in SDK 1.0.2210.55 per search result [C]).
- The spec lists **no** supported manifest versions and **no** supported `chrome.*` API list. [C] (absence). Treat
  everything below as **[?]** until tested in the compat harness.
- Scope is per profile (`Profile.GetBrowserExtensions`). [C] spec; Flux matches this (EXTENSIONS.md).

### 2.2 Compatibility matrix (expectations, **[?] unless noted**)

Legend for a row: where the capability lands. "Native" = works in WebView2 as-is; "Adapter" = Flux must supply glue
(host-side UI/Rust); "Custom" = Flux must implement behaviour itself; "Unsupported" = cannot work with this engine;
"Alt engine" = realistic only on CEF/Chromium embedding.

| Capability | Native WebView2 | Needs adapter in Flux | Custom impl | Unsupported | Needs alternative engine |
|---|---|---|---|---|---|
| MV3 manifest load, content scripts, `chrome.runtime`, `chrome.storage` (local/sync/session) | likely yes [R] | no | no | no | no |
| MV3 background service worker (alarms, messaging, `chrome.alarms`) | likely yes [?] | no | no | no | no |
| MV2 background pages | uncertain, repo says "only if the runtime still loads it" | no | no | probably (Chromium has phased out MV2) [R] | no |
| Toolbar action popup / options page | page loads as a URL; WebView2 has **no** extension toolbar | **yes**: Flux renders action UI, opens popup as its own view (already done in `extcmd.rs`) | no | no | no |
| `chrome.action` badge/title/icon updates | events fire in the worker; no UI sink | **yes**: observe via CDP or polyfill, draw in chrome UI [?] | no | no | no |
| `chrome.tabs` / `chrome.windows` | there are no Edge tabs; calls likely return empty or fail [?] | **yes**: shim exposing Flux tabs (query/create/update/sendMessage) - needs a bridge into extension contexts, which conflicts with "no native bridge into page WebViews" unless confined to extension origins | partly | partly | for full fidelity |
| `chrome.scripting.executeScript`, `tabs.sendMessage` to a Flux tab | content scripts run in Flux page views, so messaging inside the profile may work if extension host sees them as tabs [?] | **yes** (tab id registry) | no | no | no |
| `chrome.webRequest` (observe) | partial or none [?] | maybe, fed from CDP Network | no | no | CEF |
| `chrome.webRequest` blocking (MV2) | no | no | no | yes | CEF |
| `declarativeNetRequest` (static rulesets, uBO Lite) | plausible: it is a renderer/network-service feature, not Edge UI [?] | no | fallback: Flux Shield (built-in blocker) | if absent | no |
| `chrome.cookies`, `chrome.storage`, `chrome.alarms`, `chrome.idle`, `chrome.i18n` | likely yes [?] | no | no | no | no |
| `chrome.contextMenus` | events but no host menu | **yes**: surface items in Flux context menu | no | no | no |
| `chrome.commands` (shortcuts) | no host hook | **yes**: map to Flux accelerators | no | no | no |
| `chrome.notifications` | maybe | maybe | no | no | no |
| `chrome.downloads` | likely tied to Edge downloads UI [?] | maybe: bridge to `DownloadStarting` | no | no | no |
| `chrome.nativeMessaging` | needs browser-registered hosts keyed by browser's registry path (`HKCU\Software\Microsoft\Edge\NativeMessagingHosts` or Chrome's) [R]; app-level behaviour unconfirmed | **yes** if it works at all | custom host launcher | likely | CEF |
| `chrome.identity` (OAuth, `launchWebAuthFlow`) | needs Edge sign-in/redirect plumbing | no | possible custom flow | `getAuthToken` (Google account) yes | CEF |
| `chrome.sidePanel`, `chrome.devtools.*` panels (React DevTools) | no devtools panel host | no | **hard**: DevTools extension pages need DevTools-in-WebView (inspect via native DevTools has no extension panels [?]) | yes for panels | CEF (DevTools extensions supported by Chromium) |
| `chrome.management`, `chrome.permissions` runtime prompts | uncertain | **yes** prompts | no | partly | no |
| `chrome.runtime.onInstalled`, update | no store updater | **yes**: Flux's updater (already built) | no | no | no |
| Theme extensions | crash the browser process | n/a | no | **rejected** (already enforced in Flux) | no |

### 2.3 Phased strategy and realistic expectations

No promise of universal compatibility. Tier by observed behaviour, record in the compat registry (already exists).

1. **Phase 0, harness:** automated test that installs each target extension into a fresh profile, loads a fixture page,
   asserts content-script effects and worker liveness, and logs missing `chrome.*` calls (via CDP `Runtime.exceptionThrown`
   from the worker target [?]). Output is the real matrix; replace every **[?]** above.
2. **Phase 1, content-script and DNR extensions:** Dark Reader (content scripts + storage + popup) and uBlock Origin Lite
   (MV3, declarativeNetRequest) are the best bets. Expect popups to work through Flux's action host. Fallback for
   uBO Lite: built-in Shield. Success is plausible, not guaranteed.
3. **Phase 2, tabs/windows shim:** needed by many extensions (Bitwarden quick-actions, Grammarly). Needs a small, audited
   extension-origin-only bridge; do not touch page views. Risk: Bitwarden uses native messaging for biometric unlock
   (will not work) and `chrome.tabs` heavily for autofill; basic vault + autofill may work, desktop-app integration will not.
4. **Phase 3, hard cases:** Grammarly (heavy content scripts, `identity`, runs in iframes; expect partial or none),
   React DevTools (needs DevTools panels: not available on WebView2; the standalone `react-devtools` app or in-page
   backend over CDP is the alternative), password managers with native messaging (1Password, KeePassXC-Browser:
   likely unsupported). If these become hard requirements the only real fix is a CEF backend (section 3).
5. Publish a per-extension "works / partial / unsupported" list in the UI rather than a blanket claim.

### 2.4 Compliant Chrome Web Store install

- The CRX download endpoint Flux uses (`clients2.google.com/service/update2/crx`) is Chromium's update protocol, not a
  documented public API; Google can change or block it (already noted in EXTENSIONS.md). [R]
- The Chrome Web Store Terms of Service restrict use of the store by clients other than Chrome-family products; I did not
  find a clean statement allowing third-party browsers to install from it. **[?] legal review needed**; the safe stance is
  to label installs as user-initiated, not scrape or mirror the store, and keep a non-store path (local CRX/ZIP, Edge Add-ons
  for Edge-targeted builds, per-extension publisher downloads). Microsoft Edge Add-ons is the venue designed for this
  engine; its terms should be checked separately [?].
- Verification already done: CRX3, RSA proof with `sha256(pubkey)[..16] == id`, id equals requested id, zip hardening.
  Gap: Google publisher proof is not verified (needs Google's key). Keep review dialog, permissions display, update checks.
  Do not strip or alter the `key`/ids except to write the signing key into `manifest.json` (current behaviour; keeps the store id).

## 3. Cross-platform

Wry abstracts window/webview creation (WebView2 on Windows, WKWebView on macOS, WebKitGTK on Linux) plus IPC, custom
protocols, init scripts, devtools toggle, and (per platform) a few extension traits. It does **not** abstract profiles with
the same semantics, extensions, CDP, or network interception. [R]; Flux already uses Windows-only extension traits
(`with_profile_name`, `with_additional_browser_args`, `with_browser_extensions_enabled`).

### 3.1 macOS (WKWebView)

- Isolation: `WKWebsiteDataStore(forIdentifier:)` (UUID-keyed persistent stores, macOS 14+/iOS 17+) gives per-session cookie,
  storage and cache isolation in one app; `WKWebsiteDataStore.nonPersistent()` gives ephemeral. [R]
  https://developer.apple.com/documentation/webkit/wkwebsitedatastore/init(foridentifier:) **[?] not re-fetched**.
  Wry surfaces a data-store identifier on macOS in recent versions [?].
- Extensions: WebKit has a `WKWebExtension` API (WebKit 18.4 era, macOS 15.4/iOS 18.4) allowing a host app to load
  Safari-style Web Extensions (Manifest V2/V3 subset) into a `WKWebViewConfiguration`. [R] **[?]** details: confirm at
  https://developer.apple.com/documentation/webkit/wkwebextension and https://webkit.org/blog/. Chrome extensions are not
  drop-in (Chrome-only APIs missing, different store).
- Automation: no CDP; WebKit Inspector protocol is reachable only via `_WKInspector`/private SPI or `safaridriver`
  (WebDriver). Public: `evaluateJavaScript`, `takeSnapshot`, `WKContentRuleList` for blocking, `WKURLSchemeHandler`.
- Network inspection: no public per-request hook for page traffic except content rules and `WKNavigationDelegate` policy
  callbacks; no fetch interception.

### 3.2 Linux (WebKitGTK / wpewebkit)

- Isolation: `WebKitNetworkSession` (WebKitGTK 2.40+) with a data directory per session, or `webkit_network_session_new_ephemeral()`
  for ephemeral. [R] https://webkitgtk.org/reference/webkit2gtk/stable/class.NetworkSession.html **[?] not re-fetched**.
- Extensions: WebKitGTK has no WebExtensions host API (only the legacy C "web process extension" modules). No Chrome or
  Firefox extension story. [R]
- Automation: WebDriver via `WebKitWebDriver`; remote Inspector over `WEBKIT_INSPECTOR_SERVER` (WebKit inspector protocol,
  not CDP). Network: `WebKitWebResource`/`resource-load-started`, `WebKitUserContentFilter` for blocking. [R]

### 3.3 Parity gaps

| Feature | Windows (WebView2) | macOS (WKWebView) | Linux (WebKitGTK) |
|---|---|---|---|
| Session isolation | profile per session, one process | data store per UUID (14+) | NetworkSession per dir |
| Ephemeral | InPrivate / temp profile | non-persistent store | ephemeral session |
| Chrome extensions | partial (section 2) | no (Safari-style only, 15.4+ [?]) | no |
| CDP-equivalent automation | CDP | none public (JS + snapshot) | WebKit inspector / WebDriver |
| Network inspection (Network/Fetch) | CDP + WebResourceRequested | very limited | partial (resource signals) |
| Emulation (UA, viewport, touch, throttling) | CDP Emulation/Network | UA, viewport via resize only | UA via settings |
| Per-session proxy | env args per profile? (Flux notes) | `proxyConfigurations` on data store (14+) [R] | `WebKitNetworkProxySettings` per session [R] |

Developer Mode would be Windows-first; macOS/Linux get the public browser plus reduced dev tooling.

### 3.4 Alternative backends (one paragraph each)

- **CEF (Chromium Embedded Framework):** full Chromium: real extensions API (still partial vs Chrome; Alloy vs Chrome
  runtime style), `CefRequestContext` per session for isolation, full CDP and DevTools, same engine on three OSes. Cost: ship and
  update a ~200-300 MB runtime yourself (you own security patching), a C++ FFI layer or `cef-rs` bindings, large rewrite of
  `webviews.rs`/`platform.rs`, multi-process packaging, sandbox work; loses WebView2 Evergreen shared runtime and install size.
  Realistic effort: months. Most credible path if React DevTools, password-manager native messaging or full webRequest
  are hard requirements. [R]
- **Servo:** Rust-native, embeddable (`servo` crate, embedding API in flux), per-webview isolation immature, no extensions,
  limited web compat and no media/DRM parity. Cost: research project, not a shipping engine for a general browser today. [R] [?] status
  in late 2026.
- **Ladybird:** from-scratch engine with its own multi-process architecture, not packaged as an embeddable library for
  third-party apps (as of last knowledge), alpha/beta quality, no extensions. Cost: not viable as a backend; watch only. [R] [?]

## 4. Automation

### 4.1 What is feasible, by mechanism

| Operation (Playwright-like) | CDP (`CallDevToolsProtocolMethod`) | `ExecuteScript` (page JS) | UI Automation / OS input |
|---|---|---|---|
| Navigate, reload, history | `Page.navigate`, `Page.getNavigationHistory`; or native `Navigate` | `location`/`history` | no |
| Click / type / key | `Input.dispatchMouseEvent/KeyEvent/insertText` (trusted events) | synthetic events (`isTrusted=false`, some sites ignore) | OS-level input, last resort |
| Query DOM / text / a11y snapshot | `DOM.*`, `Accessibility.getFullAXTree`, `Runtime.evaluate` | `querySelector`, innerText | UIA tree of the host exposes limited web content |
| Screenshot | `Page.captureScreenshot`; or `CapturePreview` | no | screen capture |
| Wait for network idle / request | `Network.*` events, `Page.lifecycleEvent` | polling only | no |
| Intercept / mock / block | `Fetch.enable` + `requestPaused`; `Network.setBlockedURLs` | no | no |
| Emulation (viewport, UA, geo, touch, throttle) | `Emulation.*`, `Network.emulateNetworkConditions` | partial (UA via override only through CDP) | no |
| Cookies | `Network.getCookies`/`Storage.*`; also `CookieManager` | `document.cookie` (no HttpOnly) | no |
| Dialogs, file chooser, downloads | `Page.javascriptDialogOpening`, `Page.setInterceptFileChooserDialog`; native events | no | UIA for native dialogs |
| Iframes / OOPIF | `Target.setAutoAttach` is **limited**: WebView2 CDP is bound to the main target; cross-process iframes need session ids [?] | same-origin only | no |
| Multi-view / multi-tab | one CDP session per WebView2 (already per tab) | per view | no |

Caveats: CDP is reachable from the host process only; do not expose it as a port (no `--remote-debugging-port`) in the
public build. Playwright's own `connectOverCDP` to WebView2 works with `--remote-debugging-port` [R] but that is a dev-only
route and conflicts with the "automation compile-time only" rule if it ships.

### 4.2 Capability detection

1. At startup, QI each interface (`ICoreWebView2_N`, `ICoreWebView2Profile7`, `...Controller4`) and record a bitset; also
   read the runtime version (`GetAvailableBrowserVersionString`, `NewBrowserVersionAvailable`).
2. Probe CDP lazily: call `Browser.getVersion`, then each domain's `enable` once per tab; record success/error per domain.
3. Expose `capabilities` (a tool and a JSON blob) listing `{engine, runtime, features:{cdp:[domains], extensions, inprivate, ...}}`.
   Tools degrade (CDP click -> JS click) and report the fallback in the result. Never throw for a missing optional feature.
4. On other platforms the same shape reports `cdp: []`, so agents know to use the reduced tool set.

### 4.3 MCP facts (current spec)

- Current revision at fetch time: **2026-07-28** [C] https://modelcontextprotocol.io/specification/latest (schema dir
  `2026-07-28`). Earlier revisions used an `initialize` handshake and connection-scoped sessions; this one is **stateless**:
  every request carries `_meta` with `protocolVersion` and `clientCapabilities`; `tools/call` results include `resultType`
  (`complete` | `input_required`); sampling and roots are deprecated. [C] https://modelcontextprotocol.io/specification/2026-07-28/basic.md
  Flux's `docs/MCP.md` should be checked against this (it may target an older revision) - **[?] not reconciled here**.
- Transports: **stdio** (newline-delimited JSON-RPC over a client-launched subprocess) and **Streamable HTTP** (each message
  an HTTP POST to one endpoint; replies as JSON or a request-scoped SSE stream); custom transports allowed. [C]
  https://modelcontextprotocol.io/specification/2026-07-28/basic/transports.md
- Auth: optional. HTTP transports SHOULD follow the authorization spec (OAuth 2.1, Protected Resource Metadata RFC 9728,
  Resource Indicators RFC 8707 with `resource` on authorize and token requests, PKCE, bearer tokens in the `Authorization`
  header, never in the query string, audience validation, RFC 9207 `iss` check); **stdio SHOULD NOT** use it and takes
  credentials from the environment. [C] https://modelcontextprotocol.io/specification/2026-07-28/basic/authorization.md
  For a local app: stdio (no network surface) is the right default; if HTTP is added, bind 127.0.0.1 only, check `Origin`
  and `Host`, require a per-launch random bearer token (HTTP-origin rules are in the transport page, not re-read here [?]).
- Tool annotations: tools may carry `annotations` (`readOnlyHint`, `destructiveHint`, `idempotentHint`, `openWorldHint`,
  `title`) [R]; the spec states clients **MUST** treat annotations as untrusted unless from a trusted server, and there
  **SHOULD** be a human in the loop able to deny tool calls. [C] https://modelcontextprotocol.io/specification/2026-07-28/server/tools.md
  Mark read tools (`get_page_text`, `list_tabs`, `screenshot`) `readOnlyHint:true`; mark `eval_js`, cookie writes/deletes,
  `delete_session`, `net_rule_*`, `close_tabs` as `destructiveHint:true` / `openWorldHint:true` (they reach arbitrary web).
  Annotations are advisory only; enforce in the server.
- Server MUST validate inputs, enforce access control, rate-limit, and sanitise outputs; clients SHOULD show inputs,
  validate results and log usage. [C] same tools page. Stateful tools should use explicit opaque handles (tab id,
  session id) with real authorisation checks, not connection state. [C] same page.

### 4.4 Prompt-injection mitigations (page content is hostile)

- Treat everything returned from a page (text, DOM, titles, console, network bodies, screenshots with text) as **untrusted data**,
  never instructions. Wrap it in a clearly marked envelope in tool results (e.g. `<untrusted_page_content origin=...>`),
  keep it out of the tool *description* and out of any field a client may treat as a system hint.
- Origin-scoped capability: a session/tab tool call is allowed only for the sessions the user granted to that MCP client;
  no cross-session tool chaining by default (preserves the isolation invariant).
- Gate destructive/exfiltrating tools (`eval_js`, cookie export, session export, file upload, navigation to new origins
  after reading sensitive pages) behind user confirmation and surface it in Flux UI, independent of annotations.
- Redact: never return cookie values or auth headers to the model unless the user explicitly invoked an export tool;
  truncate large bodies; strip invisible/zero-width and hidden-DOM text from `get_page_text` where feasible (hidden text is a
  common injection carrier).
- Log every tool call (name, session, origin, outcome) without secrets. Rate-limit and cap steps per run.
- Compile-time gate stays: automation is `--features dev` only (CLAUDE.md).

## 5. Per-tab session isolation cost model and recommendation

Isolation unit options on WebView2:

| Unit | Isolation | Cost | Notes |
|---|---|---|---|
| Separate UDF/environment per session | strongest (own browser process, cache, GPU state, runtime args e.g. proxy) | highest: extra browser + GPU + utility processes per session; tens to low hundreds of MB each [?], slower first paint | needed only for per-session browser args (e.g. different proxy flag) or crash isolation |
| Profile per session (current) | cookies, storage, cache, permissions separated; one browser process shared | low incremental: profile data on disk + per-profile network/storage service state; renderers per site anyway | **current design, matches `with_profile_name`** |
| Profile per tab | same as above, one more profile for every tab | adds profile data + cleanup churn; no extra security vs per-session unless tabs of one session must not see each other | only for the "isolated tab" product mode where each tab gets its own session (already the default in Flux) |
| InPrivate profile (`IsInPrivateModeEnabled`) | in-memory, no disk, discarded on close | cheapest cleanup, no persistence; cannot restore; extensions disabled or per-policy by default in InPrivate [?] | use for Temporary sessions and private windows |

Costs to measure (no authoritative numbers exist [?]): resident set of browser + renderers for 1, 5, 20, 50 profiles each
with one blank tab and one real site; cold create time; disk per profile (empty profile is a few MB [?]); idle CPU.
Method: `Get-Process msedgewebview2` grouped by UDF, plus `OpenTaskManagerWindow` for attribution [C process-model page].

Recommendation:

1. Keep **one environment/UDF, one profile per session**; a tab shares a session unless the user picks isolated mode.
   Never create a UDF per session unless a per-session browser arg is needed; if so, accept the extra process group.
2. Use **InPrivate controller options for temporary sessions and private windows** (requires raw controller options or
   `with_environment`); fall back to a named temp profile deleted on close if Wry cannot pass the flag.
3. **Cleanup:** on last-tab-close of a temporary session call profile `Delete` (after closing all views; retry on
   file-lock, schedule delete-at-next-start with a tombstone list in SQLite); sweep orphan `s-*` profile folders at startup
   that have no row. Extensions registry tombstones already follow this pattern.
4. **Memory:** on hide, `TrySuspend` + `MemoryUsageTargetLevel=Low` for background tabs (already wired); cap live views,
   destroy least-recent views and restore from URL/scroll state; measure before adding "discard after N minutes".
5. **Tests:** any profile creation/deletion change needs the isolation e2e (cookie set in A not visible in B, deleted
   profile leaves no folder) per CLAUDE.md.

## Key constraints

1. One browser process per UDF; sessions as profiles share it, so a browser-process crash takes every view down; `ProcessFailed` must trigger recovery.
2. Profile isolation is real at the data level (cookies, storage, cache) but not at the process level; renderer sharing follows Chromium site isolation.
3. `AddBrowserExtension` takes unpacked folders only, copies nothing, and requires the extensions environment option; Microsoft publishes no supported-API list, so compatibility must be measured, not assumed.
4. No Edge tabs/toolbar/DevTools panels exist: popups, badges, menus, shortcuts, and `chrome.tabs/windows` need Flux adapters; DevTools-panel extensions (React DevTools) and native-messaging password managers are likely unsupported without CEF.
5. Promise per-extension status, not universal Chrome compatibility; ship a compat harness first.
6. Chrome Web Store CRX download is an unofficial endpoint with ToS risk; keep local CRX/ZIP and verification paths and get a legal read.
7. CDP covers Network, Fetch, Emulation, Input, DOM, Accessibility, Page screenshot on the main target only; iframes/workers need extra work; CDP and the remote-debugging port must stay out of the public build.
8. Cross-platform parity is weak: macOS/Linux have isolation (data store / NetworkSession) but no CDP, no Chrome extensions, and little network inspection; CEF is the only engine that restores parity, at months of cost and self-owned security patching.
9. MCP current revision is 2026-07-28 (stateless, `_meta` per request, stdio and Streamable HTTP); use stdio by default, treat annotations as advisory, enforce confirmation and origin/session scoping server-side, and treat all page content as untrusted data. `docs/MCP.md` needs reconciling with this revision.
10. Keep one UDF with profile per session; use InPrivate/temp profiles for temporary sessions; measure per-profile memory before setting limits, and add an orphan-profile sweep.
