import type { Bookmark, Group, HistoryEntry, Session, State, Tab } from "./types";
import { send } from "./ipc.svelte";
import { ui } from "./ui.svelte";

const empty: State = {
  workspaces: [], active_workspace_id: "", groups: [], tabs: [], sessions: [], active_tab_id: null,
  recently_closed: [],
  settings: {
    theme: "system", tab_mode: "normal", default_session_mode: "shared", perf_mode: "balanced", https_upgrade: true,
    max_live_webviews: 8, suspend_after_min: 15, dot_size: 8, group_line_px: 2,
    search_url: "",
  },
  metrics: { app_mem_mb: null, browser_mem_mb: null, live_webviews: 0 },
};

/** Single source of truth: what a `state` snapshot from Rust changes is replaced (`takeState`). */
export const app = $state<{ s: State }>({ s: empty });
/** The two lists that can be long. Always replaced whole, so they need no watching of each entry. */
class Lists { history = $state.raw<HistoryEntry[]>([]); bookmarks = $state.raw<Bookmark[]>([]); }
export const lists = new Lists();

function same(a: unknown, b: unknown): boolean {
  if (a === b) return true;
  if (typeof a !== "object" || typeof b !== "object" || !a || !b || Array.isArray(a) !== Array.isArray(b)) return false;
  const x = a as Record<string, unknown>, y = b as Record<string, unknown>, keys = Object.keys(x);
  return keys.length === Object.keys(y).length && keys.every((k) => k in y && same(x[k], y[k]));
}

/** A snapshot from Rust. What is equal keeps its object, so only what shows a change is drawn again. `stale`: not in this snapshot. */
export function takeState(next: State, stale: string[]) {
  const s = app.s as unknown as Record<string, unknown>, n = next as unknown as Record<string, unknown>;
  for (const k of Object.keys(s)) if (!(k in n) && !stale.includes(k)) delete s[k];
  const old = new Map(app.s.tabs.map((t) => [t.id, t]));
  next.tabs = next.tabs.map((t) => { const o = old.get(t.id); return o && same(o, t) ? o : t; });
  for (const k of Object.keys(n)) {
    if (stale.includes(k)) continue;
    if (k === "history" || k === "bookmarks") (lists as unknown as Record<string, unknown>)[k] = n[k] ?? [];
    // Settings always: a control that Rust did not accept goes back to what holds.
    else if (k === "settings" || !same(s[k], n[k])) s[k] = n[k];
  }
}

export const PALETTE = ["#5b8def", "#8b6cf0", "#e0699a", "#e5654f", "#f26b21", "#e8a23a", "#5bb26a", "#2fa8a0", "#8a93a3"];

const COLOURS = ["Blue", "Violet", "Pink", "Red", "Orange", "Amber", "Green", "Teal", "Grey"];
export const colourName = (c: string) => COLOURS[PALETTE.indexOf(c)] ?? "Custom";

/** Tabs of the active workspace in display order: pinned first (stable), rest in strip order. */
export function visibleTabs(s: State): Tab[] {
  const t = s.tabs.filter((x) => x.workspace_id === s.active_workspace_id);
  return [...t.filter((x) => x.pinned), ...t.filter((x) => !x.pinned)];
}
export const sessionOf = (s: State, id: string): Session | undefined => s.sessions.find((x) => x.id === id);
export const groupOf = (s: State, id: string | null): Group | undefined => (id ? s.groups.find((x) => x.id === id) : undefined);
export const activeTab = (s: State): Tab | undefined => s.tabs.find((t) => t.id === s.active_tab_id);
/** The pages of Flux itself, each in a tab (`own_page` in browser.rs): title and icon. */
export const OWN = { "about:settings": ["Settings", "gear"], "about:downloads": ["Downloads", "download"], "about:sessions": ["Sessions", "layers"] } as const;
export const ownPage = (u?: string) => (u && Object.hasOwn(OWN, u) ? OWN[u as keyof typeof OWN] : undefined);
/** The icon of a tab without one of its website. */
export const pageIcon = (u?: string) => ownPage(u)?.[1] ?? (u?.startsWith("file:") ? "file" : "globe");
/** Pages the chrome draws itself: the start page and those of Flux. They have no native view. */
export const isChromePage = (u?: string) => !u || u === "about:blank" || !!ownPage(u);
/** Only a tab that is actually loading shows the indicator. A restored tab that has not been opened yet is idle, not loading. */
export const isBusy = (t?: Tab) => !!t && !isChromePage(t.url) && t.state === "loading";
/** What an agent is doing with a tab, for the lock mark. */
export const agentMark = (id: string | undefined) => (id ? app.s.agent?.tabs?.[id] : undefined);
/** The mark in words, with the name of the agent. */
export const agentSays = (id: string) => { const m = agentMark(id), n = app.s.agent?.names?.[id] ?? "An agent"; return m === "working" ? `${n} is working in this tab` : m ? `You took this tab over from ${n === "An agent" ? "an agent" : n}` : ""; };
export const AGENT_NOTE = { working: "An agent is controlling this tab", paused: "You took this tab over from an agent" };
export const tabTitle = (t: Tab) => t.locked ? "Locked tab" : t.custom_title || (isChromePage(t.url) ? (ownPage(t.url)?.[0] ?? "New tab") : t.title || t.url);
const isMain = (x: Session) => !x.temporary && !x.space && !x.home;
/** The session of an isolated tab; undefined for every other tab. Also when isolated tabs were switched off meanwhile. */
export const isolatedOf = (t: Tab): Session | undefined => {
  const own = t.locked ? undefined : sessionOf(app.s, t.session_id);
  const x = own?.home ? sessionOf(app.s, own.home) : own; // with a DNS server of its own it belongs to the session it came from
  return x && isMain(x) && x !== app.s.sessions.find(isMain) ? x : undefined;
};
/** Every session of isolated tabs: all but the main one, private tabs, profiles and those made for a DNS server. */
export const isolatedSessions = (): Session[] => app.s.sessions.filter(isMain).slice(1);
/** The front page of the website an isolated session belongs to (a host, with its port). */
export const siteUrl = (site: string) => `${/^(localhost|127\.|\[|[^/]*:\d+$)/.test(site) ? "http" : "https"}://${site}/`;
/** An icon that did not load (an address kept by an older version) makes room for the globe. */
const failed = $state<Record<string, true>>({});
export const iconFails = (e: Event) => { failed[(e.currentTarget as Element).getAttribute("src") ?? ""] = true; };
export const siteIcon = (icon?: string | null) => (icon && !failed[icon] ? icon : undefined);
/** The colour the user put behind the icon of a tab, a little wider than the icon. */
export const iconPlate = (t: Tab) => (t.icon_background ? `background:${t.icon_background};box-shadow:0 0 0 2px ${t.icon_background};border-radius:2px` : undefined);
export const hostOf = (u: string) => { try { return new URL(u).host || u; } catch { return u; } };

/** A new tab is a normal one, whichever tab is in front. Isolated only when asked for (`newIsolated`). */
export function newTab(url?: string) {
  send({ cmd: "new_tab", url, mode: "shared" });
}

/** Settings, in front already or not: it shows the asked section itself. */
export function openSettings(sec?: string) {
  if (sec) ui.settingsSec = sec;
  openOwn("about:settings");
}
/** A page of Flux opens as a tab, like a web page. One that is open is focused instead of a second one. */
export function openOwn(url: keyof typeof OWN) {
  const a = activeTab(app.s);
  if (a?.url === url) return;
  const t = visibleTabs(app.s).find((x) => x.url === url);
  if (t) send({ cmd: "activate_tab", id: t.id });
  else if (a && a.url === "about:blank" && !sessionOf(app.s, a.session_id)?.temporary) send({ cmd: "navigate", id: a.id, url });
  else send({ cmd: "new_tab", url, mode: "shared" });
}
