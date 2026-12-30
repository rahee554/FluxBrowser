<script lang="ts">
  import { fly } from "svelte/transition";
  import { app } from "./store.svelte";
  import { ui } from "./ui.svelte";
  import { cutout, send } from "./ipc.svelte";
  import { calm } from "./edition";
  import type { AgentRisk } from "./types";
  import Icon from "./Icon.svelte";

  // An agent wants to do something that cannot be undone (Settings > Developer > Agent rules). It waits for a minute.
  const q = $derived(ui.agentAsk);
  const ALWAYS: Record<AgentRisk, string> = { act: "press such buttons", script: "run scripts", request: "send requests", data: "use sign-in data" };
  let ready = $state(false);
  // Buttons do nothing for a moment, so that a click meant for the page is not an answer.
  $effect(() => { void q?.ask; ready = false; const t = setTimeout(() => (ready = true), 500); return () => clearTimeout(t); });
  const answer = (ok: boolean, always = false) => { if (q && (ready || !ok)) { send({ cmd: "agent_answer", ask: q.ask, ok, always }); ui.agentAsk = null; } };
  const away = $derived(!!q?.tab_id && q.tab_id !== app.s.active_tab_id && app.s.tabs.some((t) => t.id === q.tab_id));
</script>

{#if q}
  <div class="ask popup" role="alertdialog" aria-live="assertive" aria-label="{q.agent} asks before it goes on. Press F6 to answer." use:cutout={q.ask} in:fly={{ y: calm() ? 0 : -8, duration: calm() ? 0 : 200 }}>
    <header><span class="ic"><Icon name="agent" size={18} /></span><div><b class="truncate">{q.agent} asks first</b>{#if q.site}<span class="note truncate" title={q.title ?? ""}>on {q.site}</span>{/if}</div></header>
    <p>It wants to <b>{q.what}</b>.</p>
    {#if away}<button class="btn quiet see" onclick={() => send({ cmd: "activate_tab", id: q.tab_id! })}><Icon name="eye" size={14} />Look at the tab</button>{/if}
    <div class="acts">
      <button class="opt" disabled={!ready} onclick={() => answer(true)}>Allow</button>
      <button class="opt no" onclick={() => answer(false)}>No</button>
    </div>
    {#if !q.site}<span class="note foot">This yes is for one time.</span>
    {:else if q.kind !== "script"}<button class="btn quiet more" disabled={!ready} onclick={() => answer(true, true)}>Let it {ALWAYS[q.kind]} here until I close Flux</button>
    {:else}<span class="note foot">Allowing it covers this site until you close Flux.</span>{/if}
  </div>
{/if}

<style>
  .ask { position: fixed; right: calc(var(--page-right, 0px) + 18px); top: calc(var(--page-top, 80px) + 8px); z-index: 60; width: 328px; max-width: calc(100vw - 24px); padding: 14px; display: grid; gap: 12px; }
  header { display: flex; align-items: center; gap: 10px; } header div { min-width: 0; display: grid; gap: 1px; } .ic { display: grid; place-items: center; width: 32px; height: 32px; flex: none; border-radius: var(--radius); background: var(--accent-soft); color: var(--accent); }
  b { font-weight: 600; } p { margin: 0; line-height: 1.45; overflow-wrap: anywhere; } .note { font-size: 12px; color: var(--text-muted); } .foot { text-align: center; }
  .see { justify-self: start; display: flex; align-items: center; gap: 6px; margin: -4px 0 -4px -8px; }
  .acts { display: grid; grid-template-columns: 1fr 1fr; gap: 8px; }
  .opt { height: 34px; border-radius: var(--r-full); font-weight: 600; color: var(--accent); background: var(--accent-soft); transition: background var(--dur), opacity var(--dur-slow); }
  .opt:hover:not(:disabled) { background: color-mix(in srgb, var(--accent) 24%, transparent); } .opt:disabled { opacity: 0.6; }
  .opt.no { color: var(--text); background: var(--surface-2); } .opt.no:hover { background: var(--surface-3); } .more { margin-top: -4px; font-size: 12px; }
</style>
