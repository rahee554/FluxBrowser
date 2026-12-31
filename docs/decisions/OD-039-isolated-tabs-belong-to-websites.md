# OD-039: Every new tab is a normal one; an isolated tab belongs to a website

**Status:** Requested by the owner in chat on 2026-12-31. How it is built was chosen by the implementer. Replaces items 2 and 3 of
[OD-035](OD-035-isolated-tabs-in-normal-use.md) where they speak of Developer Mode ("A new tab opens in").

Owner chat, 2026-12-31, quoted:
- "Sessions are different and canbe managable properly. and Isolated tab can be a different thing.. but cant be confused with session.."
- "isolated session means 1 isolated session of a website.. keep track of them as an isolated sessions of websites.. not other then that.."
- "And the sessions you added it should be changed some how..  because the we open new tab that opens a new session which is not a good practice"
- "every new tab will be in normal session if not pressed with  Ctrl"
- "why the normal new tab in session 4 ??? we want Site based sessions properly not always dont show sessions here.."
- "make sure to prioritize the favicon showing onscreen sometiems"

## Decided

| # | Item | What it means | Where it lives |
|---|---|---|---|
| 1 | New tab | Always in the main session, in Developer Mode too, whichever tab is in front. The setting "A new tab opens in" is gone; its stored value counts only for an agent that names no session | `resolve_session` (`browser.rs`), `newTab` (`store.svelte.ts`) |
| 2 | Isolated tab | Only when asked for: Ctrl+click on New tab, its menu, or "Open page in an isolated tab". Its session belongs to the first website it opens and is called after it; a second account is "github.com 2". A search on the way does not count. A name the user gave stays | `note_site` |
| 3 | Label | Only an isolated tab has a name in the toolbar. A normal tab has none | `TopBar.svelte` |
| 4 | List | The sidebar and the menu of New tab list isolated websites by name. A click goes to the open tab, or opens the website again, signed in as before | `Sidebar.svelte`, `openSession` |
| 5 | Nothing left behind | An isolated tab closed before it opened a website takes its session with it. All others stay until the user deletes them | `drop_unused` |
| 6 | From older versions | The main session is called "Main". A numbered one gets the website of its tabs. One without tabs keeps its number and is folded away in the sidebar: it may hold sign-ins, so Flux does not delete it | `name_old_sessions` |
| 7 | On disk | The website and the name made from it are encrypted, like addresses | `store.rs` (`sessions.site`) |
| 8 | Icons | Flux takes the picture from the engine, not its address, so it also shows on `http://` and where a website refuses a second request. It is there while the page loads when another tab or a bookmark knows the website. Icons of private and secret tabs are never used elsewhere | `platform.rs` (`icon_text`), `known_icon` |

Separate people or jobs with many websites each are what profiles are for ([OD-028](OD-028-profiles.md)).
