<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/brand/banner-dark.svg">
    <img src="assets/brand/banner-light.svg" alt="FLUX Browser. Built for speed. Engineered for automation." width="100%">
  </picture>
</p>

<p align="center">
  <a href="https://github.com/rahee554/FluxBrowser/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/rahee554/FluxBrowser/actions/workflows/ci.yml/badge.svg"></a>
  <img alt="Windows 10 and 11" src="assets/brand/badges/windows.svg">
  <img alt="Built with Rust" src="assets/brand/badges/rust.svg">
  <img alt="AI agents: MCP built in" src="assets/brand/badges/agents.svg">
  <a href="#license"><img alt="License: MIT or Apache-2.0" src="assets/brand/badges/license.svg"></a>
  <img alt="Status: early development" src="assets/brand/badges/status.svg">
</p>

<p align="center">
  <b>Website: <a href="https://rahee554.github.io/FluxBrowser/">rahee554.github.io/FluxBrowser</a></b><br>
  <a href="https://github.com/rahee554/FluxBrowser/releases">Download</a> ·
  <a href="docs/MCP.md">Agent guide</a> ·
  <a href="CONTRIBUTING.md">Contribute</a>
</p>

**Flux Browser is a lightweight, Rust-powered browser for developers, AI agents and intelligent web automation.** It runs on
the WebView2 engine that Windows already has, so it does not bring a second copy of Chromium.

It is one browser with two modes. **Public mode** is what you get when you open it: a quiet, everyday browser.
**Developer Mode** is one switch in Settings. It adds tools for building sites and lets AI agents drive the browser. It takes
nothing away.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="site/img/hero-dark.webp">
    <img src="site/img/hero-light.webp" alt="Flux Browser with the new tab page open" width="90%">
  </picture>
</p>

## Which mode has what

| | Public mode | Developer Mode |
|---|:---:|:---:|
| Tabs, groups, bookmarks, history, downloads, private tabs | ✓ | ✓ |
| Ad and tracker blocking, memory saver, Chrome extensions | ✓ | ✓ |
| Liquid glass look, themes, your own new tab page | ✓ | ✓ |
| Native DevTools beside the page, Inspect in the right-click menu | ✓ | ✓ |
| Your own DNS server, user agent for every site or a single one | ✓ | ✓ |
| Request interceptor, request rules, device mode, cookie tools | | ✓ |
| Isolated tabs: a website with sign-ins of its own (a switch in Settings) | ✓ | ✓ |
| AI Agent Control over MCP, debugging port for Playwright scripts | | ✓ |

Every developer tool has its own switch and is off until you turn it on. What is off does not run.

## Public mode

- **Tabs that rest.** Tabs you leave alone use less memory and are then paused. They come back where you left them. All tabs
  return after a restart.
- **Blocking built in.** Ads and trackers are blocked with Brave's open-source engine and the EasyList, EasyPrivacy, uBlock
  Origin and Peter Lowe lists. Tracking tags are removed from links.
- **Chrome extensions.** Install from the Chrome Web Store or from a `.crx` or `.zip` file. Flux checks the signature and
  shows the permissions first. Not every extension works: see [docs/EXTENSIONS.md](docs/EXTENSIONS.md).
- **Liquid glass.** Bars, menus and messages are panes of glass over your desktop and pages (Windows 11 22H2 or later). One
  switch turns it off.
- **Your new tab page.** Wallpapers, moving wallpapers that follow the pointer, your own picture, a clock, bookmarks and the sites you visit most.
- **Your window.** Choose the corners, the height of the bars, the size of tabs and which buttons you see.
- **Sites ask first.** Camera, microphone, location and notifications: until you close the site, always, or never.
- **DevTools where you want them.** The engine's own (F12), at the right, bottom or left, or in a window.
- **The usual things.** Private tabs, tab groups, find, zoom per site, print, F11, site permissions, notifications, a task
  manager, a right-click menu like the one in Chrome and Edge, and the [shortcuts](https://rahee554.github.io/FluxBrowser/shortcuts.html) you know.

<p align="center">
  <img src="site/img/glass.webp" alt="The main menu as a pane of glass over a picture of northern lights" width="49%">
  <img src="site/img/newtab.webp" alt="Choosing the look of the new tab page" width="49%">
</p>

## Developer Mode

Turn it on under **Settings > Developer**, then switch on what you need. A **Dev** button in the tab strip keeps the switches
close.

| Tool | What it does |
|---|---|
| Request interceptor | Stop a request, read it, change it, answer it yourself or drop it |
| Device mode | Pages at phone and tablet sizes |
| Developer dock | Request rules and network conditions beside the page |
| Request rules | Block, mock, redirect or delay requests, or change their headers |
| Cookie tools | List, edit, import and export cookies |
| Isolated sessions | Be signed in to one site as several people at once |
| User agent, proxy | A user agent per tab or session, a proxy per session |
| Unpacked extensions | Load an extension from a folder while you build it |
| AI Agent Control | Let AI agents use the browser |
| Debugging port | Connect your own Playwright or Puppeteer scripts |

<p align="center"><img src="site/img/interceptor.webp" alt="The request interceptor below a page, with three stopped requests" width="90%"></p>

## For AI agents

The MCP server is part of the browser. There is no Node process and no second browser to install.

1. Turn on **Settings > Developer > AI Agent Control**.
2. Copy the command shown there into your terminal. For Claude Code it looks like this:

```powershell
claude mcp add flux -- "C:\path\to\flux.exe" --mcp
```

The agent now has 86 tools: open tabs, read pages, click, type, fill in forms, upload, stop and change requests, take pictures and more.

- **You can see it and stop it.** A tab an agent works in shows a lock and ignores your mouse and keyboard. **Take over** in
  the address bar stops the agent there, and only you can hand the tab back.
- **Your sign-ins or none.** A tab an agent opens starts in a session of its own, unless it asks for yours.
- **Without a window.** `--mcp --headless` works off screen: 125 MB with one page, 189 MB with five
  ([measured](https://rahee554.github.io/FluxBrowser/agents.html#cost)). `--mcp --isolated` starts an empty, temporary browser that deletes
  itself at the end. Several can run side by side.
- **Ready-made scripts.** Sign in, search, fill by label, answer cookie banners, read tables and articles, check a page, take
  pictures at many screen sizes. Agents can save and record their own.
- **Every size.** From a 320-pixel phone to a 4K screen, also in the background.

Speed against Playwright MCP, medians on one test page ([how it was measured](docs/MCP.md#speed)):

| Action | Flux | Playwright MCP |
|---|---:|---:|
| Click | **93 ms** | 558 ms |
| Run a script | **2 ms** | 514 ms |
| Fill three fields | 23 ms | 23 ms |
| Page snapshot | 42 ms | **11 ms** |
| Screenshot | 91 ms | **63 ms** |

Playwright MCP also drives Firefox and WebKit and runs on macOS and Linux. Flux does not. Full guide, tool list and comparison:
[docs/MCP.md](docs/MCP.md).

> [!WARNING]
> An agent acts as you on every site you are signed in to. AI Agent Control is off by default, answers only to programs on your own
> computer, and needs a token that changes on each run. Keep approving what your agent does.

## Install

Flux runs on 64-bit Windows 10 and 11. Take one of the two files from the
[latest release](https://github.com/rahee554/FluxBrowser/releases/latest):

| File | Your data |
|---|---|
| `FluxBrowserSetup-<version>.exe`, for your account only, no administrator rights | In your Windows account |
| `FluxBrowser-<version>-portable-x64.zip`, unpack and start `flux.exe` | In a `data` folder beside the program |

Both update themselves from GitHub: Flux looks for a new version when it starts and puts it in place when you close it
(Settings, About).

The files are **not code-signed yet**, so Windows SmartScreen warns before they run. Each release lists SHA-256 checksums to
compare.

### Build it yourself

You need [Rust](https://rustup.rs) (stable, MSVC), Node.js 20 or later and the WebView2 runtime, which comes with Windows 11.

```powershell
git clone https://github.com/rahee554/FluxBrowser
cd FluxBrowser
scripts\setup.ps1          # check what is needed, install UI packages
scripts\dev.ps1            # build and run
scripts\check.ps1          # format, lint, tests, UI build
scripts\build-release.ps1  # installer and portable zip in dist\ (needs Inno Setup 6)
```

## Status

Flux is early software: expect rough edges. It has no account, no sync, no password manager of its own and no telemetry in its
own code. What changed in each version: [changelog](CHANGELOG.md).

## How it is built

Rust owns all browser state. The interface is a Svelte 5 app in its own view, and that view is the only one that can talk to
Rust. Every web page runs in a separate view without any bridge to the browser. Each session is its own WebView2 profile.

```
apps/desktop     the browser (Rust, Wry, WebView2)
crates/flux-mcp the MCP server, part of the same program
ui               the interface (Svelte 5, TypeScript)
site             the website
installer        Inno Setup script
docs             guides, decisions
assets/brand     logo, icons, banners and badges
```

More: [ARCHITECTURE.md](ARCHITECTURE.md) · [developer guide](README-dev.md) · [all docs](docs/README.md) ·
[changelog](CHANGELOG.md)

## Contribute

Bug reports, ideas and pull requests are welcome: see [CONTRIBUTING.md](CONTRIBUTING.md). Report security problems privately, as
described in [SECURITY.md](SECURITY.md).

Does your site or extension work in Flux? You can say so:

```md
[![Tested in Flux Browser](https://raw.githubusercontent.com/rahee554/FluxBrowser/main/assets/brand/badges/tested-with.svg)](https://github.com/rahee554/FluxBrowser)
```

## License

[MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option.
