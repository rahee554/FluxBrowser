// Rust -> UI cookie messages for the developer dock (docs/NETWORK.md).
import type { Cookie, HeldItem, NetDetail, NetEntry, Msg, NetPreset, NetRule, PastItem } from "./types";
import { dock } from "./dock.svelte";
import { onToolMsg, tools } from "./tools.svelte";
import { api, onAnswer } from "./api.svelte";
import { feat } from "./edition";
export { dock, persistDock, toggleDock, type DockTab, type DockPos } from "./dock.svelte";

// The fields are replaced as a whole, so each one is state (a raw object would not notice it).
export const net = new (class {
  cookies = $state.raw<Record<string, Cookie[]>>({}); // by session_id
  /** Recorded requests by tab, oldest first. */ seen = $state.raw<Record<string, NetEntry[]>>({});
  detail = $state.raw<NetDetail | null>(null);
})();
/** As many as Rust keeps. */
const RING = 2000;
function more(tab: string, entries: NetEntry[]) {
  const all = new Map((net.seen[tab] ?? []).map((e) => [e.req_id, e]));
  for (const e of entries) all.set(e.req_id, e);
  net.seen = { ...net.seen, [tab]: [...all.values()].slice(-RING) };
}

/** The interceptor, by tab. */
export interface Watch { on: boolean; pattern: string | null; responses: boolean; all: boolean; items: HeldItem[]; log: PastItem[] }
export type Resent = Omit<Extract<Msg, { type: "net_resent" }>, "type">;
export type HeldDetail = Omit<Extract<Msg, { type: "net_held_detail" }>, "type">;
export const icpt = new (class { tabs = $state.raw<Record<string, Watch>>({}); detail = $state.raw<HeldDetail | null>(null); resent = $state.raw<Resent | null>(null); })();

/** A rule to finish in the rules panel: made from a request, or a ready-made one. */
export const draft = new (class { rule = $state.raw<Pick<NetRule, "pattern" | "action"> | null>(null); })();
export function makeRule(rule: Pick<NetRule, "pattern" | "action">) { draft.rule = rule; dock.tab = "rules"; }

/** A tool that was switched off keeps nothing in memory. */
export function dropOff() {
  if (!feat("network_console_panels")) { net.seen = {}; net.detail = null; }
  if (!feat("cookie_tools")) net.cookies = {};
  if (!feat("interceptor")) { icpt.tabs = {}; icpt.detail = null; icpt.resent = null; }
  if (!feat("page_tools")) Object.assign(tools, { result: null, check: null, servers: null, compare: null, speed: null, moment: null, points: null, asks: null, picking: null, picked: null });
  if (!feat("agent_control")) tools.agents = null;
  if (!feat("api_client")) { api.answer = null; api.past = []; }
}

/** Forget what waited in tabs that are gone. */
export function dropWatch(ids: Set<string>) {
  if (Object.keys(icpt.tabs).some((i) => !ids.has(i))) icpt.tabs = Object.fromEntries(Object.entries(icpt.tabs).filter(([i]) => ids.has(i)));
  if (icpt.detail && !ids.has(icpt.detail.tab_id)) icpt.detail = null;
  if (Object.keys(net.seen).some((i) => !ids.has(i))) net.seen = Object.fromEntries(Object.entries(net.seen).filter(([i]) => ids.has(i)));
  if (net.detail && !ids.has(net.detail.tab_id)) net.detail = null;
}

export function onDockMsg(m: Msg): boolean {
  if (onToolMsg(m)) return true;
  if (m.type === "cookies") net.cookies = { ...net.cookies, [m.session_id]: m.cookies };
  if (m.type === "net_held") { const { type: _t, tab_id, ...w } = m; icpt.tabs = { ...icpt.tabs, [tab_id]: w }; return true; }
  if (m.type === "net_held_detail") { icpt.detail = m; return true; }
  if (m.type === "net_resent") { icpt.resent = m; return true; }
  if (m.type === "api_answer") { onAnswer(m.id, m.tab_id ?? null, m.answer); return true; }
  if (m.type === "net_batch") { more(m.tab_id, m.entries); return true; }
  if (m.type === "net_detail") { net.detail = m; return true; }
  // The console goes to automation clients; the UI uses the native DevTools.
  return m.type === "cookies" || m.type === "console";
}

// Conditions are write-only in the contract (only Tab.net_conditions_active is echoed), so remember the last UI choice per tab.
export interface Cond { preset: NetPreset; down: number; up: number; lat: number; noCache: boolean; ua: string | null }
export const conds = $state<Record<string, Cond>>({});
export const defaultCond = (): Cond => ({ preset: "none", down: 1600, up: 750, lat: 150, noCache: false, ua: null });
