# OD-044: Clear or reset one site

**Status:** PROPOSED. Work on it started on the owner's word in chat, 2026-12-31, quoted: "star working on the ppanned stuff for 0.3.0".
Only the owner sets APPROVED. The
recommended answers are used until the owner says otherwise: open tabs of the site load again; "Clear this site when I close it" comes
later. Owner asked in chat on 2026-12-31: "plan the Reset and Cleaning history per site as well".


## What there is today

- "Clear browsing data" works for all sites at once, by time (`clear_browsing_data` in `app.rs`).
- Developer Mode has "reset site" for the open tab (`site_reset` in `toolcmd.rs`): it deletes the stored data of one origin and reloads.
- History can only be cleared by time. There is no list of sites and what they keep.

## Built so far (2026-12-31, not approved)

- Address bar "Clear this site…" window with history, stored data and permissions of one site in one session:
  `apps/desktop/src/site.rs`, `apps/desktop/src/app/sitecmd.rs` (`site_clear`), `ui/src/lib/AddressBar.svelte:92`, `ClearData.svelte`.
  Live run 2026-12-31 (main session report). Status: IN_PROGRESS, REGISTRY R32-6.
- Not built: step 2 (history menu) and step 5 (Settings "Sites" list). The two-session test required by the Rules is not in the
  evidence yet.
- Agents refused: `automation.rs:581`.

## Plan

**1. From the page.** The site button in the address bar gets "Clear this site…". A small window names the site and the session
("google.com in Main") and has these boxes:

| Box | Deletes | Ticked at first |
|---|---|---|
| History of this site | Its entries in history, in the closed tabs and in the address bar suggestions | yes |
| Cookies and stored data | Cookies, local storage, databases, service workers, offline files. Signs the user out here | no |
| Permissions and settings | Answers to permission questions, zoom, blocker exception | no |

"Reset site" ticks all three. The tab then loads again.

**2. From history.** A right click on an entry: "Remove", and "Remove everything from google.com".

**3. From Settings, Privacy and security: "Sites".** A list with search: each site that has history, answers or an exception, with
its icon and "Clear…". Stored data is shown for the sessions that are open, because WebView2 only tells it through a live page.

## Rules

- **One session at a time.** Clearing google.com in Main never signs out an isolated google.com. "In all sessions" is a box of its own,
  not ticked. This is the isolation invariant: it needs a test with two sessions on one site.
- **Site = the registrable name** (google.com with mail.google.com) for history and cookies, and the window lists the addresses it
  found. Sign-in often lives on another address (accounts.google.com), so clearing only one origin would look broken.
  A shared host such as github.io or localhost with a port counts as its own site.
- **Saved passwords, bookmarks and downloads stay.** The window says so.
- Not available to agents. Nothing is written to the log except that it happened.
- The secret profile keeps no history. Its stored data can be cleared only while it is unlocked.

## Limits

- WebView2 cannot delete stored files (images, scripts) of one site, only of a whole session. The window does not promise it.
  "Load again without stored files" does it for the open page.
- A session without an open page has no live view. Flux opens an empty hidden one of that session, clears, and closes it.
  To be measured first: whether `Storage.clearDataForOrigin` works from such a page for every origin.

## Order of work

1. History per site (state logic and tests). 2. Permissions, zoom and exceptions per site. 3. Stored data per site and session,
with the two-session test and a security review. 4. The window and the history menu. 5. The list in Settings.

## Questions for the owner

1. When a site is cleared, should its open tabs in that session load again by themselves? Recommended: yes, otherwise the page still
   shows the old sign-in.
2. Should there also be "Clear this site when I close it" for chosen sites? Recommended: yes, as a later step.
