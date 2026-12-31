# OD-043: Sites that open at once the second time (plan for 0.3)

**Status:** PROPOSED. The owner asked for a plan on 2026-12-31. Nothing here is built, except step 0, which is part of OD-041.

Owner chat, 2026-12-31, quoted: "plan site caching site static stuff caching for the 0.3.0 release so a site loaded 2nd time wil load
faster then ever.,. with very fast response.. auto load and optimize and auto cache auto validation and stuff"

## What is asked for, as understood

The second visit to a website feels instant, without any setting, and never shows something old as if it were new.

## What there is today

- The engine (WebView2, Chromium) already stores files of sites, checks with the site whether they changed, and keeps compiled scripts.
- Flux worked against it: it deleted every stored file older than 30 minutes. **This was the main reason for slow second visits.** Step 0.
- Each session has files of its own. That is part of their isolation and stays so.

## What Flux should not do

- **Keep a second store of its own.** Every request would go through Flux, which costs more time than it saves, and Flux would have to
  repeat all rules about age, sign-ins and changes that the engine follows already.
- **Use a stored file after the site said it is out of date.** That breaks sign-ins, shops and web apps after an update.
- **Share files between sessions.** A site could tell from the speed that another session was there.

## Steps, in order

| Step | What | How it helps | Checked by |
|---|---|---|---|
| 0 | Stop deleting stored files early; larger limit (0.2.9, OD-041) | The second visit finds its files | Files still there after an hour |
| 1 | Measure: first visit, second visit after a minute, an hour and a restart, on 20 well-known sites | Shows where time goes before anything is built | A table in PERFORMANCE.md |
| 2 | Back and Forward at once: find out what stops the engine from keeping the page in memory (Flux's own hooks may), and remove it | Back takes no loading at all | The page says it came from memory |
| 3 | Get ready while the user types: when the address bar is sure of a known site, look up its name and open the connection, in the session of that tab | Saves the first steps of each visit | Time to the first byte |
| 4 | Load ahead: the page the user is about to open (pointer resting on a link, first suggestion) is loaded out of sight. Not on metered networks, not with little memory, not for addresses that change something such as signing out | Opens at once | Time until the page is seen; no double actions |
| 5 | Pictures of frequent sites: a sleeping tab shows its last picture while it loads | Feels instant, honest because it is replaced | Seen in the running app |
| 6 | Settings: one switch, "Open pages faster", with what it does and what it uses | The user is in control | - |

Steps 3 and 4 send requests before the user presses Enter, so a site could learn of a visit that never happened. They stay off in private and
secret tabs.

## Aim, to be confirmed by step 1

Second visit at least a third faster than in 0.2.8 (median of the 20 sites), Back below a tenth of a second, no more memory than 5 % above today.

## Questions for the owner

1. May Flux load a page ahead when the pointer rests on its link? It makes opening instant and uses some extra data.
2. How much disk space may stored files use: 1 GB (recommended) or more?
