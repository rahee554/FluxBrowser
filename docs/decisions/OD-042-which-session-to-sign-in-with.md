# OD-042: Ask which session to sign in with

**Status:** Requested by the owner in chat on 2026-12-31. Built the same day (`signin.rs`). How it is built was chosen by the implementer.

Owner chat, 2026-12-31, quoted: "when signing in based on a website.. and detected that there is multiple sessions so it should show us
which session you want to continue with proeprly so we can select maybe we opened multiple gmail accounts and we signin through google so it
should show which session first then open that link with that session properly"

## Decided

| # | Item | What it means |
|---|---|---|
| 1 | When | A tab arrives at the sign-in page of a provider (Google, Microsoft, Apple, Facebook, GitHub), and another session of the user belongs to a website of that provider. Never in private, secret or profile tabs, never for tabs of agents |
| 2 | What it shows | The normal tabs and the isolated tabs of that provider by name and colour. No address and no account name is read from the pages |
| 3 | What a choice does | The website where the sign-in began opens in the chosen session, and the user presses its sign-in button there. The half-done sign-in is not carried over: the website keeps its own note of it in the first session, and would refuse the answer in another |
| 4 | Staying here | Goes on as it is, and does not ask again in this tab for that provider |
| 5 | Isolation | Nothing but the address of the website where the sign-in began goes from one session to the other, without query, fragment and credentials; a path that could hold a key is cut to the website. No cookie, no storage, no sign-in address |
| 6 | Not offered | Sessions of agents, and sessions with another proxy: the website would see another address. Nothing is asked when the user typed the address of the provider |
| 7 | Switch | Settings, General, "Ask which session to sign in with", on by default. Agents cannot change it |

## Known limits

- The path of the address goes over when it looks harmless (parts of at most 20 characters without `;`, `%` and `=`), so that the user lands on the sign-in page.
- An isolated session that an agent made, and whose tabs are all closed, can still be offered by its name. To be marked when it is made (R32-9).
- After moving inside a website that loads no new page, the chosen session opens the page that was loaded last.
