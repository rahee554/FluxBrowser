# OD-050: Memory that adapts: shared processes, habits, stepping aside; ad blocking stays in Flux

**Status:** Requested by the owner in chat on 2027-01-01. How it is built was chosen by the implementer.

Owner chat, quoted:

- "make this adaptive not slow others but share memory as needed Turn on Share memory between tabs of one website in Settings"
- "do a trial Ad blocking inside the engine. Turn the block lists into the engine's own rules ... Private tabs would keep today's blocker, and
  it needs a trial first."
- "Flux learns your habits. Tabs you return to daily stay ready; ones you never reopen unload after 10 minutes instead of an hour. This stays
  on your PC."
- "Step-aside mode. When a game or other fullscreen app is in front, Flux pauses everything except music, calls, downloads and messages."
- "DO test these and implement as needed"

| # | Choice of the implementer | Why |
|---|---|---|
| 1 | Sharing is Automatic by default, decided once at each start: from 3 tabs more than websites on, or from 1 with 8 GB of memory or less, or less than a quarter free | The engine takes the switch only at its start. Its own gentler switches had no effect (docs/MEMORY.md) |
| 2 | While tabs share, hidden tabs of the website on screen are paused after 10 s, not 2 min | A busy hidden tab took the page in front from 32 to 7 frames a second; paused, it was back at 32 |
| 3 | A daily website (4 of the last 7 days) keeps only its tab used last | Thirty tabs of one website would take the memory of all others |
| 4 | "Never comes back" needs 3 tabs left for 10 minutes and at most 1 return in 10. Something typed in the page: the usual time counts | A wrong guess costs the user a reload |
| 5 | Habits are on by default, one line for each website in the local database, none of private tabs, the secret profile and agents. Clearing the history deletes them, so does the switch | They say which websites are used |
| 6 | Step aside is on by default, starts after 8 s and pauses pinned tabs too; screen recordings also go on | A screenshot tool or a quick look at a video must not trigger it |
| 7 | Ad blocking inside the engine is **not** built | The trial below |

## Trial: block lists as rules of the engine (declarativeNetRequest)

126,193 network rules became 19,198 engine rules; 95.8 % could be converted. 5,539 need Flux (special options, patterns), and so do the 42,812
hiding rules. Optimised build, local test server, two runs, 2027-01-01:

| | No blocker | Flux (today) | Rules in the engine |
|---|---|---|---|
| One request | 0.70 ms | 1.10 ms | 0.80-0.90 ms |
| 600 files at once | 269-316 ms | 354-411 ms | 327-335 ms |
| A blocked request | - | 0.80-0.90 ms | 0.30-0.40 ms |
| Memory with four isolated tabs | 433-441 MB | 421-434 MB | 607-610 MB |

It would save about 0.3 ms a request, which nobody notices when pages load their files side by side, and cost about 180 MB in this test, because
each session needs its own copy of the blocker. It also has to keep today's blocker beside it for the rest. Worth another look if WebView2 offers such rules
without an extension.
