// Rust -> UI cookie messages for the developer dock (docs/NETWORK.md).
import type { Cookie, HeldItem, Msg, NetPreset, NetRule, PastItem } from "./types";
import { dock } from "./dock.svelte";
import { onToolMsg } from "./tools.svelte";
export { dock, persistDock, toggleDock, type DockTab, type DockPos } from "./dock.svelte";

// The fields are replaced as a whole, so each one is state (a raw object would not notice it).
export const net = new (class { cookies = $state.raw<Record<string, Cookie[]>>({}); })(); // by session_id

/** The interceptor, by tab. */
export interface Watch { on: boolean; pattern: string | null; responses: boolean; all: boolean; items: HeldItem[]; log: PastItem[] }
export type Resent = Omit<Extract<Msg, { type: "net_resent" }>, "type">;
export type HeldDetail = Omit<Extract<Msg, { type: "net_held_detail" }>, "type">;
export const icpt = new (class { tabs = $state.raw<Record<string, Watch>>({}); detail = $state.raw<HeldDetail | null>(null); resent = $state.raw<Resent | null>(null); })();

/** A rule to finish in the rules panel: made from a request, or a ready-made one. */
export const draft = new (class { rule = $state.raw<Pick<NetRule, "pattern" | "action"> | null>(null); })();
export function makeRule(rule: Pick<NetRule, "pattern" | "action">) { draft.rule = rule; dock.tab = "rules"; }

/** Forget what waited in tabs that are gone. */
export function dropWatch(ids: Set<string>) {
  if (Object.keys(icpt.tabs).some((i) => !ids.has(i))) icpt.tabs = Object.fromEntries(Object.entries(icpt.tabs).filter(([i]) => ids.has(i)));
  if (icpt.detail && !ids.has(icpt.detail.tab_id)) icpt.detail = null;
}

export function onDockMsg(m: Msg): boolean {
  if (onToolMsg(m)) return true;
  if (m.type === "cookies") net.cookies = { ...net.cookies, [m.session_id]: m.cookies };
  if (m.type === "net_held") { const { type: _t, tab_id, ...w } = m; icpt.tabs = { ...icpt.tabs, [tab_id]: w }; return true; }
  if (m.type === "net_held_detail") { icpt.detail = m; return true; }
  if (m.type === "net_resent") { icpt.resent = m; return true; }
  // Network and console streams go to automation clients; the UI uses the native DevTools.
  return m.type === "cookies" || m.type === "net_batch" || m.type === "net_detail" || m.type === "console";
}

// Conditions are write-only in the contract (only Tab.net_conditions_active is echoed), so remember the last UI choice per tab.
export interface Cond { preset: NetPreset; down: number; up: number; lat: number; noCache: boolean; ua: string | null }
export const conds = $state<Record<string, Cond>>({});
export const defaultCond = (): Cond => ({ preset: "none", down: 1600, up: 750, lat: 150, noCache: false, ua: null });
