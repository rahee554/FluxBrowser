# OD-032 Scripts for agents (`run_script`)

Status: APPROVED 2026-12-29 (owner chat) as a feature. How it is built is the implementer's proposal and needs a security review
before it is switched on. Tasks: SCR-1..4.

## Owner request, quoted

"audit and analyze the Developer tools and add more developer frinedly tools and scripting Ad full freedom to ai agents to run scripts
and exuecte scripts in this browser for testing and debugging faster then playwright"

## Decisions

- One MCP tool, `run_script`, takes a whole test as JavaScript: open pages, click, fill, wait, read, compare, take pictures. One
  request replaces many, which is where an agent loses most of its time.
- The script does **not** run in the page it tests. It runs in a hidden helper view with an in-memory profile, no network, no address
  bar and no way to call Flux. Flux asks the helper for its next step and gives it the answer; the helper cannot start anything itself.
- Every step is an ordinary agent command. The switches, the refusals, the tabs the user took over, private and secret tabs, and the
  read block after a password fill apply to it exactly as to a single call.
- Only the steps for pages are on the list. Settings, extensions, saved passwords, session export and import, and deleting data are not.
- A run ends after 60 s (at most 300 s), and at once when the user pauses agents or switches agent control off. Tabs the script opened are closed unless
  it asks to keep them.
- When a step fails, the answer has the step, the message, the page's own errors, a snapshot and a picture, so that the agent need not
  ask again.

"Full freedom" is read as: any script, on any page the agent may already use. It is not read as access to the user's own tabs, passwords
or settings; those limits (OD-021, OD-023, OD-030, OD-031) stay until the owner changes them.

## Not chosen

- Running the script in the page: it ends at the first navigation, and the page could change it.
- Node or Playwright inside Flux: another runtime to install and update, and the round trips stay.
- A JavaScript engine as a new dependency: WebView2 already has one.
