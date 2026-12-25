# OD-022 A debugging port for outside Playwright scripts

Status: APPROVED (owner, chat, 2026-12-25). Only the owner sets this. Scope limited to the quoted request.
Date: 2026-12-25 · Raised by: main session · Blocks: MCP-5

## Problem

Existing Playwright and Puppeteer scripts attach through a browser debugging port (`connectOverCDP`). OD-021 left this out
because the port has no password.

## Owner decision

The main session asked whether to let outside Playwright scripts connect through a debugging port, and said that it "gives
any program on your PC full control while it's on" and should be "a separate switch, off by default". Owner chat, 2026-12-25,
quoted: "Yes on all."

## What it means

1. A switch of its own, `developer.debug_port`, under Developer Mode. Off by default. Agent control does not turn it on.
2. WebView2 fixes its arguments when it starts, so turning the switch on or off applies after a restart. Settings says so,
   and shows whether the port is open now, also after Developer Mode is switched off.
3. The port listens on 127.0.0.1 only: 9222, or the next free one up to 9231.
4. While the port is on, Flux's own interface runs in a WebView2 process of its own that the port cannot reach. A script
   sees pages, never the interface or its IPC. This costs one more browser process, only while the switch is on (OD-020).
5. Sessions with their own proxy have their own WebView2 process and are not reachable through the port.

## Accepted risk

Any program on the computer can connect while the port is open. It can read and control every page in the reachable
sessions, private tabs included, with their cookies. Settings says this next to the switch.

An extension that may read every site can probably also read the port's list of open pages (addresses and titles), because
Chromium checks the web origin only for control connections. Not tested.

## Unchanged

Agents cannot change this switch or any other developer switch. `--remote-allow-origins` is never set, so web pages cannot
connect to the port. Page WebViews get no native bridge.
