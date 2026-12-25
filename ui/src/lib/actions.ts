import { app, newTab, PALETTE, sessionOf, tabTitle, visibleTabs } from "./store.svelte";
import { send } from "./ipc.svelte";
import { confirmDialog, dismissToast, setMemChip, toast, ui, type MenuItem } from "./ui.svelte";
import type { Tab } from "./types";
import { hint } from "./shortcuts";
import { dev, feat, acct } from "./edition";

let batch = { n: 0, at: 0, id: 0 };
/** Close with an undo toast (reopen_closed once per closed tab); closes within 4s merge into one toast. */
export function closeWithUndo(ids: string[]) {
  if (!ids.length) return;
  send({ cmd: "close_tabs", ids });
  ui.selection = [];
  const now = Date.now();
  if (now - batch.at < 4000) dismissToast(batch.id); else batch.n = 0;
  const n = (batch.n += ids.length);
  // One closed tab is easy to reopen (Ctrl+Shift+T): no message for it.
  if (n < 2) { batch = { n, at: now, id: 0 }; return; }
  const id = toast(`${n} tabs closed`, "info", {
    label: "Undo",
    run: () => { for (let i = 0; i < n; i++) send({ cmd: "reopen_closed" }); batch.n = 0; },
  });
  batch = { n, at: now, id };
}

export function newGroupDialog(ids: string[]) {
  confirmDialog({
    title: "New group", input: { value: "", placeholder: "Group name" }, colors: PALETTE[app.s.groups.length % PALETTE.length],
    confirm: "Create", onOk: (name, color) => send({ cmd: "create_group", name, color, tab_ids: ids }),
  });
}

export function groupItems(ids: string[], clear = false): MenuItem[] {
  const done = () => { if (clear) ui.selection = []; };
  const gs = app.s.groups.filter((g) => g.workspace_id === app.s.active_workspace_id);
  return [
    ...gs.map((g) => ({ label: g.name, swatch: g.color, run: () => { send({ cmd: "assign_group", ids, group_id: g.id }); done(); } })),
    ...(gs.length ? [{ sep: true }] : []),
    { label: "New group…", icon: "plus", run: () => { newGroupDialog(ids); done(); } },
    { label: "Remove from group", run: () => { send({ cmd: "assign_group", ids, group_id: null }); done(); } },
  ];
}

export function renameTabDialog(t: Tab) {
  confirmDialog({
    title: "Rename tab", message: "Only changes the label here. Leave empty to restore the page title.",
    input: { value: t.custom_title ?? tabTitle(t) }, confirm: "Rename",
    onOk: (v) => send({ cmd: "rename_tab", id: t.id, title: v === t.title ? null : v }),
  });
}

export const targetIds = (t: Tab) => (ui.selection.includes(t.id) ? [...ui.selection] : [t.id]);

const ASLEEP = ["suspended", "unloaded", "frozen", "idle", "trimmed"];

/** The same page again in a session of its own: no cookies or sign-ins from any other tab. */
export const openIsolated = (t: Tab) => send({ cmd: "new_tab", mode: "isolated", url: t.url });

/** The Developer Mode part of the tab menu: only what is switched on. */
function devTabItems(t: Tab, ids: string[], sfx: string): MenuItem[] {
  const items: MenuItem[] = [
    ...(feat("isolated_accounts") ? [{ label: "New tab in this session", icon: "user", run: () => send({ cmd: "new_tab", mode: "existing", session_id: t.session_id, group_id: t.group_id ?? undefined }) },
      { label: "Open page in a new isolated session", icon: "plus-session", run: () => openIsolated(t) }] : []),
    ...(feat("per_tab_ua") ? [{ label: "User agent…" + sfx, icon: "globe", run: () => uaDialog(ids) }] : []),
    ...(feat("responsive_toolbar") ? [{ label: "Emulate device…" + sfx, icon: "device", run: () => { ui.deviceIds = ids; ui.device = true; } }] : []),
    ...(feat("devtools_shortcut") ? [{ label: "Open DevTools", icon: "code", hint: hint("devtools"), run: () => send({ cmd: "devtools", id: t.id }) }] : []),
  ];
  return items.length ? [...items, { sep: true }] : [];
}

export function tabMenu(t: Tab): MenuItem[] {
  const ids = targetIds(t);
  const many = ids.length > 1;
  const sfx = many ? ` (${ids.length})` : "";
  const picked = app.s.tabs.filter((x) => ids.includes(x.id));
  const strip = visibleTabs(app.s), at = strip.indexOf(t);
  const web = picked.some((x) => /^https?:/i.test(x.url));
  const muted = picked.every((x) => x.muted), pinned = picked.every((x) => x.pinned), awake = picked.every((x) => x.keep_awake);
  const others = strip.filter((x) => !ids.includes(x.id) && !x.pinned), right = strip.slice(at + 1).filter((x) => !ids.includes(x.id) && !x.pinned);
  return [
    { label: "New tab to the right", icon: "plus", run: () => newTabNextTo(t) },
    { sep: true },
    { label: "Reload" + sfx, hint: many ? undefined : hint("reload"), icon: "reload", run: () => send({ cmd: "reload_tabs", ids }) },
    { label: "Duplicate" + sfx, hint: many ? undefined : hint("duplicate"), icon: "copy", run: () => send({ cmd: "duplicate_tabs", ids }) },
    { label: (pinned ? "Unpin" : "Pin") + sfx, hint: many ? undefined : hint("pin"), icon: "pin", run: () => { send({ cmd: "pin_tabs", ids, pinned: !pinned }); ui.selection = []; } },
    { label: (muted ? "Unmute" : "Mute") + sfx, hint: many ? undefined : hint("mute"), icon: muted ? "speaker" : "muted", run: () => send({ cmd: "mute_tabs", ids, muted: !muted }) },
    ...(many ? [] : [{ label: "Rename…", icon: "edit", run: () => renameTabDialog(t) }]),
    { label: "Add to group", icon: "layers", sub: groupItems(ids, true) },
    { sep: true },
    ...(web ? [
      ...(picked.some((x) => ASLEEP.includes(x.state)) ? [{ label: "Wake up" + sfx, icon: "play", run: () => send({ cmd: "tab_lifecycle", ids, action: "wake" }) }]
        : [{ label: "Put to sleep" + sfx, icon: "moon", run: () => send({ cmd: "tab_lifecycle", ids, action: "idle" }) }]) as MenuItem[],
      ...(dev.on ? [{ label: "Pause scripts" + sfx, icon: "pause", run: () => send({ cmd: "tab_lifecycle", ids, action: "freeze" }) }] : []) as MenuItem[],
      { label: "Never put to sleep", checked: awake, run: () => { for (const i of ids) send({ cmd: "keep_awake", id: i, on: !awake }); } },
      { sep: true },
    ] : []),
    ...(web ? devTabItems(t, ids, sfx) : []),
    { label: "Close" + sfx, icon: "x", hint: many ? undefined : hint("close_tab"), run: () => closeWithUndo(ids) },
    { label: "Close other tabs", disabled: !others.length, run: () => closeWithUndo(others.map((x) => x.id)) },
    { label: "Close tabs to the right", disabled: !right.length, run: () => closeWithUndo(right.map((x) => x.id)) },
    { label: "Reopen closed tab", hint: hint("reopen_closed"), disabled: !app.s.recently_closed.length, run: () => send({ cmd: "reopen_closed" }) },
  ];
}

/** A new tab right after `t`, in the same group: opened first, then moved once its id shows up in the state. */
function newTabNextTo(t: Tab) {
  const before = new Set(app.s.tabs.map((x) => x.id));
  newTab();
  let tries = 0;
  const look = () => {
    const nt = app.s.tabs.find((x) => !before.has(x.id));
    if (nt) { const rest = app.s.tabs.filter((x) => x.id !== nt.id); send({ cmd: "move_tab", id: nt.id, index: rest.findIndex((x) => x.id === t.id) + 1, group_id: t.group_id }); }
    else if (tries++ < 40) setTimeout(look, 25);
  };
  setTimeout(look, 0);
}

/** Right-click on an empty part of the tab strip or the toolbar. */
export function barMenu(): MenuItem[] {
  const s = app.s.settings;
  return [
    { label: "New tab", icon: "plus", hint: hint("new_tab"), run: () => newTab() },
    { label: "New private tab", icon: "private", hint: hint("new_temp"), run: () => send({ cmd: "new_tab", mode: "temporary" }) },
    { label: "Reopen closed tab", icon: "undo", hint: hint("reopen_closed"), disabled: !app.s.recently_closed.length, run: () => send({ cmd: "reopen_closed" }) },
    { sep: true },
    { label: "Search tabs", icon: "search", hint: hint("search_tabs"), run: () => (ui.switcher = true) },
    { label: "Task manager", icon: "activity", hint: hint("task_manager"), run: () => (ui.tasks = true) },
    { sep: true },
    { label: "Show bookmarks bar", checked: s.show_bookmarks_bar !== false, hint: hint("toggle_bookmarks_bar"), run: () => send({ cmd: "set_settings", settings: { show_bookmarks_bar: s.show_bookmarks_bar === false } }) },
    { label: "Show memory use", checked: ui.memChip, run: () => setMemChip(!ui.memChip) },
  ];
}

export function newTabModeItems(): MenuItem[] {
  const act = app.s.tabs.find((t) => t.id === app.s.active_tab_id);
  return [
    { label: "New tab in this session", icon: "plus", disabled: !act, hint: hint("new_same"), run: () => act && send({ cmd: "new_tab", mode: "shared", session_id: act.session_id }) },
    { label: "New isolated tab", icon: "plus-session", run: () => send({ cmd: "new_tab", mode: "isolated" }) },
    { label: "New tab in session", icon: "user", sub: app.s.sessions.filter((s) => !s.temporary).map((s) => ({ label: s.name, swatch: s.color ?? "var(--dot-neutral)", run: () => send({ cmd: "new_tab", mode: "existing", session_id: s.id }) })) },
    { sep: true },
    { label: "New private tab", icon: "private", hint: hint("new_temp"), run: () => send({ cmd: "new_tab", mode: "temporary" }) },
  ];
}

export function sessionLabel(id: string) { return sessionOf(app.s, id)?.name ?? `Unknown ${acct}`; }

/** Bulk "navigate all to URL" with confirmation dialog. */
export function bulkNavigate(ids: string[]) {
  confirmDialog({
    title: `Open an address in ${ids.length} tabs`, message: "Every selected tab loads this address.",
    input: { value: "", placeholder: "https://…" }, confirm: "Open",
    onOk: (url) => ids.forEach((id) => send({ cmd: "navigate", id, url })),
  });
}

/** Set User-Agent for the given tabs (empty = clear). Highest precedence below tab net conditions. */
export function uaDialog(ids: string[]) {
  confirmDialog({
    title: `User agent for ${ids.length === 1 ? "this tab" : `${ids.length} tabs`}`, message: "Leave it empty to use the normal one.",
    input: { value: "", placeholder: "Mozilla/5.0 …" }, ua: true, confirm: "Apply",
    onOk: (ua) => send({ cmd: "set_user_agent", scope: "tabs", ids, user_agent: ua || null }),
  });
}
