<script lang="ts">
  import { untrack } from "svelte";
  import { ui } from "./ui.svelte";
  import { cutout, send } from "./ipc.svelte";
  import { withHint } from "./shortcuts";
  import Icon from "./Icon.svelte";

  let { id, pct }: { id: string; pct: number } = $props();
  const tab = $derived(id); // the same tab in a new state is not a change
  let wrap: HTMLElement | undefined = $state();
  let btn: HTMLElement | undefined = $state();
  let timer: ReturnType<typeof setTimeout> | undefined;
  const step = (n: -1 | 0 | 1) => { clearTimeout(timer); send({ cmd: "page_zoom", id, step: n }); };
  const close = () => { clearTimeout(timer); ui.zoomPop = false; };
  // Ctrl + and Ctrl - show the new size for a moment. Opened with a click it stays.
  let seen = ui.zoomSeen;
  $effect(() => {
    if (ui.zoomSeen === seen) return;
    seen = ui.zoomSeen;
    untrack(() => {
      if (ui.zoomPop && !timer) return;
      ui.zoomPop = true;
      clearTimeout(timer);
      timer = setTimeout(() => { timer = undefined; if (!wrap?.matches(":hover")) ui.zoomPop = false; }, 1800);
    });
  });
  $effect(() => { void tab; return () => { clearTimeout(timer); timer = undefined; ui.zoomPop = false; }; });
</script>

<svelte:window onkeydown={(e) => { if (e.key === "Escape" && ui.zoomPop) { close(); btn?.focus(); } }} onpointerdown={(e) => { if (ui.zoomPop && !wrap?.contains(e.target as Node)) close(); }} onblur={() => window.ipc && ui.zoomPop && !timer && close()} />
<div class="wrap" bind:this={wrap}>
  <button class="z" class:set={pct !== 100} bind:this={btn} aria-haspopup="dialog" aria-expanded={ui.zoomPop} aria-label="Zoom, {pct}%" title="Zoom: {pct}%"
    onclick={() => { clearTimeout(timer); timer = undefined; ui.zoomPop = !ui.zoomPop; }}><Icon name="zoom" />{#if pct !== 100}<span>{pct}%</span>{/if}</button>
  {#if ui.zoomPop}
    <div class="pop popup" role="dialog" aria-label="Zoom" use:cutout>
      <button class="icon-btn" aria-label="Zoom out" title={withHint("Zoom out", "zoom_out")} disabled={pct <= 25} onclick={() => step(-1)}><Icon name="minus" /></button>
      <output aria-live="polite">{#key pct}<b>{pct}%</b>{/key}</output>
      <button class="icon-btn" aria-label="Zoom in" title={withHint("Zoom in", "zoom_in")} disabled={pct >= 500} onclick={() => step(1)}><Icon name="plus" /></button>
      <button class="btn" disabled={pct === 100} title={withHint("Actual size", "zoom_reset")} onclick={() => step(0)}>Reset</button>
    </div>
  {/if}
</div>

<style>
  .wrap { position: relative; flex: none; }
  .z { display: flex; align-items: center; justify-content: center; gap: 5px; height: 24px; min-width: 26px; padding: 0 5px; border-radius: var(--r-full); color: var(--text-muted); font-size: 12px; font-variant-numeric: tabular-nums; }
  .z:hover, .z[aria-expanded="true"] { background: var(--border-strong); color: var(--text); }
  .z.set { color: var(--accent); }
  .pop { position: absolute; right: -4px; top: calc(100% + 8px); z-index: 91; display: flex; align-items: center; gap: 4px; padding: 8px; white-space: nowrap; }
  .pop > * { animation: fade 140ms var(--ease-out); }
  output { width: 54px; text-align: center; font-variant-numeric: tabular-nums; }
  output b { display: inline-block; font-weight: 600; animation: tick 160ms var(--ease-out); }
  @keyframes tick { from { opacity: 0.2; transform: scale(0.88); } }
  .btn { margin-left: 4px; }
</style>
