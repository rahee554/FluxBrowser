<script lang="ts">
  import { onMount, untrack } from "svelte";
  import type { PageCheck, Tab } from "./types";
  import { hostOf } from "./store.svelte";
  import { send } from "./ipc.svelte";
  import { confirmDialog } from "./ui.svelte";
  import { tools } from "./tools.svelte";
  import Icon from "./Icon.svelte";

  // Mistakes a page can be read for, with the elements that have them.
  let { tab }: { tab: Tab } = $props();
  const web = $derived(/^https?:/.test(tab.url));
  const c = $derived(tools.check?.tab_id === tab.id ? tools.check : null);
  const old = $derived(!!c && c.url !== tab.url);
  let busy = $state(false), turn = $state<Record<number, number>>({});
  $effect(() => { void tools.check; busy = false; turn = {}; });
  $effect(() => { if (!busy) return; const { id, url } = untrack(() => tab), t = setTimeout(() => (tools.check = { type: "page_check", tab_id: id, url, error: "The page did not answer. It may be busy.", facts: [], items: [] }), 20000); return () => clearTimeout(t); });
  const GROUPS: [PageCheck["items"][number]["group"], string][] = [["access", "For everyone"], ["speed", "Speed"], ["page", "Page"]];
  function look() { if (!web) return; busy = true; send({ cmd: "page_check", id: tab.id }); }
  onMount(() => { if (!c || old) look(); });
  // Every click goes to the next element with the same mistake.
  function show(i: number, at: number[]) { const n = turn[i] ?? 0; send({ cmd: "page_check_show", id: tab.id, at: at[n % at.length] }); turn = { ...turn, [i]: n + 1 }; }
  // The same page before and after a change, and what makes it slow.
  const cmp = $derived(tools.compare?.tab_id === tab.id ? tools.compare : null), sp = $derived(tools.speed?.tab_id === tab.id ? tools.speed : null);
  let view = $state<"check" | "speed" | "compare">("check"), wait = $state(""), had = $state(false);
  $effect(() => { if (cmp) { had = !cmp.error; if (untrack(() => wait) !== "speed") wait = ""; } });
  $effect(() => { if (sp && untrack(() => wait) === "speed") wait = ""; });
  function speed() { view = "speed"; wait = "speed"; tools.speed = null; send({ cmd: "page_speed", id: tab.id, reload: true }); }
  function compare(action: "before" | "after") { view = "compare"; wait = action; send({ cmd: "page_compare", id: tab.id, action, reload: true }); }
  const reset = () => confirmDialog({ title: `Start ${hostOf(tab.url)} afresh?`, confirm: "Start afresh", danger: true, message: "Deletes the cookies, storage and service workers of this site in this session, then loads the page again without the cache. You are signed out of it.", onOk: () => send({ cmd: "site_reset", id: tab.id }) });
</script>

<div class="bar"><button class="btn primary" disabled={!web || busy} onclick={() => { view = "check"; look(); }}>{busy ? "Checking…" : c ? "Check again" : "Check this page"}</button>
  <button class="btn" disabled={!web || !!wait} title="Loads the page again and measures it" onclick={speed}>{wait === "speed" ? "Measuring…" : "What makes it slow?"}</button>
  <button class="btn" disabled={!web || !!wait} title="Remembers how the page looks and works now" onclick={() => compare("before")}>{wait === "before" ? "Remembering…" : had ? "Remember again" : "Remember as before"}</button>
  {#if had}<button class="btn" disabled={!web || !!wait} onclick={() => compare("after")}>{wait === "after" ? "Comparing…" : "Compare with before"}</button>{/if}
  <button class="btn quiet" disabled={!web} onclick={reset}>Start this site afresh…</button>
  {#if old && !busy}<span class="hint">The page has changed since the last check.</span>{/if}</div>
<div class="list">
  {#if !web}<p class="empty">Open a website to check it.</p>
  {:else if view === "speed"}
    {#if sp?.error}<p class="empty">{sp.error}</p>{:else if sp?.result}
      <div class="facts">{#each sp.result.facts as f}<div class="f {f.level}"><b>{f.value}</b><span>{f.label}</span></div>{/each}</div>
      {#each sp.result.items as x, i}<div class="row slow"><span class="no">{i + 1}</span><span class="tx"><span>{x.what}<span class="n">{x.cost}</span></span><span class="help">{x.fix}</span>{#each x.at as a}<span class="at mono">{a}</span>{/each}</span></div>
      {:else}<p class="empty ok"><Icon name="check" size={16} />Nothing slows this page down much.</p>{/each}
    {:else}<p class="empty">Loading the page again and measuring it…</p>{/if}
  {:else if view === "compare"}
    {#if cmp?.error}<p class="empty">{cmp.error}</p>{:else if wait}<p class="empty">{wait === "before" ? "Loading the page and remembering it…" : "Loading the page and comparing…"}</p>
    {:else if cmp?.result?.regions}{@const r = cmp.result}
      <div class="cmp"><div class="say">
        <b>{r.changed ? `${r.percent! < 0.1 ? "Less than 0.1" : r.percent} % of the page looks different` : "It looks the same"}</b>
        {#each r.regions ?? [] as g}<span class="help">{g.what || "Something"} <span class="n">{g.w} × {g.h}</span></span>{/each}
        {#if r.worse?.length}<h3>Worse</h3>{#each r.worse as x}<span class="ln"><i class="bad"></i>{x}</span>{/each}{/if}
        {#if r.better?.length}<h3>Better</h3>{#each r.better as x}<span class="ln"><i class="good"></i>{x}</span>{/each}{/if}
        {#if !r.worse?.length && !r.better?.length}<span class="help">Errors, requests and speed: no real difference.</span>{/if}</div>
        {#if r.picture}<img src="data:image/png;base64,{r.picture}" alt="The page now, with the changes outlined" />{/if}</div>
    {:else}<p class="empty ok"><Icon name="check" size={16} />Remembered. Change the page, then compare.</p>{/if}
  {:else if c?.error}<p class="empty">{c.error}</p>
  {:else if c}
    <div class="facts">{#each c.facts as f}<div class="f {f.level}"><b>{f.value}</b><span>{f.label}</span></div>{/each}</div>
    {#each GROUPS as [g, title]}
      {@const rows = c.items.map((x, i) => ({ ...x, i })).filter((x) => x.group === g)}
      {#if rows.length}<h3>{title}</h3>{#each rows as x (x.i)}
        <div class="row"><i class={x.level}></i><span class="tx"><span>{x.text}{#if x.count > 1}<span class="n">{x.count}</span>{/if}</span><span class="help">{x.help}</span></span>
          {#if x.at.length}<button class="btn" aria-label="Show: {x.text}" onclick={() => show(x.i, x.at)}><Icon name="eye" size={14} />Show{#if x.at.length > 1}&nbsp;{((turn[x.i] ?? 0) % x.at.length) + 1}/{x.at.length}{/if}</button>{/if}</div>{/each}{/if}
    {/each}
    {#if !c.items.length}<p class="empty ok"><Icon name="check" size={16} />Nothing found. A check like this cannot see everything: try the page with the keyboard, too.</p>{/if}
  {/if}
</div>

<style>
  .bar { display: flex; align-items: center; gap: 8px; padding: 6px 10px; border-bottom: 1px solid var(--border); flex: none; flex-wrap: wrap; } .hint { color: var(--text-faint); font-size: 12px; }
  .list { flex: 1; overflow: auto; padding: 10px; display: flex; flex-direction: column; }
  .facts { display: flex; flex-wrap: wrap; gap: 6px 26px; padding: 2px 4px 6px; } .f { display: grid; } .f b { font-size: 15px; font-weight: 600; font-variant-numeric: tabular-nums; } .f span { font-size: 11.5px; color: var(--text-muted); }
  .good b { color: var(--ok); } .warn b { color: var(--warn); } .bad b { color: var(--danger); }
  h3 { margin: 12px 4px 4px; font-size: 12px; font-weight: 600; color: var(--text-muted); }
  .row { display: flex; align-items: center; gap: 10px; min-height: 44px; padding: 5px 4px; border-bottom: 1px solid var(--border); } .row i { flex: none; width: 8px; height: 8px; border-radius: 50%; background: var(--warn); } .row i.bad { background: var(--danger); }
  .tx { flex: 1; min-width: 0; display: grid; gap: 1px; font-size: 13px; } .help { font-size: 12px; color: var(--text-muted); } .n { margin-left: 7px; font-size: 11.5px; color: var(--text-muted); font-variant-numeric: tabular-nums; }
  .slow { align-items: flex-start; } .no { flex: none; width: 20px; color: var(--text-muted); font-variant-numeric: tabular-nums; } .at { font-size: 11.5px; color: var(--text-muted); overflow-wrap: anywhere; }
  .cmp { display: flex; gap: 16px; align-items: flex-start; } .say { flex: 1; min-width: 0; display: grid; gap: 4px; font-size: 13px; overflow-wrap: anywhere; } .say b { font-weight: 600; font-size: 14px; } .say h3 { margin: 8px 0 0; } .ln { display: flex; gap: 9px; } .ln i { flex: none; width: 8px; height: 8px; margin-top: 5px; border-radius: 50%; background: var(--danger); } .ln i.good { background: var(--ok); }
  .cmp img { flex: 0 1 45%; min-width: 0; max-width: 520px; border: 1px solid var(--border); border-radius: var(--radius-sm); }
  .row .btn { display: flex; align-items: center; gap: 5px; flex: none; font-variant-numeric: tabular-nums; } .empty { margin: auto; color: var(--text-faint); } .ok { display: flex; align-items: center; gap: 8px; }
</style>
