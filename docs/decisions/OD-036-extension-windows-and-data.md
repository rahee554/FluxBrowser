# OD-036: Extension popups that stay, extension windows, data kept over an update, release 0.2.6

**Status:** Requested by the owner in chat on 2026-12-30. How it is built was chosen by the implementer.

Owner chat, 2026-12-30, quoted:
- "Also the Extnetions has some options like for example open a file manager and select so the extention should stay as default it should
  not close by its own.. we go to select file and it closes the extention popup"
- "Bitwarden requested an Extra Child window so it goes into a tab allow child windows in it properly"
- "should have the same child window opening and closing features as chrome"
- "did you applied the fixes i shared if all done then we can release it 0.2.6"

## Decided

| # | Item | What it means | Where it lives |
|---|---|---|---|
| 1 | Popup stays | A file window, or another program in front, no longer closes the popup of an extension. A click in Flux, Esc and another account still do | `PopupBlur` (`app/extcmd.rs`), `has_dialog` (`platform.rs`) |
| 2 | Windows of an extension | `windows.create` with type `popup` or `panel`, or a sized `window.open`, opens a small window with its own button in the taskbar. It has the size and place that were asked for, if they fit on a screen. `windows.update`, `windows.remove`, `tabs.remove`, `window.close()`, Ctrl+W and the cross work | `app/extwin.rs`, `ext/worker.rs`, `WINDOWS_JS` (`ext/mod.rs`) |
| 3 | Who may ask | Only an extension, and only for its own pages. There is no address bar in such a window, so a website never gets one: its pages open as tabs. A request of a worker needs the secret key, a request inside a window must come from a page of the same extension | `ext_window_asks` (`app/extwin.rs`), `hook_ext_pages` (`platform.rs`) |
| 4 | Limits | At most 5 at a time (more become tabs), 3 new pages and 10 changes in 5 seconds. None for a private tab, a run without a window, or a locked secret profile. A window ends with its extension and its account | `MOST`, `may_ask`, `ext_may_run`, `ext_windows_check` |
| 5 | Updates keep data | A new version goes over the old one. Until 0.2.5 the old one was removed first, which deleted all that the extension had saved | `sync_profile` (`ext/wv.rs`) |
| 6 | Data stays with its publisher | A package without a signature can claim any id. It never gets the data of a signed one with that id: that is deleted first. The same when an extension was removed and is installed again | `keeps_data` (`ext/mod.rs`), `AFRESH` (`ext/wv.rs`) |
| 7 | Installed extensions | At the start after an update of Flux, the worker wrapper of each installed extension is renewed, so that they get windows without being installed again. Their data stays | `settle` (`ext/mod.rs`), `refresh` (`ext/worker.rs`) |

## Limits known

- For 15 seconds after an extension was put in again, pages that its worker opens are ignored. This keeps welcome pages away.
- A page of an extension that is open as an ordinary tab opens further windows as tabs, unless its worker asks.
- Checked with made-up extensions, not with the real Bitwarden.
