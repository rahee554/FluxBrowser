# OD-041: One question for every permission, links in Settings, messaging sites that keep running, sites that load fast again

**Status:** Requested by the owner in chat on 2026-12-31. How it is built was chosen by the implementer.

Owner chat, 2026-12-31, quoted:
- (picture of WebView2's "mail.google.com wants to: Open email links") "Fix this and its alignemtn proeprly"
- "Whats allowed and links etc everything can be controllable in settings"
- "Some apps like whatsappw eb or snapchat web. some sits uses backgorund services think of it and adapt it proeprly when we dont touch
  it for a while it need us to visit that site then we receive messages.. thats not good it should let us receive messages in backgorund"
- "a site loaded 2nd time wil load faster then ever"

## Decided

| # | Item | What it means | Where it lives |
|---|---|---|---|
| 1 | One question | Every kind of permission WebView2 names is asked in Flux's own question. Motion sensors and sound that starts by itself stay without a question, as in other browsers | `permissions.rs`, `PermissionAsk.svelte` |
| 2 | Never ask | Settings turns each kind off for all sites. A site the user allowed before keeps it, and is listed below with its answer | `Settings.never_ask` |
| 3 | E-mail links | WebView2's own box for a website that wants all e-mail links is turned off: it is a window of the engine that Flux can neither move nor draw. Settings has the choice instead: the mail app of Windows (Flux asks), Gmail, Outlook, Yahoo, another https website, or nothing. A link fills in one place of that address and can never choose the website. Only the tab in front can open one, once in 3 seconds | `Settings.mail_links`, `blocked` in `app.rs` |
| 4 | Phone links | The app of Windows (Flux asks), or nothing | `Settings.phone_links` |
| 5 | Agents | May not change 2 to 4 | `automation.rs` |
| 6 | Messaging sites | A tab keeps running when the user allowed its site to show notifications, or when it is a known messaging site. After a start up to 6 such tabs load by themselves. The user's own memory limit and a pause by hand still count. One switch turns this off | `perf.rs`, `perfcmd.rs` |
| 7 | Files of sites | Flux no longer deletes stored files after 30 minutes. The engine removes the oldest when the size limit is reached. Who chose another setting keeps it | `CacheSettings` |

Not possible in WebView2: push messages while the tab of the site is closed or Flux is not running. The tab has to stay open.
