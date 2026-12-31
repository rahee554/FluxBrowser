<script lang="ts">
  import type { Snippet } from "svelte";
  import { app, hostOf, iconFails, isBusy, isChromePage, siteIcon, tabTitle } from "./store.svelte";
  import { send } from "./ipc.svelte";
  import { openMenu } from "./ui.svelte";
  import { tabMenu } from "./actions";
  import { BAR, drag, GAP, pickLayout, put, tabsOf } from "./split.svelte";
  import type { Split, SplitNode, Tab } from "./types";
  import Icon from "./Icon.svelte";

  // The pages are native windows that Rust puts below the bars (split.rs, the same sizes). Drawn here: bars, edges, and what has no page.
  let { split, content }: { split: Split; content: Snippet<[Tab]> } = $props();
  const find = (id: string) => app.s.tabs.find((t) => t.id === id);

  // An edge follows the pointer at once; Rust hears of it once per picture and keeps the shares.
  let moving = $state<{ path: string; at: number; first: number; both: number } | null>(null);
  const LEAST = 0.1;
  function grab(e: PointerEvent, path: number[], at: number, row: boolean) {
    if (e.button !== 0) return;
    const el = e.currentTarget as HTMLElement, box = el.parentElement!, n = nodeAt(path);
    if (!("parts" in n)) return;
    const len = (row ? box.clientWidth : box.clientHeight) - GAP * (n.parts.parts.length - 1), from = row ? e.clientX : e.clientY;
    const a = n.parts.parts[at].share, both = a + n.parts.parts[at + 1].share, least = Math.min(LEAST, both / 2);
    let told = a, raf = 0;
    el.setPointerCapture(e.pointerId);
    const move = (ev: PointerEvent) => {
      const first = Math.min(both - least, Math.max(least, a + ((row ? ev.clientX : ev.clientY) - from) / len));
      moving = { path: path.join(), at, first, both };
      raf ||= requestAnimationFrame(() => { raf = 0; if (moving) tell(moving.first); });
    };
    const tell = (v: number) => { if (v !== told) { send({ cmd: "split_share", id: split.id, path, at, by: v - told }); told = v; } };
    const up = () => {
      el.removeEventListener("pointermove", move); el.removeEventListener("lostpointercapture", up);
      cancelAnimationFrame(raf);
      if (moving) tell(moving.first);
      setTimeout(() => (moving = null), 60); // the answer of Rust is here by then
    };
    el.addEventListener("pointermove", move); el.addEventListener("lostpointercapture", up);
  }
  function nodeAt(path: number[]): SplitNode {
    let n = split.root;
    for (const i of path) if ("parts" in n) n = n.parts.parts[i].node;
    return n;
  }
  const shareOf = (path: number[], i: number, v: number) => (moving?.path !== path.join() ? v : i === moving.at ? moving.first : i === moving.at + 1 ? moving.both - moving.first : v);
  function edgeKey(e: KeyboardEvent, path: number[], at: number, row: boolean) {
    const d = e.key === (row ? "ArrowRight" : "ArrowDown") ? 0.03 : e.key === (row ? "ArrowLeft" : "ArrowUp") ? -0.03 : 0;
    if (d) send({ cmd: "split_share", id: split.id, path, at, by: d });
    else if (e.key === "Enter") even(path, at);
    else return;
    e.preventDefault();
  }
  const even = (path: number[], at: number) => send({ cmd: "split_share", id: split.id, path, at, by: null });

  /** A tile is moved by its bar, over another tile (SplitDrop.svelte shows where it would go). */
  function carry(e: PointerEvent, t: Tab) {
    if (e.button !== 0 || (e.target as Element).closest("button")) return;
    const el = e.currentTarget as HTMLElement, x0 = e.clientX, y0 = e.clientY;
    el.setPointerCapture(e.pointerId);
    const move = (ev: PointerEvent) => {
      if (!drag.id && Math.hypot(ev.clientX - x0, ev.clientY - y0) < 8) return;
      drag.id = t.id; drag.x = ev.clientX; drag.y = ev.clientY;
    };
    const end = (done: boolean) => {
      for (const [k, f] of on) el.removeEventListener(k, f as EventListener);
      window.removeEventListener("keydown", esc, true);
      const to = drag.to as typeof drag.to;
      if (done && drag.id === t.id && to) put(t.id, to);
      drag.id = ""; drag.to = null;
    };
    const esc = (ev: KeyboardEvent) => { if (ev.key === "Escape") { ev.preventDefault(); ev.stopPropagation(); end(false); } };
    const on: [string, (ev: PointerEvent) => void][] = [["pointermove", move], ["pointerup", () => end(true)], ["pointercancel", () => end(false)]];
    for (const [k, f] of on) el.addEventListener(k, f as EventListener);
    window.addEventListener("keydown", esc, true);
  }
  const front = (t: Tab) => { if (t.id !== app.s.active_tab_id) send({ cmd: "activate_tab", id: t.id }); };
  const count = $derived(tabsOf(split.root).length);
</script>

{#snippet node(n: SplitNode, path: number[])}
  {#if "tile" in n}
    {@const t = find(n.tile.tab)}
    {#if t}
      {@const on = t.id === app.s.active_tab_id}
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <section class="tile" class:on data-tile={t.id} aria-label={tabTitle(t)} onpointerdown={() => front(t)}>
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <header style:height="{BAR}px" onpointerdown={(e) => carry(e, t)} oncontextmenu={(e) => { e.preventDefault(); openMenu(tabMenu(t), e.clientX, e.clientY); }}>
          <span class="ic" class:busy={isBusy(t)}>{#if siteIcon(t.favicon) && !isChromePage(t.url)}<img src={t.favicon} alt="" width="14" height="14" onerror={iconFails} draggable="false" />{:else}<Icon name={t.url === "about:settings" ? "gear" : "globe"} size={14} />{/if}</span>
          {#if !isChromePage(t.url)}<b class="truncate">{hostOf(t.url)}</b>{/if}<span class="name truncate">{tabTitle(t)}</span>
          {#if on}<button class="icon-btn" aria-label="Ready layouts" title="Ready layouts" aria-haspopup="dialog" onclick={(e) => { e.stopPropagation(); pickLayout(e.currentTarget); }}><Icon name="splitmain" size={14} /></button>{/if}
          <button class="icon-btn" aria-label="Take out of the split" title={count > 2 ? "Take this tab out of the split" : "End split view"} onclick={(e) => { e.stopPropagation(); send({ cmd: "split_take_out", tab: t.id }); }}><Icon name="x" size={14} /></button>
        </header>
        <div class="in">{@render content(t)}</div>
      </section>
    {/if}
  {:else}
    {@const row = n.parts.dir === "row"}
    <div class="parts" class:row style:gap="0">
      {#each n.parts.parts as p, i (tabsOf(p.node).join())}
        <div class="part" style:flex-grow={shareOf(path, i, p.share)}>{@render node(p.node, [...path, i])}</div>
        {#if i + 1 < n.parts.parts.length}
          <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
          <div class="edge" class:row class:on={moving?.path === path.join() && moving.at === i} style:flex-basis="{GAP}px" role="separator" tabindex="0" aria-orientation={row ? "vertical" : "horizontal"} aria-label="Size of the tiles" aria-valuenow={Math.round(p.share * 100)}
            title="Drag to resize, double-click for equal sizes" onpointerdown={(e) => grab(e, path, i, row)} ondblclick={() => even(path, i)} onkeydown={(e) => edgeKey(e, path, i, row)}></div>
        {/if}
      {/each}
    </div>
  {/if}
{/snippet}

<div class="split">{@render node(split.root, [])}</div>

<style>
  .split { position: absolute; inset: 0; background: var(--bg); }
  .parts { display: flex; flex-direction: column; width: 100%; height: 100%; }
  .parts.row { flex-direction: row; }
  .part { flex: 1 1 0; min-width: 0; min-height: 0; }
  .edge { position: relative; flex: 0 0 6px; cursor: ns-resize; touch-action: none; outline: none; }
  .edge.row { cursor: ew-resize; }
  .edge::after { content: ""; position: absolute; inset: 0; margin: auto; width: 32px; height: 2px; border-radius: 2px; background: var(--border-strong); transition: background var(--dur), transform var(--dur); }
  .edge.row::after { width: 2px; height: 32px; }
  .edge:hover::after, .edge.on::after, .edge:focus-visible::after { background: var(--accent); transform: scale(1.5); }
  .edge:focus-visible { box-shadow: none; }
  .tile { display: flex; flex-direction: column; width: 100%; height: 100%; }
  header { flex: none; display: flex; align-items: center; gap: 7px; padding: 0 2px 0 10px; border-radius: var(--radius-sm) var(--radius-sm) 0 0; background: var(--surface-2); color: var(--text-muted); font-size: 12px; cursor: grab; touch-action: none; box-shadow: inset 0 -1px 0 var(--border); transition: background var(--dur), color var(--dur); }
  header:active { cursor: grabbing; }
  /* The tile that has the keyboard: the address bar and the shortcuts act on it. */
  .tile.on > header { background: light-dark(var(--surface), var(--d-surface-3)); color: var(--text); box-shadow: inset 0 -2px 0 var(--accent); }
  .ic { display: grid; flex: none; width: 14px; }
  .ic.busy { opacity: 0.5; }
  .ic img { border-radius: 3px; }
  b { flex: 0 1 auto; font-weight: 600; min-width: 40px; }
  .name { flex: 1 1 0; min-width: 0; color: var(--text-muted); }
  header .icon-btn { width: 24px; height: 24px; flex: none; }
  .in { position: relative; flex: 1; min-height: 0; overflow: clip; background: var(--bg); display: grid; place-items: center; }
</style>
