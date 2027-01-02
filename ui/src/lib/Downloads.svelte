<script lang="ts">
  import { untrack } from "svelte";
  import { dl } from "./ui.svelte";
  import { dropCards } from "./downloads";
  import { send } from "./ipc.svelte";
  import { dayOf, timeOf } from "./days";
  import DownloadRow from "./DownloadRow.svelte";

  // The Downloads tab: everything downloaded since Flux started. The panel of the toolbar shows the same list.
  let q = $state("");
  let find: HTMLElement | undefined = $state();
  const rows = $derived.by(() => { const n = q.trim().toLowerCase(); return dl.items.filter((d) => !n || `${d.name} ${d.host}`.toLowerCase().includes(n)); });
  const days = $derived.by(() => {
    const out: { day: string; rows: typeof rows }[] = [];
    for (const d of rows) { const day = dayOf(d.at), last = out.at(-1); if (last?.day === day) last.rows.push(d); else out.push({ day, rows: [d] }); }
    return out;
  });
  const old = $derived(dl.items.some((d) => d.state !== "in_progress" && d.state !== "paused"));
  untrack(dropCards);
  // Seen here is seen: the button in the toolbar has no dot for it.
  $effect(() => { dl.seen = Math.max(0, ...dl.items.map((d) => d.id)); });
</script>

<div class="own-page"><div class="col">
  <h1>Downloads</h1>
  <div class="tools"><input bind:this={find} class="field" type="search" placeholder="Search downloads" aria-label="Search downloads" bind:value={q} />
    {#if old}<button class="btn" title="The files stay on your computer" onclick={() => { find?.focus(); send({ cmd: "downloads_clear" }); }}>Clear list</button>{/if}</div>
  {#each days as g (g.day)}
    <h2>{g.day}</h2>
    <ul class="card">{#each g.rows as d (d.id)}<DownloadRow {d} rest={find} at={timeOf(d.at)} />{/each}</ul>
  {:else}<p class="muted empty">{q.trim() ? "Nothing matches your search." : "Nothing downloaded since Flux started."}</p>{/each}
  {#if rows.length}<p class="muted foot">This list is empty again after Flux closes. The files stay on your computer.</p>{/if}
</div></div>

<style>
  ul.card { padding: 4px; margin-bottom: 24px; }
  .foot { font-size: 12px; }
</style>
