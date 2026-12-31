# OD-047: Use memory only for what is needed

**Status:** Requested by the owner, chat 2026-12-31. The six ideas were offered in a table; the owner answered with the list and "add ithem all".
Quoted where it changes the idea:

- "Choose which extensions run in isolated tabs implemenmt this when a site reqyuested extention then at that tie we can enable it directly
  like btiwarden was accessed and it is available in main we can enable it"
- "Turn off the debugging port when you don't need it OFF by default"
- "Lock the secret profile automatically when unused.. whenit is locked i guess stop everything.. but a adapt the running scripts that brings
  messages and that can be active and block extra stuff and make it idle.."
- "EACH Feature should free up memory when turned OFF whatever feature it is."

## What was built

| # | What | How it behaves |
|---|---|---|
| 1 | Unload tabs not used for hours | Memory saver "Balanced" and "Maximum": after 1 hour (owner, chat 2026-12-31: "put this into settings.. default 1 hour"), can be changed or switched off (`unload_min`). Place and typed text come back, passwords do not. Pinned, playing, downloading and messaging tabs stay |
| 2 | Extensions in isolated tabs | "When it is needed" (default), "Always" or "When I click it", per extension (`ext/need.rs`). Needed means: a password manager starts on a page with a sign-in form, an extension for certain sites starts there, one that works on every page runs as before. A click on its button always starts it. It then stays on in that session |
| 3 | Share memory between tabs of one website | A switch, off by default: one busy tab can slow the others of that site down |
| 4 | Debugging port | Off by default. Switched on, it opens for one run of Flux and is closed at the next start, unless "Open it at every start" is on |
| 5 | Secret profile | Locks by itself after the chosen time. The lock closes all of its tabs. Two kinds go on, with their media paused, picture-in-picture closed, hidden and with the memory target set to low: tabs set to "Stay active", and, with "Notifications while it is locked", tabs that bring messages. After the PIN, messaging tabs load by themselves. Memory pressure leaves them alone. A crash behind the lock is not announced |
| 6 | Faster second visits | See OD-043 |
| 7 | Off means off | A feature that is switched off lets go of what it kept. Not done: the late `User-Agent` request handler stays registered. Details: [MEMORY](../MEMORY.md#off-means-off-030-od-047-item-7) |

## What it costs

- 1 and 2: a page loads again when it is needed.
- 5: while a tab runs behind the lock, the files of the profile are not encrypted on the disk. Flux says so when "Stay active" is chosen
  and beside the switch. Without such a tab they are encrypted as before. This answers the question of OD-045.

## Measured (debug build, small test pages, private memory of all processes of Flux)

| Case | Before | After |
|---|---|---|
| Six isolated sessions with Bitwarden | 895 MB running in all | 358 MB waiting |
| One isolated session, before and after Bitwarden started | 379 MB | 479 MB |
| Secret profile with three pages, open and locked | 238 MB | 143 MB |
| Five tabs, three of them unloaded | 196 MB | 165 MB |

Real pages are larger than the test pages, so unloading them gives back more than the last row shows. That was not measured.
