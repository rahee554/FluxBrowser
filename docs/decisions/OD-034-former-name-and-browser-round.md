# OD-034: Former name removed, and a round of browser features

**Status:** Requested by the owner in chat on 2026-12-30: the items under "Decided" only. The items under "Open" are not approved.
The owner asked for the results; how each is built was chosen by the implementer, reviewed by `security-reviewer` and `code-reviewer`, and not
separately approved. The dependency round below was requested the same day ("Update all the dependencies right here properly and make sure it is
using the latest stable release of rust and its improved features"). Release, same day: "When all dne releases 0.2.5".

Owner chat, 2026-12-30, quoted in part:
- "rename existing one as well we have sessions there. and force update remove Dotlane name from everywhere in there"
- "make the tab swapping very smooth animation when we move a tab and the other goes to its other place that should be clean smooth animated"
- "when agent was accessing i see the tabs flicikering why"
- "keep updating the changelog and site changelog and site with features as well"

**Later on 2026-12-30** the owner had the rest removed as well: "nobody we disnt share with anyone so i guess you should remove dotlane name and
buildand release it". Since 0.2.6 no code moves or opens data under the former name, so items 1 and 2 below describe 0.2.5 only. Old data is not
deleted. 0.2.5 still moves it.

## Decided

| # | Item | What it means | Where it lives |
|---|---|---|---|
| 1 | Former name removed | At the first start `%LOCALAPPDATA%\Dotlane` becomes `FluxBrowser` and `dotlane.db` becomes `flux.db`. Renamed in place, never copied. If something is in the way, all stays and the next start tries again. Installed extensions are re-pointed | `apps/desktop/src/oldname.rs`, `main.rs`, `ext/mod.rs` (`settle`), `crates/flux-mcp/src/lib.rs` |
| 2 | Extension helper files | New installs get `flux-worker.js` and `flux-compat.js`, with marks `#flux=` and `#flux-worker`. An extension installed before keeps its old names until its next update, because Chromium registers a worker once per version | `ext/worker.rs` |
| 3 | API client | One request of the user's own, sent from Flux, not the page. Optional tab cookies. Optional unchecked certificate, never together with cookies except on this computer and without a proxy. Keys never follow a redirect to another site. With a DNS server of the user and no proxy, only `localhost` and IP addresses work | `api.rs`, `app/toolcmd.rs`, `ui/src/lib/ApiPanel.svelte` |
| 4 | JSON view and table | A JSON page is a tree; its lists are a table. Runs in an isolated world | `ui/src/lib/jsonview.js`, `app/toolcmd.rs` (`json_page`) |
| 5 | Interceptor | Watch and Hold. Export of the picked requests to Downloads, secrets left out unless ticked, refused for private windows and the Secret profile. `net_intercept` is gated by the switch `interceptor`, no longer `request_rules` | `app/intercept.rs`, `app/netexport.rs`, `ipc.rs` |
| 6 | DevTools | Docked left, right or bottom, or in a window. Esc closes the DevTools that have the keyboard (`devtools_esc`, on by default) | `app/pagecmd.rs`, `devdock.rs` |
| 7 | Tab switcher | Ctrl+Tab held shows pictures of the tabs. Ctrl+Shift+U opens the profile menu. Ctrl+PageDown and Ctrl+PageUp go to the neighbours | `platform.rs`, `ui/src/lib/TabFlip.svelte`, `flip.ts` |
| 8 | Pinned developer tools | Developer tools can have a button of their own in the main bar, chosen in Settings. None by default. The setting is `interface.pinned` (the request said `pinned_tools`; the code name is `pinned`) | `model.rs` (`PINNABLE`) |
| 9 | Accent | The accent also colours the logo and the window, notification and shortcut icons. Default blue (the main tabs). Dark shades Grey, Dark and Black (`dark_shade`) | `brand.rs`, `ui/src/lib/theme.ts`, `model.rs` (`MAIN_COLOR`) |
| 10 | Extensions on any page | Extensions open on any page, including the new tab page. A welcome page appears only once per extension | `app/extcmd.rs` |
| 11 | User agents | Chrome and Edge follow the engine. Firefox comes from Mozilla's public list (`https://product-details.mozilla.org/1.0/firefox_versions.json`), at most once a week, only with automatic updates on and Developer Mode on. Nothing about the user is sent. Safari and Samsung come with Flux. Chosen ones are renewed, own saved ones never | `ua.rs`, `app.rs` |
| 12 | Tab drag | Neighbours slide and the dragged tab glides into place | `ui/src/lib/TabStrip.svelte` |
| 13 | Dependencies | Rust 1.101 and edition 2024; Wry 0.58.2, Tao 0.38.0, ureq 3.6.1, TypeScript 7.1.2 with svelte-check 4.8.2. TLS of Flux's own downloads moved from `ring` to `aws-lc-rs` (what `rustls` recommends: key exchange that holds against quantum computers). Held back: `windows` and `windows-core` at 0.62, because `webview2-com`, `wry` and `tao` use those types; `flate2` at 1.1.11, because 1.2.0 (2026-12-27) brings a new decompressor (`sirocco`) and Flux unpacks extension files with it | `Cargo.toml`, `ui/package.json`, `.github/dependabot.yml` |

The live checks of the main session (test profiles, 2026-12-30; none by the owner) are in [FEATURE_INVENTORY](../audit/FEATURE_INVENTORY.md) section 2.10 and in
[REGISTRY](../tasks/REGISTRY.md) "Round of 2026-12-30". Not live verified: Esc in DevTools, holding the real Ctrl key and the
icon change in the taskbar.

Earlier records this changes:
- [OD-024](OD-024-flux-browser-public-release.md) point 3 (an old profile stays in its folder). Replaced by item 1. OD-024 keeps its text.
- [OD-025](OD-025-browser-control-round.md) point 6 names the "Request rules" switch for the interceptor. Replaced by item 5 (`interceptor`). Its text stays.

## Open

Not decided. Each needs the owner.

1. Should agents' net list and net get need only `network_console_panels`? Today `net_get` needs `network_console_panels` or
   `interceptor` (`apps/desktop/src/ipc.rs`, lines 689-691).
2. Local stand-ins for blocked trackers. See the research note [decentraleyes](../research/decentraleyes.md).
3. Encryption of the site files (storage, cache and history) of ordinary profiles: ENC-3 in [REGISTRY](../tasks/REGISTRY.md), BLOCKED,
   owner to choose (see [OD-030](OD-030-encryption-at-rest.md)).
