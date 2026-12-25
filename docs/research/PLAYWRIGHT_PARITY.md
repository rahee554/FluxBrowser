# Playwright parity: behaviour to reproduce in a WebView2 engine

Fetched 2026-12-25. Extends [ENGINE_EXTENSIONS_AUTOMATION.md](ENGINE_EXTENSIONS_AUTOMATION.md) section 4 (CDP
feasibility table). Text was read through a summarising fetch tool, so wording is paraphrased; re-check exact strings
against the linked page before copying them. "src" = Playwright `main` branch source (unversioned, may change).
**UNCONFIRMED** = not verified against a source. Items marked "(inference)" are conclusions, not sourced facts.

## 0. Answer

A compatible engine is buildable over `CallDevToolsProtocolMethod` / `...ForSession` per view, with no debugging port.
CDP provides input, DOM, accessibility tree, network and dialogs. Playwright's locators, actionability, auto-wait,
assertions, snapshot and tool surface are client logic that Flux would have to build.

## 1. Actionability

Sources: https://playwright.dev/docs/actionability, src
https://raw.githubusercontent.com/microsoft/playwright/main/docs/src/actionability.md

| Action | Visible | Stable | Receives events | Enabled | Editable | Not inert |
|---|---|---|---|---|---|---|
| click, dblclick, check, uncheck, setChecked, tap | x | x | x | x | | x |
| hover, dragTo | x | x | x | | | |
| screenshot (element) | x | x | | | | |
| fill, clear | x | | | x | x | x |
| selectOption | x | | | x | | x |
| selectText | x | | | | | |
| scrollIntoViewIfNeeded | | x | | | | |
| press, pressSequentially, focus, blur, dispatchEvent, setInputFiles | | | | | | |

The two fetches of this page disagreed on whether screenshot needs "receives events" (the rendered-page summary said
yes, the source markdown said no). The table follows the source markdown. **UNCONFIRMED**; verify before coding.

Definitions:
- Visible: non-empty bounding box and not `visibility:hidden`. `display:none` and zero size are not visible;
  `opacity:0` is visible.
- Stable: same bounding box for two consecutive animation frames. src: rAF loop comparing `getBoundingClientRect()`.
- Enabled: disabled means a form control with `[disabled]`, inside a disabled `<fieldset>`, or a descendant of
  `[aria-disabled=true]`.
- Editable: enabled and not readonly (`[readonly]` on select/input/textarea, or `[aria-readonly=true]` on a
  supporting role).
- Not inert: not in a subtree with `inert`.
- Receives events: the element is the hit target at the action point (no overlay captures it).

`force`: skips pre-checks, the visible/enabled/stable/editable checks, the hit-target check and interceptor; a
not-visible or not-in-viewport element then fails instead of retrying. src
https://raw.githubusercontent.com/microsoft/playwright/main/packages/playwright-core/src/server/dom.ts

Implementation details (src, `dom.ts` and
https://raw.githubusercontent.com/microsoft/playwright/main/packages/injected/src/injectedScript.ts):
- Retry delays ms: `0, 20, 100, 100, 500`, then 500.
- Scroll into view cycles per retry: protocol default, `block/inline: end`, `center`, `start` (helps with sticky
  headers).
- Retargeting: a non-input/textarea/select/contenteditable node moves to the closest `button`/`[role=button]`/
  `[role=checkbox]`/`[role=radio]` ancestor (a `button-link` variant includes `a`/`[role=link]`); `follow-label`
  moves a `<label>` to its control.
- Hit test: `elementsFromPoint` per shadow root, then walk up the composed tree to the target; an interceptor also
  checks the first trusted input event and blocks it if it lands elsewhere. The error describes the blocking element.

Action semantics (https://playwright.dev/docs/api/class-locator, https://playwright.dev/docs/input):
- click: checks, scroll into view, mouse click at centre or `position`, waits for initiated navigation
  (`noWaitAfter` deprecated). Options: `button, clickCount, delay, modifiers, position, steps, trial, force,
  timeout`, and `scroll: auto|none` (1.62).
- check/uncheck: no-op if already in state; only checkbox/radio; clicks, then verifies the state or throws.
- fill: `<input>`, `<textarea>`, `[contenteditable]`, or a label's control; `""` clears; fires `input`. src: text,
  email, number, password, search, tel, url are focused, selected and typed; color, date, time, datetime-local,
  month, range, week get `.value` set plus `input` and `change`; other input types throw.
- selectOption: `<select>` only (or via label); by value, label or index; fires `change` and `input`; returns values.
- hover: checks, scroll, move to centre/position.
- dragTo: hover source, mousedown, move to target (`steps`), mouseup; `sourcePosition`, `targetPosition`. Some pages
  need a second move over the target to get `dragover`.
- element screenshot: scrolls into view; options `type png|jpeg|webp, quality, animations, caret (hidden by
  default), mask, maskColor, omitBackground, scale, style, path`.

## 2. Locators

Sources: https://playwright.dev/docs/locators, https://playwright.dev/docs/api/class-page,
https://playwright.dev/docs/other-locators

- `getByRole(role, {name, exact, checked, disabled, expanded, includeHidden, level, pressed, selected,
  description (1.60)})`. Explicit and implicit ARIA roles; W3C accessible-name rules. `name` string is a
  case-insensitive substring; `exact` makes it case-sensitive whole string; RegExp ignores `exact`. ARIA-hidden
  elements are excluded unless `includeHidden`. `disabled` is inherited. `level` applies to heading (h1-h6
  implicit), listitem, row, treeitem.
- `getByText(text, {exact})`: default case-insensitive substring; `exact` is case-sensitive whole string; regex
  allowed. Whitespace is always normalised (runs collapse, newlines become spaces, trimmed), even with `exact`.
  `input type=button|submit` match on `value`. The `text=` engine picks the smallest element containing the text.
- `getByLabel`: form controls by associated label text. Exact handling of `aria-label`/`aria-labelledby` and default
  substring matching was not read here: **UNCONFIRMED**.
- `getByPlaceholder`, `getByAltText` (img, area), `getByTitle`: by that attribute; string or regex; `exact` as above
  (confirmed for title; **UNCONFIRMED** individually for placeholder and alt).
- `getByTestId`: `data-testid`; configurable (`testIdAttribute`, `selectors.setTestIdAttribute`); string or regex.
- `locator(css|xpath)`: auto-detected. All locators pierce open shadow roots; XPath does not; closed roots are
  unsupported.
- Strictness: a single-element action on a locator with more than one match throws ("strict mode violation ...
  resolved to N elements"). `count()` and `toHaveCount` do not. Exact message text is **UNCONFIRMED**.
- `first()`, `last()`, `nth(i)` zero-based. `>> nth=-1` is last. `:nth-match(sel, n)` is one-based.
- `filter({hasText, hasNotText, has, hasNot, visible})`: hasText is a case-insensitive substring anywhere inside;
  `has` is resolved relative to the outer match. Also `and()`, `or()`.
- `>>` chains selectors, each relative to the previous; `*` prefix returns that intermediate step. Engines: `css=`,
  `xpath=`, `text=`, `id=`, `data-testid=`, `data-test-id=`, `data-test=`. `text=x` is substring/insensitive,
  `text="x"` exact/sensitive, `text=/re/i` regex. CSS extensions: `:has-text() :text() :text-is() :text-matches()
  :visible :has() :is() :nth-match()`; layout selectors are deprecated.
- `frameLocator(selector)`: scopes into an iframe; strict (error if the locator matches in more than one frame).

## 3. Web-first assertions and timeouts

Sources: https://playwright.dev/docs/test-assertions, https://playwright.dev/docs/test-timeouts

- Retrying: toBeAttached, toBeChecked, toBeDisabled, toBeEditable, toBeEmpty, toBeEnabled, toBeFocused, toBeHidden,
  toBeInViewport, toBeVisible, toContainText, toContainClass, toHaveAccessibleDescription, toHaveAccessibleName,
  toHaveAttribute, toHaveClass, toHaveCount, toHaveCSS, toHaveId, toHaveJSProperty, toHaveRole, toHaveScreenshot,
  toHaveText, toHaveValue, toHaveValues, toMatchAriaSnapshot; page: toHaveTitle, toHaveURL, toHaveScreenshot;
  response: toBeOK.
- Defaults: test 30 s; expect 5 s; action and navigation: none in the test runner/library; hooks 30 s;
  `connectOverCDP` 30 s. `expect.toPass` default 0.
- playwright-mcp differs: action 5000 ms, navigation 60000 ms, settle 500 ms.
- ARIA snapshot (https://playwright.dev/docs/aria-snapshots): YAML `- role "name" [attr=value]`, indentation is
  nesting; case-sensitive, whitespace-normalised, order matters, partial by default, `/children:
  contain|equal|deep-equal`, regex in names.

## 4. playwright-mcp

Source: https://github.com/microsoft/playwright-mcp (README, `main`, 2026-12-25). `?` = optional.

Core (default):
- `browser_click(element?, target, doubleClick?, button?, modifiers?)`
- `browser_close()`
- `browser_console_messages(level, all?, filename?)`
- `browser_drag(startElement?, startTarget, endElement?, endTarget)`
- `browser_drop(element?, target, paths?, data?)`
- `browser_emulate_media(colorScheme?, reducedMotion?, forcedColors?, contrast?, media?)` (optionality of each
  **UNCONFIRMED**)
- `browser_evaluate(element?, target?, function, filename?, format?)`
- `browser_file_upload(paths?)`
- `browser_fill_form(fields)` (field object schema not captured)
- `browser_find(text?, regex?, maxResults?, filename?)`
- `browser_handle_dialog(accept, promptText?)`
- `browser_hover(element?, target)`
- `browser_navigate(url)`, `browser_navigate_back()`
- `browser_network_request(index, part?, filename?)`
- `browser_network_requests(static, filter?, all?, filename?)`
- `browser_press_key(key)`
- `browser_resize(width, height)`
- `browser_run_code_unsafe(code?, filename?)`
- `browser_select_option(element?, target, values)`
- `browser_snapshot(target?, filename?, depth?, boxes?)`
- `browser_take_screenshot(element?, target?, type?, filename?, fullPage?, scale, omitBackground?)`
- `browser_type(element?, target, text, submit?, slowly?)`
- `browser_wait_for(time?, text?, textGone?)`
- `browser_tabs(action, index?, url?, isolatedContext?)`

`target` is an element reference from the snapshot or a selector: the exact accepted syntax was not captured
(**UNCONFIRMED**).

Opt-in via `--caps`:
- config: `browser_get_config()`
- network: `browser_network_state_set(state)`, `browser_route(pattern, resourceType?, abort?, status?, body?,
  bodyFile?, contentType?, headers?, removeHeaders?, allowOrigin?, upstream?)`, `browser_route_list()`,
  `browser_unroute(pattern?)`
- storage: `browser_cookie_clear()`, `browser_cookie_delete(name, domain?, path?)`, `browser_cookie_get(name)`,
  `browser_cookie_list(domain?, path?)`, `browser_cookie_set(name, value, domain?, path?, expires?, httpOnly?,
  secure?, sameSite?)`, `browser_localstorage_{list(), get(key), set(key,value), delete(key), clear()}`,
  `browser_sessionstorage_{list(), get(key), set(key,value), delete(key), clear()}`,
  `browser_storage_state(filename?)`, `browser_set_storage_state(filename)`
- devtools: `browser_annotate()`, `browser_highlight(element?, target, style?)`,
  `browser_hide_highlight(element?, target?)`, `browser_resume(step?, location?)`, `browser_start_recording()`,
  `browser_stop_recording()`, `browser_start_tracing()`, `browser_stop_tracing()`,
  `browser_start_video(filename?, size?, fps?, cursor?)`, `browser_stop_video()`,
  `browser_video_chapter(title, description?, duration?)`, `browser_video_show_actions(duration?, position?,
  cursor?, style?)`, `browser_video_hide_actions()`
- vision: `browser_mouse_click_xy(x, y, button?, clickCount?, delay?)`, `browser_mouse_down(button?)`,
  `browser_mouse_up(button?)`, `browser_mouse_move_xy(x, y)`, `browser_mouse_drag_xy(startX, startY, endX, endY)`,
  `browser_mouse_wheel(deltaX, deltaY)`
- pdf: `browser_pdf_save(filename?)`
- testing: `browser_generate_locator(element?, target)`, `browser_verify_element_visible(role, accessibleName)`,
  `browser_verify_list_visible(element, target, items)`, `browser_verify_text_visible(text)`,
  `browser_verify_value(type, element, target, value)`
- No separate "tracing" cap was found; tracing tools sit under devtools. The README options text lists only vision,
  pdf, devtools for `--caps`, while its tool sections also name config, network, storage, testing.

Command-line options (most also have a `PLAYWRIGHT_MCP_*` env var):
- Browser/profile: `--browser chrome|firefox|webkit|msedge`, `--headless`, `--executable-path`, `--user-data-dir`,
  `--isolated` (in-memory profile), `--storage-state`, `--device`, `--mobile`, `--viewport-size`, `--user-agent`,
  `--ignore-https-errors`, `--sandbox/--no-sandbox`
- Attach: `--cdp-endpoint`, `--cdp-header "Name: Value"` (repeatable), `--cdp-timeout`, `--extension`, `--endpoint`,
  `--profile-dir-name`, `--background`, `--no-tab-group`, `--close-tabs-on-disconnect`
- Sessions: `--session-name`, `--session-color`, `--resume-session`, `--shared-browser-context`, `--save-session`,
  `--bind`
- Server: `--port` (standalone server at `/mcp`), `--host` (default localhost), `--allowed-hosts`
- Security/network: `--allowed-origins` and `--blocked-origins` (semicolon separated; block wins; default allow
  all; do not affect redirects), `--block-service-workers`, `--proxy-server`, `--proxy-bypass`,
  `--allow-unrestricted-file-access`, `--ignore-roots`, `--redact-url-params`, `--secrets <dotenv file>` (replaces
  values in tool responses). README: Playwright MCP is not a security boundary; secrets/redaction are conveniences.
- Init: `--init-page`, `--init-script`, `--grant-permissions`
- Output: `--snapshot-mode full|none`, `--snapshot-boxes`, `--output-dir`, `--output-max-size`,
  `--file-paths relative|absolute`, `--image-responses allow|omit|only`,
  `--codegen typescript|python|java|csharp|none`, `--test-id-attribute`, `--console-level`
- Timeouts: `--timeout-action` (5000), `--timeout-navigation` (60000), `--timeout-settle` (500), `--idle-timeout`
- Other: `--caps`, `--config <json>`, `--no-webmcp`
- `--save-trace` and `--save-video` are **not** in the current README.

## 5. connectOverCDP and WebView2

Sources: https://playwright.dev/docs/webview2,
https://raw.githubusercontent.com/microsoft/playwright/main/docs/src/webview2.md,
https://playwright.dev/docs/api/class-browsertype

- Needs `--remote-debugging-port=<port>` via `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS` or
  `CoreWebView2EnvironmentOptions.AdditionalBrowserArguments`; unique `WEBVIEW2_USER_DATA_FOLDER` per parallel
  worker; connect `chromium.connectOverCDP('http://localhost:9222')`, then `contexts()[0].pages()[0]`.
- Options: `headers` (sent with the connect request), `timeout` (30000), `slowMo`, `isLocal` (1.58), `noDefaults`
  (1.60), `artifactsDir` (1.61). Chromium only; lower fidelity than Playwright's own protocol.
- Authentication: neither Playwright page documents any. `headers` only helps if something in front of the endpoint
  checks it. That the raw port has no authentication is (inference), **UNCONFIRMED** by a primary source.
- Exposure: CDP grants cookie, DOM, script and network control. Chrome 136 ignores the switch on the default
  profile because attackers used it to steal cookies: https://developer.chrome.com/blog/remote-debugging-port
  (Chrome behaviour; whether it affects WebView2 is **UNCONFIRMED**).
- (inference) The port belongs to the browser process, so with Flux's one shared environment it would expose all
  session profiles and possibly the `flux://ui/` chrome WebView, which has IPC. Must be tested before any port is
  considered.
- The `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS` variable is honoured by non-elevated hosts, ignored by elevated ones:
  https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/security. (inference) a release build may
  therefore be opened to CDP by the user environment; worth a security review.
- Args API: https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/win32/icorewebview2environmentoptions

In-process alternative: `CallDevToolsProtocolMethod`, `GetDevToolsProtocolEventReceiver`
(https://learn.microsoft.com/en-us/microsoft-edge/webview2/how-to/chromium-devtools-protocol) and
`CallDevToolsProtocolMethodForSession` (SDK 1.0.1185.39+). Cross-origin iframes and workers are separate targets:
use `Target.setAutoAttach` with `flatten:true`; event args expose `SessionId`
(https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/win32/icorewebview2_11). This resolves the
`[?]` on OOPIF in section 4.1 of the earlier research.

## 6. Keyboard, dialogs, files, pages, state, trace

Keys (https://playwright.dev/docs/api/class-keyboard):
- Names: `KeyboardEvent.key` values plus `F1-F12, Digit0-9, KeyA-Z, Backquote, Minus, Equal, Backslash, Backspace,
  Tab, Delete, Escape, ArrowUp/Down/Left/Right, End, Enter, Home, Insert, PageUp, PageDown`. A single character is
  case-sensitive.
- Modifiers `Shift, Control, Alt, Meta, ShiftLeft, ControlOrMeta` (Control on Windows). Combos `Control+Shift+T`:
  modifiers held while the last key is pressed.
- `down`/`up`; `press` = down+up (`delay`); `type` = key events per char (non-US chars only `input`);
  `insertText` = `input` only. CapsLock not emulated.

Dialogs (https://playwright.dev/docs/dialogs, /docs/api/class-dialog): types alert, confirm, prompt, beforeunload.
With no listener all are dismissed except beforeunload, which is accepted. With a listener it must accept or dismiss
or the triggering action stalls. `message()`, `type()`, `defaultValue()`, `accept(promptText?)`. MCP instead uses
`browser_handle_dialog`.

Upload (/docs/input, /docs/api/class-locator): `setInputFiles` takes paths, a directory (`webkitdirectory`: one),
buffers with name and MIME type, or `[]` to clear; dynamic inputs: `filechooser` event then `setFiles`.

Download (https://playwright.dev/docs/downloads): `page.on('download')` per attachment; url, suggested filename,
stream, `saveAs`; temp folder (`downloadsPath`); deleted when the context closes.

New pages (https://playwright.dev/docs/pages): `context.on('page')` for any new page; `page.on('popup')` for those
opened by that page (fires once the popup has navigated to its initial URL). Register the wait before the click.

storageState (https://playwright.dev/docs/api/class-browsercontext):
`{ cookies: [{name,value,domain,path,expires,httpOnly,secure,sameSite:"Strict"|"Lax"|"None"}],
origins: [{origin, localStorage:[{name,value}]}] }`; `expires` in Unix seconds. Options `indexedDB` (1.51),
`credentials` (1.62), `opfs` (1.63); their JSON shape is **UNCONFIRMED**. `setStorageState` clears cookies, storage,
IndexedDB, OPFS, credentials first. sessionStorage is not part of the state format.

Trace (https://playwright.dev/docs/trace-viewer): `context.tracing.start({screenshots, snapshots})` /
`stop({path:'trace.zip'})`; actions with locator and timing, before/action/after DOM snapshots, film strip, logs,
console, network, metadata, attachments; `npx playwright show-trace`. Internal zip format is not documented there:
**UNCONFIRMED**; do not promise viewer compatibility.

## 7. Native / build / not possible

| Supported by the platform (CDP or WebView2) | Flux builds | Not possible or not promised |
|---|---|---|
| Trusted input (`Input.*`), navigation, screenshot, PDF | Locator engine, accessible-name/role matching (or map from `Accessibility.getFullAXTree`) | Closed shadow roots via Playwright-style locators |
| DOM, a11y tree, `Runtime.evaluate` in page | Actionability, retry, scroll, hit-test logic | Firefox/WebKit engines |
| Cookies, emulation, network interception (`Fetch`) | Assertions, snapshot refs, MCP tool schemas, strictness errors | Byte-compatible Playwright traces (undocumented format) |
| OOPIF sessions, dialog/file chooser CDP events | Frame routing by session, dialog/download/popup event queue, storageState import/export | Real Playwright client without a debugging port |

(inference) Running actionability code in the page needs `Runtime.evaluate`, ideally in an isolated world
(`Page.createIsolatedWorld`), which does not add a page-to-Rust bridge. Keep it that way (CLAUDE.md IPC rule).
CDP method names in this table come from the protocol domains listed in the earlier research and were not
individually re-verified here. WebView2 interaction with its own dialog, download and new-window events while CDP
equivalents are enabled is **UNCONFIRMED** and needs a live spike.

The user-facing request "Playwright built in": bundling the Playwright library or playwright-mcp would need Node and
a debugging port; reimplementing the behaviour in Rust avoids both. That is an owner decision (dependency, security
boundary).
