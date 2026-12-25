<script lang="ts">
  import { untrack } from "svelte";
  import { app } from "./store.svelte";
  import { ui } from "./ui.svelte";
  import { cutout, send } from "./ipc.svelte";
  import Icon from "./Icon.svelte";

  // Drawn inside the page area (App.svelte), at its top right corner. Results come back as `find_result`.
  let text = $state("");
  let input: HTMLInputElement | undefined = $state();
  let looked = "";
  const tid = app.s.active_tab_id;

  $effect(() => { input?.focus(); input?.select(); });
  function run(dir: 1 | -1) {
    if (!tid) return;
    if (!text) { if (looked) send({ cmd: "find_stop", id: tid }); looked = ""; ui.findHit = { index: 0, count: 0 }; return; }
    looked = text;
    send({ cmd: "find", id: tid, text, forward: dir > 0 });
  }
  let first = true;
  $effect(() => { const { n, dir } = ui.findStep; if (first) { first = false; return; } void n; untrack(() => run(dir)); });
  // Closing, or going to another tab or page, removes the highlights.
  $effect(() => () => { if (tid) send({ cmd: "find_stop", id: tid }); ui.findHit = { index: 0, count: 0 }; });
  const close = () => (ui.find = false);
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<div class="find popup" role="search" tabindex="-1" use:cutout onkeydown={(e) => { if (e.key === "Escape") { e.stopPropagation(); close(); } }}>
  <input id="find-text" class="in" bind:this={input} bind:value={text} placeholder="Find in page" aria-label="Find in page" spellcheck="false" autocomplete="off"
    oninput={() => run(1)}
    onkeydown={(e) => { if (e.key === "Enter") { e.preventDefault(); run(e.shiftKey ? -1 : 1); } }} />
  <span class="n" class:none={!!text && !ui.findHit.count} role="status">{text ? (ui.findHit.count ? `${ui.findHit.index} of ${ui.findHit.count}` : "No matches") : ""}</span>
  <i class="sep"></i>
  <button class="icon-btn" aria-label="Previous match" title="Previous match (Shift+F3)" disabled={!ui.findHit.count} onclick={() => run(-1)}><Icon name="up" /></button>
  <button class="icon-btn" aria-label="Next match" title="Next match (F3)" disabled={!ui.findHit.count} onclick={() => run(1)}><Icon name="down" /></button>
  <button class="icon-btn" aria-label="Close" title="Close (Esc)" onclick={close}><Icon name="x" /></button>
</div>

<style>
  .find { position: absolute; top: 8px; right: 24px; z-index: 80; display: flex; align-items: center; gap: 2px; height: 40px; padding: 0 6px 0 12px; width: 360px; max-width: calc(100% - 32px); }
  .in { flex: 1; min-width: 0; height: 100%; border: 0; background: transparent; }
  .in:focus-visible { box-shadow: none; outline: 0; }
  .find:focus-within { border-color: var(--accent); }
  .n { font-size: 12px; color: var(--text-muted); white-space: nowrap; font-variant-numeric: tabular-nums; }
  .n.none { color: var(--danger); }
  .sep { width: 1px; height: 18px; margin: 0 4px 0 8px; background: var(--border); }
</style>
