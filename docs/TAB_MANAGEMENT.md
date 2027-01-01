# Tab management

Status: partly built. The tab strip sits in the top bar with normal, compact, and dots-only display modes,
and the sidebar lists tabs and recently closed tabs. Per-state dot indicators, bulk actions, and most of
the shortcut set are still planned.

## Tab model

Tabs are ordered in the strip and carry: `id`, `workspace_id`, `group_id`, `session_id`, `url`, `title`,
`custom_title`, `favicon`, `state`, `pinned`, `can_go_back`, `can_go_forward`, `last_active_at`
(see [IPC](IPC.md) for exact types).

## Display modes

- **normal**: dot, favicon, title
- **compact**: dot, title
- **dots**: dot only, with tooltip

## Dot states (planned)

| State | Appearance |
|---|---|
| Inactive | small subtle dot in group color |
| Active | highlighted, thin ring |
| Loading | small animated ring |
| Suspended | hollow or muted |
| Error or crashed | warning state |
| Attention | attention marker |

## Interactions (planned)

- Click activates; middle-click closes; right-click opens a context menu
- Ctrl-click toggles selection; shift-click selects a range
- Drag to reorder or to move between groups
- Hover tooltip: title, URL, session, group
- Double-click empty strip opens a new tab

## Operations (planned)

Open, close, reopen closed, duplicate, rename locally, pin, mute, reload, back and forward, move, search,
quick switcher, restore after restart.

Bulk actions: close, reload, move, group, suspend, wake, duplicate, pin. Destructive bulk actions need
a confirm or an undo.

## Shortcuts (planned)

| Key | Action |
|---|---|
| Ctrl+T | New tab |
| Ctrl+W | Close tab |
| Ctrl+Shift+T | Reopen closed tab |
| Ctrl+Tab (held) | Tab switcher: pictures of the tabs in strip order, or last used first (`interface.tab_switch`: "order", the default, / "recent"). Each press moves on, and a mark on the tab strip shows the tab that is chosen; letting Ctrl go picks the tab. With "off", the next tab at once |
| Ctrl+Shift+Tab (held) | The same, going back |
| Ctrl+PageDown / Ctrl+PageUp | Next / previous tab (neighbours) |
| Ctrl+Shift+U | Profile menu |
| Ctrl+L | Focus address bar |
| Ctrl+R | Reload |
| Ctrl+F | Find in page |
| Ctrl+1..8 | Activate tab 1–8 |
| Ctrl+9 | Last tab |
| Ctrl+Shift+A | Search tabs |
| Alt+Left / Alt+Right | Back / forward |

Shortcuts must work while a page has focus. The POC shows the focused page WebView swallows these keys.
Pages get no IPC, so the planned fix is native accelerator handling ,
not a page-side bridge.
