<script lang="ts">
  import { onMount } from "svelte";
  import { app, activeTab } from "./store.svelte";
  import { cutout, send } from "./ipc.svelte";
  import { ui } from "./ui.svelte";
  import { READY, splitOf, tabsOf } from "./split.svelte";
  import type { SplitNode } from "./types";
  import Icon from "./Icon.svelte";

  // Ready layouts. A click arranges the pages at once: free places get the tabs used last, then new ones.
  const pop = $derived(ui.splitPop);
  const now = $derived(splitOf(app.s, activeTab(app.s)?.id));
  let el: HTMLElement | undefined = $state();
  const close = (back = false) => { const o = ui.splitPop?.opener; ui.splitPop = null; if (back) o?.focus(); };
  const pick = (l: (typeof READY)[number]) => { send({ cmd: "split_pick", layout: l.layout, count: l.n }); close(); send({ cmd: "focus_page" }); };
  /** Is the split arranged like this picture now? Its sizes may differ. */
  const shape = (n: SplitNode): string => ("tile" in n ? "1" : `${n.parts.dir[0]}(${n.parts.parts.map((p) => shape(p.node)).join()})`);
  const drawn = (l: (typeof READY)[number]) => `${l.dir}(${l.parts.map(([, k]) => (k < 2 ? "1" : `${l.dir === "c" ? "r" : "c"}(${Array(k).fill("1").join()})`)).join()})`.replace(/c/g, "C").replace(/r/g, "c").replace(/C/g, "r");
  const large = (n: SplitNode) => ("parts" in n && n.parts.parts.length === 2 ? Math.sign(Math.round((n.parts.parts[0].share - 0.5) * 20)) : 0);
  const is = (l: (typeof READY)[number]) => !!now && shape(now.root) === drawn(l) && (l.n !== 2 || large(now.root) === (l.layout === "main" ? 1 : l.layout === "main_right" ? -1 : 0));
  function key(e: KeyboardEvent) {
    const b = [...(el?.querySelectorAll<HTMLElement>("button") ?? [])], i = b.indexOf(document.activeElement as HTMLElement);
    const d = { ArrowRight: 1, ArrowLeft: -1, ArrowDown: 4, ArrowUp: -4 }[e.key];
    if (!d) return;
    e.preventDefault();
    b[Math.max(0, Math.min(b.length - 1, i + d))]?.focus();
  }
  onMount(() => el?.querySelector<HTMLElement>("button")?.focus({ preventScroll: true }));
</script>

<svelte:window onkeydown={(e) => { if (e.key === "Escape") { e.preventDefault(); close(true); } }} onpointerdown={(e) => { if (!el?.contains(e.target as Node) && !pop?.opener.contains(e.target as Node)) close(); }} onblur={() => window.ipc && close()} onresize={() => close()} />
{#if pop}
  <div class="pop popup" role="dialog" aria-label="Split view" tabindex="-1" bind:this={el} style:right="{pop.right}px" style:top="{pop.y}px" use:cutout onkeydown={key}>
    <h2>Split view</h2>
    <div class="all">
      {#each READY as l (l.layout + l.n)}
        <button class:on={is(l)} aria-pressed={is(l)} aria-label="{l.name}, {l.n} pages" title={l.name} onclick={() => pick(l)}>
          <span class="pic" class:row={l.dir === "c"}>{#each l.parts as [size, k], i (i)}<span class="part" class:row={l.dir === "r"} style:flex-grow={size}>{#each Array(k) as _, j (j)}<i></i>{/each}</span>{/each}</span>
        </button>
      {/each}
    </div>
    <p>Your last used tabs fill the places. Drag a page by its bar to move it, or drag a tab onto a page.</p>
    {#if now}<button class="btn end" onclick={() => { send({ cmd: "split_end", id: now.id }); close(); }}><Icon name="x" size={14} />End split view ({tabsOf(now.root).length} pages)</button>{/if}
  </div>
{/if}

<style>
  .pop { position: fixed; z-index: 92; width: 260px; padding: 12px; }
  .pop > * { animation: fade 140ms var(--ease-out); }
  h2 { margin: 0 0 10px; font-size: 12.5px; font-weight: 600; }
  .all { display: grid; grid-template-columns: repeat(4, 1fr); gap: 6px; }
  .all button { padding: 6px; border-radius: var(--radius); background: var(--surface-2); transition: background var(--dur); }
  .all button:hover { background: var(--accent-soft); }
  .all button.on { background: var(--accent-soft); box-shadow: inset 0 0 0 1.5px var(--accent); }
  .all button:focus-visible { box-shadow: var(--focus); }
  .pic, .part { display: flex; flex-direction: column; gap: 2px; }
  .pic { height: 32px; }
  .row { flex-direction: row; }
  .part { flex: 1 1 0; min-width: 0; min-height: 0; }
  i { flex: 1 1 0; border-radius: 2px; background: var(--text-faint); opacity: 0.55; transition: background var(--dur), opacity var(--dur); }
  .all button:hover i, .all button.on i { background: var(--accent); opacity: 0.9; }
  .all button :is(.pic, .pic.row) > .part:first-child > i:first-child { opacity: 0.9; }
  p { margin: 10px 0 0; font-size: 12px; line-height: 1.4; color: var(--text-muted); }
  .end { display: flex; align-items: center; justify-content: center; gap: 6px; width: 100%; margin-top: 10px; }
</style>
