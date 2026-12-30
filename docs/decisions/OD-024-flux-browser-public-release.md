# OD-024 Flux Browser: new name, public repository and first release

Status: APPROVED (owner, chat, 2026-12-25). Only the owner sets this. Scope limited to the quoted requests.
Date: 2026-12-25 · Raised by: owner · Blocks: REL-1

## Owner decision

Owner chat, 2026-12-25, quoted:
- "we are rebranding our browser overall name it Flux Browser"
- "8th version is OK do create all icons and badges and site banners and stuff with this icon"
- "init this repo and commit publish main branch and actions to github pages. releases and everything and protect the branch and
  the tag release"

## What it means (main session's reading)

1. The product is Flux Browser, "Flux" in running text. The logo is the folded ribbon (`assets/brand`).
2. Technical names change too ("rename it to FLux Browser Everywhere", owner, same day): program `flux.exe`, crates `flux` and
   `flux-mcp`, `FLUX_*` variables, `flux://ui/`, `flux.db`, `.flux-session`. Old session files still open. The helper files inside
   extensions that are already installed keep their old names.
3. New profiles use `%LOCALAPPDATA%\FluxBrowser`. An existing `%LOCALAPPDATA%\Dotlane` profile stays where it is and in use.
   Note (2026-12-30): replaced by [OD-034](OD-034-former-name-and-browser-round.md). The old folder and `dotlane.db` are now renamed at the first start.
4. The repository is public. It starts with one clean commit; the earlier local history is not published, because its commits
   carry a private e-mail address.
5. The first version is 0.1 (tag `v0.1.0`). It is not code-signed (OD-004 is still open) and says so.

The owner was told that other projects use the name Flux Browser. Trademarks were not checked.
