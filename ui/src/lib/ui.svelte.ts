import type { Download } from "./types";

export interface MenuItem {
  label?: string; icon?: string; sep?: boolean; danger?: boolean; disabled?: boolean;
  /** A tick that can be on or off: the row is announced as a checkbox. */
  checked?: boolean; swatch?: string; /** A profile: its picture. */ face?: { name?: string; color?: string | null; avatar?: string | null; lock?: boolean }; hint?: string; sub?: MenuItem[]; run?: () => void;
}
export interface DialogSpec {
  title: string; message?: string; input?: { value: string; placeholder?: string };
  colors?: string; ua?: boolean; confirm: string; danger?: boolean; onOk: (value: string, color: string) => void;
}
type Act = { label: string; run: () => void };
/** `dl` = a running download whose progress the message shows; `open` = what a click on the message does; `also` = second button. */
interface ToastMore { title?: string; icon?: string; dl?: number; file?: boolean; open?: () => void; also?: Act; ms?: number }
export interface Toast extends ToastMore { id: number; level: "info" | "error"; text: string; count?: number; /** Counts up when a message takes the place of the last one. */ rev?: number; action?: Act }

const ls = (k: string, d: string) => { try { return localStorage.getItem(k) ?? d; } catch { return d; } };

export const ui = $state({
  sidebar: ls("dl.sidebar", "0") === "1", // drawn only in Developer Mode
  focus: false,
  menu: null as null | { x: number; y: number; items: MenuItem[]; opener: HTMLElement | null },
  dialog: null as null | DialogSpec,
  switcher: false,
  /** Ctrl+Tab is held: the tabs to choose from and the chosen one (flip.ts). */
  flip: null as null | { ids: string[]; at: number; shown: boolean },
  /** Bookmarks and history panel: which tab is open, or null when closed. */
  library: null as null | "bookmarks" | "history",
  find: false,
  /** Bumped to look for the next (+1) or previous (-1) match while the find bar is open. */
  findStep: { n: 0, dir: 1 as 1 | -1 },
  findHit: { index: 0, count: 0 },
  downloads: false,
  clearData: false,
  /** The website of this tab is about to be cleared: its address and the name of the session. */
  clearSite: null as null | { tab: string; host: string; session?: string },
  selection: [] as string[],
  toasts: [] as Toast[],
  /** Saved site permissions, asked for when Settings shows them. */
  permissions: null as import("./types").SitePermission[] | null,
  /** Questions of pages (camera, location, …) that wait for an answer. */
  asks: [] as import("./types").PermissionAsk[],
  /** Tabs at the sign-in of a provider, where more than one session has an account. */
  signIns: [] as import("./types").SignInAsk[],
  agentAsk: null as import("./types").AgentAsk | null, // an agent waits for a yes
  /** Address of a store page that offers a theme, which cannot be installed. */
  themeUrl: "",
  zoomPop: false,
  /** The ready layouts of the split view, below this point of the window. */
  splitPop: null as null | { right: number; y: number; opener: HTMLElement },
  zoomSeen: 0,          // counts up when a key changed the zoom
  focusAddress: 0,      // not 0: asked for; the address bar sets it back
  tasks: false,         // task manager (lazy chunk)
  memChip: ls("dl.memchip", "0") === "1",
  sessionEdit: null as string | null,
  /** The window with all profiles. */
  profiles: false,
  /** The profile dialog: `id` = edit that one, else a new one. */
  profileEdit: null as null | { id?: string; secret?: boolean; /** The colour and picture of the main tabs. */ main?: boolean },
  /** Asks for the PIN of the secret profile. `open` = go to its tabs afterwards. */
  pin: null as null | { what: "unlock" | "disable" | "change"; open?: boolean },
  shortcuts: false,
  addressClear: false,
  sessionIO: null as null | { mode: "export"; id: string } | { mode: "import"; path: string },
  shieldPop: false,
  settingsSec: null as string | null,
  device: false,        // device toolbar visible
  deviceIds: [] as string[], // explicit emulation targets (empty = active tab)
});

export function toggleSidebar(v = !ui.sidebar) {
  ui.sidebar = v;
  try { localStorage.setItem("dl.sidebar", v ? "1" : "0"); } catch { /* ignore */ }
}

export function openMenu(items: MenuItem[], x: number, y: number) {
  ui.menu = { x, y, items, opener: document.activeElement as HTMLElement | null };
}
export function menuAt(el: Element, items: MenuItem[]) {
  const r = el.getBoundingClientRect();
  // The same button closes its own menu.
  if (el === lastOpener && Date.now() - closedAt < 250) return;
  lastOpener = el;
  openMenu(items, r.left, r.bottom + 4);
}
let lastOpener: Element | null = null, closedAt = 0;
export const closeMenu = () => { if (ui.menu) { ui.menu = null; closedAt = Date.now(); } };
export const confirmDialog = (d: DialogSpec) => { ui.dialog = d; };

let tid = 0;
const timers = new Map<number, ReturnType<typeof setTimeout>>();
export function dismissToast(id: number) {
  clearTimeout(timers.get(id)); timers.delete(id);
  ui.toasts = ui.toasts.filter((t) => t.id !== id);
}
// How long messages stay (Settings.interface.toast_stay): a factor on the times below.
let stay = 1;
export const setStay = (s: string) => { stay = s === "short" ? 0.65 : s === "long" ? 2.2 : 1; };
const arm = (id: number, ms: number) => {
  clearTimeout(timers.get(id));
  timers.set(id, setTimeout(() => dismissToast(id), ms * stay));
};
/** Milliseconds: a short note, one with a button, and one that says what went wrong. */
const NOTE = 2000, ASK = 4500, ERROR = 6000;
export function toast(text: string, level: "info" | "error" = "info", action?: Act, more: ToastMore = {}) {
  if (level === "error") {
    const dup = ui.toasts.find((t) => t.text === text && t.level === level && !t.action);
    if (dup) { dup.count = (dup.count ?? 1) + 1; arm(dup.id, ERROR); return dup.id; }
  } else if (!action && !Object.keys(more).length) {
    // A short note takes the place of the last one: "Bookmarked", then "Bookmark removed". They do not pile up.
    const last = ui.toasts.find((t) => t.level === "info" && !t.action && !t.dl && !t.title && !t.open);
    if (last) { last.text = text; last.rev = (last.rev ?? 0) + 1; arm(last.id, NOTE); return last.id; }
  }
  const id = ++tid;
  ui.toasts.push({ id, level, text, action, ...more });
  while (ui.toasts.length > 3) dismissToast(ui.toasts[0].id);
  arm(id, more.ms ?? (level === "error" ? ERROR : action ? ASK : NOTE));
  return id;
}

/** While the pointer or the keyboard is on a toast it does not leave. */
export function holdToasts(hold: boolean) {
  for (const t of ui.toasts) hold ? clearTimeout(timers.get(t.id)) : arm(t.id, t.level === "error" || t.action ? 3000 : 1200);
}

/** Files downloaded since start (newest first), pushed by Rust. `seen` = the newest one the open panel has shown. */
export const dl = $state<{ items: Download[]; seen: number }>({ items: [], seen: 0 });

/** Latest `processes` sample while the task manager is open. */
export const procs = $state<{ p: import("./types").Processes | null }>({ p: null });
export function setMemChip(v: boolean) {
  ui.memChip = v;
  try { localStorage.setItem("dl.memchip", v ? "1" : "0"); } catch { /* ignore */ }
}

