# OD-027 InPrivate for private tabs, a DNS server per tab, more interceptor

Status: APPROVED (owner, chat, 2026-12-25). Scope limited to the quoted requests.
Date: 2026-12-25 · Raised by: owner

## Owner requests, quoted

- "i checked detectincognito it says No. You are using Edge in a regular browser window."
- "Also Add Per Tab DNS Server."
- "IMprove the INtercepter and do not invent the wheel we have developer tools so that intervepter should provide a kind of feature
  the normal developer tool doesnt provide"
- "Rename Agent Control to AI Agent Control."

## What it means (main session's reading)

1. Private tabs run in WebView2's InPrivate mode. Nothing is written to disk. Sites can see that the tab is private.
   Side effect: WebView2 runs no extension there (measured 2026-12-25).
2. DNS belongs to an environment, so a tab with its own server moves to its own session and data folder. It never falls back to
   the normal server. Agents cannot set it.
3. The interceptor gets what DevTools do not have: a log to send again with changes, and lasting rules from a request.
   Watching traffic stays the job of the DevTools Network tab (OD-017).
