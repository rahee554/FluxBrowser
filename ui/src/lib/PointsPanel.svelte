<script lang="ts">
  import { onMount } from "svelte";
  import type { SavePoint, Tab } from "./types";
  import { hostOf } from "./store.svelte";
  import { send } from "./ipc.svelte";
  import { tools } from "./tools.svelte";
  import Icon from "./Icon.svelte";

  // One site as it is now, to go back to: signed in, half through a form, with a full basket.
  let { tab }: { tab: Tab } = $props();
  let name = $state("");
  const web = $derived(/^https?:/.test(tab.url)), list = $derived(tools.points ?? []);
  onMount(() => { send({ cmd: "points_list" }); });
  function save() { if (!web) return; send({ cmd: "point_save", id: tab.id, name: name.trim() || null }); name = ""; }
  const time = (p: SavePoint) => new Date(p.at).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
  const holds = (p: SavePoint) => [p.cookies && `${p.cookies} ${p.cookies === 1 ? "cookie" : "cookies"}`, p.stored && `${p.stored} stored ${p.stored === 1 ? "value" : "values"}`].filter(Boolean).join(", ") || "no data";
</script>

<form class="bar" onsubmit={(e) => { e.preventDefault(); save(); }}><input class="field" bind:value={name} maxlength="60" placeholder={web ? `${hostOf(tab.url)}, signed in` : "Name"} aria-label="Name of the save point" spellcheck="false" />
  <button class="btn primary" disabled={!web}><Icon name="save" size={13} />Save this site now</button><span class="hint">Its cookies, storage and address. Gone when you close Flux.</span></form>
<div class="list">
  {#each list as p (p.id)}
    <div class="row"><span class="tx"><b class="truncate">{p.name}</b><span class="help truncate" title={p.url}>{p.url.replace(/^https?:\/\//, "")}</span></span><span class="help">{holds(p)} · {time(p)}</span>
      <button class="btn" title="Replaces what this site has stored in this tab's session" onclick={() => send({ cmd: "point_restore", id: tab.id, point: p.id })}><Icon name="undo" size={13} />Go back to it</button>
      <button class="icon-btn" aria-label="Delete {p.name}" title="Delete" onclick={() => send({ cmd: "point_delete", point: p.id })}><Icon name="trash" size={13} /></button></div>
  {:else}<div class="empty"><Icon name="save" size={22} /><p>Sign in once, try as often as you like</p><p class="help">Save a site here, change something in it, and go back in one click. It also works in another session.</p></div>{/each}
</div>

<style>
  .bar { display: flex; align-items: center; gap: 8px; padding: 6px 10px; border-bottom: 1px solid var(--border); flex: none; } .bar .field { flex: 0 1 230px; min-width: 90px; height: 28px; } .bar .btn, .row .btn { display: flex; align-items: center; gap: 6px; flex: none; } .hint { min-width: 0; color: var(--text-muted); font-size: 12px; margin-left: 4px; }
  .list { flex: 1; overflow: auto; padding: 4px 10px 10px; display: flex; flex-direction: column; } .row { display: flex; align-items: center; gap: 12px; min-height: 46px; padding: 5px 4px; border-bottom: 1px solid var(--border); }
  .tx { flex: 1; min-width: 0; display: grid; gap: 1px; font-size: 13px; } b { font-weight: 600; } .help { font-size: 12px; color: var(--text-muted); } .row > .help { flex: none; font-variant-numeric: tabular-nums; } .empty { margin: auto; text-align: center; color: var(--text-muted); } .empty p { margin: 4px 0 0; }
</style>
