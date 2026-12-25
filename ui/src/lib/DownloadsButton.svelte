<script lang="ts">
  import { ui, dl } from "./ui.svelte";
  import { cutout, leaveRow, send } from "./ipc.svelte";
  import { withHint } from "./shortcuts";
  import Icon from "./Icon.svelte";
  import { downloadAct as act, progress } from "./downloads";
  import type { Download } from "./types";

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
  const size = (n: number) => (n < 1024 ? `${n} B` : n < 1048576 ? `${Math.round(n / 1024)} KB` : n < 1073741824 ? `${(n / 1048576).toFixed(1)} MB` : `${(n / 1073741824).toFixed(2)} GB`);
  const line = (d: Download) =>
    d.state === "in_progress" ? `${size(d.received)}${d.total ? ` of ${size(d.total)}` : ""}`
    : d.state === "paused" ? `Paused, ${size(d.received)}${d.total ? ` of ${size(d.total)}` : ""}`
    : d.state === "completed" ? `${size(d.received)} · ${d.host}` : d.state === "cancelled" ? "Cancelled" : "Failed";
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
            <li class:gone={d.state === "cancelled" || d.state === "failed"}>
              <div class="t">
                {#if d.state === "completed"}<button class="nm truncate" title="Open {d.name}" onclick={() => act(d, "open")}>{d.name}</button>{:else}<span class="nm truncate" title={d.name}>{d.name}</span>{/if}
                <span class="muted s">{line(d)}</span>
                {#if d.state === "in_progress" || d.state === "paused"}<span class="bar"><i class:any={!d.total} style:width={d.total ? `${Math.min(100, (d.received / d.total) * 100)}%` : "40%"}></i></span>{/if}
              </div>
              {#if d.state === "in_progress" && d.kind === "file"}
                <button class="icon-btn" aria-label="Pause {d.name}" title="Pause" onclick={() => act(d, "pause")}><Icon name="pause" /></button>
              {:else if d.state === "paused"}
                <button class="icon-btn" aria-label="Resume {d.name}" title="Resume" onclick={() => act(d, "resume")}><Icon name="play" /></button>
              {:else if d.state === "completed"}
                <button class="icon-btn" aria-label="Show {d.name} in its folder" title="Show in folder" onclick={() => act(d, "show")}><Icon name="folder" /></button>
              {/if}
              {#if d.state === "in_progress" || d.state === "paused"}
                <button class="icon-btn" aria-label="Cancel {d.name}" title="Cancel" onclick={() => act(d, "cancel")}><Icon name="x" /></button>
              {:else}
                <button class="icon-btn" aria-label="Remove {d.name} from the list" title="Remove from the list" onclick={(e) => { leaveRow(e.currentTarget, panel); act(d, "remove"); }}><Icon name="x" /></button>
              {/if}
            </li>
          {:else}<li class="empty muted">Files you download appear here until you close Flux.</li>{/each}
        </ul>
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
  .bar i { display: block; height: 100%; background: var(--accent); border-radius: inherit; }
  .bar i.any { opacity: 0.6; }
  .pop { position: absolute; right: 0; top: calc(100% + 6px); z-index: 91; width: 360px; padding: 6px; }
  .hd { display: flex; align-items: center; justify-content: space-between; min-height: 32px; padding: 0 2px 0 8px; }
  ul { list-style: none; margin: 0; padding: 0; max-height: min(420px, 60vh); overflow-y: auto; }
  li { display: flex; align-items: center; gap: 2px; min-height: 48px; padding: 4px 2px 4px 8px; border-radius: var(--radius-sm); }
  li:hover { background: var(--surface-2); }
  .t { flex: 1; min-width: 0; display: grid; gap: 1px; justify-items: start; }
  .nm { max-width: 100%; font-weight: 500; }
  button.nm:hover { text-decoration: underline; }
  .gone .nm { text-decoration: line-through; color: var(--text-muted); }
  .s { font-size: 12px; font-variant-numeric: tabular-nums; }
  .bar { width: 100%; height: 4px; margin-top: 3px; border-radius: 2px; background: var(--surface-3); overflow: hidden; }
  .empty { padding: 8px; }
  .empty:hover { background: none; }
</style>
