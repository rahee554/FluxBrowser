<script lang="ts">
  import { app, activeTab, tabTitle } from "./store.svelte";
  import { cutout } from "./ipc.svelte";
  import { beside, drag, MOST, splitOf, tabsOf } from "./split.svelte";
  import type { SplitSide } from "./types";

  // While a tab is held over the page: where it would go. It covers the pages, so that the area can be drawn at all.
  let el: HTMLElement | undefined = $state();
  const me = $derived(app.s.tabs.find((t) => t.id === drag.id));
  /** Half of the tile on that side, in px of the window. */
  let mark = $state<{ x: number; y: number; w: number; h: number } | null>(null);
  let swap = $state<boolean | null>(null);
  $effect(() => {
    const { x, y, id } = drag, box = el?.getBoundingClientRect();
    drag.to = null; mark = null; swap = null;
    if (!box || x < box.left || x > box.right || y < box.top || y > box.bottom) return;
    const now = splitOf(app.s, app.s.active_tab_id), n = now ? tabsOf(now.root) : [];
    let at = beside(id)?.id, r: DOMRect | undefined = box;
    if (now) {
      const tiles = [...document.querySelectorAll<HTMLElement>("[data-tile]")].filter((t) => t.dataset.tile !== id);
      const hit = tiles.find((t) => { const q = t.getBoundingClientRect(); return x >= q.left && x <= q.right && y >= q.top && y <= q.bottom; });
      if (n.includes(id) || hit) { at = hit?.dataset.tile; r = hit?.getBoundingClientRect(); }
    }
    if (!at || !r || at === id) return;
    const dx = (x - r.left) / r.width, dy = (y - r.top) / r.height;
    // Its middle: in the place of the page there. At a side: beside it.
    if (now && Math.min(dx, 1 - dx, dy, 1 - dy) > 0.27) {
      drag.to = { at, side: "middle" }; swap = n.includes(id);
      mark = { x: r.left - box.left, y: r.top - box.top, w: r.width, h: r.height };
      return;
    }
    if (!n.includes(id) && n.length >= MOST) return; // full: only in the place of another
    const side = ([[dx, "left"], [1 - dx, "right"], [dy, "top"], [1 - dy, "bottom"]] as [number, SplitSide][]).sort((a, b) => a[0] - b[0])[0][1];
    drag.to = { at, side };
    const w = side === "left" || side === "right" ? r.width / 2 : r.width, h = side === "top" || side === "bottom" ? r.height / 2 : r.height;
    mark = { x: (side === "right" ? r.right - w : r.left) - box.left, y: (side === "bottom" ? r.bottom - h : r.top) - box.top, w, h };
  });
</script>

<div class="drop" bind:this={el} use:cutout>
  {#if mark}<div class="mark" style:left="{mark.x}px" style:top="{mark.y}px" style:width="{mark.w}px" style:height="{mark.h}px"><span class="truncate">{#if swap !== null}<b>{swap ? "Change places" : "Show here instead"}</b>{" "}{/if}{me ? tabTitle(me) : ""}</span></div>
  {:else}<p>{activeTab(app.s) ? "Drop it at a side of the page" : ""}</p>{/if}
</div>

<style>
  .drop { position: absolute; inset: 0; z-index: 70; pointer-events: none; background: color-mix(in srgb, var(--bg) 35%, transparent); animation: fade 140ms var(--ease-out); }
  .mark { position: absolute; display: grid; place-items: center; padding: 12px; border: 2px solid var(--accent); border-radius: var(--radius); background: color-mix(in srgb, var(--accent) 26%, transparent); transition: left 160ms var(--ease-out), top 160ms var(--ease-out), width 160ms var(--ease-out), height 160ms var(--ease-out); }
  .mark span, p { max-width: 90%; padding: 6px 12px; border-radius: var(--radius); background: var(--raised); color: var(--text); font-size: 12.5px; box-shadow: 0 2px 8px #0003; }
  p { position: absolute; left: 50%; bottom: 20px; margin: 0; transform: translateX(-50%); }
</style>
