# OD-037: Split view and cut-outs of tabs (plan for 0.3)

**Status:** PROPOSED. Work on it started on the owner's word in chat, 2026-12-31, quoted: "star working on the ppanned stuff for 0.3.0".
Only the owner sets APPROVED.

**Work status (2026-12-31):** built in the main tree without APPROVED: split state and places (`split.rs`), interface
(`Splits.svelte`, `SplitDrop.svelte`, `SplitPicker.svelte`, `split.svelte.ts`), IPC in `docs/IPC.md`, agents refused
(`automation.rs:577-579`). Tracked in [REGISTRY](../tasks/REGISTRY.md) SPLIT-1 and SPLIT-2 and SPLIT-4 (IN_PROGRESS). Not built: cut-outs
(SPLIT-5), switcher pictures, measurements. Deviation from the plan text below: Rust sends the tree, not rectangles; the
interface draws the same tree with the same sizes (`split.rs`). "Open link in split view" is TEST_VERIFIED only (native menu not
driven). Reason for the work start: owner's chat 2026-12-31 "star working on the ppanned stuff for 0.3.0". That is not an approval of this record.

The questions at the end were not answered one by one, so the recommended answers are used until the owner says otherwise: the cut is a
live part of the page, at most six tiles, the bar of a tile is always visible. The plan was asked for on 2026-12-30. Answers question Q11 of `project-discovery.md`.

Owner chat, 2026-12-30, quoted: "Also there should be tab switching option for the later where we can crop a specific part of the tab and
we use multiple split views of multiple tabs at once flexibily and customizably.. plan this for 0.3 FIRST UNDERSTNAD and thne plan
accurately properly.."

## What is asked for, as understood

1. **Split view.** Several tabs are visible at the same time in one window. The user decides how many, where each one is and how large.
2. **Cut-out.** A place in the split can show only a chosen part of a page, for example the chart, the chat or the player. It stays the
   live page: it can be clicked, scrolled and typed in.
3. **Switching.** Such an arrangement behaves like one tab: one click or Ctrl+Tab goes to it and away from it. There can be several.

## Terms

- **Split:** an arrangement of tabs. **Tile:** one place in it. **Cut:** the part of the page that a tile shows. **Focused tile:** the one
  the address bar, Back, Find, zoom and the shortcuts act on.

## How it works for the user

| Action | How |
|---|---|
| Make a split | Drag a tab onto the page: areas light up at the left, right, top and bottom, after a short hold, so that it does not happen by accident (a complaint about Chrome). Or choose tabs with Ctrl+click, right-click, "Show side by side". Or right-click a link, "Open link in split" |
| Arrange | Drag the edge between two tiles; double-click makes them equal. Drag a tile by its bar to another side. Ready layouts: two columns, two rows, three columns, one large and two small, four |
| Cut out | The scissors in the bar of a tile. The page stands still, the user draws a rectangle, the tile shows only that. The same button brings the whole page back |
| Leave | Close in the bar takes the tab out of the split; the tab stays open. "Separate" ends the split |
| Switch | In the tab bar the tabs of a split are joined as one item. Ctrl+Tab shows it as one picture |
| Keyboard | One key adds the next tab to the split, others move between tiles. Alt+Shift+N is what Chrome uses; the final keys are checked against `shortcuts.ts` in SPLIT-4 |

## What the research and the code say

Sources: [research/split-view-2026-12.md](../research/split-view-2026-12.md) and a reading of the code on 2026-12-30.

- Chrome, Edge, Firefox and Brave show two pages, Opera and Zen up to four, Vivaldi more. None was found that shows a live part of a page.
- Each tab already is a child window of its own, so several can be visible. No other engine feature is needed.
- One place decides which page is visible: `Views::sync` and `relayout` (`webviews.rs`). About 40 places in the program and 16 in the interface read the active tab.
- A visible page cannot be frozen, so each tile costs the memory and processor time of a page in front.
- Keys reach only the page that has the keyboard, so each tile needs the hooks that a page has today, and must report when it gets it.
- `chrome.tabs.query({active:true})` already names every WebView2 page as active (WebView2Feedback 4607). An extension may act on the
  wrong tile. The worker wrapper answers with the focused one.

**The cut was tried** (2026-12-30, throwaway build, not in the repository). Two tabs side by side, the second showed 300 x 240 of a page
that is 1000 x 700.
- It needs no new window: the window that Wry makes around each page already cuts off what lies outside it. The page is only moved and
  enlarged inside it, which took less than a millisecond.
- The tile was made smaller and larger: the page kept its 1000 x 700, so nothing in it moved, and the cut grew and shrank with the tile.
- Flux sets the zoom of a site again after each load, which undid the zoom of the cut. Zoom needs one owner (SPLIT-3).
- Not tried yet: a real mouse, wheel and keyboard in the cut, and where lists of a page open. The screen was not available. This is
  the first step of SPLIT-5, before any interface for it is built.

## Design

**State (Rust, `browser.rs`).** A split belongs to a workspace and holds a tree: a row or a column with parts and their shares, or a tile
with a tab and its cut. A tab is in at most one split, and a tile has exactly one tab.
`active_tab_id` keeps its name and now means the focused tile. So the places that mean "the page the user works in" stay right without a
change. Only those that mean "the pages that are visible" are changed: `sync`, `relayout`, the memory saver, permission questions, picture of
the page behind a menu, the pictures of the tab switcher, and the docked DevTools.

**Places.** One pure function makes rectangles from the tree and the free area. Rust sends them with the state; the interface draws
bars, edges and the ring around the focused tile in the gaps. Menus cut holes into each tile as today.

**Cut.** The window that holds a page is as large as the tile, and the page inside is as large as it was when it was cut, moved up and left.
Zoom and size change together, so the page is not laid out again when the tile gets larger. No script is put into the page.
A cut belongs to the address without its query. On another page the tile shows the whole page, and one click brings the cut back.

**Kept.** Under one new key in `app_state`, so older versions ignore it. Splits with a private tab or a tab of the secret profile
are never written.

**Commands.** `split_make`, `split_add`, `split_take_out`, `split_move`, `split_shares`, `split_end`, `tile_focus`, `tile_cut`. They go into
`docs/IPC.md` first. Agents may read splits; changing them counts as a change of the user's window.

## Rules

- Normal use and Developer Mode alike. Without a split nothing changes: no memory, no time.
- Each tile keeps its own session, profile and connection. Tabs of the secret profile are never in one split with others.
- A question for a permission or a sign-in is shown in the tile that asks, with its address. A cut never hides which site asks.
- A cut page can hide what a site wants to show, not the other way round: the bar of the tile always names the site.
- At most six tiles. The number is checked with measurements in SPLIT-2.

## Not in 0.3

The same tab in two tiles (the engine shows a page once) · a split over two windows · a cut that follows an element when the page changes
(needs a script in the page) · a cut as a small window above other programs (a good next step after 0.3).

## Tasks

| ID | Task | Needs | Done when |
|---|---|---|---|
| SPLIT-1 | State: tree, commands, checks, saving; contract in `docs/IPC.md` | Owner's answers | Unit tests: make, add, move, shares, take out, close a tab, workspace change, restart, old and new files, no private tab saved |
| SPLIT-2 | Several visible pages: places, one step for all when the window changes, holes, focus | SPLIT-1 | Two, four and six tiles seen in the running app. Time to resize, memory and idle processor time measured against single tabs and written to `docs/PERFORMANCE.md` |
| SPLIT-3 | Readers of the active tab: address, find, zoom, full screen of a page, permission questions, sign-in fill, downloads, extensions, DevTools, device mode, saver | SPLIT-2 | A list of each place with its decision. A test for each that means "visible" |
| SPLIT-4 | Interface: bars, edges, drop areas, joined tabs, ready layouts, menus, Ctrl+Tab, keys, reduced motion, screen reader names | SPLIT-2 | Seen in the running app at 100, 150 and 200 % and on a small window; `ui-reviewer` |
| SPLIT-5 | Cut: draw on a still picture, show, change, take back, keep | SPLIT-3, SPLIT-4 | Click, wheel, keyboard, lists, IME and file window in a cut page; other zoom, other scale of Windows, moving the window |
| SPLIT-6 | Security review and isolation tests; agents | SPLIT-3, SPLIT-5 | Two accounts side by side share no cookie; locking hides the secret profile; no question without its site |
| SPLIT-7 | Docs, website, 0.3.0 | all | Full test run |

SPLIT-1 to SPLIT-4 are useful alone. If the cut takes longer, 0.3 can come without it and the cut follows.

## Questions for the owner

1. Is this what you meant, above all: a cut is a live part of the page that you can still use, not a picture?
2. Up to six tiles: enough?
3. A thin bar on each tile with its site, the scissors and close: always visible (recommended, because the site stays readable), or only when
   you point at the tile?
