import { app, activeTab, newTab, visibleTabs, openOwn, openSettings } from "./store.svelte";
import { send } from "./ipc.svelte";
import { ui, toggleSidebar, closeMenu, menuAt } from "./ui.svelte";
import { toggleDock } from "./dock.svelte";
import { dev, feat } from "./edition";
import { goProfile, isLocked, profileMenu, secretProfile } from "./profiles.svelte";
import { flip } from "./flip";
import type { DeveloperSettings } from "./types";
import { nextTile, splitKey, splitOf, stripTabs, tabsOf } from "./split.svelte";
import { closeWithUndo, groupNow, newGroupDialog } from "./actions";

export interface Shortcut { id: string; label: string; group: string; keys: string[]; /** Needs Developer Mode, or one of its features. */ dev?: true | keyof DeveloperSettings; run: () => void }

const act = () => activeTab(app.s);
/** The selected tabs, else the one in front. */
const chosen = () => { const t = act(); return ui.selection.length ? [...ui.selection] : t ? [t.id] : []; };
const withTab = (f: (id: string) => void) => () => { const t = act(); if (t) f(t.id); };

function moveActive(dir: -1 | 1) {
  const vt = visibleTabs(app.s), t = act();
  if (!t) return;
  // Tabs side by side move as one, past the next tab that is not among them.
  const x = splitOf(app.s, t.id), own = x ? tabsOf(x.root) : [];
  let i = vt.indexOf(t) + dir;
  while (vt[i] && own.includes(vt[i].id)) i += dir;
  const n = vt[i];
  if (!n) return;
  const rest = app.s.tabs.filter((x) => x.id !== t.id);
  send({ cmd: "move_tab", id: t.id, index: rest.findIndex((x) => x.id === n.id) + (dir > 0 ? 1 : 0), group_id: n.group_id });
}
function step(dir: -1 | 1) {
  const vt = stripTabs(app.s), t = act();
  if (vt.length) send({ cmd: "activate_tab", id: vt[((t ? vt.indexOf(t) : 0) + dir + vt.length) % vt.length].id });
}
function nth(n: number) {
  const vt = stripTabs(app.s), t = n === 9 ? vt[vt.length - 1] : vt[n - 1];
  if (t) send({ cmd: "activate_tab", id: t.id });
}
function findNext(dir: 1 | -1) {
  if (!ui.find) ui.find = true;
  ui.findStep = { n: ui.findStep.n + 1, dir };
}

/** F6: address bar -> active tab -> page -> address bar. */
function cycleFocus() {
  const el = document.activeElement as HTMLElement | null, ask = document.querySelector<HTMLElement>(".ask");
  // A question of the page comes first.
  if (ask && !ask.contains(el)) ask.querySelector<HTMLElement>(".opt")?.focus();
  else if (el?.getAttribute("aria-label") === "Address bar") document.querySelector<HTMLElement>('[role="tab"][aria-selected="true"]')?.focus();
  else if (el?.getAttribute("role") === "tab") { el.blur(); send({ cmd: "focus_page" }); }
  else ui.focusAddress++;
}
const openMainMenu = () => document.querySelector<HTMLElement>("#main-menu")?.click();
const openProfiles = () => { const at = document.querySelector("#profile-menu, #main-menu"); if (at) menuAt(at, profileMenu()); };
const notWeb = (id: string) => !/^https?:/i.test(app.s.tabs.find((t) => t.id === id)?.url ?? "");

/** The zoom panel shows the new size for a moment. */
function zoom(id: string, step: -1 | 0 | 1) { send({ cmd: "page_zoom", id, step }); if (!notWeb(id)) ui.zoomSeen++; }

/** ONE table: the shortcuts page, menu hints and tooltips read it. The ids match `map_shortcut` in platform.rs, which catches the keys. */
export const SHORTCUTS: Shortcut[] = [
  { id: "new_tab", label: "New tab", group: "Tabs", keys: ["Ctrl+T", "Ctrl+N"], run: () => newTab() },
  { id: "new_temp", label: "New private tab", group: "Tabs", keys: ["Ctrl+Shift+N"], run: () => send({ cmd: "new_tab", mode: "temporary" }) },
  { id: "new_same", label: "New tab in the same isolated session", group: "Tabs", dev: "isolated_accounts", keys: ["Ctrl+Shift+S"], run: () => { const t = act(); if (t) send({ cmd: "new_tab", mode: "existing", session_id: t.session_id }); else newTab(); } },
  { id: "close_tab", label: "Close tab", group: "Tabs", keys: ["Ctrl+W", "Ctrl+F4"], run: withTab((id) => closeWithUndo([id])) },
  { id: "reopen_closed", label: "Reopen closed tab", group: "Tabs", keys: ["Ctrl+Shift+T"], run: () => send({ cmd: "reopen_closed" }) },
  { id: "next_tab", label: "Next tab", group: "Tabs", keys: ["Ctrl+PageDown"], run: () => step(1) },
  { id: "flip_next", label: "Switch between tabs (hold Ctrl to see them)", group: "Tabs", keys: ["Ctrl+Tab"], run: () => flip(1) },
  { id: "flip_prev", label: "The same, backwards", group: "Tabs", keys: ["Ctrl+Shift+Tab"], run: () => flip(-1) },
  { id: "prev_tab", label: "Previous tab", group: "Tabs", keys: ["Ctrl+PageUp"], run: () => step(-1) },
  { id: "tab_1", label: "Go to tab 1 to 8", group: "Tabs", keys: ["Ctrl+1"], run: () => nth(1) },
  { id: "tab_9", label: "Go to the last tab", group: "Tabs", keys: ["Ctrl+9"], run: () => nth(9) },
  { id: "search_tabs", label: "Search tabs", group: "Tabs", keys: ["Ctrl+Shift+A"], run: () => (ui.switcher = true) },
  { id: "duplicate", label: "Duplicate tab", group: "Tabs", keys: ["Ctrl+Shift+K"], run: withTab((id) => send({ cmd: "duplicate_tabs", ids: [id] })) },
  { id: "pin", label: "Pin or unpin tab", group: "Tabs", keys: ["Ctrl+Shift+P"], run: () => { const t = act(); if (t) send({ cmd: "pin_tabs", ids: [t.id], pinned: !t.pinned }); } },
  { id: "mute", label: "Mute or unmute tab", group: "Tabs", keys: ["Ctrl+M"], run: () => { const t = act(); if (t) send({ cmd: "mute_tabs", ids: [t.id], muted: !t.muted }); } },
  { id: "move_left", label: "Move tab left", group: "Tabs", keys: ["Ctrl+Shift+PageUp"], run: () => moveActive(-1) },
  { id: "move_right", label: "Move tab right", group: "Tabs", keys: ["Ctrl+Shift+PageDown"], run: () => moveActive(1) },
  { id: "group_tabs", label: "Group or ungroup the selected tabs", group: "Tabs", keys: ["Ctrl+G"], run: () => groupNow(chosen()) },
  { id: "new_group", label: "Group the selected tabs with a name", group: "Tabs", keys: ["Ctrl+Shift+G"], run: () => { const ids = chosen(); if (ids.length) newGroupDialog(ids); } },
  { id: "split", label: "Show two tabs side by side, or end it", group: "Tabs", keys: ["Alt+Shift+N"], run: splitKey },
  { id: "tile_next", label: "Next page of the split", group: "Tabs", keys: ["Alt+Shift+Right"], run: () => nextTile(1) },
  { id: "tile_prev", label: "Previous page of the split", group: "Tabs", keys: ["Alt+Shift+Left"], run: () => nextTile(-1) },
  { id: "back", label: "Back", group: "Navigation", keys: ["Alt+Left"], run: withTab((id) => send({ cmd: "back", id })) },
  { id: "forward", label: "Forward", group: "Navigation", keys: ["Alt+Right"], run: withTab((id) => send({ cmd: "forward", id })) },
  { id: "reload", label: "Reload", group: "Navigation", keys: ["Ctrl+R", "F5"], run: withTab((id) => send({ cmd: "reload", id })) },
  { id: "hard_reload", label: "Reload without the cache", group: "Navigation", keys: ["Ctrl+Shift+R", "Ctrl+F5"], run: withTab((id) => send({ cmd: "reload", id, hard: true })) },
  { id: "home", label: "Start page", group: "Navigation", keys: ["Alt+Home"], run: withTab((id) => send({ cmd: "navigate", id, url: "about:blank" })) },
  { id: "focus_address", label: "Go to the address bar", group: "Navigation", keys: ["Ctrl+L", "Alt+D"], run: () => ui.focusAddress++ },
  { id: "focus_search", label: "Search from the address bar", group: "Navigation", keys: ["Ctrl+K", "Ctrl+E"], run: () => { ui.addressClear = true; ui.focusAddress++; } },
  { id: "cycle_focus", label: "Move between address bar, tabs and page", group: "Navigation", keys: ["F6"], run: cycleFocus },
  { id: "find", label: "Find in page", group: "Page", keys: ["Ctrl+F"], run: () => { const t = act(); if (t && !notWeb(t.id)) { ui.find = true; ui.findStep = { n: ui.findStep.n, dir: 1 }; document.querySelector<HTMLInputElement>("#find-text")?.select(); } } },
  { id: "find_next", label: "Next match", group: "Page", keys: ["F3"], run: () => findNext(1) },
  { id: "find_prev", label: "Previous match", group: "Page", keys: ["Shift+F3"], run: () => findNext(-1) },
  { id: "print", label: "Print", group: "Page", keys: ["Ctrl+P"], run: withTab((id) => send({ cmd: "print_page", id })) },
  { id: "save_page", label: "Save page as", group: "Page", keys: ["Ctrl+S"], run: withTab((id) => send({ cmd: "save_page", id })) },
  { id: "view_source", label: "Page source", group: "Page", keys: ["Ctrl+U"], run: withTab((id) => send({ cmd: "view_source", id })) },
  { id: "zoom_in", label: "Zoom in", group: "Page", keys: ["Ctrl++"], run: withTab((id) => zoom(id, 1)) },
  { id: "zoom_out", label: "Zoom out", group: "Page", keys: ["Ctrl+-"], run: withTab((id) => zoom(id, -1)) },
  { id: "zoom_reset", label: "Actual size", group: "Page", keys: ["Ctrl+0"], run: withTab((id) => zoom(id, 0)) },
  { id: "bookmark", label: "Bookmark this page", group: "Library", keys: ["Ctrl+D"], run: withTab((id) => send({ cmd: "toggle_bookmark", id })) },
  { id: "bookmarks", label: "Bookmarks", group: "Library", keys: ["Ctrl+Shift+O"], run: () => (ui.library = ui.library === "bookmarks" ? null : "bookmarks") },
  { id: "toggle_bookmarks_bar", label: "Show or hide the bookmarks bar", group: "Library", keys: ["Ctrl+Shift+B"], run: () => send({ cmd: "set_settings", settings: { show_bookmarks_bar: app.s.settings.show_bookmarks_bar === false } }) },
  { id: "history", label: "History", group: "Library", keys: ["Ctrl+H"], run: () => (ui.library = ui.library === "history" ? null : "history") },
  { id: "downloads", label: "Downloads", group: "Library", keys: ["Ctrl+J"], run: () => openOwn("about:downloads") },
  { id: "clear_data", label: "Clear browsing data", group: "Library", keys: ["Ctrl+Shift+Delete"], run: () => (ui.clearData = true) },
  { id: "profiles", label: "Switch profile", group: "Browser", keys: ["Ctrl+Shift+U"], run: openProfiles },
  { id: "lock_profile", label: "Open the secret profile, or lock it", group: "Browser", keys: ["Ctrl+Shift+L"], run: () => { const p = secretProfile(); if (p && isLocked(p)) goProfile(p); else send({ cmd: "profile_lock" }); } },
  { id: "fullscreen", label: "Full screen", group: "Browser", keys: ["F11"], run: () => send({ cmd: "toggle_fullscreen" }) },
  { id: "menu", label: "Main menu", group: "Browser", keys: ["Alt+F"], run: openMainMenu },
  { id: "settings", label: "Settings", group: "Browser", keys: ["Ctrl+,"], run: () => openSettings() },
  { id: "task_manager", label: "Task manager", group: "Browser", keys: ["Shift+Esc"], run: () => (ui.tasks = !ui.tasks) },
  { id: "shortcuts", label: "Keyboard shortcuts", group: "Browser", keys: ["F1", "Ctrl+/"], run: () => (ui.shortcuts = !ui.shortcuts) },
  { id: "close_window", label: "Close Flux", group: "Browser", keys: ["Ctrl+Shift+W"], run: () => send({ cmd: "window", action: "close" }) },
  { id: "devtools", label: "DevTools", group: "Page", dev: "devtools_shortcut", keys: ["F12", "Ctrl+Shift+I"], run: withTab((id) => send({ cmd: "devtools", id })) },
  { id: "toggle_dock", label: "Developer dock", group: "Developer", dev: "dock", keys: ["Ctrl+Shift+E"], run: () => toggleDock() },
  { id: "device_mode", label: "Device mode", group: "Developer", dev: "responsive_toolbar", keys: ["Ctrl+Shift+M"], run: () => { ui.deviceIds = []; ui.device = !ui.device; } },
  { id: "toggle_sidebar", label: "Sidebar", group: "Developer", dev: true, keys: [], run: () => toggleSidebar() },
];

/** The shortcuts that work now: those of a Developer Mode feature only while it is on. */
export const shortcuts = () => SHORTCUTS.filter((s) => (s.id !== "lock_profile" || !!secretProfile()) && (!s.dev || (s.dev === true ? dev.on : feat(s.dev))));

/** Display string of a shortcut, e.g. for tooltips: hint("duplicate") -> "Ctrl+Shift+K". */
export const hint = (id: string) => SHORTCUTS.find((s) => s.id === id)?.keys[0] ?? "";
export const withHint = (label: string, id: string) => (hint(id) ? `${label} (${hint(id)})` : label);

export function runShortcut(id: string) {
  closeMenu();
  if (/^tab_[2-8]$/.test(id)) return nth(+id[4]);
  shortcuts().find((s) => s.id === id)?.run();
}

const NAMES: Record<string, string> = { esc: "escape", left: "arrowleft", right: "arrowright" };
function matches(spec: string, e: KeyboardEvent) {
  const p = spec.split(/\+(?!$)/), last = p[p.length - 1].toLowerCase(), key = NAMES[last] ?? last;
  return (e.ctrlKey || e.metaKey) === p.includes("Ctrl") && (e.shiftKey === p.includes("Shift") || key === "+") && e.altKey === p.includes("Alt") &&
    (e.key.toLowerCase() === key || (key === "+" && e.key === "="));
}

/** Plain-browser fallback (mock). In the app Rust catches these keys first, in the chrome and in pages. */
export function handleKey(e: KeyboardEvent): boolean {
  const s = shortcuts().find((x) => x.keys.some((k) => matches(k, e)));
  if (!s) return false;
  e.preventDefault();
  runShortcut(s.id);
  return true;
}
