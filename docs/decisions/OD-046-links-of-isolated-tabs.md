# OD-046: Links of an isolated tab stay with it, and can go to Main

**Status:** Requested by the owner in chat on 2026-12-31. How it is built was chosen by the implementer.

Owner chat, 2026-12-31, quoted: "if we are in an isolated tab.. and click open in new tab something.. means in that specific session.. so if
new tab then open another tab and make a sesion group and right click in isolated tab has option open in new tab {Main} whichmeans in the
main proerply"

| # | Item | What it means | Where it lives |
|---|---|---|---|
| 1 | Links | A link of an isolated tab opens in the session of that tab (as before) | `open_linked` |
| 2 | Group | The two tabs then stand in a tab group with the name and colour of the session. Later links join it. When the user took the tabs out of the group, it is not made again while several of them are open. Small windows that a page opens by itself, pinned tabs and normal tabs are left alone | `group_linked` |
| 3 | To Main | Right click on a link in an isolated tab: "Open link in new tab (Main)". Only the address goes there. Private, profile and normal tabs do not have it | `open_in_main`, `page_menu` |
