<script lang="ts">
  import { onMount } from "svelte";
  import type { AskItem, Tab } from "./types";
  import { app, hostOf, openSettings } from "./store.svelte";
  import { copyText, send } from "./ipc.svelte";
  import { feat } from "./edition";
  import { toast } from "./ui.svelte";
  import { tools } from "./tools.svelte";
  import Icon from "./Icon.svelte";

  // The user points at a part of the page and says what they want. An agent picks it up.
  let { tab }: { tab: Tab } = $props();
  let note = $state(""), field = $state<HTMLTextAreaElement>();
  const p = $derived(tools.picked), web = $derived(/^(https?|file):/.test(tab.url));
  onMount(() => { send({ cmd: "asks_list" }); return stop; });
  function point() { note = ""; tools.picked = null; tools.picking = tab.id; send({ cmd: "ask_pick", id: tab.id }); }
  function stop() { if (tools.picking || tools.picked) { tools.picking = null; tools.picked = null; send({ cmd: "ask_pick_end" }); } }
  $effect(() => { if (p) field?.focus(); });
  function go() { if (!note.trim()) return; send({ cmd: "ask_send", note: note.trim() }); tools.picked = null; note = ""; }
  // For an agent that is not connected: everything it needs as text.
  const words = () => p && copyText(`${note.trim() || "(your wish)"}\n\nElement: ${p.what}\nSelector: ${p.selector}\n${p.source ? `Source: ${p.source}\n` : ""}Page: ${tab.url}`) && toast("Copied", "info", undefined, { icon: "copy" });
  const STATE: Record<AskItem["state"], string> = { waiting: "Waiting for an agent", taken: "being worked on", done: "Done" };
</script>

<svelte:window onkeydown={(e) => { if (e.key === "Escape" && (tools.picking || p)) { e.preventDefault(); stop(); } }} />
<div class="bar"><button class="btn primary" disabled={!web} onclick={() => (tools.picking ? stop() : point())}><Icon name="focus" size={14} />{tools.picking ? "Stop pointing" : p ? "Point at something else" : "Point at something"}</button>
  <span class="hint">{tools.picking ? "Click a part of the page. ↑ chooses what is around it, Esc ends it." : !feat("agent_control") ? "AI Agent Control is off, so no agent can read this. You can copy it instead." : "Click a part of the page and write what you want. A connected agent reads it."}</span>
  {#if !feat("agent_control")}<button class="btn quiet" onclick={() => openSettings("Developer")}>Settings</button>{/if}</div>
<div class="list">
  {#if p}
    <form class="new" onsubmit={(e) => { e.preventDefault(); go(); }}>
      {#if p.picture}<img src="data:image/jpeg;base64,{p.picture}" alt="The part you chose" />{/if}
      <div class="w"><b class="truncate" title={p.selector}>{p.what}</b>{#if p.source}<span class="src mono truncate" title="As the page says">{p.source}</span>{/if}
        <textarea class="field" bind:this={field} bind:value={note} rows="3" maxlength="4000" placeholder="Make this button larger and blue" aria-label="What do you want?" onkeydown={(e) => { if (e.key === "Enter" && !e.shiftKey) { e.preventDefault(); go(); } }}></textarea>
        <div class="acts"><button type="button" class="btn quiet" onclick={words}>Copy as text</button><span></span><button type="button" class="btn" onclick={stop}>Cancel</button><button class="btn primary" disabled={!note.trim()}>Ask</button></div></div>
    </form>
  {/if}
  {#each tools.asks ?? [] as a (a.id)}
    <div class="row {a.state}"><i></i><span class="tx"><span>{a.note}</span><span class="help truncate">{a.what} · {hostOf(a.url)}{#if a.source}{" · "}{a.source}{/if}</span>{#if a.reply}<span class="reply">{a.by}: {a.reply}</span>{/if}</span>
      <span class="st">{a.state === "taken" ? `${a.by} is at it` : STATE[a.state]}</span>
      {#if app.s.tabs.some((t) => t.id === a.tab_id) && a.tab_id !== tab.id}<button class="btn" onclick={() => send({ cmd: "activate_tab", id: a.tab_id })}>Show tab</button>{/if}
      <button class="icon-btn" aria-label="Delete this request" title="Delete" onclick={() => send({ cmd: "ask_delete", ask: a.id })}><Icon name="trash" size={13} /></button></div>
  {:else}{#if !p}<div class="empty"><Icon name="focus" size={22} /><p>Show it instead of describing it</p><p class="help">The agent gets the element, its styles, a picture, and on a development server the source file.</p></div>{/if}{/each}
</div>

<style>
  .bar { display: flex; align-items: center; gap: 10px; padding: 6px 10px; border-bottom: 1px solid var(--border); flex: none; } .bar .btn { display: flex; align-items: center; gap: 6px; flex: none; } .hint { color: var(--text-muted); font-size: 12px; min-width: 0; }
  .list { flex: 1; overflow: auto; padding: 10px; display: flex; flex-direction: column; }
  .new { display: flex; flex-wrap: wrap; gap: 14px; padding: 12px; margin-bottom: 8px; border-radius: var(--radius); background: var(--surface-2); } .new img { max-width: min(280px, 40%); max-height: 170px; border-radius: var(--radius-sm); border: 1px solid var(--border); align-self: start; object-fit: contain; }
  .w { flex: 1; min-width: 240px; display: grid; gap: 7px; align-content: start; } b { font-weight: 600; } .src { font-size: 12px; color: var(--accent); } textarea { font-family: inherit; resize: vertical; min-height: 58px; padding: 7px 9px; height: auto; line-height: 1.4; } .acts { display: flex; gap: 8px; } .acts span { flex: 1; }
  .row { display: flex; align-items: center; gap: 10px; min-height: 44px; padding: 6px 4px; border-bottom: 1px solid var(--border); } .row i { flex: none; width: 8px; height: 8px; border-radius: 50%; background: var(--dot-neutral); } .taken i { background: var(--warn); } .done i { background: var(--ok); }
  .tx { flex: 1; min-width: 0; display: grid; gap: 1px; font-size: 13px; overflow-wrap: anywhere; } .help { font-size: 12px; color: var(--text-muted); } .reply { color: var(--ok); font-size: 12.5px; } .st { flex: none; font-size: 12px; color: var(--text-muted); } .row .btn { flex: none; }
  .empty { margin: auto; text-align: center; color: var(--text-muted); } .empty p { margin: 4px 0 0; }
</style>
