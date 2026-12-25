# Flux Shields and privacy

## What it does

| Feature | How | Verified by |
|---|---|---|
| Ad and tracker blocking | Brave's `adblock` engine (adblock-rust, MPL-2.0). WebView2 `WebResourceRequested` on every page request (frames included); matches get a synthetic 403. The engine is built once and shared; matching runs on the UI thread in microseconds. | `tests/e2e_shield.rs` (script and pixel blocked, net log flag, counters) |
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
- The net log flags blocked requests with a boolean, not the list name (the engine does not keep per-list attribution).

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
| Tor windows | Yes | No |
| Update cadence | Own releases | Engine security depends on Microsoft's WebView2 runtime updates; filter lists refresh every 24 hours |
| Per-session isolated profiles with their own proxy | No | Yes (Flux's core feature) |
