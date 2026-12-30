# OD-035: Isolated tabs without Developer Mode

**Status:** Requested by the owner in chat on 2026-12-30. How it is built was chosen by the implementer. Settles
[OD-001](OD-001-public-session-isolation.md) with its option B: the user can have isolated tabs, the default stays shared.

Owner chat, 2026-12-30, quoted:
- "and what about isolated tab.. session as i told you can be enabled wthout enabling dev features.. some can be enable in normal as well.."
- "Add a shortcut when cliking new tab we may press control and then click new tab icon it will then create an isolated tab.. and some
  favicons are dark on dark not visible so we can give  custom names and Fav Background to each tab aswell"
- "identifiable propelry.. isolated icon when isolated tab is open properly..."

## Decided

| # | Item | What it means | Where it lives |
|---|---|---|---|
| 1 | Switch "Isolated tabs" | Settings, General. Off by default. On: the menu of the New tab button opens an isolated tab, a tab in a session of your choice, or one in the session in front. A second switch shows a button for it beside New tab | `Settings::isolated_tabs`, `Settings::effective()` (`model.rs`), `ui/src/lib/Settings.svelte` |
| 2 | Only when asked for | A plain new tab is a main one, also while an isolated or a private tab is in front, and also after the switch is off again. Main is the first session. Who used several sessions in Developer Mode and switched it off gets new tabs there, no longer in the session of the tab in front. "A new tab opens in" counts only in Developer Mode | `resolve_session` (`browser.rs`) |
| 3 | One feature, two switches | "Isolated sessions" in the list of Developer Mode is the same feature. Switched off there, it is off for both. A session keeps its options: a proxy that was set for one in Developer Mode works again when isolated tabs are on, also for the first session | `model.rs` (`apply`) |
| 4 | Agents | They cannot change this setting, like all switches of Developer Mode | `automation.rs` |
| 5 | Ctrl+click on New tab | Opens an isolated tab. While the switch is off, a message offers to turn it on. In a profile a message says that isolated tabs open among the main tabs | `newIsolated` (`ui/src/lib/actions.ts`) |
| 6 | Icon background | Tab menu, for one tab or all chosen ones: a colour behind the icon of the site. Kept with the tab, not with the site. Names were there already (Rename) | `Tab::icon_background`, `tab_icon_background` (`ipc.rs`), column in `tabs` (`store.rs`) |
| 7 | Isolated tabs can be told apart | A ring in the colour of the session: at the right of the tab, on its new tab page, in the toolbar and in the Ctrl+Tab window. On a narrow tab a dot on the icon. Shown also after the switch is off | `isolatedOf` (`ui/src/lib/store.svelte.ts`) |

## Open

Which other tools of Developer Mode should also work in normal use. The owner said "some" and named only isolated tabs. Nothing else was changed.
