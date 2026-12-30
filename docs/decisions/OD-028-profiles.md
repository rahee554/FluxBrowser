# OD-028 Profiles and the secret profile

Status: APPROVED 2026-12-29 (owner chat). Tasks: PROF-1..4.

## Owner request, quoted

- "add multiple profiles features.. and there will be a Secret profile as well that can be enabled or disabled wiht a set password
  and its Useragent will be set while creating profile and option to allow later or not.."
- "We can bring a tab of that secret profile to main as well.. but when restarted the tab will be locked asking for a pin."
- "the secret profile tabs notificaitons cna be controled separately as well.. if locked we will enable disable the notificaitons"
- "Manage profile should hsow a popup window with profiles not go to settings"
- "there will be a color for main profile as well … main should be the theme like orang accent tone for main profile"
- "When main is choosen dont show icon of the profile when other choosen then show but just avatar on hover the name"

## What was built

- A profile is a session with a workspace of its own (`Session.space`). It needs no Developer Mode. Bookmarks, history and settings
  are shared; tabs, cookies, sign-ins, site data and user agent are not.
- At most one secret profile. It has a PIN or password (4 to 128 characters), starts locked every time, and can lock by itself.
- While it is locked, its tabs reach the interface without address, title and icon, and every command that names one is refused.
- Its tabs never enter history, closed tabs or bookmarks. Agents, the automation API and the MCP server do not see it at all.
- Main has a colour (orange) and a picture. The accent "Colour of the profile" follows the profile in front.

## Limits, told to the user

- A forgotten PIN cannot be recovered; the profile can only be deleted.
- With "Notifications while it is locked" its pages stay loaded, so its files are encrypted only when Flux closes.
- Notifications that a site sends through its service worker (many mail and chat sites) are shown by WebView2 itself. Flux gets no event
  for them, so with "Notifications while it is locked" on they can show their text over the lock, and the switches of a profile do not
  reach them. With it off, no page of the locked profile runs.
- After a start nothing notifies until the profile was unlocked once.
