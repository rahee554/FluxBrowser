<script lang="ts">
  import { leaveRow } from "./ipc.svelte";
  import { downloadAct as act } from "./downloads";
  import type { Download } from "./types";
  import Icon from "./Icon.svelte";

  // One download, in the panel of the toolbar and on the Downloads page. `rest`: what gets the focus when the last row goes.
  let { d, rest, at }: { d: Download; rest?: HTMLElement; at?: string } = $props();
  const going = $derived(d.state === "in_progress" || d.state === "paused");
  const size = (n: number) => (n < 1024 ? `${n} B` : n < 1048576 ? `${Math.round(n / 1024)} KB` : n < 1073741824 ? `${(n / 1048576).toFixed(1)} MB` : `${(n / 1073741824).toFixed(2)} GB`);
  const part = $derived(`${size(d.received)}${d.total ? ` of ${size(d.total)}` : ""}`);
  const line = $derived(d.state === "in_progress" ? part : d.state === "paused" ? `Paused, ${part}` : d.state === "completed" ? `${size(d.received)} · ${d.host}` : d.state === "cancelled" ? "Cancelled" : "Failed");
</script>

<li class:gone={d.state === "cancelled" || d.state === "failed"}>
  <div class="t">
    {#if d.state === "completed"}<button class="nm truncate" title="Open {d.name}" onclick={() => act(d, "open")}>{d.name}</button>{:else}<span class="nm truncate" title={d.name}>{d.name}</span>{/if}
    <span class="muted s">{line}{at ? ` · ${at}` : ""}</span>
    {#if going}<span class="bar"><i class:any={!d.total} style:width={d.total ? `${Math.min(100, (d.received / d.total) * 100)}%` : "40%"}></i></span>{/if}
  </div>
  {#if d.state === "in_progress" && d.kind === "file"}
    <button class="icon-btn" aria-label="Pause {d.name}" title="Pause" onclick={() => act(d, "pause")}><Icon name="pause" /></button>
  {:else if d.state === "paused"}
    <button class="icon-btn" aria-label="Resume {d.name}" title="Resume" onclick={() => act(d, "resume")}><Icon name="play" /></button>
  {:else if d.state === "completed"}
    <button class="icon-btn" aria-label="Show {d.name} in its folder" title="Show in folder" onclick={() => act(d, "show")}><Icon name="folder" /></button>
  {/if}
  {#if going}
    <button class="icon-btn" aria-label="Cancel {d.name}" title="Cancel" onclick={() => act(d, "cancel")}><Icon name="x" /></button>
  {:else}
    <button class="icon-btn" aria-label="Remove {d.name} from the list" title="Remove from the list" onclick={(e) => { leaveRow(e.currentTarget, rest); act(d, "remove"); }}><Icon name="x" /></button>
  {/if}
</li>

<style>
  li { display: flex; align-items: center; gap: 2px; min-height: 48px; padding: 4px 2px 4px 8px; border-radius: var(--radius-sm); }
  li:hover { background: var(--surface-2); }
  .t { flex: 1; min-width: 0; display: grid; gap: 1px; justify-items: start; }
  .nm { max-width: 100%; font-weight: 500; }
  button.nm:hover { text-decoration: underline; }
  .gone .nm { text-decoration: line-through; color: var(--text-muted); }
  .s { font-size: 12px; font-variant-numeric: tabular-nums; }
  .bar { width: 100%; height: 4px; margin-top: 3px; border-radius: 2px; background: var(--surface-3); overflow: hidden; }
  .bar i { display: block; height: 100%; background: var(--accent); border-radius: inherit; }
  .bar i.any { opacity: 0.6; }
</style>
