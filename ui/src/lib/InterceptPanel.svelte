<script lang="ts" module>
  const kept = $state({ hold: false }); // while the dock shows something else
</script>

<script lang="ts">
  import { untrack } from "svelte";
  import type { HeldEdit, HeldItem, InterceptReq, NetRuleAction, PastItem, Tab } from "./types";
  import { menuAt } from "./ui.svelte";
  import { icpt, makeRule } from "./dock.net.svelte";
  import { send } from "./ipc.svelte";
  import Icon from "./Icon.svelte";
  import RequestsPanel from "./RequestsPanel.svelte";

  // Two ways to look at the requests of a tab: watch them go by (RequestsPanel), or hold them.
  // Held requests stop here until the user lets each one go, changes it, answers it, or drops it. What went through stays in a list: to look at,
  // to send again with changes, or to make a lasting rule of.
  let { tab }: { tab: Tab } = $props();
  const id = untrack(() => tab.id); // one panel per tab
  const w = $derived(icpt.tabs[id]);
  const on = $derived(tab.net_held != null);
  const hold = $derived(on || kept.hold);
  /** Nothing may stay behind that holds the page. */
  const mode = (h: boolean) => { kept.hold = h; if (!h && on) ask({ action: "off" }); };
  const items = $derived(w?.items ?? []), log = $derived(w?.log ?? []);
  const ask = (req: InterceptReq) => send({ cmd: "net_intercept", id, req });
  ask({ action: "list" });

  let pattern = $state(""), responses = $state(false), all = $state(false);
  let seen = false;
  $effect(() => { if (w && !seen) { seen = true; if (w.on) { pattern = w.pattern === "*" ? "" : (w.pattern ?? ""); responses = w.responses; all = w.all; } } });
  const start = () => ask({ action: "on", pattern: pattern.trim() || "*", responses, all });
  const again = () => { if (on) start(); };

  let picked = $state("");
  // The one that was picked went away by itself: show nothing rather than put another under the pointer.
  const gone = $derived(!!picked && picked.startsWith("p"));
  const past = $derived<PastItem | undefined>(log.find((x) => x.request_id === picked));
  const cur = $derived<HeldItem | undefined>(past ? { ...past, stage: "request" } : items.find((x) => x.request_id === picked) ?? (picked && gone ? undefined : items[0]));
  const curKey = $derived(cur && `${cur.request_id} ${cur.stage}`);
  const OUT = { passed: "went through", changed: "changed", answered: "answered by you", dropped: "dropped" };
  const lines = (h: [string, string][]) => h.map(([k, v]) => `${k}: ${v}`).join("\n");
  const parse = (t: string): [string, string][] => t.split("\n").map((l) => l.trim()).filter(Boolean).map((l) => { const i = l.indexOf(":", 1); return i < 0 ? [l, ""] : [l.slice(0, i).trim(), l.slice(i + 1).trim()]; });

  type Form = { url: string; method: string; status: number; headers: string; body: string };
  let was = $state<Form | null>(null), f = $state<Form>({ url: "", method: "", status: 200, headers: "", body: "" });
  let answer = $state(false), a = $state({ status: 200, headers: "content-type: application/json", body: "" });
  const d = $derived(icpt.detail?.tab_id === id && icpt.detail.request_id === cur?.request_id ? icpt.detail : null);
  $effect(() => { if (curKey) untrack(() => { was = null; answer = false; icpt.detail = null; icpt.resent = null; busy = false; ask({ action: "get", request_id: cur!.request_id }); }); });
  $effect(() => { if (d) untrack(() => { if (!cur) return; f = { url: cur!.url, method: cur!.method, status: cur!.status ?? 200, headers: lines(d!.headers), body: d!.body ?? "" }; was = { ...f }; }); });
  const changed = $derived(!!was && (Object.keys(f) as (keyof Form)[]).some((k) => f[k] !== was![k]));

  let busy = $state(false);
  const back = $derived(icpt.resent?.tab_id === id && icpt.resent.request_id === cur?.request_id ? icpt.resent : null);
  $effect(() => { if (back) busy = false; });

  function rules(e: MouseEvent & { currentTarget: Element }) {
    if (!cur) return;
    const pattern = f.url.split(/[?#]/)[0] + "*", origin = (() => { try { return new URL(f.url).origin; } catch { return f.url; } })();
    const kept = (h: [string, string][]) => h.filter(([k]) => !/^(content-length|content-encoding|transfer-encoding|set-cookie)$/i.test(k));
    const seen = back?.body != null && !back.truncated && !back.binary ? { status: back.status ?? 200, headers: kept(back.headers ?? []), body: back.body }
      : cur.stage === "response" && was && !d?.binary && !d?.truncated ? { status: f.status, headers: kept(parse(f.headers)), body: f.body } : null;
    const row = (label: string, action: NetRuleAction, p = pattern) => ({ label, run: () => makeRule({ pattern: p, action }) });
    menuAt(e.currentTarget, [
      seen ? row("Always give this answer…", { kind: "mock", ...seen }) : row("Always answer it myself…", { kind: "mock", status: 200, headers: [["content-type", "application/json"]], body: "" }),
      row("Change its headers…", { kind: "modify_headers", set: [], remove: [] }),
      row("Change the headers of the answer…", { kind: "modify_response", set: [], remove: [] }),
      row("Send it to another server…", { kind: "redirect", url: "http://localhost:3000/*" }, origin + "/*"),
      row("Delay it…", { kind: "delay", ms: 1000 }),
      row("Block it…", { kind: "block" }),
    ]);
  }

  function go() {
    if (!cur) return;
    if (answer) return ask({ action: "respond", request_id: cur.request_id, status: a.status || 200, headers: parse(a.headers), body: a.body });
    const edit: HeldEdit = {};
    if (was) {
      if (f.url !== was.url) edit.url = f.url.trim();
      if (f.method !== was.method) edit.method = f.method.trim();
      if (f.status !== was.status) edit.status = f.status;
      if (f.headers !== was.headers) edit.headers = parse(f.headers);
      if (f.body !== was.body) edit.body = f.body;
    }
    if (past) { busy = true; icpt.resent = null; return ask({ action: "resend", request_id: cur.request_id, edit }); }
    ask({ action: "continue", request_id: cur.request_id, edit });
  }
  const short = (u: string) => { try { const x = new URL(u); return { host: x.host, path: x.pathname + x.search }; } catch { return { host: "", path: u }; } };
  function key(e: KeyboardEvent) {
    const l = [...items, ...log], i = l.findIndex((x) => x.request_id === cur?.request_id);
    const n = e.key === "ArrowDown" ? l[i + 1] : e.key === "ArrowUp" ? l[i - 1] : undefined;
    if (n) { e.preventDefault(); picked = n.request_id; queueMicrotask(() => document.querySelector<HTMLElement>(".ilist [aria-selected='true']")?.focus()); }
  }
</script>

<div class="mode"><div class="seg" role="radiogroup" aria-label="What to do with requests"><button role="radio" aria-checked={!hold} onclick={() => mode(false)}>Watch</button><button role="radio" aria-checked={hold} onclick={() => mode(true)}>Hold</button></div>
  <span class="truncate" role="status" class:wait={on && items.length > 0}>{!hold ? "The page works as always" : on && items.length ? "The page waits until you let these go" : on ? "The next request stops here" : "Each request stops until you let it go"}</span></div>

{#if !hold}<RequestsPanel {tab} />{:else}
<form class="bar" onsubmit={(e) => { e.preventDefault(); start(); }}>
  <button type="button" class="btn" class:primary={!on} onclick={() => (on ? ask({ action: "off" }) : start())}><Icon name={on ? "pause" : "play"} size={13} /> {on ? "Stop holding" : "Hold requests"}</button>
  <input class="field mono" bind:value={pattern} placeholder="Every address, or a pattern: *api.example.com/*" aria-label="Address pattern" spellcheck="false" onchange={again} />
  <label class="chk"><input type="checkbox" bind:checked={responses} onchange={again} />Answers too</label>
  <label class="chk"><input type="checkbox" bind:checked={all} onchange={again} />Images, styles and scripts too</label>
</form>

{#if items.length || log.length}
  <div class="two">
    <div class="left">
      {#if items.length}<div class="hd"><span>{items.length} waiting</span><span class="sp"></span><button class="btn quiet" onclick={() => ask({ action: "continue" })}>Continue all</button><button class="btn quiet" onclick={() => ask({ action: "abort" })}>Drop all</button></div>{/if}
      <div class="ilist" role="listbox" aria-label="Requests" tabindex="-1" onkeydown={key}>
        {#each items as x (x.request_id + x.stage)}{@const s = short(x.url)}
          <button role="option" aria-selected={x.request_id === cur?.request_id} tabindex={x.request_id === cur?.request_id ? 0 : -1} onclick={() => (picked = x.request_id)} title={x.url}>
            <span class="m" class:ans={x.stage === "response"}>{x.stage === "response" ? x.status : x.method}</span>
            <span class="u"><span class="truncate">{s.path}</span><span class="truncate h">{s.host}{x.stage === "response" ? ", answer" : ""}</span></span></button>
        {/each}
        {#if log.length}<div class="hd in" role="presentation"><span>Seen</span><span class="sp"></span><button class="btn quiet" onclick={() => ask({ action: "clear" })}>Clear</button></div>{/if}
        {#each log as x (x.request_id)}{@const s = short(x.url)}
          <button role="option" class="past" aria-selected={x.request_id === cur?.request_id} tabindex={x.request_id === cur?.request_id ? 0 : -1} onclick={() => (picked = x.request_id)} title={x.url}>
            <span class="m">{x.method}</span>
            <span class="u"><span class="truncate">{s.path}</span><span class="truncate h">{x.status ? `${x.status}, ` : ""}{OUT[x.outcome]}, {s.host}</span></span></button>
        {/each}
      </div>
    </div>
    <div class="ed">{#if cur}
      <div class="acts">
        {#if past}<button class="btn primary" disabled={busy || !was} onclick={go}>{busy ? "Sending…" : changed ? "Send again with changes" : "Send again"}</button>
        {:else}<button class="btn primary" onclick={go}>{answer ? "Send this answer" : changed ? "Continue with changes" : "Continue"}</button>
        <button class="btn" onclick={() => cur && ask({ action: "abort", request_id: cur.request_id })}>Drop</button>
        {#if cur.stage === "request"}<button class="btn quiet" aria-pressed={answer} onclick={() => (answer = !answer)}>{answer ? "Back to the request" : "Answer it myself"}</button>{/if}{/if}
        {#if !answer}<button class="btn quiet" aria-haspopup="menu" onclick={rules}>Make a rule <Icon name="down" size={12} /></button>{/if}
      </div>
      {#if back}<div class="back" role="status">
        {#if back.error}<b class="bad">{back.error}</b>
        {:else}<b>Answer: {back.status}</b><details><summary>{back.headers?.length ?? 0} headers</summary><pre>{lines(back.headers ?? [])}</pre></details>{#if back.binary}<span>The answer is not text (an image or a file).</span>{:else}<pre>{back.body || "(empty)"}</pre>{#if back.truncated}<span>Only the beginning is shown.</span>{/if}{/if}{/if}
      </div>{/if}
      {#if answer}
        <label>Status<input class="field num" type="number" min="100" max="599" bind:value={a.status} /></label>
        <label>Headers<textarea class="field mono" rows="2" bind:value={a.headers} spellcheck="false"></textarea></label>
        <label class="grow">Body<textarea class="field mono" bind:value={a.body} placeholder={'{"ok": true}'} spellcheck="false"></textarea></label>
      {:else if was}
        {#if cur.stage === "request"}
          <div class="row"><label>Method<input class="field mono num" bind:value={f.method} spellcheck="false" /></label><label class="grow">Address<input class="field mono" bind:value={f.url} spellcheck="false" /></label></div>
        {:else}<label>Status<input class="field num" type="number" min="100" max="599" bind:value={f.status} /></label>{/if}
        <label>Headers<textarea class="field mono" rows="5" bind:value={f.headers} spellcheck="false"></textarea></label>
        {#if d?.binary}<p class="note">The body is not text (an image or a file), so it cannot be edited here.</p>
        {:else if d?.truncated}<p class="note">The body is larger than 5 MB, so it cannot be edited here.</p>
        {:else}<label class="grow">Body<textarea class="field mono" bind:value={f.body} placeholder={cur.stage === "request" ? "This request has no body" : ""} spellcheck="false"></textarea></label>{/if}
      {/if}
      {:else}<p class="note">Pick a request to look at it, to send it again with changes, or to make a rule of it.</p>{/if}</div>
  </div>
{:else}
  <div class="none">
    {#if on}<p><b>Waiting for the next request</b></p><p>Use the page. Each {all ? "request" : "page or data request"} that matches stops here first.</p>
    {:else}<p><b>Stop requests before they leave</b></p><p>Read them, change address, headers or body, answer them yourself, or drop them. The page waits meanwhile, so a chat or a form seems to hang until you press Continue. Only this tab is affected.</p>{/if}
  </div>
{/if}{/if}

<style>
  .mode { display: flex; align-items: center; gap: 10px; padding: 6px 10px 0; font-size: 12px; color: var(--text-muted); flex: none; } .mode .wait { color: var(--warn); font-weight: 500; }
  .bar { display: flex; flex-wrap: wrap; align-items: center; gap: 8px 12px; padding: 6px 10px; border-bottom: 1px solid var(--border); flex: none; }
  .bar .btn { display: flex; align-items: center; gap: 6px; } .bar .field { flex: 1 1 200px; width: auto; min-width: 120px; }
  .chk { display: flex; align-items: center; gap: 6px; font-size: 12px; color: var(--text-muted); white-space: nowrap; }
  .mono { font-family: var(--mono); font-size: 12px; }
  .two { flex: 1; min-height: 0; display: grid; grid-template-columns: minmax(180px, 34%) 1fr; }
  .left { display: flex; flex-direction: column; min-height: 0; border-right: 1px solid var(--border); }
  .hd { display: flex; align-items: center; gap: 2px; height: 34px; padding: 0 4px 0 12px; font-size: 12px; color: var(--text-muted); border-bottom: 1px solid var(--border); white-space: nowrap; overflow: hidden; }
  .hd .btn { padding: 0 7px; } .sp { flex: 1; }
  .ilist { flex: 1; overflow: auto; padding: 4px; }
  .ilist button { display: flex; align-items: center; gap: 10px; width: 100%; height: 40px; padding: 0 8px; border-radius: var(--radius-sm); text-align: left; }
  .ilist button:hover { background: var(--surface-2); } .ilist button[aria-selected="true"] { background: var(--accent-soft); }
  .m { flex: none; width: 46px; font: 600 11px var(--mono); color: var(--accent); } .m.ans { color: var(--ok); }
  .u { display: grid; min-width: 0; font-size: 12.5px; line-height: 1.35; } .h { font-size: 11.5px; color: var(--text-muted); }
  .ed { display: flex; flex-direction: column; gap: 8px; min-height: 0; overflow: auto; padding: 8px 12px 12px; }
  .acts { display: flex; flex-wrap: wrap; gap: 6px; }
  label { font-size: 12px; color: var(--text-muted); } .ed label { display: flex; flex-direction: column; gap: 4px; }
  .row { display: flex; gap: 8px; } .grow { flex: 1; min-width: 0; } .num { width: 90px; }
  textarea.field { height: auto; padding: 6px 9px; resize: vertical; line-height: 1.5; } .ed > .grow { min-height: 84px; } .ed > .grow textarea { flex: 1; min-height: 60px; }
  .none { margin: auto; padding: 16px; max-width: 420px; text-align: center; color: var(--text-muted); font-size: 12.5px; line-height: 1.5; } .none p { margin: 0 0 4px; } .none b { color: var(--text); font-size: 13px; }
  .hd.in { margin: 4px -4px; border-top: 1px solid var(--border); } .hd.in:first-child { margin-top: -4px; border-top: 0; } .ilist .hd.in .btn { width: auto; height: 28px; } .past .m { color: var(--text-muted); }
  .back { flex: none; display: grid; gap: 6px; padding: 8px 10px; border-radius: var(--radius-sm); background: var(--surface-2); font-size: 12px; } .back .bad { color: var(--danger); font-weight: 500; }
  .back pre { margin: 0; max-height: 180px; overflow: auto; font: 12px/1.5 var(--mono); white-space: pre-wrap; overflow-wrap: anywhere; user-select: text; }
  .note { margin: 0; font-size: 12px; color: var(--text-muted); }
</style>
