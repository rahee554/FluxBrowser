# OD-031 Password manager

Status: APPROVED 2026-12-29 (owner chat) as a feature. The defaults below are the implementer's choice and open to change. Tasks: PWD-1..6.

## Owner request, quoted

"create a proper password manager in it to store passwords as well like other browsers.. and can auto fill when needed."

## Decisions

- Flux keeps passwords itself. The engine's own password saving is off for good; it has no list, no export and no profiles.
- **On by default**, because it only asks. Nothing is saved without a click.
- **A click fills, never a page load.** A hidden field on a page therefore gets nothing.
- Each profile has passwords of its own. Private tabs can use the ones of their profile, and never save. The secret profile's are
  sealed to its PIN.
- The same address first; another subdomain of the same site second (Public Suffix List, crate `psl`), only between https pages.
- Showing, copying and exporting ask Windows Hello, or the PIN for the secret profile.
- No page gets a way to call Flux: Flux asks the page in a world of its own, as with the store button (OD-025).
- Agents cannot list, read, save or fill passwords. A document into which one was filled, or from which one was sent, is closed to
  them for as long as it exists: also when a navigation ends without a new page, and when going back shows it again. What it sends
  is not kept, and request rules made by agents do not apply to it.
- Nothing is filled in on a page that an agent has worked in, because it could have left something there that reads along. Flux
  loads the page again first. While a request rule of an agent or the interceptor is on for the tab, it says so and does not fill.

## Amended rule

CLAUDE.md says "No secrets in code, SQLite, or logs". Saved passwords are in `flux.db`, always encrypted, also in a portable copy, with
a key wrapped by Windows. Plain secrets in SQLite stay forbidden. The rule text itself is for the owner to change.

## Limits

- Programs of the same Windows user can ask Windows for the key, as with Chrome's older stores.
- Passwords of a portable copy open only on the computer and for the user that saved them (not those of the secret profile).
- An agent works as the user. In a site it may use, it can leave something behind (a service worker, stored data) that also runs in
  later pages of that site. Give agents an isolated session for sites whose password matters.
- The debugging port for outside programs (OD-022) gives full access to pages, a filled in password included.
- Login fields inside frames of another site are not filled yet.
