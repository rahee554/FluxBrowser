# Extension compatibility on WebView2 159: measured

Date: 2026-12-25. Task: EXT-1. Status: research note, not a decision. Runtime: WebView2 / Edg **159.0.4402.78**,
Windows 11.

**Build under test:** a public-edition `flux.exe` built from the working tree at 00:23 on 2026-12-25. Production
code changed while this was measured (popup handling in particular), so re-check popup behaviour and line numbers
against the current tree. Code is cited by file and function for that reason.

**Method:** isolated data dir, CDP on a test-only port, chrome IPC (`ext_install_*`, `ext_popup`, ...). API probe:
`apps/desktop/tests/fixtures/ext/probe-ext` (MV3), installed with `ext_install_file` as a zip and run in the service
worker, the popup view and an extension page opened as a tab. The probe expects a test server on `127.0.0.1:8791`.
Store extensions were installed with `ext_install_store` + `ext_confirm`. Nothing was signed in to. The only input
typed was a test sentence in a local test page. Anything not listed as observed is **unverified**.

**Popups of store extensions** were inspected by loading their popup page in a tab, because Flux's popup view closes
on focus loss and the test window was not in the foreground. `chrome.tabs` treats the two the same (checked with the
probe, and in the real popup view with uBO Lite). Popup sizing is therefore **not** assessed.

## Summary

The limits in `docs/EXTENSIONS.md` are mostly wrong for this runtime. WebView2 159 runs most of the Chromium extension
system: **every Flux webview is a tab in its own window of type `popup`**. The real gaps are:

1. An extension popup is itself a "tab", so `tabs.query({active:true,currentWindow:true})` from it (and from the worker
   while it is open) returns the popup, not the page. "Do something to this site" popups fail.
2. Flux refuses `chrome.tabs.create` of an extension page ("Blocked scheme: chrome-extension").
3. `chrome.tabs.remove` destroys the view but Flux keeps a blank "active" tab.
4. `chrome.userScripts` is absent and could not be switched on: userscript managers cannot run scripts.
5. `action.onClicked` cannot fire, and badge / per-tab popup / per-tab icon are not shown.
6. No window has type `normal`.

## (a) API results

**ok** right data; **empty** resolves with no data; **wrong** resolves with misleading data; **throws**; **absent**;
**no effect** resolves but nothing happens. `W` = service worker, `P` = popup view. An extension page opened as a tab
(91 probe entries) behaved like `P`: `tabs.query({active,currentWindow})` returns that page itself. The differences
were `sidePanel.open` (needs a gesture there) and an empty `downloads.search` (separate data dir).

### tabs, windows, messaging

| API | W | P | Observed detail |
|---|---|---|---|
| `tabs.query({})`, `({url})` | ok | ok | One entry per live view **of that profile** (account), with URL and title. Unloaded/trimmed tabs are missing. The chrome UI is not listed. |
| `tabs.query({active,currentWindow})` | ok | **wrong** | W follows Flux's active tab (checked over three switches). P returns `popup.html`. |
| same, from W while the popup is open | **wrong** | | Returns `popup.html`; correct again after the popup closes. |
| `tabs.query({windowType:'normal'})`, `windows.getAll({windowTypes:['normal']})` | empty | empty | All windows are `popup`; every tab is `active:true` in its own window. |
| `tab.lastAccessed` | ok | ok | Updated when Flux activates a tab. |
| `tabs.get`, `detectLanguage`, `get/setZoom` | ok | ok | |
| `tabs.getCurrent` | empty (correct) | ok | |
| content script `sender.tab` | ok | | Real tab id, windowId, url, frameId, documentId. |
| `tabs.sendMessage`, `tabs.connect` | ok | ok | Reach the right content script. |
| `scripting.executeScript` (ISOLATED, MAIN), `insertCSS` | ok | ok | With `<all_urls>` host permission. |
| `tabs.captureVisibleTab` | ok | ok | PNG data URL. |
| `tabs.update({url})` | ok | unverified | Navigated the Flux tab. |
| `tabs.create({url: http})` | partly | ok | Becomes a Flux tab. From W the promise resolves `undefined`: no tab id. |
| `tabs.create({url: extension page})` | **broken** | | Flux toast "Blocked scheme: chrome-extension". |
| `tabs.duplicate` | **broken** | | Opens an unmanaged 211x72 WebView2 window. |
| `tabs.remove` | **broken** | | View destroyed; the Flux tab stays "active" and blank. |
| `windows.create` (`popup`, `normal`) | partly | | Becomes an ordinary tab; resolves `undefined`; size and type ignored. |
| `tabs.group` / `tabGroups.query` | throws / empty | throws | "Tabs can only be moved to and from normal windows." |
| `runtime.sendMessage`, `runtime.connect` | n/a | ok | |
| `runtime.openOptionsPage` | **broken** | **broken** | Opens an unmanaged WebView2 window with its own address bar. |
| `runtime.getContexts`, `extension.getViews`, `offscreen.createDocument` | ok | ok | `getViews` is absent in W, as in Chrome. |

### action, menus, keys, notifications, DevTools

| API | Result | Detail |
|---|---|---|
| `action.setBadgeText/getBadgeText`, colour, title, icon | ok, **not shown** | The toolbar shows the static manifest icon. |
| `action.setPopup` (per tab) | not honoured | By code: `ext_open_popup` uses the manifest `default_popup`. |
| `action.openPopup` | throws | "Browser window has no toolbar." |
| `action.onClicked` | **cannot fire** | Flux never invokes it (by code). CDP `Extensions.triggerAction` also refuses: "Browser window does not support extension actions." |
| `contextMenus.create` / `onClicked` | **ok** | The item appears in the native page menu; invoking it fired `onClicked` with `pageUrl` and tab id. |
| `commands.getAll` | ok | Shortcuts reported as bound. |
| `commands.onCommand` | unverified | A synthetic CDP key did not fire it. Physical keys were not tried. |
| `notifications.create` | **ok, shown** | Toast at bottom-right. `onClicked` unverified. |
| `omnibox` | no effect | Flux's address bar never calls it. |
| `sidePanel.open` | no effect | Throws from W; from P it resolved and nothing appeared. |
| `devtools_page` / `devtools.panels` | **ok** | React DevTools' Components, Profiler and Suspense panels registered in native DevTools (Developer Mode) and Components showed react.dev's tree. |

### storage, permissions, content scripts, lifecycle

| API | Result | Detail |
|---|---|---|
| `storage.local/sync/session` | ok | `sync` stays local. `managed` empty. |
| `permissions.getAll/contains` | ok | |
| `permissions.request` without gesture | throws, as in Chrome | With a real click: unverified. |
| Content scripts: ISOLATED, MAIN, `document_start`, CSS | ok | |
| Worker stop and wake | ok | Target gone after 30 s idle; a page reload woke it and the message got its reply. |
| Extension after app restart | ok | |
| `activeTab` (no host permission) | **broken** | `executeScript` fails "Cannot access contents of the page": nothing grants it. |
| `userScripts` | **absent** | Also with `--disable-features=UserScriptUserExtensionToggle` and with `extensions.ui.developer_mode=true` written into a test profile. `edge://extensions` is `ERR_INVALID_URL`. |
| Manifest V2 | **loads and runs** | Content script ran; **blocking** `webRequest` cancelled a request while enabled and not while disabled. |
| `alarms`, `idle`, `i18n`, `runtime.getPlatformInfo`, `power` | ok | |

### network

| API | Result | Detail |
|---|---|---|
| `declarativeNetRequest` static block, dynamic block, redirect, modifyHeaders | ok | All four seen from the page. |
| `webRequest` observe | ok | |
| `webRequest` blocking, MV3 | no effect | As in Chrome. |
| `webNavigation`, `cookies.*` | ok | Scoped to the account's profile. |
| `proxy.settings.get`, `privacy.*.get` | ok | Setting was not tested. Whether an extension can override an account proxy is **unverified and security-relevant**. |

### data and system

| API | Result | Detail |
|---|---|---|
| `history`, `bookmarks` | ok | The **WebView2 profile's** history and Edge bookmark tree, not Flux's. |
| `downloads.download` | ok, bypasses Flux | Saved to the user's real `Downloads` folder; an `edge://downloads-hub` view appeared. The current tree's download handling was not tested. |
| `management.getSelf/getAll` | ok | |
| `identity.getRedirectURL`, `launchWebAuthFlow` (non-interactive) | ok | Interactive flow untested. |
| `identity.getAuthToken` | throws | "This API is not supported on Microsoft Edge." |
| `nativeMessaging` | **API live** | A missing host gives "Specified native messaging host not found". A real host round-trip and the registry keys searched are unverified. |
| `debugger.attach`, `pageCapture`, `fontSettings`, `system.display`, `browsingData.settings`, `declarativeContent` rules | ok | |
| `tabCapture.getMediaStreamId` | throws | Needs an action invocation. |
| `sessions.getRecentlyClosed`, `readingList`, `tts.getVoices` | empty | |
| `topSites.get` | wrong | A built-in office.com entry. |

## (b) Store extensions

"Popup sees itself" = the popup takes its own URL as the current site (gap 1).

| Extension | Verdict | Observed | Cause of the failure |
|---|---|---|---|
| uBlock Origin Lite | partial | 6 rulesets enabled; `testMatchOutcome` matched ad URLs. Its network effect could not be isolated (Flux's tracking prevention blocks the same hosts). Popup: "not a website". | popup sees itself |
| AdGuard | partial | Hid a test `#ad_banner` element. Popup: "Current website: chrome-extension://.../popup.html". | popup sees itself; own page blocked |
| Dark Reader | partial | Darkens pages. Popup global controls render; site toggle says "This page is protected by browser". | popup sees itself |
| Bitwarden | partial | Popup renders the login screen (also in the real popup view). Vault and autofill **unverified**. | |
| 1Password | broken or unverified | Popup shows only the logo; worker `TypeError ... 'openerTabId'`; own page blocked. Desktop-app integration unverified. | `tabs.create` returns nothing (likely) |
| Grammarly | works on page, partial | Injects its UI into the test page; popup renders. Suggestions and sign-in unverified. | |
| LanguageTool | partial | Toolbar injected into the textarea. Popup calls `window.close()` on itself and vanishes. | popup sees itself (inferred) |
| React DevTools | works in DevTools | Panels work. Popup says the page does not use React, on react.dev too. | static popup / per-tab popup; cause of the worker's `getPopup` value unverified |
| Wappalyzer | **does not install** | "Too many files in package": 13,888 entries, 80 MB. | Flux `MAX_FILES = 10_000` (`ext/crx.rs`) |
| Tampermonkey | broken | Popup: "Please enable the Allow User Scripts extension setting"; `.user.js` is just displayed. | `userScripts` absent |
| Violentmonkey | broken | Shows its install page for `.user.js`; after Install the script does not run. | `userScripts` absent |
| Google Translate | partial | Popup: "Cannot access contents of the page". Selection bubble not seen (English text, English UI): unverified. | `activeTab` never granted |
| SponsorBlock | works on page | Its bar/buttons injected on a YouTube video. Actual skipping and the popup on YouTube unverified. | |
| Return YouTube Dislike | **works** | Dislike count (19K) shown on YouTube. | |
| Vimium | works on page | `f` shows link hints. Popup: "not allowed to run on this page". | popup sees itself |
| Honey | unverified | Popup renders onboarding. Coupons not tested. | |
| ColorZilla | unverified | Popup menu renders. Picking a colour not tested. | |
| Momentum | broken | New-tab override not applied; no popup; its page blocked. | `chrome_url_overrides` not wired |
| Raindrop.io | unverified | Popup renders login; own page blocked. Saving not tested. | |
| Privacy Badger | partial | Content scripts load. Popup: "doesn't work on special pages". Blocking unverified. | popup sees itself |
| Stylus | partial | Popup shows `popup.*` as the site. Applying a style unverified. | popup sees itself |
| Consent-O-Matic | partial | Popup shows the extension id as the site. Auto-consent unverified. | popup sees itself |
| JSON Viewer Pro | **works** | Renders `data.json` as a tree. | |
| JSON Formatter, JSON Viewer, ModHeader | not tested | Store endpoint returned HTTP 204 for the ids tried. | unverified |
| I still don't care about cookies | installs | Used for the store-page path; behaviour not tested. | |

Welcome pages on `https://` open as normal tabs (seen: Dark Reader, Bitwarden, Grammarly, LanguageTool, Honey,
ColorZilla, Momentum, Tampermonkey). Extension-page onboarding was blocked for AdGuard, 1Password, SponsorBlock,
Return YouTube Dislike, Momentum, Raindrop and Consent-O-Matic.

## The Chrome Web Store page path

Observed on `chromewebstore.google.com/detail/...` in a normal tab:

- The page works. It reports brand "Google Chrome", has `chrome.webstorePrivate` and reads `chrome.management`
  ("Remove from Chrome" / "Enable now" for installed or disabled extensions).
- **"Add to Chrome" works.** It opens Edge's own dialog ('Add "..." to Microsoft Edge?'). After "Add extension",
  WebView2 does not install by itself: Flux intercepts the `.crx` download (`procs::hook_view`, `Ev::ExtStore`),
  downloads it through its own pipeline and raises its review prompt. Accepting installed it, and a reload of the store
  page then showed "Remove from Chrome". So there are two confirmations, the first naming "Microsoft Edge".
- **"Remove from Chrome" does not stick:** Edge's dialog removed it from the profile (status "installable") while
  Flux's registry still listed it. Re-adding at the next sync is expected from the code, **not observed**.
- "Enable now" was not clicked. It could override a Flux off switch: unverified.
- In the test build the review dialog existed in the chrome DOM but was **not drawn** over the page: the binary
  rejected the `cutout` IPC message its own UI sends (166 log warnings). `ipc.rs` gained `cutout` after that build.
  Visibility of the dialog in a consistent build is **unverified** and worth one check.

## (c) Ranked fixes

Effort: S under a day, M a few days, L more. "Boundary" = needs an owner decision and security review before work.

| # | Fix | Mechanism | Unlocks | Effort | Security boundary |
|---|---|---|---|---|---|
| 1 | Correct the compatibility text | `ext/manifest.rs` `compat()` and `docs/EXTENSIONS.md`: warn for `userScripts`, `activeTab`-only, popup-less `action`, new-tab override, side panel; drop the false warnings (tabs, menus, DevTools panels, notifications, bookmarks, history, MV2, native messaging) | Users stop being warned off working extensions | S | No |
| 2 | Let extensions open their own pages | Accept `chrome-extension://<installed id>/` in the new-window path (`app.rs` `Ev::NewWindow` / `open_from`, which goes through `normalize_url`) | Onboarding, dashboards, pop-outs: the 7 extensions above, Tampermonkey | S | **Yes (navigation rule).** Web pages can also `window.open` web-accessible extension pages; restrict by source frame or accept as Chrome does |
| 3 | Popups see the real page | First try without injection: do not focus the popup, so the worker's "last focused window" stays the page (**unverified**; fixes only popups that ask their worker, and hurts typing). Full fix: at install, add a JS shim to the worker and extension pages that maps active-tab queries to the most recently accessed `http(s)` tab. Prototype override returned the right tab inside a popup. No native bridge needed | AdGuard, uBO Lite, Dark Reader, Vimium, Stylus, Privacy Badger, Consent-O-Matic, LanguageTool, userscript-manager popups, likely password fill | M | **Yes for the shim:** it changes signature-verified extension code. Flagged, not assumed allowed |
| 4 | Raise the file-count cap | `MAX_FILES` 10,000 -> about 25,000 in `ext/crx.rs`; keep the 200 MB byte cap | Wappalyzer and other icon-heavy packages | S | Zip-bomb limit: security review |
| 5 | Closing and creating tabs | Handle `window.close` / `tabs.remove` on page views (no blank tab). Return a real tab for `tabs.create` by handing WebView2 the new view (`NewWindowRequested` + `put_NewWindow`). Whether either event fires for `tabs.remove` is unverified | Tab managers, 1Password (likely), sign-in flows | M | No (review the new-window change) |
| 6 | Stray windows | `openOptionsPage` and `tabs.duplicate` bypass the new-window handler. Needs the shim (rewrite to `tabs.create`) plus fix 2; no host-only mechanism found | Options buttons inside popups | S after 3 | As fix 3 |
| 7 | New-tab override and side panel | Flux opens the manifest's `newtab` page as the new tab (with consent) and `side_panel.default_path` as a docked view like the popup. Rendering unverified | Momentum, other new-tab extensions, side-panel apps | M | Low: extension pages only, no IPC |
| 8 | Badge and per-tab popup/icon | The host reads `chrome.action.*` from an extension context it opens, and maps tab ids to Flux tabs (no direct mapping exists) | Block counters, password counts, React DevTools popup | L | **Yes:** host script in an extension context |
| 9 | `action.onClicked`, `commands` | Shim plus a host-triggered message. Test physical shortcuts first: `onCommand` may already work | Popup-less extensions | M | **Yes** |
| 10 | `activeTab` | Optional, per-extension "allow on all sites" that adds host permission at install | Google Translate popup and other `activeTab`-only tools | S | **Yes:** grants more than the manifest asked |
| 11 | Store-page removal | Detect an extension missing from a profile at sync and update the registry instead of re-adding | "Remove from Chrome" behaves | S | No |

## (d) What could not be fixed (with what was tried)

- **`chrome.userScripts`** (Tampermonkey, Violentmonkey MV3): no toggle UI, and the flag and preference attempts
  failed. An MV2 userscript manager would not need this API, since MV2 loads; no such package was tested.
- **`identity.getAuthToken`** (Google-account sign-in inside extensions): refused by Edge.
- **Normal windows and tab groups:** every view is a `popup` window. A shim could only pretend.
- **`action.openPopup`**, CDP `Extensions.triggerAction`: refused by the engine.
- **Omnibox keywords:** no host API found to forward address-bar input, short of fix 9's mechanism.

## Claims in the docs and code that are wrong

| Claim (`docs/EXTENSIONS.md`, `ext/manifest.rs`) | Observed |
|---|---|
| "`chrome.tabs` / `chrome.windows` are not implemented: queries return nothing" | Implemented. The fault is the popup-window model. |
| "`chrome.tabs.create` from a service worker opens a stray window" | `http(s)` URLs become Flux tabs; extension URLs are blocked by Flux. Stray windows come from `openOptionsPage` and `duplicate`. |
| Context-menu items do nothing / are not shown | Shown and clickable. |
| DevTools panels are not shown | Shown in Developer Mode. |
| Native messaging does nothing / unsupported | API is live; round-trip unverified. |
| Notifications may not be shown; `bookmarks`, `history` not available | Shown; available (profile data, not Flux's). |
| MV2 "only if the runtime still loads it", "Limited" | It loads, including blocking `webRequest`. Future runtimes may drop it. |
| Extension keyboard shortcuts do nothing | **Unverified** either way. |
| Side panels do nothing | Correct. |

Security notes for a reviewer: extensions reach their account profile's history, bookmarks, cookies and (with
`debugger`) its pages; `downloads` writes to `Downloads` outside Flux's handling; `proxy` is exposed.

## Not tested

Physical keyboard shortcuts; native-messaging round-trip; anything behind a sign-in; popup sizing for store extensions;
dev edition and "Load unpacked"; private/temporary windows; accounts with proxies; extension auto-update; CRX/zip file
dialog. Minor: a zip install's id is derived from the data-dir path string, so a `FLUX_DATA_DIR` written with
forward slashes gives an id that does not match WebView2's (seen in the test harness only).
