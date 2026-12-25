<script lang="ts">
  import { app } from "./store.svelte";
  import { UA_ALL, UA_GROUPS } from "./uas";

  // Every place that asks for a user agent: the normal one, the user's own, a template, or any text.
  let { value, onpick, label, normal = "Normal" }: { value: string; onpick: (ua: string) => void; label: string; normal?: string } = $props();
  const own = $derived(app.s.settings.user_agents ?? []);
  const known = $derived(!value || own.some((x) => x.ua === value) || UA_ALL.some((x) => x.ua === value));
  let typing = $state(false), text = $state("");
  function change(v: string) { if (v === "\n") { typing = true; text = value; } else { typing = false; onpick(v); } }
  const done = () => { const v = text.trim(); if (v) { typing = false; onpick(v); } };
</script>

<span class="ua">
  <select class="field" aria-label={label} value={typing ? "\n" : value} onchange={(e) => change(e.currentTarget.value)}>
    <option value="">{normal}</option>
    {#if own.length}<optgroup label="Saved">{#each own as x (x.name)}<option value={x.ua}>{x.name}</option>{/each}</optgroup>{/if}
    {#each UA_GROUPS as g (g.name)}<optgroup label={g.name}>{#each g.list as x (x.label)}<option value={x.ua}>{x.label}</option>{/each}</optgroup>{/each}
    {#if !known && !typing}<option {value}>Custom</option>{/if}
    <option value={"\n"}>Type another…</option></select>
  {#if typing}<span class="t"><input class="field mono" bind:value={text} placeholder="Mozilla/5.0 …" aria-label="{label}: text" maxlength="512" spellcheck="false" onkeydown={(e) => { if (e.key === "Enter") { e.preventDefault(); done(); } }} {@attach (i) => (i as HTMLElement).focus()} />
    <button class="btn" type="button" disabled={!text.trim()} onclick={done}>Use</button></span>{/if}
</span>

<style>
  .ua { display: grid; gap: 8px; min-width: 0; flex: 1; } .t { display: flex; gap: 8px; }
  .mono { font-family: var(--mono); font-size: 12px; }
</style>
