# Chrome extensions

The public browser and Developer Mode both install Chrome extensions (MV3 and MV2; a future runtime may drop MV2).
"Load unpacked" is a Developer Mode feature (runtime gate, see Security). Code: `apps/desktop/src/ext/*` (CRX, manifest, registry, WebView2 calls) and
`apps/desktop/src/app/extcmd.rs` (IPC, popup, sync). UI: `ui/src/lib/Ext*.svelte` (the manager and review dialog are lazy chunks).

Extensions do not run in private tabs: WebView2 starts none in an InPrivate profile (OD-027). Flux puts none there and hides their buttons.

## How it works

- WebView2 extensions are per profile. Every view is created with `with_browser_extensions_enabled(true)` (chrome,
  pages, popups; an environment option, so all views of a data dir must agree).
- The registry lives in SQLite (`app_state` key `extensions`, JSON): id, name, version, icon, popup/options path, source
  (`store` / `file` / `unpacked`), global `enabled`, `pinned`, `off_sessions` (per-account off), `applied`
  (profile -> installed version), compat level and reasons, permissions.
- **Sync:** when a profile gets its first live view (new account, first use after start) and after any registry change,
  `ICoreWebView2Profile7::GetBrowserExtensions` is compared with the registry: missing ones are added
  (`AddBrowserExtension`), changed versions are removed and re-added, `Enable(bool)` follows global + per-account state.
  Extensions we never installed (Edge built-ins) are never touched. Removed extensions are not added back to any profile
  (`ext_resync` skips `removed`, `extcmd.rs`). Removal keeps a tombstone until every profile that had
  it has dropped it. A tab that started loading before its extension attached is reloaded once.
- **Files:** `<data root>\extensions\<id>\<version>\` (store/file) or the user's own folder (unpacked, never deleted).
  Old versions are pruned when no profile still uses them.
- **Ids:** CRX installs write the signing key into `manifest.json` as `"key"`, so WebView2 uses the Web Store id. Unpacked
  folders without a key get Chromium's path-derived id (SHA-256 of the UTF-16LE absolute path).
- **Worker wrapper** (`ext/worker.rs`, called from `ext/mod.rs` `prepare` after the signature check): an installed package
  (store, CRX or zip) with an MV3 background service worker gets two files, `flux-worker.js` and `flux-compat.js`, next
  to the worker. The wrapper imports the original worker and does two things: `tabs.query` and `windows.*` answer as in a
  one-window browser (`popup` windows report as `normal`), and a toolbar click on an extension with no popup reaches
  `action.onClicked`. `tabs.create`, `tabs.duplicate` and `windows.create`
  (own pages) return the tab Flux opened, and the extension can open its own pages (next point). The wrapper has no channel to Rust and does not replace an existing file. Unpacked extensions are left
  as they are. At the start Flux compares the wrapper of each installed extension with its own and renews an old one
  (`settle`, `refresh`); the extension is then added over itself and keeps its data.
  It knows its own file by the mark or the key in it, not by its name: Chromium registers a worker once per version, so a file with another name keeps
  that name until the next version of the extension.
- **Extension pages as tabs.** A website must not be able to open `chrome-extension://` pages, but WebView2 names the
  website in front as the opener when a *worker* calls `tabs.create`. So:
  - a page of an extension may open pages of the same extension (`platform.rs` `hook_ext_pages`, `same_extension`);
  - a worker's request carries `#flux=<key>`, a random key made at each install (`Ext.page_key`). Rust compares it
    (`worker.rs` `own_page`), removes it, and opens the clean address. It is never logged or sent to the UI;
  - no key is written when `web_accessible_resources` lets a website read the wrapper (for example `*` or `*.js`): then
    worker-opened pages stay blocked for that extension;
  - at most 3 pages in 5 seconds per tab, and none in an account where the extension is off.
- **Windows** (`app/extwin.rs`, OD-036). `windows.create` with type `popup` or `panel` opens a window without an address bar, only for pages
  of the extension itself. WebView2 drops the size that was asked for, so the wrapper and `WINDOWS_JS` write it at the end of the address:
  `#flux-window=width,height,left,top`, and a fifth number for `windows.update` (1 = to the front, 0 = not) or for a new window that leaves
  the keyboard alone (2, `focused: false`). Rust takes it off again (`split_ask`). Size 240x160 to 1600x1000, on a screen, 5 at a time.
- **Updates** go over the installed version (`sync_profile`), because removing an extension deletes `storage.local` and IndexedDB. Only when
  the new package has no signature and the old one had one is the old one removed first (`keeps_data`).
  Not tested: whether another extension with the `tabs` permission can see the address before Rust removes the key.

## Install sources

On a store page, use **Add to Flux**: the button in the page itself, or the one in the address bar (OD-025). The
in-page button takes the place of "Add to Chrome" (`STORE_BUTTON_JS` in `ext/mod.rs`, run by `app/pagecmd.rs` in an
isolated world; see [SECURITY.md](SECURITY.md)). It reads "Adding…" or "Added to Flux" as fits. A theme page says
"Themes do not work in Flux". The store's own button has no installer behind it in WebView2, so `STORE_JS`
(`ext/mod.rs`, store pages only) still ends that call at once and points to Flux's button.
Package downloads show in the downloads button with progress and can be cancelled.

1. Chrome Web Store link or 32-letter id. Downloads
   `https://clients2.google.com/service/update2/crx?response=redirect&prodversion=<runtime major>.0.0.0&acceptformat=crx2,crx3&x=id%3D<id>%26uc`.
   **This endpoint is unofficial** (Chromium's own update protocol). Google can change or block it. Downloads come from the
   app itself, through the global proxy (`fetch.rs`), HTTPS only. With a SOCKS global proxy the download stops with an
   error; it never goes direct.
2. Local `.crx` or `.zip` (file dialog).
3. Developer Mode only: unpacked folder.

Every install ends in a review dialog (`State.ext_prompt`: permissions, host access, compat level and reasons). Nothing is
installed without a click. A silent update needs all of: both versions from the store, a newer version, and no new permission
or host (`silent_update`, `extcmd.rs`). Otherwise the same dialog appears.

## Verification and limits

- CRX3 only. The header is parsed by a tiny protobuf reader. An RSA PKCS#1 v1.5 / SHA-256 proof is accepted only if
  `sha256(public_key)[..16] == crx_id` and the signature over `"CRX3 SignedData\0" || len || signed_header_data || zip`
  verifies. The id must also equal the requested Web Store id. CRX2 (SHA-1) and ECDSA-only CRX3 are refused. The Web Store
  publisher proof is not checked (it needs Google's key).
- Unzip: `enclosed_name` (no `..`, no absolute path), names with `:` rejected, at most 25 000 files (`crx.rs` `MAX_FILES`) and 200 MB inflated,
  counted on actual bytes. No links are created.
- Manifest version strings are limited to digits and dots (they become folder names).
- Download cap 150 MB. Update checks use the `updatecheck` XML (no full download when nothing is new), at most daily per
  extension, and on "Check for updates".

## Compatibility levels

Computed from the manifest at install time and shown in the UI (badge + reasons). Source: `Manifest::compat`.

| Level | Triggers |
|---|---|
| Full | Nothing below. May still carry a note: toolbar counts not shown, notification clicks untested, DevTools panels need Developer Mode. |
| Partial | `activeTab` with no host access, toolbar button without a popup, `tabGroups` and `commands` without the worker wrapper, `oauth2`, `chrome_url_overrides`, `omnibox`, `nativeMessaging`, `bookmarks`, `sessions`, `downloads`, `tabCapture`. |
| Limited | `userScripts`, a side panel without the worker wrapper, nothing runnable. |

## What works and what does not (2026-12-25)

Measured on WebView2 159. To the
extension system every Flux view is one tab in its own window of type `popup`.

| Works | Note |
|---|---|
| Tab and window queries, messaging, scripting, content scripts, storage, service worker | Only live views of the same account are listed. MV3 installs get the worker wrapper (see How it works). The two tables below predate it; the notes say where it changes a row. |
| declarativeNetRequest, webRequest (blocking only in MV2), cookies | |
| Context-menu items, notifications | Notification clicks are untested. |
| `action.onClicked` for an extension without a popup (MV3 installs) | Worker wrapper. Picture-in-Picture click verified live 2026-12-25. |
| DevTools panels | Developer Mode. |
| `tabs.create`, `tabs.update`, `tabs.remove` from a worker (MV3 installs) | Verified live 2026-12-25 with a test extension: real tab id returned, update and remove act on Flux's tab. |
| Empty tabs and normal windows: `windows.create`, `tabs.create` with `chrome://newtab`, `about:blank` or nothing, `active: false` | From a worker or an extension page (MV3 installs). A window is a tab of Flux. Such an empty tab has a page of its own (`Views::real`); others are drawn by the interface and no extension sees them. Extensions read it as `chrome://newtab/`. |
| `debugger`: clicks, keys, pictures | Also in tabs behind the one in front, when the extension opened them: they are drawn out of sight until 30 minutes after their last page or last look (`App::ext_works`), and are not paused meanwhile. |
| Extension pages opened by a worker, a popup or an extension page (welcome, options) | MV3 installs; see How it works. Unpacked and older installs: from a popup or an extension page only. |
| MV2 | |

| Does not work | Why |
|---|---|
| Userscript managers | `chrome.userScripts` is absent and could not be switched on. |
| Toolbar badge, per-tab icon | Flux draws the toolbar and does not show them. |
| `activeTab` without host access | Nothing grants it. |
| Google-account sign-in (`identity.getAuthToken`) | Refused by the engine. |
| Tab groups; `windows.*` as normal windows | Every native window is a `popup`. For MV3 installs with the worker wrapper, `windows.*` reports `normal`; tab groups work only inside the extension that makes them and are not shown in the tab bar (OD-038). |
| Omnibox keywords, new-tab override | No Flux UI is wired to them. |
| `tabs.duplicate` from an extension page or popup (stray window) | Only the worker wrapper replaces it. |
| `chrome://settings` and addresses of programs (`claude://`) | Flux does not open them for an extension. `chrome://extensions` and `chrome://extensions/shortcuts` open Settings, Extensions. |
| Bookmarks and history APIs | They work on the WebView2 profile's data, not Flux's. |

Unverified: native-messaging round trip, anything behind a sign-in.

Popups ask for "the active tab" and would find themselves, so `POPUP_JS` (`ext/mod.rs`, popups only, no native
bridge) answers with the page the user was on, and turns `openOptionsPage` into a tab. The measurements above predate
this shim; it has not been re-measured.

## Side panels, groups and shortcuts (OD-038)

`ext/base.rs` runs first in the wrapped worker and in each page of an extension outside the tabs. WebView2 keeps the options of a side
panel (`setOptions`, `setPanelBehavior`) but opens none, so `sidePanel.open` asks Flux with the end of an address, `#flux-window=,,,,N`:
3 = beside the tab in front, 4 = beside all tabs of the account, 5 = close the one of that tab, 6 = close whichever is there. As for a
window (OD-036), a worker needs its key and a page must be one of the extension. `app/extpanel.rs` opens the page in a native view without
IPC; `ExtPanel.svelte` keeps the room for it. The page holds a Web Lock named after its view, so that `runtime.getContexts` can call it
`SIDE_PANEL` and `tabs.query` leaves it out. It also opens a port `flux-panel` before its first message, so that the others get a sender
without a tab, as in Chrome.

Shortcuts: `ext/keys.rs` holds the keys of the extensions that run in the tab in front. A key goes to the worker the way a press of the
toolbar button does. The user can choose another key or none in Settings, Extensions (`ext_set_key`); keys of Flux and of other extensions are refused.
The engine knows of no keys, so Flux writes them to `flux-keys.json` beside the files of the extension, and `commands.getAll` is answered from there
(`base::KEYS_JS`; not for unpacked folders, which Flux does not change).

## Isolated sessions: extensions on demand (OD-047, 0.3.0)

Each isolated session runs its own copies of the extensions, so they cost memory there. `ext/need.rs` decides when each one starts
in an isolated session: `Everywhere` (blockers, themes), `Logins` (password managers, by their store id), `Sites` (one site), or
`Click` (its button). The setting is `Needed` (default), `Always` or `Click`. In the main session nothing changes. Measured with the
real Bitwarden: 895 MB in six isolated sessions with it, 358 MB while it waits ([PERFORMANCE](PERFORMANCE.md#030-work-2026-12-31-live-runs-private-bytes-of-the-process-tree)).

- An update keeps the choice "In isolated tabs" and the place where the extension was started (`ext/need.rs`, test `an_update_keeps_the_choices`).
- A page that the extension loaded again after an update: only when nothing was typed or changed in it (all kinds of fields,
  frames and editors), and never when it is the answer to a sent form. Otherwise a message says to reload the page
  (`app/extcmd.rs` `reload_targets`, test `only_fresh_web_tabs_reload`).
- A tab with its own DNS server follows the choices of the session it came from.
- Agents may not use `ext_set_isolated` (refused, `automation.rs`). Only the user chooses where extensions run.

## Certain websites only (OD-048)

`Ext.sites` (command `ext_set_sites`, `ext/sites.rs`) names the only websites an extension works on; empty = all. A website stands for its
subdomains too.

- **When it runs.** In an account (main, isolated session, profile) it starts when a page of one of these websites is open there, and rests
  two minutes (`LINGER`) after the last one went away. A tab that is unloaded counts as closed. The first page loads once more, because it
  came up without the extension, but not when something was typed, after a sent form, or when its address works only once (a sign-in
  code). Its own pages, windows, popup and side panels keep it running too. Its stored data stays: it is switched off, not removed.
- **Which pages it reaches.** Flux narrows the host permissions, content scripts, `externally_connectable` and
  `web_accessible_resources` in its own copy of `manifest.json`. The original is kept beside the folder of the package as
  `<version>.whole.json`, never in it: a package could bring a file of that name. If narrowing fails, or the engine does not take the narrowed copy, the extension is switched off and a message says so.
  "Every website" puts the original back. A folder loaded unpacked is never written to: that extension is only started and stopped, and
  reaches every page while it runs.
- **Not narrowed.** Rules of a blocker (`declarativeNetRequest`) count for every page of the account while it runs. Permissions that name no
  website stay as well: with `tabs` it can read the addresses and titles of the other open tabs of the account while it runs.
- **Only when needed.** The choice "In profiles and isolated tabs" (`Ext.isolated`, `ext/need.rs`) counts for profiles too (`Browser::apart`). In a profile
  "needed" ends when the profile closes: after the next start of Flux, or after the lock has closed its pages, it waits again (`App::ext_rest`).
- **Profiles.** `off_sessions` wins: switched off in a profile, it does not start there whatever is open. New profiles get every
  extension until it is unticked.
- In isolated sessions "When it is needed" means: when one of its websites is open. "When I click it" still waits for the click.
- Agents cannot change the websites. On a private tab or in the secret profile the menu does not offer the website in front, because the
  choice is stored outside of them.

## Reload

`ext_reload` (`App::ext_reload`, `app/extcmd.rs`) turns an extension off and on again in every account where it runs, in two rounds of the usual sync. What it
saved stays; what it keeps in memory (`storage.session`) goes, so a password manager is locked afterwards. Its popup, windows and side panels close. Open pages get
its scripts again when they are reloaded. In the menu of its icon and in Settings, Extensions.

## Copy from Main (OD-049)

`ext_copy_data` (`app/extcopy.rs`) puts what an extension saved in Main into its copy in one other session. Needs the setting `ext_share`.

- A hidden page of the extension (`manifest.json#flux-copy`) in Main's profile reads `storage.local` and `storage.sync`. A second one in the
  target writes them, removes what is not among them, and starts the extension again. The new values go in first, so a stop halfway loses
  nothing.
- Not copied: `storage.session`, IndexedDB, cookies, files. An extension that keeps its sign-in there has to be signed in by hand.
- It is one copy at one time, not a link: later changes stay where they are made. A service that renews its sign-in key at each use may sign
  one of the two out.
- It stops when the target is locked or deleted, its connection changes, its data is cleared, or the switch goes off. 20 s for each step, 32 MB.
- **Revoke** (`ext_revoke_data`): `Ext.copied` names the sessions that got data of Main. Revoking empties `storage.local` and `storage.sync` there and
  starts the extension again. Main is not touched, and the service is not told: to end the sign-in everywhere, do it at the service.
- Where the extension does not run, it is started only for the writing and then switched off again. That is kept in memory, so a stop halfway
  changes none of the user's choices. A copy into an isolated session leaves it on there; where it is switched off nothing is copied.
- `copied` also names the folder of the connection: each proxy or DNS server has its own. The row in Settings is about the one in use: with another one set it offers
  "Copy from Main" again, and "Revoke" returns with the old one. The record goes when that folder is deleted.
  Copies made before `copied` existed (0.3.2, 0.3.3) show "Revoke" only after copying again.
- Tests: `data_of_main_goes_where_the_user_sends_it` and `in_a_profile_it_starts_only_when_needed` in `e2e_ext`.

## UI

- Toolbar: puzzle button (panel of all extensions + Manage) and one icon per pinned extension, right of the Shields button.
  Each panel row can pin or unpin, and remove. Its right-click menu turns the extension on or off. An extension that is off (globally or for the tab's
  account) has no toolbar icon. Right-click an icon for Options / Unpin.
- Click an extension with a popup: `chrome-extension://<id>/<popup>` loads out of sight in a spare view and is then shown
  at its measured size (800x600 max), in the **same environment and profile as the active tab**, so it talks to that
  account's own extension instance. It closes on a click elsewhere in Flux, Esc, resize or switching to another account's tab. A file window or another program
  in front leaves it open. Extensions
  without a popup open their options page. Options pages open as a normal tab of the active account (`allowed_nav` accepts
  `chrome-extension://<32 a-p>/...` only).
- Settings -> Extensions: add by link/id, install from file, (dev) load unpacked, check for updates; per extension: on/off,
  show in toolbar, per-account switches, compat details, options, remove.

## Security

- Extension pages and popups are untrusted web content: no IPC handler, no Flux bridge, popup navigation pinned to its
  own `chrome-extension://<id>/` origin (everything else goes to a tab of the account or is dropped).
- Extension data is per profile, so accounts stay isolated; the popup is created inside the active tab's profile.
- Never auto-installs; the review dialog is shown for every new install.
- `ext_confirm` uses the field `key`, not `token`: the automation API reserves `token` for its own auth.
- `ext_load_unpacked` is in the protocol but refused unless Developer Mode is on. The gate is `Settings::effective()` in
  `ipc.rs`; a refused command is logged by name only.

## Live check (2026-12-25)

Run in the real app (one build; Developer Mode items need the switch on) as noted in [CHANGELOG.md](../CHANGELOG.md).

- Web Store installs of Dark Reader and uBlock Origin Lite, with progress.
- Dark Reader popup names the site it is used on.
- Toolbar click on Picture-in-Picture is delivered to the extension.

Not verified live: native messaging; a click on a Windows notification from an extension.

## Tests

- Unit: `ext::crx` (real CRX3 built and signed in the test with a generated RSA key: valid, tampered, wrong id, CRX2,
  garbage; zip-slip and NTFS-stream names), `ext::manifest` (compat levels, sanitising), `ext` (store link parsing, version
  order, path ids, package prepare pins the id), `ipc` (parse/reject), `webviews::allowed_nav`.
- E2E (dev, `apps/desktop/tests/e2e_ext.rs`): `unpacked_extension_lifecycle` installs `tests/fixtures/ext/test-ext`
  (content script marker + MV3 service worker + action popup + options page), checks two accounts, per-account off, global off,
  popup at `chrome-extension://<id>/popup.html`, options tab, remove.
  `store_ubo_lite_and_dark_reader` (needs internet) installs uBlock Origin Lite and Dark Reader from the Web Store.
  Run: `cargo test -p flux --test e2e_ext -- --ignored --nocapture --test-threads=1`
