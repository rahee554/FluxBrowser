# OD-021 One browser: agent control moves into Flux under Developer Mode

Status: APPROVED (owner, chat, 2026-12-25). Only the owner sets this. Scope limited to the quoted requests.
Date: 2026-12-25 · Raised by: main session · Blocks: DEV-3, MCP-3, MCP-4

## Problem

The automation API and MCP server existed only in a second build (`flux-dev`, Cargo feature `dev`), so agents could
not drive the browser people use, and there were two browsers to build, install and explain.

## Owner decision

Owner chat, 2026-12-25, quoted:

- "No we use the maij browser and ll dev features work in the same browser when we turned on dev mode.. There is no
  separate dev browser"
- "Remove the extra dev browser.. And when we turned on the dev mode we will have ability to turn on or off all the dev
  features.. One by one as well.. Add easy control for devmode as well. In the UI and whatever that makes this not easy
  for agents please make it agents easy add all features and if possible check playwright docs. And may the playwright be
  builtin in it so agents work perfectly with it"

This replaces the compile-time split in CLAUDE.md ("Automation API and MCP server are compile-time only") and the part of
OD-003 that kept automation out of the public binary.

## What it means

1. One binary, `flux.exe`, one data folder, one installer. No Cargo feature `dev`, no `flux-dev`, no `dist-dev`.
2. Every developer feature, agent control included, has its own switch under Developer Mode. Developer Mode is off by
   default (OD-019); agent control is a second switch, also off by default.
3. While agent control is off there is no listener, no `automation.json`, and no extra memory (OD-020). The switch works
   without a restart, and turning it off refuses connections that are already open.
4. The MCP server is the same exe: `flux.exe --mcp`.

## Unchanged security rules

127.0.0.1 only, a new random token for each run, one audit line per command (no values), page WebViews get no native
bridge, and an agent cannot change Developer Mode, agent control or the other developer switches.

## Not covered (needs its own owner decision)

Letting outside Playwright programs attach through a raw browser debugging port. That port has no password: any program
on the PC could read every page and cookie, private tabs included. Flux has its own Playwright-style engine instead (MCP-4).
