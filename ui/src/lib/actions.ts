import { app, colourName, groupOf, isolatedOf, isolatedSessions, newTab, openSettings, PALETTE, sessionOf, tabTitle, visibleTabs } from "./store.svelte";
import { copyText, send } from "./ipc.svelte";
import { confirmDialog, dismissToast, setMemChip, toast, ui, type MenuItem } from "./ui.svelte";
import type { BarButton, ExtInfo, Group, Session, Tab, TabPicture } from "./types";
import { hint } from "./shortcuts";
import { here, isLocked, profiles, lockedTabMenu, profileTabItems, secretOf } from "./profiles.svelte";
import { BUTTONS, look, shows, dev, feat, acct } from "./edition";
import { uaName } from "./uas";
import { splitItems } from "./split.svelte";
import { DNS_SERVERS, dnsName, okServer } from "./dns";
import { pictureOf } from "./shots.svelte";

let batch = { n: 0, at: 0, id: 0 };
/** Close with an undo toast (reopen_closed once per closed tab); closes within 4s merge into one toast. */
export function closeWithUndo(ids: string[]) {
  if (!ids.length) return;
  // Tabs of the secret profile are not remembered, so there is nothing to undo.
  const kept = app.s.tabs.filter((t) => ids.includes(t.id) && !secretOf(sessionOf(app.s, t.session_id))).length;
  send({ cmd: "close_tabs", ids });
  ui.selection = [];
  const now = Date.now();
  if (now - batch.at < 4000) dismissToast(batch.id); else batch.n = 0;
  const n = (batch.n += kept);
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

/** Ctrl+G: the tabs become a group at once. Pressed again on the same tabs, the group is taken apart. */
export function groupNow(ids: string[]) {
  const tabs = app.s.tabs.filter((t) => ids.includes(t.id)), g = tabs[0]?.group_id;
  if (!tabs.length) return;
  ui.selection = [];
  if (g && tabs.every((t) => t.group_id === g)) return send({ cmd: "assign_group", ids, group_id: null });
  let n = 1;
  while (app.s.groups.some((x) => x.name === `Group ${n}`)) n++;
  send({ cmd: "create_group", name: `Group ${n}`, color: PALETTE[app.s.groups.length % PALETTE.length], tab_ids: ids });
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

/** Right-click on a group, in the tab strip or the sidebar. */
export function groupMenu(g: Group): MenuItem[] {
  const ids = app.s.tabs.filter((t) => t.group_id === g.id).map((t) => t.id);
  return [
    { label: g.collapsed ? "Expand" : "Collapse", run: () => send({ cmd: "update_group", id: g.id, collapsed: !g.collapsed }) },
    { label: "Rename…", icon: "edit", run: () => confirmDialog({ title: "Rename group", input: { value: g.name }, confirm: "Rename", onOk: (name) => send({ cmd: "update_group", id: g.id, name }) }) },
    { label: "Colour", icon: "paint", sub: PALETTE.map((c): MenuItem => ({ label: colourName(c), swatch: c, checked: c === g.color ? true : undefined, run: () => send({ cmd: "update_group", id: g.id, color: c }) })) },
    { label: "Reload all", icon: "reload", run: () => send({ cmd: "reload_tabs", ids }) },
    { label: "Put all to sleep", icon: "moon", run: () => send({ cmd: "tab_lifecycle", ids, action: "idle" }) },
    { sep: true },
    ungroupItem(g),
    { label: "Close group", icon: "x", run: () => closeWithUndo(ids) },
  ];
}
const ungroupItem = (g: Group): MenuItem => ({ label: "Ungroup", icon: "layers", run: () => send({ cmd: "delete_group", id: g.id, close_tabs: false }) });

export function renameTabDialog(t: Tab) {
  confirmDialog({
    title: "Rename tab", message: "Only changes the label here. Leave empty to restore the page title.",
    input: { value: t.custom_title ?? tabTitle(t) }, confirm: "Rename",
    onOk: (v) => send({ cmd: "rename_tab", id: t.id, title: v === t.title ? null : v }),
  });
}

let anchor = "";
/** A click on a tab in a list of tabs. Shift selects everything from the tab in front (or the last one picked) to this one,
 *  Ctrl adds or removes this one, and a plain click shows it. */
export function pickTab(e: MouseEvent, t: Tab, list: Tab[]) {
  const ids = list.map((x) => x.id), front = app.s.active_tab_id ?? t.id;
  const had = ui.selection.filter((i) => ids.includes(i)), ctrl = e.ctrlKey || e.metaKey;
  if (e.shiftKey) {
    if (!had.length || !ids.includes(anchor)) anchor = ids.includes(front) ? front : t.id;
    const a = ids.indexOf(anchor), b = ids.indexOf(t.id), run = ids.slice(Math.min(a, b), Math.max(a, b) + 1);
    ui.selection = ctrl ? [...new Set([...had, ...run])] : run;
  } else if (ctrl) {
    const from = had.length || !ids.includes(front) ? had : [front];
    ui.selection = from.includes(t.id) ? from.filter((i) => i !== t.id) : [...from, t.id];
    anchor = t.id;
  } else {
    ui.selection = [];
    send({ cmd: "activate_tab", id: t.id });
  }
}

export const targetIds = (t: Tab) => (ui.selection.includes(t.id) ? [...ui.selection] : [t.id]);

const ASLEEP = ["suspended", "unloaded", "frozen", "idle", "trimmed"];

/** A tab in a session of its own: no cookies or sign-ins from any other tab. A profile has one session for all its tabs. */
export function newIsolated(url?: string) {
  const open = () => send({ cmd: "new_tab", mode: "isolated", url });
  if (here()) toast("Isolated tabs open among the main tabs, not in a profile.");
  else if (feat("isolated_accounts")) open();
  else toast("Isolated tabs are off.", "info", { label: "Turn on and open", run: () => { send({ cmd: "set_settings", settings: { isolated_tabs: true } }); open(); } });
}
/** The same page again in a session of its own. */
export const openIsolated = (t: Tab) => newIsolated(t.url);

/** Isolated tabs are among the main tabs, also when one is asked for in a profile. */
export const goMain = () => { if (here()) send({ cmd: "profile_switch", id: null }); };
/** Back to what this session has open, else its website again, signed in as before. */
export function openSession(x: Session) {
  if (!app.s.tabs.some((t) => t.session_id === x.id)) goMain();
  const last = app.s.tabs.filter((t) => t.session_id === x.id).sort((a, b) => b.last_active_at - a.last_active_at)[0];
  send(last ? { cmd: "activate_tab", id: last.id } : { cmd: "new_tab", mode: "existing", session_id: x.id, url: x.site ?? undefined });
}
export function deleteSessions(l: Session[]) {
  const n = app.s.tabs.filter((t) => l.some((x) => x.id === t.session_id)).length;
  confirmDialog({ title: l.length === 1 ? `Delete “${l[0].name}”?` : `Delete ${l.length} isolated sessions?`, danger: true, confirm: "Delete",
    message: `${l.length > 1 ? `${l.map((x) => x.name).join(", ")}. ` : ""}${n ? `${n === 1 ? "1 tab closes" : `${n} tabs close`}. ` : ""}Cookies, sign-ins and site data are deleted for good.`,
    onOk: () => l.forEach((x) => send({ cmd: "delete_session", id: x.id })) });
}
/** The session of all normal tabs: its connection, user agent and data. */
export const normalMenu = (more: MenuItem[] = []): MenuItem[] => {
  const x = app.s.sessions.find((s) => !s.temporary && !s.space && !s.home);
  return x ? [{ label: "Normal tabs: connection…", icon: "sliders", run: () => (ui.sessionEdit = x.id) }, ...more] : more;
};
/** What one can do with the session of an isolated tab: the same in the toolbar and in the sidebar. */
export function sessionMenu(x: Session, more: MenuItem[] = []): MenuItem[] {
  // The tab in front may have a DNS server of its own, which its next tab keeps.
  const act = app.s.tabs.find((t) => t.id === app.s.active_tab_id), front = act && isolatedOf(act) === x ? act : undefined;
  return [
    { label: `New tab in ${x.name}`, icon: "plus", hint: front && hint("new_same"), run: () => { goMain(); send({ cmd: "new_tab", mode: "existing", session_id: front?.session_id ?? x.id }); } },
    ...(x.site && !here() ? [{ label: `Another account on ${x.site}`, icon: "plus-session", run: () => newIsolated(x.site!) }] : []),
    ...more, { sep: true },
    { label: "Name, colour and connection…", icon: "edit", run: () => (ui.sessionEdit = x.id) },
    { label: "Clear its data…", icon: "eraser", run: () => confirmDialog({ title: `Clear data for “${x.name}”?`, danger: true, confirm: "Clear data",
      message: "Removes its cookies, site data and cache. Its tabs stay open and are signed out.", onOk: () => send({ cmd: "clear_session_data", id: x.id }) }) },
    { label: "Delete…", icon: "trash", run: () => deleteSessions([x]) },
  ];
}

/** The Developer Mode part of the tab menu: only what is switched on. */
function devTabItems(t: Tab, ids: string[], sfx: string, web: boolean): MenuItem[] {
  const picked = app.s.tabs.filter((x) => ids.includes(x.id));
  const items: MenuItem[] = [
    ...(web && feat("isolated_accounts") ? [...(isolatedOf(t) ? [{ label: `New tab in ${isolatedOf(t)!.name}`, icon: "isolated", run: () => send({ cmd: "new_tab", mode: "existing", session_id: t.session_id, group_id: t.group_id ?? undefined }) }] : []),
      ...(here() ? [] : [{ label: "Open page in an isolated tab", icon: "plus-session", run: () => openIsolated(t) }])] : []),
    ...(feat("per_tab_ua") ? [{ label: "User agent…" + sfx, icon: "idcard", run: () => uaDialog(ids) },
      ...(picked.some((x) => x.user_agent) ? [{ label: "Clear user agent" + sfx, icon: "x", run: () => clearUa(ids) }] : [])] : []),
    ...(feat("per_tab_dns") ? [{ label: "DNS server" + sfx, icon: "server", sub: dnsItems(ids) }] : []),
    ...(web && feat("responsive_toolbar") ? [{ label: "Emulate device…" + sfx, icon: "device", run: () => { ui.deviceIds = ids; ui.device = true; } }] : []),
    ...(web && dev.on && feat("devtools_shortcut") ? [{ label: "Open DevTools", icon: "code", hint: hint("devtools"), run: () => send({ cmd: "devtools", id: t.id }) }] : []),
  ];
  return items.length ? [...items, { sep: true }] : [];
}

const clearUa = (ids: string[]) => send({ cmd: "set_user_agent", scope: "tabs", ids, user_agent: null });
/** Menu of the user agent mark on a tab. */
export const uaItems = (t: Tab): MenuItem[] => [
  { label: uaName(t.user_agent, app.s.settings.user_agents), disabled: true },
  { label: "Change user agent…", icon: "idcard", run: () => uaDialog([t.id]) },
  { label: "Clear user agent", icon: "x", run: () => clearUa([t.id]) },
];

function setDns(ids: string[], server: string | null) {
  const was = app.s.tabs.filter((t) => ids.includes(t.id)).map((t) => ({ id: t.id, dns: sessionOf(app.s, t.session_id)?.dns_server ?? null }));
  if (was.every((x) => x.dns === server)) return;
  send({ cmd: "set_tab_dns", ids, server });
  const priv = app.s.tabs.filter((t) => ids.includes(t.id)).every((t) => sessionOf(app.s, t.session_id)?.temporary);
  toast(priv ? (server ? `This private tab asks ${dnsName(server)} now. It starts fresh.` : "This private tab uses the normal DNS server again. It starts fresh.") : server ? `This tab asks ${dnsName(server)} now. It has cookies and sign-ins of its own.` : "This tab uses the normal DNS server again, with your usual sign-ins.", "info",
    { label: "Undo", run: () => was.forEach((x) => send({ cmd: "set_tab_dns", ids: [x.id], server: x.dns })) });
}
/** Another DNS server for these tabs. It belongs to a whole browser process, so they get one of their own. */
export function dnsItems(ids: string[]): MenuItem[] {
  const now = app.s.tabs.filter((t) => ids.includes(t.id)).map((t) => sessionOf(app.s, t.session_id)?.dns_server ?? "");
  const row = (label: string, server: string): MenuItem => ({ label, checked: now.every((x) => x === server), run: () => setDns(ids, server || null) });
  const own = [...new Set(now)].filter((x) => x && !DNS_SERVERS.some((k) => k[0] === x));
  return [row("As in other tabs", ""), { sep: true }, ...DNS_SERVERS.map(([v, n]) => row(n, v)), ...own.map((x) => row(dnsName(x), x)), { sep: true },
    { label: "Another server…", icon: "edit", run: () => confirmDialog({
      title: "DNS server for this tab", message: "The DNS-over-HTTPS address from your provider. The tab opens again with cookies and sign-ins of its own.",
      input: { value: own[0] ?? "", placeholder: "https://dns.example.com/dns-query" }, confirm: "Use",
      onOk: (v) => (okServer(v) ? setDns(ids, v) : toast("That is not a DNS-over-HTTPS address. It starts with https://", "error")) }) }];
}

/** A colour behind the icon of the site, for icons that are as dark or as light as the tab. */
function plateItems(picked: Tab[], ids: string[]): MenuItem[] {
  const row = (label: string, color: string | null): MenuItem => ({ label, swatch: color ?? undefined, checked: picked.every((t) => (t.icon_background ?? null) === color) || undefined, run: () => { send({ cmd: "tab_icon_background", ids, color }); ui.selection = []; } });
  return [row("None", null), { sep: true }, row("White", "#ffffff"), row("Black", "#16181d"), ...PALETTE.map((c) => row(colourName(c), c))];
}

/** The same page as another kind of tab: normal, private, isolated or of a profile. */
function convertItems(picked: Tab[], ids: string[]): MenuItem[] {
  const main = app.s.sessions.find((s) => !s.temporary && !s.space && !s.home), of = (t: Tab) => sessionOf(app.s, t.session_id);
  const go = (mode: "main" | "temporary" | "isolated" | "existing", session_id?: string) => () => { send({ cmd: "tab_convert", ids, mode, session_id }); ui.selection = []; };
  const row = (label: string, now: boolean, run: () => void, swatch?: string): MenuItem => ({ label, swatch, checked: now, disabled: now, run });
  const site = (x: Session) => +picked.some((t) => { try { return new URL(t.url).host.replace(/^www\./, "") === x.site; } catch { return false; } });
  const iso = feat("isolated_accounts") ? isolatedSessions().sort((a, b) => site(b) - site(a) || a.name.localeCompare(b.name, undefined, { numeric: true })) : [];
  const to = (x: Session) => row(x.name, picked.every((t) => t.session_id === x.id), go("existing", x.id), x.color ?? "var(--dot-neutral)");
  const own = profiles().filter((p) => !isLocked(p));
  return [
    row("Normal tab", picked.every((t) => t.session_id === main?.id), go("main")),
    row("Private tab", picked.every((t) => !!of(t)?.temporary), go("temporary")),
    ...(feat("isolated_accounts") ? [{ label: "New isolated tab", run: go("isolated") }] : []),
    ...(iso.length ? [{ sep: true }, ...iso.map(to)] : []),
    ...(own.length ? [{ sep: true }, ...own.map(to)] : []),
    { sep: true }, { label: "The page loads again", disabled: true },
  ];
}

/** What Ctrl+Tab, the hover card and the lists show of these tabs. */
function pictureItems(picked: Tab[], ids: string[]): MenuItem[] {
  const usual = pictureOf({ ...picked[0], picture: null });
  const row = (label: string, show: TabPicture | null): MenuItem => ({ label, checked: picked.every((t) => (t.picture ?? null) === show), run: () => send({ cmd: "tab_picture", ids, show }) });
  return [row("Show", "show"), row("Blur", "blur"), row("Hide", "hide"), { sep: true }, row(picked.length > 1 ? "Default" : `Default (${{ show: "show", blur: "blur", hide: "hide" }[usual]})`, null)];
}

/** How long a tab may stay in the background before it is put to sleep. */
function sleepItems(picked: Tab[], ids: string[]): MenuItem[] {
  const now = (t: Tab) => (t.keep_awake ? 0 : t.sleep_after ?? null);
  const row = (label: string, minutes: number | null): MenuItem => ({ label, checked: picked.every((t) => now(t) === minutes), run: () => send({ cmd: "tab_sleep", ids, minutes }) });
  return [row("Stay active", 0), { sep: true }, row("After 5 minutes", 5), row("After 15 minutes", 15), row("After 30 minutes", 30), row("After 1 hour", 60), row("After 3 hours", 180), { sep: true }, row("As set in Settings", null)];
}

const hostOf = (url?: string) => { try { const u = new URL(url ?? ""); return /^https?:$/.test(u.protocol) ? u.hostname.replace(/^www\./, "") : ""; } catch { return ""; } };
/** Whether an extension is meant for the page of this tab: any, unless websites were chosen for it (as `meant_for` in ext/sites.rs). */
export function forSite(e: ExtInfo, t?: Tab | null): boolean {
  const h = hostOf(t?.url);
  return !e.sites.length || !!t?.url.startsWith(`chrome-extension://${e.id}/`) || (!!h && e.sites.some((s) => h === s || h.endsWith("." + s)));
}
/** On which websites an extension works, from the page in front. */
function siteItems(e: ExtInfo): MenuItem[] {
  const t = app.s.tabs.find((t) => t.id === app.s.active_tab_id), s = t && sessionOf(app.s, t.session_id);
  // The choice is kept outside the private session or the lock, so a website of these is not offered.
  const h = !s || s.temporary || secretOf(s) ? "" : hostOf(t?.url), on = e.sites.includes(h);
  const set = (sites: string[]) => () => send({ cmd: "ext_set_sites", id: e.id, sites });
  return [
    { label: "Every website", checked: !e.sites.length, run: set([]) },
    ...(h ? [{ label: e.sites.length && !(on && e.sites.length === 1) ? h : `Only ${h}`, checked: on, run: set(on ? e.sites.filter((x) => x !== h) : [...e.sites, h]) }] : []),
    { sep: true },
    { label: "Choose websites…", icon: "globe", run: () => openSettings("Extensions") },
  ];
}

/** Sessions an extension can take its data into: not Main, not private, not locked. */
export const copyTargets = () => { const s = app.s.sessions.filter((s) => !s.temporary && !s.home && !isLocked(s)); const m = s.find((x) => !x.space); return s.filter((x) => x !== m); };
export function copyExt(e: ExtInfo, s: { id: string; name: string }) {
  confirmDialog({ title: `Copy “${e.name}” from Main?`, message: `Its settings and sign-in in Main replace what it has saved in ${s.name}. A password manager may still ask for its master password.`, confirm: "Copy", onOk: () => send({ cmd: "ext_copy_data", id: e.id, session_id: s.id }) });
}
export function revokeExt(e: ExtInfo, s: { id: string; name: string }) {
  confirmDialog({ title: `Revoke “${e.name}” in ${s.name}?`, message: `Everything it has saved in ${s.name} is deleted, and it is signed out there. Main keeps its sign-in.`, confirm: "Revoke", onOk: () => send({ cmd: "ext_revoke_data", id: e.id, session_id: s.id }) });
}
/** For the session in front, when that is allowed and it is not Main. */
function copyItem(e: ExtInfo): MenuItem[] {
  const t = app.s.tabs.find((t) => t.id === app.s.active_tab_id), own = t && sessionOf(app.s, t.session_id);
  const s = own && copyTargets().find((x) => x.id === (own.home ?? own.id));
  if (s && e.copied.includes(s.id)) return [{ label: "Revoke the copy from Main…", icon: "x", disabled: !e.enabled, run: () => revokeExt(e, s) }];
  return app.s.settings.ext_share && s && !e.off_sessions.includes(s.id) ? [{ label: "Copy sign-in and settings from Main…", icon: "copy", disabled: !e.enabled, run: () => copyExt(e, s) }] : [];
}

/** Everything one can do with an extension, for its icon and for the list. */
export function extItems(e: ExtInfo): MenuItem[] {
  return [
    ...(e.has_options ? [{ label: "Options", icon: "sliders", disabled: !e.enabled, run: () => send({ cmd: "ext_options", id: e.id }) }] : []),
    { label: "Show in toolbar", checked: e.pinned, run: () => send({ cmd: "ext_pin", id: e.id, pinned: !e.pinned }) },
    { label: "Works on", icon: "globe", sub: siteItems(e) },
    ...copyItem(e),
    { label: "Reload", icon: "reload", disabled: !e.enabled, run: () => send({ cmd: "ext_reload", id: e.id }) },
    { label: "Turned on", checked: e.enabled, run: () => send({ cmd: "ext_set_enabled", id: e.id, enabled: !e.enabled }) },
    ...(e.source === "store" ? [{ label: "View in Chrome Web Store", icon: "globe", run: () => newTab(`https://chromewebstore.google.com/detail/${e.id}`) }] : []),
    { label: "Manage extensions", icon: "puzzle", run: () => openSettings("Extensions") },
    { sep: true },
    { label: "Remove…", icon: "trash", danger: true, run: () => removeExt(e) },
  ];
}
export function removeExt(e: ExtInfo) {
  confirmDialog({ title: `Remove “${e.name}”?`, message: "Its saved data is deleted too.", danger: true, confirm: "Remove", onOk: () => send({ cmd: "ext_remove", id: e.id }) });
}

export function tabMenu(t: Tab): MenuItem[] {
  if (t.locked) return lockedTabMenu(t, () => send({ cmd: "close_tabs", ids: [t.id] }));
  const ids = targetIds(t);
  const many = ids.length > 1;
  const sfx = many ? ` (${ids.length})` : "";
  const picked = app.s.tabs.filter((x) => ids.includes(x.id));
  const strip = visibleTabs(app.s), at = strip.indexOf(t);
  const g = groupOf(app.s, t.group_id);
  const web = picked.some((x) => /^https?:/i.test(x.url));
  const muted = picked.every((x) => x.muted), pinned = picked.every((x) => x.pinned), bare = picked.every((x) => x.icon_only);
  const others = strip.filter((x) => !ids.includes(x.id) && !x.pinned), right = strip.slice(at + 1).filter((x) => !ids.includes(x.id) && !x.pinned);
  return [
    { label: "New tab to the right", icon: "plus", run: () => newTabNextTo(t) },
    { sep: true },
    ...profileTabItems(picked, sfx),
    { label: "Reload" + sfx, hint: many ? undefined : hint("reload"), icon: "reload", run: () => send({ cmd: "reload_tabs", ids }) },
    { label: "Duplicate" + sfx, hint: many ? undefined : hint("duplicate"), icon: "copy", run: () => send({ cmd: "duplicate_tabs", ids }) },
    { label: (pinned ? "Unpin" : "Pin") + sfx, hint: many ? undefined : hint("pin"), icon: "pin", run: () => { send({ cmd: "pin_tabs", ids, pinned: !pinned }); ui.selection = []; } },
    ...(app.s.settings.tab_mode === "dots" || pinned ? [] : [{ label: (bare ? "Show the title" : "Show icon only") + sfx, icon: "icononly", run: () => { send({ cmd: "icon_tabs", ids, icon_only: !bare }); ui.selection = []; } }]),
    { label: (muted ? "Unmute" : "Mute") + sfx, hint: many ? undefined : hint("mute"), icon: muted ? "speaker" : "muted", run: () => send({ cmd: "mute_tabs", ids, muted: !muted }) },
    ...(many ? [] : [{ label: "Rename…", icon: "edit", run: () => renameTabDialog(t) }]),
    ...(picked.some((x) => x.favicon) ? [{ label: "Icon background" + sfx, icon: "paint", sub: plateItems(picked, ids) }] : []),
    ...(picked.every((x) => /^(https?:|about:blank$)/i.test(x.url) && !secretOf(sessionOf(app.s, x.session_id))) ? [{ label: "Convert tab to" + sfx, icon: "swap", sub: convertItems(picked, ids) }] : []),
    { label: "Picture in previews" + sfx, icon: "eye", sub: pictureItems(picked, ids) },
    ...splitItems(t, ids),
    { label: "Add to group", icon: "layers", sub: groupItems(ids, true).slice(0, -1) },
    ...(g ? [{ label: "Remove from group" + sfx, run: () => { send({ cmd: "assign_group", ids, group_id: null }); ui.selection = []; } }, { ...ungroupItem(g), label: `Ungroup “${g.name}”`, icon: undefined }] : []),
    { sep: true },
    ...(web ? [
      ...(picked.some((x) => ASLEEP.includes(x.state)) ? [{ label: "Wake up" + sfx, icon: "play", run: () => send({ cmd: "tab_lifecycle", ids, action: "wake" }) }]
        : [{ label: "Put to sleep" + sfx, icon: "moon", run: () => send({ cmd: "tab_lifecycle", ids, action: "idle" }) }]) as MenuItem[],
      ...(dev.on ? [{ label: "Pause scripts" + sfx, icon: "pause", run: () => send({ cmd: "tab_lifecycle", ids, action: "freeze" }) }] : []) as MenuItem[],
      { label: "Sleep timer" + sfx, icon: "clock", sub: sleepItems(picked, ids) },
      { sep: true },
    ] : []),
    ...devTabItems(t, ids, sfx, web),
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

export const toggleButton = (b: BarButton) => {
  const { hidden } = look();
  send({ cmd: "set_settings", settings: { interface: { hidden: hidden.includes(b) ? hidden.filter((x) => x !== b) : [...hidden, b] } } });
};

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
    { label: "Buttons", icon: "sliders", sub: BUTTONS.filter((b) => b.needs?.() ?? true).map((b) => ({ label: b.label, checked: shows(b.key), run: () => toggleButton(b.key) })) },
    { label: "Customise the window…", icon: "paint", run: () => openSettings("Appearance") },
  ];
}

/** Right-click where nothing has a menu of its own: the new tab page, Settings, a panel. */
export function anyMenu(first: MenuItem[] = []): MenuItem[] {
  const sel = String(getSelection() ?? "").trim();
  return [
    ...(sel ? [{ label: "Copy", icon: "copy", hint: "Ctrl+C", run: () => void copyText(sel) }, { sep: true }] : []),
    { label: "New tab", icon: "plus", hint: hint("new_tab"), run: () => newTab() },
    { label: "New private tab", icon: "private", hint: hint("new_temp"), run: () => send({ cmd: "new_tab", mode: "temporary" }) },
    { label: "Reopen closed tab", icon: "undo", hint: hint("reopen_closed"), disabled: !app.s.recently_closed.length, run: () => send({ cmd: "reopen_closed" }) },
    { sep: true },
    ...first,
    { label: "Settings", icon: "gear", run: () => openSettings() },
  ];
}

export function newTabModeItems(): MenuItem[] {
  const on = feat("isolated_accounts"), act = app.s.tabs.find((t) => t.id === app.s.active_tab_id), iso = act && isolatedOf(act);
  // By website. Numbered ones of older versions are in the sidebar only: nobody can tell them apart here.
  const known = isolatedSessions().filter((x) => x.site || !/^(Session|Isolated tab)( \d+)?$/.test(x.name)).sort((a, b) => a.name.localeCompare(b.name, undefined, { numeric: true }));
  return [
    { label: "New tab", icon: "plus", hint: hint("new_tab"), run: () => newTab() },
    ...(on && !here() ? [{ label: "New isolated tab", icon: "plus-session", hint: "Ctrl+Click", run: () => newIsolated() }] : []),
    ...(iso ? [{ label: `New tab in ${iso.name}`, icon: "isolated", hint: hint("new_same"), run: () => send({ cmd: "new_tab", mode: "existing", session_id: act!.session_id }) }] : []),
    ...(on && known.length ? [{ label: "Isolated websites", icon: "isolated", sub: known.map((x) => ({ label: x.name, swatch: x.color ?? "var(--dot-neutral)", run: () => openSession(x) })) }] : []),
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
  const now = [...new Set(app.s.tabs.filter((t) => ids.includes(t.id)).map((t) => t.user_agent ?? ""))];
  confirmDialog({
    title: `User agent for ${ids.length === 1 ? "this tab" : `${ids.length} tabs`}`, message: "Leave it empty to use the normal one.",
    input: { value: now.length === 1 ? now[0] : "", placeholder: "Mozilla/5.0 …" }, ua: true, confirm: "Apply",
    onOk: (ua) => send({ cmd: "set_user_agent", scope: "tabs", ids, user_agent: ua || null }),
  });
}
