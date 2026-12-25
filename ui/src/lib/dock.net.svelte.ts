// Rust -> UI cookie messages for the developer dock (docs/NETWORK.md).
import type { Cookie, Msg, NetPreset } from "./types";
export { dock, persistDock, toggleDock, type DockTab, type DockPos } from "./dock.svelte";

export const net = $state.raw({ cookies: {} as Record<string, Cookie[]> }); // by session_id

export function onDockMsg(m: Msg): boolean {
  if (m.type === "cookies") net.cookies = { ...net.cookies, [m.session_id]: m.cookies };
  // Network and console streams go to automation clients; the UI uses the native DevTools.
  return m.type === "cookies" || m.type === "net_batch" || m.type === "net_detail" || m.type === "console";
}

// Conditions are write-only in the contract (only Tab.net_conditions_active is echoed), so remember the last UI choice per tab.
export interface Cond { preset: NetPreset; down: number; up: number; lat: number; noCache: boolean; ua: string | null }
export const conds = $state<Record<string, Cond>>({});
export const defaultCond = (): Cond => ({ preset: "none", down: 1600, up: 750, lat: 150, noCache: false, ua: null });
