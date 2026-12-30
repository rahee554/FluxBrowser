# OD-038: Side panels of extensions, tab groups and shortcuts for them, release 0.2.7

**Status:** Requested by the owner in chat on 2026-12-30 and 2026-12-31. How it is built was chosen by the implementer.

Owner chat, quoted:
- "We installed claude in chrome extention which opens a side panel and its not working check whhy"
- "the fix should immediately go to as 0.2.7"
- "commit this one as well 0.2.7 as this is urgent claude code extention need to open prorperly"
- "update chanelogs and make the inernal edges very tiny round corner to look good attractive"
- "fix the icon animation as well make it smoother and attractive it was ok at start but slow and not good now"
- "logo animation is too fast not noticable"
- "remember some extentions like claude code this is tab limited if we open it in a tab then it will not be open in another tab and claude in chrome gains the access of a tab and work on it so keep that flow in mind too"

## Decided

| # | Item | What it means | Where it lives |
|---|---|---|---|
| 1 | Side panel | `sidePanel.open`, or the button when `openPanelOnActionClick` is set, shows the extension's own page right of the web page. The button, the cross, `window.close()` and `sidePanel.close` close it. WebView2 keeps the options of a panel but never opens one | `ext/base.rs`, `app/extpanel.rs`, `webviews.rs` (`place_panels`), `ui/src/lib/ExtPanel.svelte` |
| 2 | Which tab | A panel set for one tab goes and comes back with that tab. One without a tab stays beside all tabs of its account. Never beside another account, a private tab, or a locked secret profile | `pick`, `ext_panels_check` |
| 3 | Who may ask | Only the extension itself: its worker with the secret key, or a page of it (checked by the frame that asks). Same rules as for its windows (OD-036): own pages only, no IPC, no address bar, pinned to its origin | `ext_window_asks`, `OwnPage`, `split_ask` |
| 4 | Without a press | Chrome opens a panel only after a press. WebView2 does not say whether there was one, so: without a press of its button, shortcut or popup a panel never takes the keyboard, never replaces or covers the panel of another extension, and does not come back for 30 seconds after the user closed it | `ext_pressed`, `SHUT` |
| 5 | Messages of a panel | They reach the extension without a tab, as in Chrome. Claude refuses its own panel otherwise ("sender is not an extension page") | `PT`, `flux-panel` (`ext/base.rs`) |
| 6 | Tab groups | `tabs.group`, `tabs.ungroup` and `tabGroups` work inside the extension that uses them, in its session storage. The tab bar does not show them | `ext/base.rs` |
| 7 | Shortcuts | The keys that an extension suggests work where it runs in the tab in front. Flux's own keys come first, except Ctrl+E (Ctrl+K does the same). Nobody gets the keys for editing text (Ctrl+A, C, V, X, Y, Z) | `ext/keys.rs`, `platform.rs` (`hook_keys`) |
| 8 | Installed extensions | At the start after the update of Flux they get all this without being installed again, and what may not work in them is worked out anew | `settle` (`ext/mod.rs`), `manifest::RULES` |

## Limits known

- `tabGroups.on…` and `sidePanel.onOpened` / `onClosed` do not report anything.
- A panel asked for a tab that is not in front does not open.
- A real empty tab (`about:blank`) is not listed to extensions: it cannot be told from the view that Flux keeps ready for popups.
- Extensions loaded from a folder have no wrapper: their worker cannot open a panel, their popup can.
- An extension gets no picture of a tab that is not in front. Reading it and working in it do work.
- Popups still look like a tab to the rest of their extension.

Tried with the real Claude extension 1.0.126 signed in (2026-12-31, a test copy, with the owner's consent): sign-in, chat, "open google com" done in its
tab, one panel for each tab, work in a tab behind another, shortcut.
