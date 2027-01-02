# Release and developer scripts

All scripts are PowerShell 5.1 compatible, idempotent, and accept `-Help`. Run from the repo root:
`powershell -ExecutionPolicy Bypass -File scripts\<name>.ps1`. They check prerequisites first
(rustc, cargo, Node >= 20, npm, WebView2 runtime) and fail with an actionable message.

| Script | Purpose |
|---|---|
| `scripts/setup.ps1` | Prereq check, `npm ci` in `ui/` (skipped if up to date), `cargo fetch --locked`. |
| `scripts/dev.ps1 [-Debug] [-Automation] [-DataDir <path>] [-Fixtures]` | Runs the browser: builds the UI, runs `npm run build -- --watch` in the background and the debug `flux.exe` (FLUX_UI_DIR=ui/dist, RUST_LOG=info). `-Automation` starts it with AI Agent Control on in a profile of its own (`target\agent-profile`, or `-DataDir`). `-Fixtures` also starts fixture-server on :8787. Children are killed on exit. Reload the chrome UI after a rebuild. |
| `scripts/ui-dev.ps1` | Vite dev server with the mock backend (design-only, no native shell). |
| `scripts/check.ps1 [-E2E]` | `cargo fmt --check`, one `clippy -D warnings` run, one `cargo test --workspace` run, svelte-check, ui build. `-E2E` adds the ignored real-app tests (e2e and MCP stdio). Non-zero exit on failure. |
| `scripts/build.ps1 [-Release] [-Installer]` | ui build + `cargo build` of `flux.exe`. `-Installer` runs the release pipeline. |
| `scripts/build-release.ps1 [-SkipInstaller]` | Release pipeline: one exe, one UI, one installer (below). |
| `scripts/proc-tree.ps1`, `scripts/machine-info.ps1` | Helpers used by the benchmark harness. |

## Building the installer

Prerequisite: Inno Setup 6 (`winget install JRSoftware.InnoSetup`; found via PATH or Program Files).

```powershell
powershell -ExecutionPolicy Bypass -File scripts\build-release.ps1
```

One build for everyone (OD-021):

| Item | Value |
|---|---|
| UI build | `npm run build` -> `ui\dist` |
| Cargo | `cargo build --release -p flux --bin flux` |
| Stage | `dist\stage`: `flux.exe` (copied from the release `flux.exe`), `ui\dist\`, icon |
| Installer | `dist\FluxBrowserSetup-<version>.exe` |
| Portable | `dist\FluxBrowser-<version>-portable-x64.zip`: the stage plus `portable.txt`, in a `Flux Browser` folder |
| Data dir (kept on uninstall unless asked) | `%LOCALAPPDATA%\FluxBrowser` |

The version comes from `apps/desktop/Cargo.toml`. fixture-server is not shipped. The MCP server is not a separate
file: it is `flux.exe --mcp` (source build: `flux.exe --mcp`), and it needs Developer Mode and AI Agent Control on.

The release exe serves the UI from `ui\dist` next to it (see `apps/desktop/src/assets.rs`); nothing is read from the repo.
Release profile: fat LTO, codegen-units=1, opt-level 3, strip.

## Installer behaviour

- Per-user, no admin: installs to `%LOCALAPPDATA%\Programs\Flux Browser`; Start menu shortcut, desktop shortcut if ticked; 64-bit Windows 10 1809 or later; icon `assets/brand/app-icon.ico`.
- Registers Flux with Windows as a browser for `http` and `https`, for this user only (OD-051). It does not make Flux the default: the user does, in Windows. Uninstall takes the registration away.
- Registers Flux for `.pdf` and `.svg` files and `flux-shell.dll` for their previews in Explorer, for this user only (OD-052). The user chooses Flux for them in Windows. An update puts the former DLL aside, as Explorer may hold it. Not in the portable zip.
- Icons: after a change of `assets/brand/app-icon.svg` or `favicon.svg`, run `python scripts/make-icons.py` (needs Pillow) for the `.ico` files and the PNG.
- WebView2 runtime check (registry, machine and user). If missing, it asks, then downloads Microsoft's Evergreen bootstrapper and installs it for this user. A silent setup does not ask.
- Uninstall removes the program. User data (`%LOCALAPPDATA%\FluxBrowser`: tabs, sessions, cookies) is kept unless the user answers Yes to the prompt; a silent uninstall always keeps it.
- Silent/custom dir: `FluxBrowserSetup-<ver>.exe /VERYSILENT /SUPPRESSMSGBOXES /DIR=C:\path`; uninstall with `unins000.exe /VERYSILENT`.
- Not signed. Windows SmartScreen will warn until the installer is code-signed (not set up).

## Publishing

- Public site: `.github/workflows/pages.yml` publishes `site/` to GitHub Pages on each push to `main` that changes `site/`.
- Tag release: pushing a tag such as `v0.2.0` runs `.github/workflows/release.yml`. It checks the tag against the version, runs
  the tests, builds the installer and a zip, and publishes both with SHA-256 checksums. Notes come from CHANGELOG.md. `site/changelog.html` shows the same text: change both.
- Published copies find the new release by themselves ([AUTO_UPDATE.md](AUTO_UPDATE.md)), so keep the names of the two files. Never replace a file of a published release.
- Releases are not code-signed (see Installer behaviour).

## Smoke test used for 0.1.0

Silent install to a temp dir, launch with a temp `FLUX_DATA_DIR`, alive after 6 s, silent uninstall (files and shortcut removed).

## Checks for 0.3.4 (2027-01-02)

- Unit tests, clippy, svelte-check, `cargo audit`, `npm audit`, and the real-app suites except `e2e_shield_real`.
- Two security reviews of PDF and SVG files and of extension shortcuts. All findings were fixed.
- Live: a hostile SVG got no script, frame, style sheet, file outside its folder or server; 2,685 PDF and SVG files of the owner went through the previews
  (2,543 got one), and 40 of the drawings were compared with Edge.
- A trial installer under other names: Windows listed it under "Open with", Explorer showed the previews with the mark, uninstalling left nothing.
- Live, in light and dark: the Downloads and Sessions pages, the restart dot, the accents, the shortcuts of extensions.
- Not done: "Configure" in the real Claude in Chrome (a small extension did the same), a real key press while Settings waits for a shortcut, "Update now" with a
  real update, installing on a clean computer.

## Checks for 0.3.3 (2027-01-01)

- Unit tests, clippy, svelte-check, `cargo audit`, `npm audit`, and the real-app suites except `e2e_shield_real`.
- Two security reviews of the tabs that extensions open and of links from other programs. The findings of the first were fixed; of the second, two low ones are accepted (registry, R33-28).
- The registration with a trial installer under other names: Windows offered it for `http` and `https`, the default browser did not change, uninstalling left nothing.
- A code review of the extension reload and the new defaults; its two findings were fixed, one with a test.
- Live, in a test copy, in light and dark: the "Default browser" setting, the colours of the new tab page, the buttons, the place of messages, the Reload button of an extension. In the installed 0.3.2: Claude in Chrome 1.0.127 connects, and fails with the fault that this version fixes.
- Not done: the real Claude in Chrome with the fix (the test does the same steps), Flux chosen as the default in Windows, the freeze itself made to happen again (the stack of the
  frozen Flux showed the cause), installing on a clean computer.

## Checks for 0.3.2 (2027-01-01)

- Unit tests, clippy, svelte-check, `cargo audit`, `npm audit`, and the real-app suites except `e2e_shield_real`.
- A review of the code and one of the security for links beside their page, shared memory, habits and stepping aside; their findings were fixed. The fixes were tested, not
  reviewed again.
- Live, in test copies: links opened by real clicks; eight tabs of one website shared and paused, a connected call went on; a borderless window over the whole screen
  paused all tabs, and the page was back after 0.43 s; settings in light and dark.
- Habits, 13 minutes with the usual time set to 12: a website nobody comes back to was unloaded after 9.9 minutes, an ordinary one after 12, the daily one and the one with
  typed text stayed. Habits are encrypted in the database: a value written from outside is ignored, which made two earlier runs of this check worthless.
- Flux learns only while its window is in front. Found by this check: it must ask `in_front`, as `focused` ends when the page has the keyboard.
- Not done: a real game, two screens, sound playing while Flux steps aside, a page that records the screen, a signed-in Bitwarden for "Copy from Main", installing on a
  clean computer.

## Checks for 0.3.1 (2027-01-01)

- Unit tests, clippy, svelte-check, `cargo audit`, `npm audit`, and all real-app suites (`--ignored`), the one with the Chrome Web Store included.
- Reviews of the code and the security; their findings were fixed. The fixes after the last review were tested, not reviewed again.
- Ten paused pages that call a server all the time sent nothing for ten seconds (`a_paused_tab_sends_nothing`). The first version of this test drove the pages with
  `eval` and found that a tab an agent has used went on at full speed while it was shown as paused. Without the repair exactly the five used tabs of ten go on.
- In a test copy, through its own interface: two extensions kept to one website load its page no more than needed, and a limited copy that the engine refuses is
  switched off with one message (a file was taken out of its package).
- Ctrl+Tab in the running app, light and dark, sent as the shortcut messages and not with a real keyboard: one tab to the right for each press, the mark on the tab
  strip moves along, also on a closed group and in a strip that scrolls, on a split and with "Last used first".
- A script on the automation connection must say something at least now and then: an idle connection is closed, which looks like a program that hangs.
- `e2e_shield_real` needs `SCRATCH`, a folder for its pictures.
- Not done: whether the memory of an extension comes back when its account has no page left, a pause tried again by Flux itself after a refusal, installing on a
  clean computer.

## Checks for 0.3.0 (2026-12-31)

- Unit tests, clippy, svelte-check, `cargo audit`, `npm audit`, and all real-app suites (`--ignored`).
- In the running app (test copy): split view, message dots on Main and the secret profile (also behind the lock and after the PIN), two tabs dragged
  to Main and one back, unloading after an hour, extensions on demand with Bitwarden in six isolated sessions, the debugging port for one run,
  clearing one site, "Restart now" on a busy computer.
- Which profile pictures are in the toolbar: each of the three rules, behind the lock too, from the menu, from Settings and while a tab is dragged.
- The last checks found two mistakes in the message dots, both fixed: with the Flux window in front a tab in the background got none, and a site allowed to
  notify while its page was open was not known as one that brings messages until it loaded again. Earlier runs had passed because the test window was behind
  another one: test with the window in front too.
- `unpacked_extension_lifecycle` failed in about half its runs: a page that loaded again right after an extension had started in its session came up
  without it, because the engine brings the scripts a little later. Flux waits 500 ms now (`SCRIPTS_IN`); then 8 of 8 passed.
- Back from memory: 11 of 15 visits on real sites, 11 ms against 636 ms to the first paint ([PERFORMANCE.md](PERFORMANCE.md)).
- Known: a reload by hand sends a form again without asking (not new). Clearing one site was checked with two
  sessions on one website in the running app (one signed out, the other still signed in), but no test in the repository does this yet.
- Not done: a click with a real mouse into another page of a split (its rule changed late), "Open link in split view" in the menu of a link, real messages
  from WhatsApp or Snapchat, a whole sign-in with a Google account, installing on a clean computer.

## Checks for 0.2.9 (2026-12-31)

- Unit tests, clippy, svelte-check, `cargo audit`, `npm audit`, and all real-app suites (`--ignored`).
- In the running app: no box of WebView2 for e-mail links, on two websites one after the other; Flux's own question for MIDI, fonts and screens;
  e-mail links to a website, also with `target=_blank`, and nothing from a tab in the background.
- A tab allowed to show notifications sent 12 requests in 12 seconds from the background while an ordinary tab was paused, and loaded by itself after
  a restart.
- The question which session to sign in with, up to Google's own sign-in page: in the same tab, in a small window, and through a redirect.
- In one of three runs the ordinary tab was shown as paused but went on running: the answer of `TrySuspend` is ignored. Not new; planned for 0.3.0.
- Two reviews (code, security). Low points left: "Known limits" in OD-042.
- Not done: a whole sign-in with a Google account, real messages from WhatsApp or Snapchat, a click on "Open link in new tab (Main)" (unit test
  only), installing on a clean computer.

## Checks for 0.2.8 (2026-12-31)

- Unit tests, clippy, svelte-check, `cargo audit`, `npm audit`, and all real-app suites (`--ignored`).
- The white passkey window was reproduced in the installed 0.2.7 with the owner's Bitwarden: its page was drawn beside the window, moved by the
  position of the window. In a test copy with the same extension and the fix, the passkey page is seen in the window, three times in a row, and 44
  windows opened and closed without a crash.
- Sessions and icons in the running app: a new tab is normal in Developer Mode too, isolated tabs are named after their website and keep the name after
  a restart, and a mistyped address does not name one.
- Not done: a whole sign-in with a passkey on the new version, installing on a clean computer.

## Checks for 0.2.7 (2026-12-31)

- Unit tests, clippy, svelte-check, `cargo audit`, `npm audit`, and all real-app suites (`--ignored`).
- The real Claude extension 1.0.126 in a test copy, signed in with the owner's consent: it signs in, chats, opened a site in its tab, keeps one panel
  for each tab, works in a tab behind another, and its shortcut opens and closes the panel. Only signing in showed that Claude refuses a panel
  whose messages carry a tab: test an extension with its account, not only its first page.
- The extension was installed by a build without that repair and worked after the start with the new one.
- Not done: shortcuts with a real keyboard (the command was handed over inside Flux), installing on a clean computer.

## Checks for 0.2.6 (2026-12-30)

| | Size |
|---|---|
| `FluxBrowserSetup-0.2.6.exe` | 7.9 MB (0.2.5: 7.9) |
| `FluxBrowser-0.2.6-portable-x64.zip` | 8.2 MB (0.2.5: 8.1) |
| `flux.exe` | 19.7 MB (0.2.5: 19.5) |

- Unit tests, clippy, svelte-check, `cargo audit`, `npm audit`, and all eleven real-app suites (`--ignored`).
- An extension installed with 0.2.0 was opened with 0.2.5 and then with 0.2.6, once with the data folder moved by 0.2.5 and once not: its saved
  data is there, its worker starts, and it opens a small window. This test found a wrapper that 0.2.6 did not know at first.
- Not done: installing on a clean computer, the real Bitwarden, and the shortcuts of extensions with real keys.

## Checks for 0.2.5 (2026-12-30)

| | Size |
|---|---|
| `FluxBrowserSetup-0.2.5.exe` | 7.9 MB (0.2.0: 7.4) |
| `FluxBrowser-0.2.5-portable-x64.zip` | 8.1 MB (0.2.0: 7.6) |
| `flux.exe` | 19.5 MB (0.2.0: 18.2) |

- Unit tests, clippy, svelte-check, `cargo audit`, `npm audit`, and all real-app suites (`--ignored`).
- Data of the published 0.2.0 opened with 0.2.5: tabs, sign-in cookie, site storage and an extension's own data are kept, also when the folder still
  has the former name. A secret profile stays locked, refuses a wrong password and opens with the right one.
- With every processor core busy, the engine can need more than ten seconds to end. A restart then waited for it for ever. Flux now notes what is left
  when it closes (`engine.left`) and the next start waits up to eight seconds, then ends it (`procs.rs` `note_left`, `end_left`).
- Real-app tests need their data (`TEMP`) on an SSD. On a busy hard disk the UI was ready after 8 to 9 seconds, on the SSD after 0.5 to 0.8, with the
  same `flux.exe`. Leave the test windows alone: a click on a tab in one of them wakes tabs that the memory test has put to sleep.
- `e2e_mem` read old numbers when its window was in the background, because processes are then measured only every six seconds. It now waits for new ones.
- Not done: installing on a clean computer, Esc in DevTools, holding the real Ctrl key, the icon in the taskbar.

## Checks for 0.2.0 (2026-12-30)

| | Size |
|---|---|
| `FluxBrowserSetup-0.2.0.exe` | 7.4 MB (0.1.0: 6.5) |
| `FluxBrowser-0.2.0-portable-x64.zip` | 7.6 MB (0.1.0: 6.2) |
| `flux.exe` | 18.2 MB (0.1.0: 14.9) |

- The checks of `ci.yml` in a clean copy of the committed files, all real-app suites (`--ignored`), `cargo audit`, `npm audit`.
- A profile made by 0.1.0 opened with 0.2.0: tabs, bookmark, history and cookie are there; the database is encrypted, in the portable copy
  not (OD-030). The portable copy starts and keeps its data beside it. `flux.exe --mcp --headless` answers.
- After publishing: a portable 0.1.0 found 0.2.0 on GitHub, loaded it in 18 seconds and was 0.2.0 after closing, with its tabs, bookmark and
  history. Closing with `taskkill` and with the Windows Restart Manager (what the installer uses) works with both versions, and no tab is lost.
- A test must close only the browser window (class `Window Class`). A close message to the hidden `Tao Thread Event Target` window can leave
  the process hanging; people, `taskkill` and the Restart Manager did not cause this.
- Not done: installing on a clean computer, and the silent update from an installed 0.1.0.
