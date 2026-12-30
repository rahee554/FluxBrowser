<script lang="ts">
  import type { Row } from "./api.svelte";
  import Icon from "./Icon.svelte";
  // Names and values, each with a tick. The empty line at the end becomes a new one as soon as something is typed.
  let { rows, what, list }: { rows: Row[]; what: string; list?: string } = $props();
  const add = (at: 0 | 1, e: Event & { currentTarget: HTMLInputElement }) => {
    const v = e.currentTarget.value; if (!v) return;
    e.currentTarget.value = ""; rows.push(at ? ["", v, true] : [v, "", true]);
    const n = rows.length - 1; queueMicrotask(() => { const i = box?.querySelectorAll<HTMLInputElement>(".r")[n]?.querySelectorAll<HTMLInputElement>("input.field")[at]; i?.focus(); i?.setSelectionRange(v.length, v.length); });
  };
  let box: HTMLElement | undefined = $state();
</script>

<div class="rows" bind:this={box}>
  {#each rows as r, i}<div class="r">
    <input type="checkbox" bind:checked={r[2]} aria-label="Send {r[0] || what}" />
    <input class="field mono" bind:value={r[0]} aria-label="Name of the {what}" placeholder="Name" {list} spellcheck="false" />
    <input class="field mono v" bind:value={r[1]} aria-label="Value of {r[0] || what}" placeholder="Value" spellcheck="false" />
    <button class="icon-btn" aria-label="Remove {r[0] || what}" title="Remove" onclick={() => rows.splice(i, 1)}><Icon name="x" size={13} /></button></div>{/each}
  <div class="r new"><span></span><input class="field mono" placeholder="Name" aria-label="New {what}" {list} spellcheck="false" oninput={(e) => add(0, e)} /><input class="field mono v" placeholder="Value" aria-label="Value of the new {what}" spellcheck="false" oninput={(e) => add(1, e)} /><span></span></div>
</div>

<style>
  .rows { display: grid; gap: 4px; } .r { display: grid; grid-template-columns: 16px minmax(80px, 2fr) minmax(90px, 3fr) 24px; align-items: center; gap: 6px; }
  .r .field { width: 100%; height: 28px; font-size: 12px; } .r .icon-btn { width: 24px; height: 24px; } .mono { font-family: var(--mono); } .new { opacity: 0.7; } .new:focus-within { opacity: 1; }
</style>
