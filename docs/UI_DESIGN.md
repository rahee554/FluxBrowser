# Flux chrome UI design (ui/)

Svelte 5 (runes) + TS + Vite, plain CSS, inline SVG icons (`lib/Icon.svelte`). Build: `cd ui && npm run build` -> `ui/dist` (base `./`).
Dev in a normal browser: `npm run dev` -> `lib/mock.ts` stands in for Rust when `window.ipc` is undefined.

## Tokens (`src/app.css`, on `:root`)
Light/dark pairs use `light-dark()`; `color-scheme: light dark` follows the OS, `data-theme="light|dark"` (from `settings.theme`) forces one.
Surfaces `--bg --surface --surface-2 --surface-3 --raised`; lines `--border --border-strong`; text `--text --text-muted --text-faint`;
`--accent --accent-soft --danger --warn --dot-neutral --shadow`. Radii `--radius-sm 6px`, `--radius 8px`. Motion `--dur 140ms`, `--ease`
(all animation/transition collapse under `prefers-reduced-motion`). Sizes `--bar-h 36px --strip-h 30px --sidebar-w 260px`.
Settings-driven: `--dot-size` (settings.dot_size), `--group-line` (settings.group_line_px, default 2px). Font: Segoe UI Variable / Inter stack, 13px.
Group colour palette (8): `#5b8def #8b6cf0 #e0699a #e5654f #e8a23a #5bb26a #2fa8a0 #8a93a3` (`PALETTE` in store).

## Signature dot (`Dot.svelte`)
Colour = group colour, else session colour, else `--dot-neutral`.
- background: small filled dot (75% opacity)
- active: filled + 1.5px ring offset 3px
- loading: spinning ring (partial arc)
- suspended: hollow ring; unloaded: dotted hollow ring
- crashed/error: red warning triangle

## Vertical order (top to bottom)
Tab strip (very top edge, `--bg` surface) -> toolbar (nav + address + session chip, `--surface`, 36px) -> bulk bar (only when >1 selected) -> page area.
Tabs are floating pills on the strip; the active one is a lighter pill. See Tab strip below.

## Tab strip
Source: `ui/src/lib/TabStrip.svelte`, `ui/src/lib/DevButton.svelte`.

- **Tabs.** Floating rounded pills (radius 8px, `--radius`) on `--bg`. Hover: a light tint of `--surface`.
  The active tab is `--surface` (light) or `--surface-3` (dark) with a soft shadow. Selected tabs (ctrl or shift) get an
  `--accent-soft` fill and a 1.5px accent ring.
- **Widths.** Normal 240px (shrinks evenly to 56px). Compact 160px. Dots and pinned tabs 38px, icon only.
- **Groups.** A group is a solid name chip in the group colour (name; the count when collapsed; click toggles collapse)
  plus one `--group-line` line in the group colour under its label and its tabs. No tinted backgrounds. Collapsed groups
  hide their tabs except the active one.
- **Marks on the icon** (the favicon's corner):
  - Account colour: a small dot at the bottom right. Only for accounts other than the main one, and only with Separate
    accounts on (Developer Mode).
  - Network conditions active: a `--warn` dot at the top right. Device emulation active: an `--accent` dot. When both are on,
    the network dot shows. Both need Developer Mode.
  - The gap around a dot is cut out of the icon with a mask. Never paint a ring in the colour of the bar: on glass the bar is
    see-through, and the ring shows as an outline.
- **Agent in a tab** (`TabStrip.svelte`, `.held`): the `agent` icon on a plate of `--accent-soft` that breathes three times and then rests, before the title (in place of the icon on small tabs). Muted and still after the user took the tab over. The name of the agent is in the tooltip (`agentSays`).
- **No movement without end** in the bars, except while something loads: one small pulse keeps the graphics card drawing 60 pictures a second (measured: 140 to 200 ms of work per second).
- **Dev button.** Only in Developer Mode, in the tab strip. It opens a panel with:
  - quick tools: DevTools, Device, Dock and Sidebar. A tool shows only when its switch is on (Sidebar always). Developer tools can have a button of their own in the main bar, chosen in Settings (`interface.pinned`; none by default);
  - one switch per Developer Mode feature (`FEATURES` in `ui/src/lib/edition.ts`);
  - a switch that turns Developer Mode off;
  - a link to Settings > Developer.

  The button reads "Dev". While an agent is working it reads "Agent" with a pulsing dot. With AI Agent Control on and no
  agent working, it shows a steady dot.
Selection: ctrl toggles, shift ranges; >1 selected shows the bulk bar (close w/ undo toast, reload, group, suspend, wake, pin, duplicate, navigate all w/ confirm).
DnD: HTML5; drop on a tab = `move_tab {index, group_id: target.group_id}`, drop on group label = end of group, drop on empty strip = end (group unchanged).
`index` = final position within `state.tabs` (global array) after removing the dragged tab and inserting it before/after the target.
Keyboard: arrows/Home/End move focus, Enter/Space activate, Delete closes. Tabs are `role=tab` with `aria-label` "title, session X, state".

## Layout and overlay protocol (IPC.md)
Chrome covers the whole window and is fully opaque: `html/body` and the page-area element paint `--bg`. Native page webviews are separate child HWNDs stacked
above the chrome view, so no transparency is needed (it would only expose the desktop). The page-area element is blank unless the active tab has no live
webview: suspended/unloaded shows a centred "Tab suspended — click to wake" (`wake_tabs`), crashed/error "Tab crashed — reload" (`reload_tabs`).
`index.html` carries a CSP meta: `default-src 'self'; img-src 'self' data: https:; style-src 'self' 'unsafe-inline'; script-src 'self'; connect-src 'self'`.
- `layout`: `<main class="page">` measured via ResizeObserver + window resize + sidebar/focus/bulk-bar changes; sends logical-px insets
  `{top,left,right,bottom}` only when the values change. Sent right after mount, then `ready` precedes it.
- `overlay`: ref-counted (`acquireOverlay/releaseOverlay`, `useOverlay(() => open)`); `open:true` on first holder, `false` when the last releases.
  Holders: menus/submenus, dialogs, quick switcher, find bar, address-bar suggestions, tab tooltip, toasts.
- Sidebar and bulk bar are chrome layout (they shrink the page area), not overlays.
- Focus mode: bars and sidebar hidden, a 6px strip remains (click or Esc exits; shortcut `focus_mode` toggles).

## Shortcuts handled
From Rust `{type:"shortcut"}`: `focus_address`, `search_tabs`, `find`, `toggle_sidebar`, `focus_mode`. When the chrome has focus:
Ctrl+L, Ctrl+Shift+A, Ctrl+F, Ctrl+B, Ctrl+T, Ctrl+Shift+T, Ctrl+W, Esc.

## Files
`App.svelte` (shell, layout, IPC receive), `lib/`: `ipc.svelte.ts`, `store.svelte.ts`, `ui.svelte.ts`, `actions.ts`, `mock.ts`, `types.ts`, `TopBar`, `AddressBar`,
`TabStrip`, `BulkBar`, `Sidebar`, `Menu`/`MenuList`, `Dialog`, `QuickSwitcher`, `FindBar`, `Toasts`, `Dot`, `Icon`.

## Fix round 1 notes
Tokens: light `--bg #e9e9ed / --surface #fff`, dark `#121316 / #1f2025`; `--text-faint` AA (#6e707a / #8a8c95); `accent-color` set; thin themed scrollbars.
Tabs: min width 112 (normal) / 88 (compact); close button absolute, only on hover/focus/active; edge-fade mask on overflow, "+" stays right, focus/active scrolls into view.
Active tab: `inset 0 2px 0 accent`. Selected: soft fill + inset 1px accent ring; group line z-index above. Focus ring is an outline on `.in`.
Dots: min 8px, no halo; suspended = hollow ring, unloaded = dotted ring, background = 70% solid. Group label in dots mode = 6px group-coloured dot.
Tooltip: replaced by the hover card (Round 6).
Bulk bar: surface-2, 3px accent left border, slides in; selection clears after group/move/pin/reload/suspend/wake/duplicate/close.
Sidebar: sessions list max 30vh; Settings is sticky at the bottom (max 45vh); empty groups dimmed; temp sessions get a dashed TEMP badge.
Menus reserve a 16px icon slot. Quick switcher rows: hostname + group dot/name. Dialog: focus trap, `.app` inert while open, focus restored, first palette colour preselected, selected swatch ring uses `--text`.

## Frameless layout (round 2)
Top row = tab strip: sidebar toggle (far left), tabs + "+", empty drag area (mousedown button 0 -> `window drag`; double-click -> `window toggle_maximize`), then
46px-wide minimize / maximize-restore (icon from `state.window?.maximized`, may be undefined) / close (red hover) buttons. Nav row: back/forward/reload, left-aligned
address bar (max 780px), spacer, session chip, devtools (dev), menu. Settings is a centred modal (`Settings.svelte`, sections Appearance/Tabs/Sessions/Performance/Privacy/Developer),
opened from menu -> Settings or Ctrl+, (shortcut action `settings`); overlay ref-counted, `.app` inert while open. Sidebar: see Round 6.

## Round 2
- Tab width is layout-only (flex 0 1 180px); the close button is absolute and the title fades under it via mask on hover/focus/active (no padding/width change).
- Tab strip: 16px logo mark left of sidebar toggle; empty drag area (>=40px) before window controls; tabs scroll.
- confirm_external renders a dialog (Open -> open_external {id,url}). Settings > Developer has an AI Agent Control switch; About section with tagline. No-tabs start screen with logo, buttons, shortcut hints.

## Developer dock (Phase 10)
Toggle: nav-row `<>` button (left-click; right-click menu has "Open native DevTools"), Ctrl+Shift+E, Rust shortcut `toggle_dock`. `DevDock.svelte` is chrome layout (not an overlay): bottom (default) or right,
resized by the grip (pointer drag or arrow keys, `role=separator`), size/pos/open persisted in localStorage (`dl.dock.*`). The page area shrinks, so the existing ResizeObserver sends `layout` insets on every resize.
Tabs: Interceptor, Request rules (inline editor, up/down reorder), Conditions (preset segmented, disable cache, UA presets; warn dot on tab strip + dock tab via `Tab.net_conditions_active`), Cookies (masked until reveal, add/edit/delete).
The dock has no Network or Console panel. Those were removed (OD-017: use what WebView2 provides). The dock button "Open DevTools" runs the `devtools` shortcut, which opens WebView2's own DevTools (Elements, Network, Console). F12 opens it too (`platform.rs`).
Developer Mode only: the dock and its code load only when Developer Mode is on (`Settings::effective()`).
Contract gaps: no rule-reorder command (UI re-appends via delete+upsert), conditions are write-only.

Session settings (`SessionDialog.svelte`, opened from the sidebar Sessions row gear button or right-click): name, colour, User-Agent (presets + custom), proxy
(validated client-side like Rust, `netopts.ts`), saved with `update_session` (null clears). Sidebar rows show `UA` / globe+host badges; the session chip tooltip lists them.
Settings -> Privacy has the global proxy ("Applies after restart") via `set_settings {proxy}`.

## Dock panels and question for agents (OD-033)

Commands and messages: [IPC.md](IPC.md#tools-for-agents-and-people-od-033-agent-side-docsmcpmd). Panels sit in `DevDock.svelte`; a panel shows only when its switch is on.

| Part | Switch | Design rules |
|---|---|---|
| Agents (`AgentsPanel.svelte`) | `agent_control` | Rules summary line with "Change rules". Agent cards with Pause / Let it go on; a hidden tab has "Bring into view", others "Show". Log beside, or below under 640 px of panel width |
| Point and ask (`AskPanel.svelte`) | `page_tools` | One main button to start and stop pointing; Esc ends. The source line is titled "As the page says". "Copy as text" works without an agent |
| What happened (`MomentPanel.svelte`) | `page_tools` | Newest first, picture beside. The dock tab has a dot while the shown tab is recorded. Say that typing is never kept |
| Page check (`CheckPanel.svelte`) | `page_tools` | Also holds the speed report and before/after |
| Save points (`PointsPanel.svelte`) | `page_tools` | Say what a point holds and that it is gone when Flux closes |
| Question (`AgentAsk.svelte`) | `agent_control` | Popup at the top right over the page (`cutout`), `role=alertdialog`. Allow and "always" wait 500 ms so a stray click is not a yes; No works at once. No "always" button for scripts |

## Drag URL to tab, and shortcuts

- Drag the address bar's site (lock/globe) icon, or selected address text, to produce `text/uri-list` + `text/plain`. Drop on a tab: `navigate` + `activate_tab`. Drop on empty strip: new tab (default mode). Drop on "+": same session; on ring-plus: new isolated session. Internal tab reorders use the `application/x-flux-tab` MIME and are ignored by the URL handlers. Dropped text is accepted only if http(s)/about or plain search text (`lib/drop.ts`); Rust re-validates.
- Limitation: page content lives in native child webviews, so drags starting inside a page do not reach the chrome; only drags from the chrome itself or from other apps over the tab strip work.
- All shortcuts live in `lib/shortcuts.ts` (one table: key handler, cheat-sheet dialog `Ctrl+/`, menu/tooltip hints). F6 only cycles address -> tabs -> blur; it cannot focus the native page.

## Round 3: shields, session I/O, device mode

- **Shields**: shield button right of the address bar (badge = blocked on this page, hidden at 0 or when shields are down). Popover: per-site switch (`shield_site`), page/total counts, link to Settings > Privacy & Shields. Session dialog has a Follow global / Always on / Always off override (`shield_session`).
- **Settings**: "Privacy & Shields" (global switch, cosmetic, filter lists with rules/updated/error + Update now, privacy toggles; restart note on third-party cookies, WebRTC warning). "Network" holds proxy and the default User-Agent for all tabs.
- **Session I/O**: sidebar session row "..." menu (settings, export session, cookies.txt/JSON export, import cookies) and an import icon in the Sessions header. Export dialog: passphrase + confirm with strength hint, "Export unencrypted" with a red credential warning. Flow: dialog, then `pick_file`, then `session_export`; results arrive as toasts.
- **Device mode**: Ctrl+Shift+M or the phone button toggles a slim toolbar under the nav row (preset, custom WxH/DPR/mobile, rotate; X turns emulation off). Targets the active tab, or the tabs chosen via the tab menu / bulk bar "Emulate device...". Emulated tabs show a small accent dot.
- **User-Agent**: tab menu and bulk bar "Set User-Agent..." (scope tabs).
- **URL drop**: the outer ~22px of a tab shows the insertion marker; dropping there opens a new tab (new_tab, then move_tab once its id appears). The middle still navigates that tab.

## One build and start page (r4)
- One UI build: `npm run build` writes `ui/dist`. There is no `VITE_EDITION` and no `DEV` flag (OD-021). Developer Mode UI (dock, device bar, UA, per-account proxy, cookies IO, DevTools, dev shortcuts, Dev menu) is shown or hidden by the runtime switches from Rust state. Status of this change: IN_PROGRESS.
- General copy says "account" (`acct`/`Acct` helpers); dev keeps "session".
- Settings, Shortcuts and Account dialogs are lazy chunks. The mock backend is a lazy chunk too (`mock.impl.ts`).
- Start page: see Round 5 below (replaces the earlier layout).

## Round 5: start page, errors, downloads, notifications (2026-12-25)

This file describes the design, not the status of each item.

- **Start page** (`StartPage.svelte`): search box; bookmarks and most-visited tiles (on by default); recently closed (off by default; hidden in private tabs); clock (off by default; ticks once a minute, only while shown). Look: wallpapers, two-colour gradients and solid colours (`background.ts`), or your own picture with a darken slider (`Customise.svelte`).
- **Accent colour** (`Customise.svelte`, `theme.ts`): "profile" (the default: the colour of the profile in front), a set of presets, and a custom colour. The accent also colours the logo and the window, notification and shortcut icons (`brand.rs`, OD-034). Main tabs are blue by default. In another colour the mark is made as bright as the orange one where it would be too dark (blue, violet); `recolour` in `theme.ts` and `brand.rs` must stay the same.
- **Dark shade** (`Settings.dark_shade`, OD-034): grey, dark (default) or black. It sets how dark the dark theme is (`theme.ts` `DARK_TINT`).
- **Error pages** (`ErrorPage.svelte`, all texts in `errors.ts`): offline and connection errors, error statuses without a page of the site, and pages the ad blocker stopped ("Open anyway") are drawn by the browser with a retry. With reduced motion the animation is hidden.
- **Site permissions** (`SitePermissions.svelte`, Settings): lists the choices WebView2 saved and lets you change or forget them. See [IPC.md](IPC.md) `permissions`.
- **Downloads button** (`DownloadsButton.svelte`): progress in the top bar, and a list of the downloads of this run (kept in memory, see `downloads.rs`).
- **Pages of Flux** (`OWN` in `store.svelte.ts`, `own_page` in `browser.rs`): Settings, Downloads (Ctrl+J) and Sessions are tabs, one column of 680 px (`.own-page` in `app.css`).
  `DownloadRow.svelte` is the row of both the panel and the page. Sessions lists Main, profiles, isolated websites and private tabs with their tabs; a locked profile shows no tabs.
- **Dot on the main menu**: an update is ready, or `State.restart`. The first entry of the menu is then "Update now" or "Restart now". A new setting that is read only at the start
  belongs in `AtStart` (`model.rs`).
- **Device button**: also first in the header of docked DevTools; in the toolbar while the DevTools are in a window of their own, even when hidden there.
- **Glass notifications** (`Toasts.svelte`): in-app messages use a blurred background.
- **Tab animation** (`TabStrip.svelte`): tabs animate on open and close. Off with reduced motion (`prefers-reduced-motion`).
- **Alt+Enter** (`AddressBar.svelte`): opens the typed address in a new tab.
- **Website notifications**: shown as Windows toasts (`notify.rs`). A click opens or focuses the site's tab (`app.rs` `NotificationClicked`).
- Settings -> Performance: Memory saver (on/off, balanced/max) and Cache (smart clean, keep newer than, size cap, CacheStorage trim) with "Cache in use" / "Freed so far" from `metrics`.

## Round 6 (2026-12-25)

| Item | Rule | Source |
|---|---|---|
| Ctrl+G | Groups the chosen tabs at once ("Group N"); again on the same tabs ungroups. Ctrl+Shift+G asks for a name. | `actions.ts` `groupNow` |
| Hover card | Picture, title, site, unusual states, memory. Opens after 450 ms (40 ms from tab to tab). Can be switched off. | `TabStrip.svelte` |
| Tab drag | Neighbours slide; the tab glides into place; Esc cancels. Pinned tabs stay among pinned. | `TabStrip.svelte` |
| Tab switcher (Ctrl+Tab held) | Pictures of the tabs in strip order or last used first (`tab_switch`). The chosen one has an accent tint and a short accent bar on the tab strip, which scrolls to it; in a closed group the group label has a ring. Ctrl+Shift+Tab goes back. Picking a tab ends it | `TabFlip.svelte`, `TabStrip.svelte`, `flip.ts` |
| Logo | A globe whose bands make an F, with a cursor (from 26 px up); `word` adds "FLUX Browser". It builds itself when a tab is new. Brand sheet: `assets/brand/brand.html`. | `Logo.svelte` |
| Address bar | Zoom icon when zoomed; `view-source:` stays visible. | `AddressBar.svelte` |
| Sidebar | One list of tabs in their groups, sessions below. Row actions in the three-dot or right-click menu. New isolated sessions are "Session N", each with a colour. | `Sidebar.svelte`, `browser.rs` `add_numbered_session` |
| Window settings | Corners (square, soft, round), bar height (low, normal, high), tab size, widest tab, motion (full, less), hover card, hide buttons, reset. | `model.rs` `InterfaceSettings`, `Settings.svelte`, `app.css` `data-corners`, `data-density`, `data-motion` |
| Live wallpapers | Six, react to the pointer. Still when Flux is not in front or with reduced motion. | `live.ts`, `LiveWallpaper.svelte` |
| Permission question | Until I close this site / always / never. Private tabs have no "always". | `PermissionAsk.svelte` |
| Extensions panel | Pin at the right end of the row; remove shows left of it on hover or keyboard focus. On/off is in the right-click menu and in Settings. Off extensions have no toolbar icon. | `ExtBar.svelte` |
| DevTools | Docked right (default), bottom or left, or in a window (`devtools_side`); element picker. Esc closes them when they have the keyboard (`devtools_esc`, on by default). | `Devtools.svelte`, `devdock.rs` |
| Settings | DNS server (applies after restart); user agents (all tabs, saved, per site or path). | `Dns.svelte`, `UserAgents.svelte` |
| Interceptor | Dock tab, Developer Mode. Watch or Hold; list of requests; export of the picked ones (OD-034). | `InterceptPanel.svelte`, `RequestsPanel.svelte` |
| API client | Dock tab "API client", Developer Mode (`api_client`). One request of your own; the answer as text, a tree or a table (JSON view). | `ApiPanel.svelte`, `DevDock.svelte` |
| Offline page | Small game "Signal run"; space changes sides. | `OfflineGame.svelte` |

## Overlay freeze-frame, tab strip (r5)
- Overlay: on `overlay open` Rust captures the visible page (CapturePreview JPEG, served at `snapshot/<n>`), sends `page_snapshot {n}`; the UI paints it in `<main class="page">` and sends `overlay_commit`, and only then is the native view hidden (UI fallback 150ms). On close the view returns first, the image is dropped ~120ms later. The tab tooltip became the hover card (Round 6).
- Tabs: the Chrome-like shapes of this round were replaced by floating pills. See Tab strip above.
- Loading: `Ev::Load(started)` is now also sent from NavigationStarting (wry's Started is ContentLoading = first response bytes, so slow servers showed no spinner).

## Liquid glass (UI-4)
- **Every bar that lies on the window itself uses `--bar`**, never `--surface`. `--surface` is a thin film for things on a tinted ground;
  straight over the blurred desktop it turns grey and hides the icons. Check a change over a white, a grey and a dark backdrop.
- Menus and messages use `--pane` with the edge `--rim`: over a page they cannot cast a shadow, so the edge is all that sets them apart.
- `Settings.glass` (default on). `State.glass_on` says whether Windows draws the acrylic backdrop; the UI then sets `data-glass` on the root. The tokens are in `app.css` under `:root[data-glass]`.
- Over a page, the native window is cut without smoothing. `ipc.svelte.ts` therefore sends `behind`, shows the picture (`/behind/<n>`) under the popup, and makes the hole 2 px larger, so CSS smooths the edge. The picture is renewed every second while something is open, and dropped after that.
- A popup over a page (`.cut`) has no outer shadow: it would end at the hole as a dark rim.

## Profiles, messages and icon-only tabs (0.2, Unreleased)

Behaviour: [SESSION_MANAGEMENT](SESSION_MANAGEMENT.md#profiles-od-028). Status: [FEATURE_INVENTORY](audit/FEATURE_INVENTORY.md) section 2.9.

- **Glass messages** (`Toasts.svelte`): blurred background under `:root[data-glass]`. Place from `Settings.interface.toast_place`
  (six places, bottom right by default); time on screen from `toast_stay` (short, normal, long).
- **Avatars** (`Avatar.svelte`, also on the unlock window and the page of a locked tab): a disc in the profile colour with a picture from the list in that file, or the first letter
  of the name. Without a name it shows a user figure. A secret profile adds a padlock on the corner (`lock`).
- **Main colour:** `Settings.interface.main_color`, blue `#4f7fe0` by default (`model.rs` `MAIN_COLOR`; it was orange before 0.2.5, `edition.ts` has the same value). With `Settings.accent`
  set to "default", the accent follows the profile in front. The colour is a setting, not a token in `app.css`.
- **Locked tab:** the title reads "Locked tab" and the tab has no icon (`store.svelte.ts` `tabTitle`).
- **Icon-only tabs:** "Show icon only" in the tab menu. Widths follow the tab strip rules above.
- **Manage profiles:** a window over the page (`ProfilesDialog.svelte`, `ProfileDialog.svelte`), not a Settings page.
- **Main and profiles side by side (0.3.0):** with at least one profile, the toolbar shows Main and every profile
  (`ProfileButton.svelte`, `shownFaces()` in `profiles.svelte.ts`). The one in front has a ring; a click goes to another. A red dot
  means new messages. Each has a rule, `profile_icon`: always, only with new messages, never (right-click on the picture, or Settings, Profiles,
  "Pictures in the toolbar"). Without a choice: always, and with more than four pictures the normal profiles only with news.
  The profile in front keeps its picture whatever the rule says. While tabs are dragged, a hidden one that can take them appears.
  "Main and profiles" in Settings, Toolbar buttons hides them all; then only the profile in front shows.
- **Dot on a tab:** a tab with news has a dot. The profile menu says "New messages".
- **Moving tabs:** one or several selected tabs can be dragged onto the Main picture or back onto their profile. The menu
  while dragging shows the count ("Move 2 tabs to Main").

## Split view (0.3.0, plan OD-037 PROPOSED)

Rust sends the split as a tree (`split.rs`); the interface draws the same tree with the same sizes. Files: `Splits.svelte`,
`SplitDrop.svelte` (drop areas on the sides of a page), `SplitPicker.svelte` (twelve layouts), `split.svelte.ts`. The plan in OD-037
asks that each tile's bar names its site and that the focused tile is marked; that was not checked in this pass. Status and open items: [REGISTRY](tasks/REGISTRY.md) SPLIT-1 to SPLIT-4.
- 0.3.0 rules seen in use: pin, group and move act on the whole split (`split.rs` tests `a_split_is_pinned_and_grouped_as_one`,
  `a_split_moves_as_one`). A ready layout with fewer places lets the other tabs stand alone. Private tabs drop out of a saved split.
  A page beside takes the keyboard only after a click or touch in it (REGISTRY R33-15).
