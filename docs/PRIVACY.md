# Flux Shields and privacy

## What it does

| Feature | How | Verified by |
|---|---|---|
| Ad and tracker blocking | Brave's `adblock` engine (adblock-rust, MPL-2.0). WebView2 `WebResourceRequested` on every page request (frames included); matches get a synthetic 403; a whole page that is stopped shows Flux's error page with "Open anyway" (`Tab.error` "blocked"). The engine is built once and shared; matching runs on the UI thread in microseconds. | `tests/e2e_shield.rs` (script and pixel blocked, net log flag, counters) |
| Cosmetic filtering | Host-specific hide CSS injected at document start; generic class/id rules found by reading the page's classes and ids after DOMContentLoaded and load (Rust drives it with ExecuteScript, pages get no bridge). | e2e (`##.ad-banner` computed `display:none`) |
| Per-site / global / per-session | `shield_site`, `Settings.shields.enabled`, `Session.shields` (true forces on, false forces off). Shields down also stops parameter stripping. | e2e |
| Tracking parameter stripping | utm_*, fbclid, gclid, msclkid, mc_eid, igshid and others, removed from top-level navigations. | unit + e2e |
| HTTPS upgrade | Top-level http to https. Skipped for localhost, private and link-local addresses, single-label and `.local/.lan/.internal` names, and URLs with a non-default port. If the https load fails a toast explains it and the host is allowed on http until restart (navigate to the http URL again). A server that redirects back to http pins the host to http. | unit + e2e (`.invalid` host upgraded) |
| Global Privacy Control | `Sec-GPC: 1` on all requests plus `navigator.globalPrivacyControl`. | e2e (server saw the header) |
| Tracking prevention | `Profile.PreferredTrackingPreventionLevel` = Strict (ICoreWebView2Profile3). | log read-back (`set=3 read back=3`) |
| Third-party cookies | Browser arg `--test-third-party-cookie-phaseout` (environment-wide, read at startup). | e2e: without the arg a cross-site frame kept its cookie, with it it did not |
| WebRTC IP protection | Page shim forcing `iceTransportPolicy: 'relay'`. | e2e (no ICE candidates; without the shim a host and a srflx public address appear) |
| Passwords and autofill | `IsPasswordAutosaveEnabled` and `IsGeneralAutofillEnabled` off by default (`privacy.password_save`). | log (`ok: true`) |

Microsoft Defender SmartScreen is switched off (`webviews.rs`, `browser_args`): Flux does not warn about known dangerous
sites or downloads. Task SEC-01 is open. Other browser security features are left on.

## What Flux learns (`habits`, OD-050)

To decide which tabs stay loaded, Flux keeps one line for each website in its local database: the last day it was used, which of the seven days up to
then, and how often its tabs were left and opened again. No addresses, no times of day, at most 500 websites. Nothing from private tabs, the
secret profile or agents. It is never sent anywhere. Clearing the history (any range) deletes all of it; clearing one site, or one line of the history,
deletes that site's line; so does switching it off (Settings, Performance, "Learn which sites you come back to") for all.

## Filter lists

Nothing is bundled. Lists download on first run and refresh every 24 hours on a background thread (in parallel; retry after 30 minutes
on failure, with a toast). They are cached in `<data root>/shield/lists/`; the compiled engine is saved as `engine.bin` and loaded
at the next start, so blocking starts within a second or two. Before the first download finishes nothing is blocked.
List downloads do not use the Flux proxy setting. Measured: all five default lists (about 163k rules) download and build in about 4 s;
the cached engine is 8 MB.
`FLUX_SHIELD_LISTS=file1;file2` replaces the downloads with local files (tests).

| List | License / source |
|---|---|
| EasyList, EasyPrivacy, EasyList Cookie (annoyances, off by default) | GPLv3+ / CC BY-SA 3.0, easylist.to and fanboy.co.nz |
| uBlock Origin filters and privacy | GPLv3, github.com/uBlockOrigin/uAssets |
| Peter Lowe's list | free for non-commercial use with attribution, pgl.yoyo.org/adservers |

The `adblock` crate is MPL-2.0.

## Limits (honest)

- **Not reachable in WebView2:** a supported "block third-party cookies" setting (the Chromium switch above is used and tested, but it is not a documented WebView2 option and may change with the runtime); `--force-webrtc-ip-handling-policy` (tried, ignored by runtime 156); rewriting response bodies or headers; Sec-Fetch header control.
- Scriptlets (uBO `+js()`), procedural cosmetic filters (`:has-text` and similar), `$removeparam`, `$csp` and redirect resources are not applied. Blocked requests get an empty 403, not a stub resource, so some sites may show errors.
- Third-party detection uses the top-level page as source; a request's own frame is not considered.
- The WebRTC shim breaks peer-to-peer calls that have no TURN server; turn `webrtc_protect` off for those.
- Cosmetic changes from toggles apply from the next navigation. No Referrer trimming (cannot be done robustly without response header control).
- HTTPS upgrade does not apply to subresources or to ports other than 80.
- Flux asks GitHub for a new version of itself at start and every 6 hours (`Settings.auto_update`, on by default; docs/AUTO_UPDATE.md). No identifier is sent.
- Flux asks Mozilla's public list (`product-details.mozilla.org`) for the newest Firefox version, at most once a week. It runs only with automatic updates on and Developer Mode on, and it sends no information about you. See [NETWORK](NETWORK.md#versions-in-the-list).
- The net log flags blocked requests with a boolean, not the list name (the engine does not keep per-list attribution).

## Saved passwords (OD-031)

Flux keeps passwords itself. The engine's password saving stays off. Setting: `privacy.password_manager`, on by default.
Status: see [FEATURE_INVENTORY](audit/FEATURE_INVENTORY.md) section 2.4.

| Topic | Behaviour |
|---|---|
| Saving | Only after a click on the save question. "Never" stores the site so that it is not offered again. |
| Filling | A click on the offer fills the login. A page load fills nothing, so a hidden field gets nothing. |
| Matching | The same address first. Another subdomain of the same site second, only between https pages (Public Suffix List). |
| Profiles | Each profile has its own passwords. Private tabs use their profile's passwords and never save. The secret profile's passwords need its PIN. |
| Showing, copying, exporting | Ask Windows Hello, or the PIN of the secret profile. An export is a plain CSV with every password in it. |
| Agents | Cannot list, read, save or fill passwords. An agent cannot read a page into which a password was filled until that page's next document. |
| Storage | Each login is sealed in `flux.db`, also in a portable copy. See [SECURITY](SECURITY.md#encryption-at-rest-od-030). |

Limits:

- Programs of the same Windows user can ask Windows for the key, as with other browsers' older stores.
- A portable copy's passwords open only on the computer and for the user that saved them.
- Login fields inside frames of another site are not filled yet (PWD-4, PLANNED in [REGISTRY](tasks/REGISTRY.md)).
- Import reads the CSV files of Chrome, Edge and Firefox. Wire format: [IPC](IPC.md#saved-passwords-od-031-behaviour-docsprivacymd).

## Developer Mode tools for agents and people (OD-033)

All of it is off unless Developer Mode is on. It is kept in memory only and is gone when Flux closes.

| Data | What is kept | Who sees it |
|---|---|---|
| Recording of a tab | Only after it is started for that tab. Clicks, loads, errors, requests, small pictures. Typed text is not listed, but a picture shows the page as it was. Never private tabs or the secret profile. Nothing while the page holds a password Flux filled in | You, and agents that may use the tab |
| Point and ask | Your wish, the element (HTML, text, styles), a picture of it, the address | You, and agents that may use the page. Not offered in the secret profile |
| Save points | Live sign-in: cookies, local and session storage, address of one site | Values are never shown. Yours and an agent's are separate |
| Comparison pictures | A picture and measurements of a page | Whoever made them |
| Agent log | Command names, tabs, errors. At most 300 lines | You |

Recording takes clicks, errors and requests also from a page with a filled password; only pictures are left out.
Agent limits: [MCP.md](MCP.md#safety-rules).

## Compared with Brave

| | Brave | Flux |
|---|---|---|
| Network blocking engine and default lists | adblock-rust, curated lists | Same engine; EasyList, EasyPrivacy, uBO and Peter Lowe lists. Brave's own list management and regional lists are not replicated |
| Cosmetic filtering | Yes, including scriptlets and procedural filters | Static hide rules only |
| GPC | Yes | Yes |
| Tracking parameter stripping | Yes | Yes (smaller list) |
| HTTPS upgrade | Yes | Yes (rules above) |
| Fingerprint farbling and randomization | Yes | No |
| Chromium-level hardening and patches | Yes, own builds | No: uses the system WebView2 (Edge) runtime as shipped by Microsoft |
| Tor windows | Yes | No (planned for later, [OD-029](decisions/OD-029-tor-windows.md)) |
| Update cadence | Own releases | Engine security depends on Microsoft's WebView2 runtime updates; filter lists refresh every 24 hours |
| Per-session isolated profiles with their own proxy | No | Yes (Flux's core feature) |
