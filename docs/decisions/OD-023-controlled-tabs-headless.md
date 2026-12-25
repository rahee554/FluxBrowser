# OD-023 Controlled tabs are locked; agents can work without a window

Status: APPROVED (owner, chat, 2026-12-25). Only the owner sets this. Scope limited to the quoted request.
Date: 2026-12-25 · Raised by: owner · Blocks: MCP-6

## Owner decision

Owner chat, 2026-12-25, quoted: "Do a complete comparison with playwright and make sur to upgrade all the weak areas properly.. And
add builtin scripts for basic usage needed.. A controlled tab should show an icon locked should controlled headlessly as well test
all the way and can control all sizes as well"

## What it means (main session's reading)

1. A tab an agent works in shows a lock, and its page takes no mouse or keyboard input from the user. The lock ends 30 seconds
   after the agent's last action.
2. The user can take the tab over at any time. Every agent request for that tab is then refused until the user hands it back.
   The automation API cannot hand it back.
3. A headless run is a normal window placed outside every screen, without a taskbar button (WebView2 has no headless mode).
   It works only while agent control is on. Starting Flux again brings the window on screen, so the user can always reach it.
4. `--mcp --isolated` starts a browser in a temporary data folder of its own. It needs no switch, by the rule that already
   exists for test profiles (OD-021): nothing of the user is in it. It closes when the program that started it ends.
5. Built-in scripts only use the tools an agent already has. They add no new power.

## Unchanged

Agent control is off by default, under Developer Mode. Agents cannot change developer switches. Page WebViews get no native
bridge. Nothing of a private tab is written to disk.
