# Network tools — spec & contract (Phase 10)

Built on WebView2 CDP (`CallDevToolsProtocolMethod` + `GetDevToolsProtocolEventReceiver`) per page
webview, plus WebView2 `WebResourceRequested` where CDP is insufficient. All local; nothing leaves
the machine. Capture is OFF by default per tab (cheap); an MCP or automation network tool
enables it for that tab. The dock has no Network panel (OD-017): people use WebView2's own DevTools.

## Features
1. **Request log** per tab: method, url, type (document/xhr/fetch/script/img/…), status, mime,
   size (encoded/decoded), timing (start, TTFB, total), initiator, from-cache, failed reason.
   Ring buffer 2000 entries/tab. Request/response headers on demand; bodies on demand
   (`Network.getResponseBody`, capped 5 MB, text/json/base64).
2. **Filters**: text, type, status class (2xx/3xx/4xx/5xx/failed), domain, method.
3. **HAR export** (HAR 1.2) per tab → file in data root `exports/`; sensitive headers
   (Cookie, Set-Cookie, Authorization) redacted unless "include secrets" explicitly chosen.
4. **Rules** (ordered, per tab or per session or global; persisted in SQLite):
   - `block` url pattern (glob) → fail request
   - `mock` pattern → status, headers, body (inline text/JSON or file)
   - `modify_headers` pattern → set/remove request headers
   - `modify_response` pattern → set/remove headers of the answer
   - `redirect` pattern → url
   - `delay` pattern → ms
   Implemented with CDP `Fetch.enable` patterns + `Fetch.fulfillRequest/failRequest/continueRequest`.
5. **Conditions** per tab: throttling presets (Offline, Slow 3G, Fast 3G, 4G, custom down/up/latency)
   via `Network.emulateNetworkConditions`; disable cache; custom User-Agent
   (`Network.setUserAgentOverride` / `Emulation.setUserAgentOverride`); extra headers;
   per-session default UA persisted.
   **Without the cache, always** (`cachefree.rs`, not a condition): requests to this computer (localhost, `*.localhost`,
   loopback addresses), and every request of a hard-reloaded page until the next navigation. Each gets
   `Cache-Control: no-cache` in the request hook, and the copies in memory are dropped when the page starts. What a
   page's own service worker answers is still the page's.
6. **Cookies & storage inspector** per session: list/edit/delete cookies (CDP `Network.getCookies`/
   `setCookie`/`deleteCookies`) — shows values only in the UI on explicit reveal; never logged.
7. **Proxy**: global proxy setting (WebView2 env args `--proxy-server`, `--proxy-bypass-list`)
   requires restart. Per-session proxy = opt-in separate WebView2 environment per distinct proxy
   (documented trade-off: extra browser process). Phase 10b.
8. **Replay**: re-issue a logged request (fetch from the page context with same method/headers/body)
   and **copy as cURL / fetch**.

## IPC additions (UI → Rust)
```ts
| { cmd: "net_capture"; id: string; on: boolean }
| { cmd: "net_clear"; id: string }
| { cmd: "net_get"; id: string; req_id: string; body: boolean }        // → Msg net_detail
| { cmd: "net_export_har"; id: string; include_secrets: boolean; confirm?: boolean } // → toast with path; secrets need confirm
| { cmd: "net_intercept"; id: string; req: InterceptReq }              // types: docs/IPC.md "Request interceptor"
| { cmd: "net_replay"; id: string; req_id: string }
| { cmd: "net_conditions"; id: string; preset: "none"|"offline"|"slow3g"|"fast3g"|"4g"|"custom";
    down_kbps?: number; up_kbps?: number; latency_ms?: number; disable_cache?: boolean; user_agent?: string | null }
| { cmd: "net_rule_upsert"; rule: NetRule }
| { cmd: "net_rule_delete"; rule_id: string }
| { cmd: "cookies_list"; session_id: string; url?: string }            // → Msg cookies
| { cmd: "cookie_set"; session_id: string; cookie: Cookie }
| { cmd: "cookie_delete"; session_id: string; name: string; domain: string; path: string }
```
## Rust → UI
```ts
| { type: "net_batch"; tab_id: string; entries: NetEntry[] }   // incremental, batched ≤ every 250 ms, only for tabs with capture on
| { type: "net_detail"; tab_id: string; entry: NetEntry; req_headers: [string,string][]; res_headers: [string,string][]; body?: { text?: string; base64?: string; truncated: boolean } }
| { type: "cookies"; session_id: string; cookies: Cookie[] }

interface NetEntry { req_id: string; method: string; url: string; rtype: string; status: number | null;
  mime: string | null; size: number | null; start_ms: number; ttfb_ms: number | null; total_ms: number | null;
  from_cache: boolean; failed: string | null; blocked_by_rule: string | null; mocked_by_rule: string | null; }
interface NetRule { id: string; scope: { kind: "global" } | { kind: "session"; id: string } | { kind: "tab"; id: string };
  enabled: boolean; pattern: string; by_agent?: boolean; // set by Flux: an agent made it or changed it last
  action:
    | { kind: "block" } | { kind: "mock"; status: number; headers: [string,string][]; body: string }
    | { kind: "modify_headers" | "modify_response"; set: [string,string][]; remove: string[] }
    | { kind: "redirect"; url: string } | { kind: "delay"; ms: number }; }
interface Cookie { name: string; value: string; domain: string; path: string; expires: number | null;
  http_only: boolean; secure: boolean; same_site: "Strict" | "Lax" | "None" | null; }
// State additions: State.net_rules: NetRule[]; Tab.net_capture: boolean; Tab.net_conditions_active: boolean
```
Network state is NOT part of the full-state snapshot (too large) — it streams via `net_batch`.

## Implementation status and contract notes (Phase 10, Rust core)
Implemented and verified (`cargo test -p flux --test e2e_net -- --ignored`): request log + filters, bodies, HAR
export (redacted), all five rule actions (block, mock, modify_headers, redirect, delay), offline and slow3g
conditions, cookies list/set/delete, console, replay (a captured POST re-issued with the same method/body),
snapshot/click/type/press_key/wait_for, per-session default User-Agent, per-session proxy.
Additions to the contract above:
- `net_detail` also carries `curl: string`, `fetch: string`, `req_body?: {text, truncated}` (1 MB cap),
  `body_error?: string`. Headers are unredacted for the UI; automation `net_get` redacts unless `include_secrets`.
- `{type:"console", tab_id, entries:[{ts, level, text, url?}]}` streams (batched 250 ms) for tabs with capture on;
  ring buffer 500/tab, always recorded, read via MCP `console_logs`.
- `{cmd:"net_rule_move", rule_id, index}` reorders rules (persisted). Precedence: tab > session > global, then list order.
- `Tab.net_conditions: {preset, down_kbps, up_kbps, latency_ms, disable_cache, user_agent} | null` (plus `net_conditions_active`).
- `Msg shortcut "toggle_dock"` for Ctrl+Shift+E. HAR export replies with toast `HAR saved: <path>`.
- Cookie commands need a live tab in the session, else toast error "Open a tab in this session first".
- Entries for redirects: the hop is kept as `<id>~N`. Extra CDP events used: `*ExtraInfo` (real Cookie/Set-Cookie headers).
- **First navigation (fixed).** Page views are created at `about:blank`; the app then applies and awaits Runtime/Log/Network/
  Fetch enable, conditions and the User-Agent override over CDP, and only then loads the tab's URL. So rules, capture and
  conditions apply to a tab's very first request (e2e: a block rule that exists before the tab opens blocks its first load).
  Consequence: the first `eval` on a freshly opened tab is parked until its URL is loading, and a `navigate` issued during
  that window just replaces the pending URL. The tab keeps its real URL/title meanwhile (about:blank events are ignored).
- **Per-session User-Agent.** `Session.user_agent` (SQLite migration v3, `update_session`). Set on the view when a
  page is opened. Precedence: see [User agent precedence](#user-agent-precedence).
- **Per-session proxy (section 7).** `Session.proxy` (migration v3, `update_session`; `http://`, `https://`, `socks5://`
  `host:port`, no credentials/path, validated). A session with a proxy runs in its own WebView2 environment created with
  `--proxy-server=<p> --proxy-bypass-list=<-loopback>` (loopback is proxied too; Chromium bypasses it by default). WebView2
  forbids different browser args on one user data dir, so each distinct proxy string gets its own folder
  `<data root>/WebView2/proxy-<fnv1a64 of the string>/` (one extra browser process group per distinct proxy). **Profile data
  (cookies, storage, cache) of a proxied session lives in that folder**, under the same `s-<uuid>` profile name; sessions
  without a proxy keep using `<data root>/WebView2/`. Consequently changing a session's proxy starts it with an empty
  profile in the new folder. **The old environment's data is not migrated**: its folder is queued for sweep (removed once
  its views are gone, at the latest at next start; switching back cancels that), and "Clear session data" /
  session deletion also remove the profile's folders in every other environment. An invalid stored proxy fails closed:
  the session's tabs are not loaded (marked crashed with a toast) rather than connecting directly.
  Changing the proxy closes and recreates the session's webviews (tab ids, urls, titles, groups kept; page state and
  history are lost). Isolation holds: the proxy args belong to the environment, so other sessions never see them.
- **Global proxy.** `Settings.proxy` applies to the default environment (chrome view and unproxied sessions); read at
  startup only, so saving it shows a "restart to apply" toast (WebView2 cannot change environment args at runtime).
- Known limits: the proxy has no authentication (credentials in the URL are rejected), no per-proxy bypass list, and no
  PAC. Creating many distinct proxies means many browser process groups. `--proxy-bypass-list=<-loopback>` is Chromium
  syntax; plain localhost proxying is verified, remote proxies use the same flag path but were not exercised.

## Request interceptor

Stops requests of one tab until a person or an agent decides. Implemented in `apps/desktop/src/app/intercept.rs` on
CDP `Fetch` (`requestPaused`, `continueRequest`, `continueResponse`, `fulfillRequest`, `failRequest`,
`getResponseBody`). Nothing of it is written to disk. Commands: [IPC.md](IPC.md#request-interceptor-behaviour-docsnetworkmd).

| Topic | Behaviour |
|---|---|
| What stops | Addresses matching the glob (default `*`). Pages, XHR and fetch; with `all`, every resource type |
| Request stage | Change address (http or https only), method, headers or body; abort; or answer with `respond` |
| Response stage | Only with `responses`. Change status, headers or body. Address and method are fixed. Failed requests do not stop |
| Order with rules | At the request stage rules come first: a request that a rule matches is handled by the rule and does not stop. `modify_response` rules act on the answer |
| Seen | The last 100 requests per tab that went through, in memory. Look at one, send it again (`resend`: a `fetch` in its page, with the cookies of the page; CORS applies; in a world the page cannot see, and only while the tab shows the site the request came from or goes to) or make a rule of it |
| Limit | 200 held per tab. Further requests pass. Edited bodies at most 5 MB |
| Private windows | Refused |
| Switch | Developer Mode, Interceptor (`developer.interceptor`, OD-034). Turning it off releases everything and turns the interceptor off |
| Modes | Watch: the page works as always, nothing waits (choosing it turns holding off). Hold: each request waits until the user lets it go. The panel is the Interceptor tab of the dock |
| Export | The picked requests go to the Downloads folder as HAR, JSON, curl or CSV. Cookies and sign-in headers are left out unless ticked. Refused for private windows and the Secret profile (`app/netexport.rs`) |
| Agent holds | If an agent turned it on, each held request goes on unchanged after 60 s. A hold from the UI has no time limit |
| Also released | `off`; the tab loads a new page; the user takes the tab over from an agent (also turns it off) |
| Refused change | If the engine refuses a change, the request goes on unchanged and Flux shows a toast |

## API client

Developer Mode, switch "API client" (`developer.api_client`, OD-034). The API panel sends one request of the user's own
(method, address, headers, body, time limit 1-300 s). It goes out from Flux, not from the page: no CORS, any header, any
method except CONNECT. Code: `apps/desktop/src/api.rs`, `app/toolcmd.rs`; wire format: [IPC.md](IPC.md#api-client-request-export-json-view-od-034-behaviour-docsnetworkmd).

| Topic | Behaviour |
|---|---|
| Cookies | Only with the box ticked. Then the cookies this tab has for that address are sent. The website must be open in that tab first |
| Unchecked certificate | Allowed for servers under development. Never together with cookies, unless the address is this computer (`localhost`, `127.x.x.x`, `::1`) and no proxy is in use |
| Redirects | Followed when asked, at most 10. Headers that may carry a key (anything but Accept, Accept-Language, Content-Type, Content-Length, User-Agent) and cookies do not go to another site. A body stays on its site. A 303, or a 301 or 302 after POST, becomes GET without a body |
| DNS server | With a DNS server of the user and no proxy, only `localhost` and IP addresses work. Flux does not ask another server instead. A proxy of the tab's session is used for names |
| Answers | Up to 5 MB. An image up to 2 MB is shown as a picture. Nothing of a request or answer is logged or stored |
| User agent | `FluxBrowser`, unless a header gives another |

### JSON view

Developer Mode, switch "JSON view" (`developer.json_view`). A page whose type is JSON is shown as a tree you can fold,
search and copy, and its lists as a table you can edit. The script is `ui/src/lib/jsonview.js`. It runs in a world of its
own (`flux-json`): the page cannot change it, and it works where the page may not run scripts. API answers use the same view.

## Recorded requests export

Only the user starts it, from the Interceptor. Formats: HAR, JSON, curl, CSV. Bodies only if ticked. Cookies and other
sign-in headers only if ticked. Refused for private windows and the Secret profile. Agents use `net_export_har`
instead, which has its own rules (MCP.md).

## User agent precedence

The first that applies wins (`apps/desktop/src/ua.rs`, `App::ua_step` in `app/netcmd.rs`).

| Order | User agent | Needs | Set by |
|---|---|---|---|
| 1 | One tab (`net_conditions.user_agent`, `set_user_agent` scope `tabs`) | User agent per tab | CDP override |
| 2 | Device mode device of the tab | Device mode | CDP override |
| 3 | Site rule (`Settings.site_user_agents`) | nothing | WebView2 setting on navigation |
| 4 | Session (`Session.user_agent`) | User agent per tab | WebView2 setting on navigation |
| 5 | Overall (`Settings.user_agent`) | nothing | WebView2 setting on navigation |
| 6 | WebView2's own | | |

A site rule is `example.com` (with subdomains), `localhost:3000`, or with a path (`example.com/shop`). The longest
matching rule wins. When the value changes on a navigation, the request hook also writes the header, because the view
setting comes too late for the first request.

### Versions in the list

The list offers Chrome, Edge, Firefox, Safari and Samsung Internet. Chrome and Edge carry the version of the engine that
runs. Safari and Samsung Internet come with Flux. Firefox takes the present version from Mozilla's public list
(`https://product-details.mozilla.org/1.0/firefox_versions.json`, field `LATEST_FIREFOX_VERSION`, through the proxy of
Flux if one is set). It is asked for at most once a week, only with automatic updates on and Developer Mode on
(`app.rs`, `ua::fetch_due`). The request sends no information about the user. A chosen user agent that names an older
browser is renewed to the present version; a user agent saved under a name of the user's own is never changed.

## Custom DNS

`Settings.dns_server` is a DNS-over-HTTPS `https://` address (`apps/desktop/src/dns.rs`). WebView2 has no API for it.
Flux writes Chromium's "secure DNS" choice into `EBWebView/Local State` before the first view exists, so a change
applies after a restart. There is no fall-back: a name the server cannot look up is an error. It is written for the
default environment only, not for the folders of proxied sessions. Agents cannot change it.

### For one tab

Developer Mode, "DNS server per tab" (`developer.per_tab_dns`, `set_tab_dns`). A DNS server belongs to a whole WebView2
environment, so the tab moves to a session made for it, with an environment and data folder per pair of proxy and server
(`webviews.rs` `Env`). It starts without the sign-ins of the other tabs. Tabs from the same session with the same server share
one. "As in other tabs" brings the tab back to its first session. A private tab stays private and only changes its environment.
If the server cannot be written before the environment starts, the page does not open: it never falls back to the normal server.
Agents cannot change it.

A redirect rule whose pattern and address both end with `*` keeps the rest of the address.

## UI
Developer panel (bottom dock or right dock, resizable, toggled by devtools button / Ctrl+Shift+E):
tabs **Network** (virtualized table, filters, detail pane: headers/payload/response/timing, actions:
copy URL/cURL/fetch, replay, block this URL, mock this response), **Rules**, **Conditions**,
**Cookies**. Compact, monospace for URLs, status colors subtle. Rules also editable from Settings
→ Network. Page area shrinks when dock is open (layout insets).

## MCP tools (agents)
`net_start_capture`, `net_list` (filters), `net_get` (headers/body), `net_wait_for` (url pattern,
timeout → first matching completed entry), `net_export_har`, `net_rule_add/remove/list`,
`net_set_conditions`, `net_intercept`, `cookies_list/set/delete`. Plus CDP page-control tools: `snapshot`
(accessibility tree with refs), `click`, `type`, `press_key`, `wait_for` (selector/text),
`console_logs` (Runtime.consoleAPICalled + Log.entryAdded ring buffer).

## Security
Bodies/cookies never written to logs. HAR redaction default on. Rules can't target the chrome
origin. Automation/MCP access to cookies requires automation enabled (same token gate) and is
audit-logged by cmd name only.
