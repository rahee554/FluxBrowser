# OD-040: Full access for debugging, for agents

**Status:** PROPOSED. The owner asked for it on 2026-12-31; one question below is open. Nothing is built.

Owner chat, 2026-12-31, quoted:
- "You know how this kind of issues are occuring and the reasons are unknown so i recommend to add COmpelte powerr to MCP and the DEV Port to
  have complete access of the installed borowser to ai as well as ai agents can debug and find the causes of the issues.."

## Why

The white passkey window was found through the debugging port, by hand. The MCP server sees only tabs: no worker, popup, window or side panel of an
extension, not the log of Flux, and not whether a page is drawn where its window is. The page itself said that it was visible.

## Proposal

A switch of its own under Developer Mode, "Full access for debugging", off by default. Agents cannot turn it on. While it is on, a mark in the
toolbar says so. MCP then gets:

| Tool | What it gives |
|---|---|
| `inspect_browser` | Everything that runs: tabs, extension workers, popups, windows, side panels, with state, size, place, and faults Flux can see itself (drawn outside its window, no answer, crashed) |
| `flux_log` | The log of Flux, which holds no secrets |
| `snapshot`, `eval_js`, `console_logs`, `screenshot` | The tools that exist, also for a worker, popup, window or panel of an extension |

The debugging port stays as it is (OD-022): it already reaches everything.

## Open question

A password manager that is unlocked keeps its passwords in its worker. Full access to it is full access to every password.
1. **Recommended:** full access to all extensions except password managers. For those only state, size, errors and the names of messages. That
   would have been enough for the white window.
2. Full access to them as well, after a yes from the user each time.

The locked secret profile stays closed in both.
