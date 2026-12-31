import { activeTab, app, visibleTabs } from "./store.svelte";
import { send } from "./ipc.svelte";
import { ui, type MenuItem } from "./ui.svelte";
import type { Split, SplitLayout, SplitNode, SplitSide, State, Tab } from "./types";

// Tabs side by side (OD-037). Rust owns the arrangement (split.rs) and places the pages; the chrome draws the same tree around them.
/** Sizes as in split.rs, px. */
export const GAP = 6, BAR = 28, MOST = 6;

export const tabsOf = (n: SplitNode): string[] => ("tile" in n ? [n.tile.tab] : n.parts.parts.flatMap((p) => tabsOf(p.node)));
export const splitOf = (s: State, id: string | null | undefined): Split | undefined => (id ? s.splits?.find((x) => tabsOf(x.root).includes(id)) : undefined);

/** The tab strip as the keys see it: a split counts once, as its tile that was used last. */
export function stripTabs(s: State): Tab[] {
  const all = visibleTabs(s);
  if (!s.splits?.length) return all;
  return all.filter((t) => {
    const x = splitOf(s, t.id);
    if (!x) return true;
    const mine = all.filter((y) => tabsOf(x.root).includes(y.id));
    return t === (mine.find((y) => y.id === s.active_tab_id) ?? [...mine].sort((a, b) => b.last_active_at - a.last_active_at)[0]);
  });
}

/** The ready arrangements: layout, places, name, and what the little picture shows: columns of rows (`c`) or rows of columns (`r`), with their sizes. */
export const READY: { layout: SplitLayout; n: number; name: string; dir: "c" | "r"; parts: [number, number][] }[] = [
  { layout: "columns", n: 2, name: "Two columns", dir: "c", parts: [[1, 1], [1, 1]] },
  { layout: "main", n: 2, name: "Large and small", dir: "c", parts: [[3, 1], [2, 1]] },
  { layout: "main_right", n: 2, name: "Small and large", dir: "c", parts: [[2, 1], [3, 1]] },
  { layout: "rows", n: 2, name: "Two rows", dir: "r", parts: [[1, 1], [1, 1]] },
  { layout: "columns", n: 3, name: "Three columns", dir: "c", parts: [[1, 1], [1, 1], [1, 1]] },
  { layout: "main", n: 3, name: "One large, two beside it", dir: "c", parts: [[3, 1], [2, 2]] },
  { layout: "main_right", n: 3, name: "Two beside one large", dir: "c", parts: [[2, 2], [3, 1]] },
  { layout: "top", n: 3, name: "One large, two below", dir: "r", parts: [[3, 1], [2, 2]] },
  { layout: "grid", n: 4, name: "Four", dir: "r", parts: [[1, 2], [1, 2]] },
  { layout: "main", n: 4, name: "One large, three beside it", dir: "c", parts: [[3, 1], [2, 3]] },
  { layout: "columns", n: 4, name: "Four columns", dir: "c", parts: [[1, 1], [1, 1], [1, 1], [1, 1]] },
  { layout: "grid", n: 6, name: "Six", dir: "r", parts: [[1, 3], [1, 3]] },
];
/** Opens the ready layouts below a button. */
export function pickLayout(el: HTMLElement) {
  if (ui.splitPop) { ui.splitPop = null; return; }
  const r = el.getBoundingClientRect();
  ui.splitPop = { right: Math.max(8, Math.min(window.innerWidth - r.right, window.innerWidth - 268)), y: r.bottom + 6, opener: el };
}

/** A tab that is being dragged over the page, and where it would go (SplitDrop.svelte). */
export const drag = $state<{ id: string; x: number; y: number; to: { at: string; side: SplitSide | "middle" } | null }>({ id: "", x: 0, y: 0, to: null });

/** The tab a dragged one goes beside, when that one is itself in front: the one used before it. */
export function beside(id: string): Tab | undefined {
  const a = activeTab(app.s);
  if (a && a.id !== id) return a;
  return visibleTabs(app.s).filter((t) => t.id !== id && !t.locked).sort((x, y) => y.last_active_at - x.last_active_at)[0];
}

/** The dragged tab goes where it was let go: at a side of a tile, or in its place. */
export function put(tab: string, to: { at: string; side: SplitSide | "middle" }) {
  send(to.side === "middle" ? { cmd: "split_swap", tab, at: to.at } : { cmd: "split_add", tab, at: to.at, side: to.side });
}

/** Rows for the right-click menu of a tab. */
export function splitItems(t: Tab, ids: string[]): MenuItem[] {
  const x = splitOf(app.s, t.id);
  if (ids.length > 1) {
    if (ids.length > MOST || (x && ids.every((i) => tabsOf(x.root).includes(i)) && ids.length === tabsOf(x.root).length)) return x ? own(x, t) : [];
    return [{ label: `Show side by side (${ids.length})`, icon: "split", run: () => { send({ cmd: "split_make", ids: app.s.tabs.filter((y) => ids.includes(y.id)).map((y) => y.id), layout: ids.length > 3 ? "grid" : "columns" }); ui.selection = []; } }];
  }
  if (x) return own(x, t);
  const a = beside(t.id), into = a && splitOf(app.s, a.id);
  if (!a || (into && tabsOf(into.root).length >= MOST)) return [];
  return [{ label: "Show side by side", icon: "split", run: () => send({ cmd: "split_add", tab: t.id, at: a.id, side: "right" }) }];
}
const own = (x: Split, t: Tab): MenuItem[] => {
  const n = tabsOf(x.root).length;
  return [{ label: "Split view", icon: "split", sub: [
    ...READY.filter((l) => l.n === n).map(({ layout, name }): MenuItem => ({ label: name, run: () => send({ cmd: "split_layout", id: x.id, layout }) })),
    { sep: true },
    ...(n > 2 ? [{ label: "Take this tab out", run: () => send({ cmd: "split_take_out", tab: t.id }) }] : []),
    { label: "End split view", icon: "x", run: () => send({ cmd: "split_end", id: x.id }) },
  ] }];
};

/** The key: puts the tab used before beside this one, or ends the split. */
export function splitKey() {
  const a = activeTab(app.s), x = splitOf(app.s, a?.id);
  if (!a) return;
  const b = beside(a.id);
  if (x) send({ cmd: "split_end", id: x.id });
  else if (b) send({ cmd: "split_make", ids: [a.id, b.id], layout: "columns" });
  send({ cmd: "focus_page" });
}
/** Moves the keyboard to the next tile. */
export function nextTile(dir: 1 | -1) {
  const a = app.s.active_tab_id, x = splitOf(app.s, a);
  if (!a || !x) return;
  const l = tabsOf(x.root);
  send({ cmd: "activate_tab", id: l[(l.indexOf(a) + dir + l.length) % l.length] });
  send({ cmd: "focus_page" });
}
