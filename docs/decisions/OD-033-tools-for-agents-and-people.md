# OD-033: Seven tools for people who build with AI agents

**Status:** APPROVED 2026-12-30 (owner chat). The owner asked "What other dev tools we can add in this agentic ai
time", got a list of seven, and answered "Start all". The means below are chosen by the implementer.

| # | Tool | What it does | Lives in |
|---|---|---|---|
| 1 | Point and ask | The user picks an element and writes a wish. An agent gets the element, its styles, a picture and, where a development build says so, the source file | `app/askcmd.rs` |
| 2 | What just happened | The last 30 seconds of a tab: clicks, page loads, errors, requests, pictures | `app/momentcmd.rs` |
| 3 | Before and after | Look, errors, requests and speed of a page, compared with the same page earlier | `compare.rs` |
| 4 | Save points | Sign-in, storage and address of one site in one tab, to come back to | `app/pointcmd.rs` |
| 5 | Agent safety rules | Which sites agents may use, a question before risky steps, a log | `app/guard.rs` |
| 6 | Agent board | Every connected agent with its tabs; pause and take over | `app/guard.rs` |
| 7 | Speed report | A short list of what makes a page slow | `compare.rs`, `page_measure.js` |

Later the same day the owner wrote: "Add all 7 features ane keep upgrading the changelog as well 0.2.0 will be released soon
and it should have a headless version as well agents may access headless properly.. Agents can reuse the sessions of main
loggedin as well". Read as:

| # | Tool | What it does |
|---|---|---|
| 8 | Headless | `flux.exe --headless` and `--mcp --headless` work without a window. If Flux is open already, an agent's tabs stay out of the tab strip; the agent board lists them and can bring one into view |
| 9 | Signed in as Main | `open_tab` takes `session: "main"`. The user can switch this off in the safety rules |

Then: "Agent can acces if we tell to acces the session to agent for testing.." and "when an agent is accessing tab show a mini agent
icon on tab so we know it's being accessed". Read as: agents are told to use the user's sessions only when asked to; with the
switch off, the user can open single sessions to them; and the tab shows the agent's icon instead of a lock.

There is one program (OD-021): the headless version is the same `flux.exe` with an option, not a second download.

## Rules they keep

- All of it needs Developer Mode. 1 to 4 and 7 belong to the switch "Page tools", 5 and 6 to "AI Agent Control".
- No page gets a way to call Rust. Picking uses the inspector of the engine (`Overlay`). Clicks are read by the
  method of OD-031: a script in an isolated world answers a call that waits.
- Recording is off until the user, or an agent at work in that tab, switches it on for a tab, and ends with the tab. What was typed is not written down,
  only that something was; a picture shows the page as it was. Nothing is recorded in private tabs, in the secret profile, or while a page holds a
  password that Flux filled in.
- Requests, moments, save points and pictures for comparison stay in memory. They are gone when Flux closes or their switch
  is turned off. Moments and comparisons go with their tab; save points and wishes stay, to be used in another tab.
- An agent reads only what belongs to a tab it may use. It cannot change the safety rules, answer a question to the
  user, or see what the user saved for themselves (save points and comparisons of the user are separate).
- The rule for sites is checked in Rust for every request, by the address the tab shows now. A tab an agent is at work in does not
  leave for a site that is not on the list: what is sent to a page while it changes would run in the next one.

## Limits, to be said where the tools are described

- "Ask me first" goes by the words on a button, and asks once for each site before scripts may run there. It is a
  brake, not a wall: a page can call its "Pay" button something else.
- "Only these sites" decides what agents open and see. It does not stop an allowed page from sending requests elsewhere.
- Source files are known only when the site runs as a development build of Svelte, React or Vue.
- Save points do not hold IndexedDB, caches or service workers, nor anything the server remembers.
