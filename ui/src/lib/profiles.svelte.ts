import { app, openSettings } from "./store.svelte";
import { send } from "./ipc.svelte";
import { confirmDialog, ui, type MenuItem } from "./ui.svelte";
import { hint } from "./shortcuts";
import { look, shows } from "./edition";
import { uaName } from "./uas";
import type { Cmd, IconRule, Session, Tab } from "./types";

// Profiles (OD-028): sessions with tabs of their own. At most one is the secret one, which has a lock.
export const secretOf = (s?: Session) => s?.space?.secret ?? undefined;
export const isLocked = (s?: Session) => !!secretOf(s)?.locked;
export const secretProfile = () => app.s.sessions.find((s) => secretOf(s));
/** Every profile that is in use, the secret one last. A disabled one is only in Settings. */
export const profiles = () => app.s.sessions.filter((s) => s.space && !secretOf(s)?.disabled).sort((a, b) => +!!secretOf(a) - +!!secretOf(b));
/** The profile whose tabs are in front; undefined = the main ones. */
export const here = () => app.s.sessions.find((s) => s.space?.workspace_id === app.s.active_workspace_id);
/** The main tabs have a colour and a picture too (Settings.interface). */
export const mainFace = () => ({ color: look().main_color, avatar: look().main_avatar });
export const hereColour = () => here()?.color ?? look().main_color;
/** The accent of the interface: the one chosen for good, else the colour of the profile in front. */
export const accentNow = () => ((a) => (!a || a === "default" ? hereColour() : a))(app.s.settings.accent);
/** The profile of a tab that is shown among the main tabs. */
export function visitor(t: Tab): Session | undefined {
  const s = app.s.sessions.find((x) => x.id === t.session_id), p = s?.space ? s : app.s.sessions.find((x) => x.space && x.id === s?.home);
  return p && p.space!.workspace_id !== t.workspace_id ? p : undefined;
}

/** The main tabs or a profile, as shown in the toolbar. `news` = something new waits in one of its tabs. */
export interface Face { key: string; p?: Session; name: string; color: string | null; avatar?: string | null; lock: boolean; news: boolean }
const spaces = () => new Set(app.s.sessions.map((s) => s.space?.workspace_id).filter(Boolean));
export function hasNews(p?: Session): boolean {
  const own = spaces();
  return app.s.tabs.some((t) => t.news && (p ? t.workspace_id === p.space!.workspace_id : !own.has(t.workspace_id)));
}
/** Main and every profile. Nothing without a profile. */
export function faces(): Face[] {
  const l = profiles();
  if (!l.length) return [];
  return [{ key: "main", name: "Main", ...mainFace(), lock: false, news: hasNews() },
    ...l.map((p): Face => ({ key: p.id, p, name: p.name, color: p.color, avatar: p.space!.avatar, lock: isLocked(p), news: hasNews(p) }))];
}
export const ICON_RULES: [IconRule, string][] = [["always", "Always"], ["news", "Only with new messages"], ["never", "Never"]];
/** When the picture of a profile (none = Main) is in the toolbar. With many of them, most wait for news unless told otherwise. */
export const iconRule = (p?: Session): IconRule => (p ? p.space!.icon : look().main_icon) ?? (!p || secretOf(p) || profiles().length <= 3 ? "always" : "news");
export const setIconRule = (p: Session | undefined, show: IconRule) => send({ cmd: "profile_icon", id: p?.id ?? null, show });
/** The pictures in the toolbar now. A profile in front always has its own, so that one knows where one is and how to leave. While
    tabs are dragged, those that can take them are there too. */
export function shownFaces(): Face[] {
  const now = here();
  return faces().filter((f) => {
    if (f.p && f.p === now) return true;
    if (!shows("profiles")) return false;
    const r = iconRule(f.p);
    return r === "always" || (r === "news" && f.news) || (carry.ids.length > 0 && takesTabs(f.p, carry.ids));
  });
}
/** Right-click on a picture in the toolbar. */
export const iconMenu = (f: Face): MenuItem[] => [
  ...ICON_RULES.map(([v, l]): MenuItem => ({ label: { always: "Always show this picture", news: "Show it only with new messages", never: "Never show it" }[v] ?? l, checked: iconRule(f.p) === v, run: () => setIconRule(f.p, v) })),
  { sep: true },
  { label: "Pictures in the toolbar…", icon: "gear", run: () => openSettings("Profiles#Pictures in the toolbar") },
];
/** Tabs that are being dragged to another profile, and the one they are over. */
export const carry = $state<{ ids: string[]; over: string | null }>({ ids: [], over: null });
/** Tabs of a profile can go to the main ones and back, but not into another profile: its sign-ins are not theirs. */
export function takesTabs(p: Session | undefined, ids: string[]): boolean {
  const l = app.s.tabs.filter((t) => ids.includes(t.id));
  const own = (t: Tab) => app.s.sessions.find((s) => s.space && (s.id === t.session_id || s.id === app.s.sessions.find((x) => x.id === t.session_id)?.home));
  return l.length > 0 && l.every((t) => { const o = own(t); return !!o && (p ? o === p && !!visitor(t) : !visitor(t) && !t.locked); });
}
export function giveTabs(key: string, ids: string[]) { send({ cmd: "tabs_to_main", ids, main: key === "main" }); ui.selection = []; }

export function goProfile(p?: Session) {
  if (isLocked(p)) ui.pin = { what: "unlock", open: true };
  else send({ cmd: "profile_switch", id: p?.id ?? null });
}

/** The commands that Rust answers with `profile_result`. One at a time: a password takes a moment to check. */
type Asked = Extract<Cmd, { cmd: "profile_create" | "profile_update" | "profile_unlock" | "profile_disable" | "profile_password" }>;
let waiting: ((error: string | null) => void) | null = null;
/** Resolves to what went wrong, or null. */
export function ask(cmd: Asked): Promise<string | null> {
  if (waiting) return Promise.resolve("Flux is still checking the last answer. Try again in a moment.");
  return new Promise((done) => { waiting = (e) => { waiting = null; done(e); }; send(cmd); });
}
export const onProfileResult = (ok: boolean, error?: string | null) => waiting?.(ok ? null : error || "That did not work.");

export const LOCK_AFTER: [number, string][] = [[0, "Only when I lock it"], [1, "After 1 minute"], [5, "After 5 minutes"], [15, "After 15 minutes"], [30, "After 30 minutes"], [60, "After 1 hour"]];
export const PIN_NOTE = "While the profile is locked, its cookies, sign-ins and tabs are encrypted on this computer, and only the PIN opens them. Files you download are not. A forgotten PIN cannot be recovered: you can only delete the profile. A longer password is harder to guess.";

/** One line about it: its user agent when it has one, and how many tabs. */
export const profileInfo = (x: Session) => [x.user_agent ? `${uaName(x.user_agent, app.s.settings.user_agents)}${x.space?.ua_fixed ? ", for good" : ""}` : "", x.space?.notify ? "" : "No notifications", ((n) => (n === 1 ? "1 tab" : `${n} tabs`))(app.s.tabs.filter((t) => t.session_id === x.id).length)].filter(Boolean).join(" · ");
export function removeProfile(x: Session) {
  confirmDialog({ title: `Delete “${x.name}”?`, danger: true, confirm: "Delete", message: `Its tabs close. Its cookies, sign-ins and site data are deleted for good.${secretOf(x) ? "\n\nThe PIN is not needed for this, so that a forgotten one does not leave it here for ever." : ""}`, onOk: () => send({ cmd: "delete_session", id: x.id }) });
}

/** Where to go, and what can be done with the profile in front. */
export function profileMenu(): MenuItem[] {
  const now = here(), sec = secretProfile(), open = sec && !secretOf(sec)!.locked;
  return [
    { label: "Main", face: mainFace(), hint: hasNews() ? "New messages" : undefined, checked: !now ? true : undefined, run: () => goProfile() },
    ...profiles().map((p): MenuItem => ({ label: p.name, face: { name: p.name, color: p.color, avatar: p.space!.avatar, lock: isLocked(p) }, hint: [isLocked(p) && "Locked", hasNews(p) && "New messages"].filter(Boolean).join(", ") || undefined, checked: p === now ? true : undefined, run: () => goProfile(p) })),
    { sep: true },
    ...(open ? [{ label: `Lock ${sec.name} now`, icon: "lock", hint: hint("lock_profile"), run: () => send({ cmd: "profile_lock" }) }] : []),
    { label: `Edit ${now?.name ?? "Main"}…`, icon: "edit", run: () => (ui.profileEdit = now ? { id: now.id } : { main: true }) },
    { label: "New profile…", icon: "plus", run: () => (ui.profileEdit = {}) },
    { label: "Manage profiles…", icon: "gear", run: () => (ui.profiles = true) },
  ];
}

/** The rows for tabs of a profile, in the menu of a tab. */
export function profileTabItems(tabs: Tab[], many: string): MenuItem[] {
  const ids = tabs.map((t) => t.id), away = tabs.map(visitor), p = here();
  const own = p && tabs.every((t) => t.session_id === p.id || app.s.sessions.find((s) => s.id === t.session_id)?.home === p.id);
  if (own) return [{ label: "Bring to the main tabs" + many, icon: "popout", run: () => { send({ cmd: "tabs_to_main", ids, main: true }); ui.selection = []; } }, { sep: true }];
  if (!away.every((x) => x)) return [];
  return [{ label: (away.every((x) => x === away[0]) ? `Send back to ${away[0]!.name}` : "Send back to their profiles") + many, icon: "undo", run: () => { send({ cmd: "tabs_to_main", ids, main: false }); ui.selection = []; } }, { sep: true }];
}
/** A locked tab shows nothing of itself, so there is little one can do with it. */
export const lockedTabMenu = (t: Tab, close: () => void): MenuItem[] => [
  { label: "Unlock…", icon: "unlock", run: () => (ui.pin = { what: "unlock" }) },
  ...(visitor(t) ? [{ label: `Send back to ${visitor(t)!.name}`, icon: "undo", run: () => send({ cmd: "tabs_to_main", ids: [t.id], main: false }) }] : []),
  { sep: true },
  { label: "Close", icon: "x", run: close },
];
