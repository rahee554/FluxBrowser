# OD-026 Automatic updates from GitHub, and a portable copy

Status: APPROVED (owner, chat, 2026-12-25). Only the owner sets this. Scope limited to the quoted requests.
Date: 2026-12-25 · Raised by: owner · Changes: OD-004 (updates before code signing)

## Owner requests, quoted

- "Properly installable and it should have a portable version as well which create a data folder and everything goes into that data
  folder right inthat area where the app is.."
- "make sure the iss installer is perfectly setup"
- "it should have auto update features we will be releasing it on github should adapt the version when started from git page and git
  repo and then update auto"

## What it means (main session's reading)

1. Flux looks for the newest GitHub release when it starts, downloads it and puts it in place when it closes. One switch turns this off.
2. The portable zip holds `portable.txt`; with it, everything is kept in `data` beside the program.
3. The website shows the version of the newest release by itself.
4. Agents can neither start an update nor change the switch.

## Open, for the owner

OD-004 recommended signing before automatic updates. The owner asked for updates now, so they rest on HTTPS, the fixed repository address
and GitHub's own checksum. Whoever controls the GitHub account controls what users run. A code-signing certificate, or an update key kept
outside GitHub, would close that gap. Neither is decided.
