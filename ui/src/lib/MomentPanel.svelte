<script lang="ts">
  import { onMount } from "svelte";
  import type { MomentEvent, Tab } from "./types";
  import { send } from "./ipc.svelte";
  import { tools } from "./tools.svelte";
  import Icon from "./Icon.svelte";

  // The last 30 seconds of this tab, in order. Off until it is started, in memory only, and never what was typed.
  let { tab }: { tab: Tab } = $props();
  const m = $derived(tools.moment?.tab_id === tab.id ? tools.moment : null);
  let hold = $state(false), at = $state<number | null>(null);
  const ask = () => send({ cmd: "moment_get", id: tab.id, since: m?.on ? m.frames.at(-1)?.at : undefined });
  onMount(() => { ask(); const t = setInterval(() => { if (!document.hidden && m?.on && !hold) ask(); }, 1000); return () => clearInterval(t); });
  const ICON: Record<MomentEvent["kind"], [string, string]> = { click: ["focus", "Click"], typed: ["keyboard", "Typed in"], key: ["keyboard", "Key"], sent: ["upload", "Sent"], load: ["globe", "Goes to"], loaded: ["check", "Loaded"], error: ["warn", "Error"], warn: ["warn", "Warning"], log: ["code", "Console"], request: ["server", "Request"], failed: ["ban", "Failed"] };
  const list = $derived([...(m?.events ?? [])].reverse()), shots = $derived(m?.frames ?? []);
  // The picture that belongs to the chosen moment: the first one after it.
  const shot = $derived(shots.length ? at === null ? shots.at(-1)! : shots.find((f) => f.at >= at!) ?? shots.at(-1)! : null);
  const ago = (t: number) => `${Math.max(0, ((m?.now ?? t) - t) / 1000).toFixed(1)} s`;
</script>

<div class="bar"><button class="btn" class:primary={!m?.on} onclick={() => { hold = false; at = null; send({ cmd: "moment_rec", id: tab.id, on: !m?.on }); }}><Icon name={m?.on ? "x" : "play"} size={13} />{m?.on ? "Stop recording" : "Record this tab"}</button>
  {#if m?.on}<button class="btn" aria-pressed={hold} onclick={() => { hold = !hold; if (!hold) { at = null; ask(); } }}><Icon name={hold ? "play" : "pause"} size={13} />{hold ? "Go on" : "Hold"}</button>{/if}
  <span class="hint">{m?.on ? "The last 30 seconds. Agents can read them too." : list.length ? "Stopped. Agents can no longer read this." : "Clicks, loads, errors, requests and small pictures. What you type is not listed, but a picture can show it."}</span></div>
<div class="cols">
  <div class="list" role="log" aria-label="What happened, newest first">
    {#each list as e}<button class="row {e.kind}" class:on={at === e.at} onclick={() => { at = e.at; hold = !!m?.on; }}><time>−{ago(e.at)}</time><Icon name={ICON[e.kind]?.[0] ?? "info"} size={14} /><span class="k">{ICON[e.kind]?.[1] ?? e.kind}</span><span class="t">{e.text}</span></button>
    {:else}<div class="empty"><Icon name="history" size={22} /><p>{m?.on ? "Nothing happened yet" : "What just happened?"}</p>{#if !m?.on}<p class="note">Record a tab, make the mistake happen again, and see what led to it.</p>{/if}</div>{/each}
  </div>
  {#if shot}<div class="see"><img src="data:image/jpeg;base64,{shot.jpeg}" alt="The page {ago(shot.at)} ago" /><span class="note">{ago(shot.at)} ago</span></div>{/if}
</div>

<style>
  .bar { display: flex; align-items: center; gap: 8px; padding: 6px 10px; border-bottom: 1px solid var(--border); flex: none; } .bar .btn { display: flex; align-items: center; gap: 6px; flex: none; } .hint { min-width: 0; color: var(--text-muted); font-size: 12px; margin-left: 4px; }
  .cols { flex: 1; min-height: 0; display: flex; } .list { flex: 1; min-width: 0; overflow: auto; padding: 6px 10px; display: flex; flex-direction: column; }
  .row { display: flex; align-items: baseline; gap: 9px; width: 100%; padding: 4px 6px; border-radius: var(--radius-sm); text-align: left; font-size: 12.5px; } .row :global(svg) { flex: none; align-self: center; color: var(--text-muted); } .row:hover { background: var(--surface-2); } .row.on { background: var(--accent-soft); }
  time { flex: 0 0 52px; text-align: right; color: var(--text-muted); font-variant-numeric: tabular-nums; } .k { flex: 0 0 58px; color: var(--text-muted); } .t { flex: 1; min-width: 0; overflow-wrap: anywhere; } .error .t, .failed .t, .error :global(svg), .failed :global(svg) { color: var(--danger); } .warn :global(svg) { color: var(--warn); }
  .see { flex: 0 0 38%; max-width: 420px; padding: 10px; display: grid; gap: 6px; align-content: start; border-left: 1px solid var(--border); overflow: auto; } .see img { width: 100%; border-radius: var(--radius-sm); border: 1px solid var(--border); } .note { font-size: 12px; color: var(--text-muted); }
  .empty { margin: auto; text-align: center; color: var(--text-muted); } .empty p { margin: 4px 0 0; }
</style>
