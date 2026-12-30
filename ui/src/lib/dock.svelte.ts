// Developer dock UI state (tiny, shared by chrome). The dock holds what the native DevTools lack: request rules,
// network conditions per tab, and cookies per account. Its data lives in dock.net.svelte.ts (loaded in Developer Mode).
export type DockTab = "api" | "intercept" | "rules" | "conditions" | "cookies" | "scripts" | "check" | "servers" | "agents" | "ask" | "moment" | "points";
export type DockPos = "bottom" | "right";

const ls = (k: string, d: string) => { try { return localStorage.getItem(k) ?? d; } catch { return d; } };
const lsSet = (k: string, v: string) => { try { localStorage.setItem(k, v); } catch { /* ignore */ } };

export const dock = $state({
  open: ls("dl.dock.open", "0") === "1",
  tab: "intercept" as DockTab,
  pos: (ls("dl.dock.pos", "bottom") === "right" ? "right" : "bottom") as DockPos,
  h: Number(ls("dl.dock.h", "300")) || 300,
  w: Number(ls("dl.dock.w", "520")) || 520,
});

export function persistDock() {
  lsSet("dl.dock.open", dock.open ? "1" : "0"); lsSet("dl.dock.pos", dock.pos);
  lsSet("dl.dock.h", String(Math.round(dock.h))); lsSet("dl.dock.w", String(Math.round(dock.w)));
}
export function toggleDock(v = !dock.open) { dock.open = v; persistDock(); }
export function openDock(tab: DockTab) { dock.tab = tab; toggleDock(true); }

