<script lang="ts">
  import { ui, dl } from "./ui.svelte";
  import { cutout, send } from "./ipc.svelte";
  import { withHint } from "./shortcuts";
  import Icon from "./Icon.svelte";
  import { progress } from "./downloads";
  import { openOwn } from "./store.svelte";
  import DownloadRow from "./DownloadRow.svelte";

  const running = $derived(dl.items.filter((d) => d.state === "in_progress"));
  // Overall progress, when every running file reports its size.
  const pct = $derived(progress(running));
  // Finished since the panel was last open.
  const fresh = $derived(dl.items.some((d) => d.state === "completed" && d.id > dl.seen));
  $effect(() => { if (ui.downloads) dl.seen = Math.max(0, ...dl.items.map((d) => d.id)); });
  let wrap: HTMLElement | undefined = $state();
  let btn: HTMLElement | undefined = $state();
  let panel: HTMLElement | undefined = $state();
  $effect(() => { if (ui.downloads) queueMicrotask(() => panel?.focus()); });
  const close = () => (ui.downloads = false);
</script>

<svelte:window onpointerdown={(e) => { if (ui.downloads && !wrap?.contains(e.target as Node)) close(); }} onblur={() => window.ipc && ui.downloads && close()} />

{#if dl.items.length || ui.downloads}
  <div class="wrap" bind:this={wrap}>
    <button bind:this={btn} class="icon-btn" class:on={ui.downloads} aria-label="Downloads{running.length ? `, ${running.length} in progress` : ''}" aria-haspopup="dialog" aria-expanded={ui.downloads} title={withHint("Downloads", "downloads")} onclick={() => (ui.downloads = !ui.downloads)}>
      {#if running.length}<svg class="ring" class:fav-spin={pct === null} viewBox="0 0 28 28" aria-hidden="true"><circle cx="14" cy="14" r="12" /><circle class="v" cx="14" cy="14" r="12" pathLength="100" stroke-dasharray="{pct === null ? 28 : Math.max(2, pct * 100)} 100" /></svg>{/if}
      <Icon name="download" size={running.length ? 13 : undefined} />{#if fresh && !running.length}<span class="new"></span>{/if}
    </button>
    {#if ui.downloads}
      <div class="pop popup" bind:this={panel} role="dialog" aria-label="Downloads" tabindex="-1" use:cutout onkeydown={(e) => { if (e.key === "Escape") { e.stopPropagation(); close(); btn?.focus(); } }}>
        <div class="hd"><b>Downloads</b>{#if dl.items.some((d) => d.state !== "in_progress" && d.state !== "paused")}<button class="btn quiet" onclick={() => { panel?.focus(); send({ cmd: "downloads_clear" }); }}>Clear list</button>{/if}</div>
        <ul>
          {#each dl.items as d (d.id)}
            <DownloadRow {d} rest={panel} />
          {:else}<li class="empty muted">Files you download appear here until you close Flux.</li>{/each}
        </ul>
        <button class="all" onclick={() => { close(); openOwn("about:downloads"); }}><Icon name="download" size={14} />Show all downloads</button>
      </div>
    {/if}
  </div>
{/if}

<style>
  .wrap { position: relative; flex: none; }
  .icon-btn { position: relative; }
  .ring { position: absolute; inset: 0; fill: none; stroke: var(--border-strong); stroke-width: 2.5; transform: rotate(-90deg); }
  .ring .v { stroke: var(--accent); stroke-linecap: round; transition: stroke-dasharray 200ms linear; }
  .ring.fav-spin { animation: spin 1s linear infinite; }
  .new { position: absolute; right: 4px; top: 4px; width: 7px; height: 7px; border-radius: 50%; background: var(--accent); }
  .pop { position: absolute; right: 0; top: calc(100% + 6px); z-index: 91; width: 360px; padding: 6px; }
  .hd { display: flex; align-items: center; justify-content: space-between; min-height: 32px; padding: 0 2px 0 8px; }
  ul { list-style: none; margin: 0; padding: 0; max-height: min(420px, 60vh); overflow-y: auto; }
  .empty { padding: 14px 8px; }
  .all { display: flex; align-items: center; gap: 8px; width: 100%; height: 34px; margin-top: 4px; padding: 0 8px; border-radius: var(--radius-sm); color: var(--text-muted); } .all:hover { background: var(--surface-2); color: var(--text); }
</style>
