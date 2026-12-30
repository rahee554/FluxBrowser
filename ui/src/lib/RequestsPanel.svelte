<script lang="ts" module>
  // Kept while the dock shows something else.
  const kept = $state({ q: "", method: "", type: "", format: "har" as "har" | "json" | "curl" | "csv", bodies: true, secrets: false });
</script>

<script lang="ts">
  import { untrack } from "svelte";
  import { SvelteSet } from "svelte/reactivity";
  import type { NetEntry, Tab } from "./types";
  import { net, makeRule } from "./dock.net.svelte";
  import { copyText, send } from "./ipc.svelte";
  import { feat } from "./edition";
  import { menuAt, toast } from "./ui.svelte";
  import { fromSeen } from "./api.svelte";
  import Icon from "./Icon.svelte";
  import JsonBox from "./JsonBox.svelte";

  // Every request of this tab, without holding any of them. Agents read the same list with net_list and net_get.
  let { tab }: { tab: Tab } = $props();
  const id = untrack(() => tab.id); // one panel per tab
  const on = $derived(!!tab.net_capture);
  const all = $derived(net.seen[id] ?? []);
  const KINDS: Record<string, string> = { document: "Page", xhr: "Data", fetch: "Data", script: "Script", stylesheet: "Style", image: "Image", font: "Font", media: "Media", websocket: "Socket", preflight: "Preflight" };
  const kindOf = (e: NetEntry) => KINDS[e.rtype.toLowerCase()] ?? "Other";
  const methods = $derived([...new Set(all.map((e) => e.method))].sort()), kinds = $derived([...new Set(all.map(kindOf))].sort());
  const list = $derived(((q) => all.filter((e) => (!kept.method || e.method === kept.method) && (!kept.type || kindOf(e) === kept.type) && (!q || e.url.toLowerCase().includes(q) || String(e.status ?? "").startsWith(q))))(kept.q.trim().toLowerCase()));
  const MOST = 400; // rows drawn; the newest
  const shown = $derived(list.slice(-MOST).reverse());

  const picked = new SvelteSet<string>();
  const chosen = $derived(list.filter((e) => picked.has(e.req_id)));
  const every = $derived(!!list.length && chosen.length === list.length);
  const tickAll = () => { if (every) picked.clear(); else for (const e of list) picked.add(e.req_id); };
  let cur = $state("");
  const entry = $derived(all.find((e) => e.req_id === cur));
  const d = $derived(net.detail?.tab_id === id && net.detail.entry.req_id === cur ? net.detail : null);
  let part = $state<"answer" | "sent" | "headers">("answer");
  function look(e: NetEntry) { cur = e.req_id; net.detail = null; send({ cmd: "net_get", id, req_id: e.req_id, body: true }); }
  // The answer came after it was opened.
  $effect(() => { if (entry?.total_ms != null && untrack(() => d && d.entry.total_ms == null)) send({ cmd: "net_get", id, req_id: cur, body: true }); });

  const start = () => send({ cmd: "net_capture", id, on: !on });
  const clear = () => { send({ cmd: "net_clear", id }); net.seen = { ...net.seen, [id]: [] }; picked.clear(); cur = ""; };
  const save = () => {
    send({ cmd: "net_export", id, req_ids: (picked.size ? chosen : list).map((e) => e.req_id), format: kept.format, bodies: kept.bodies, secrets: kept.secrets });
    kept.secrets = false; // asked for each file anew
  };
  const many = $derived(picked.size ? chosen.length : list.length);

  const short = (u: string) => { try { const x = new URL(u); return { host: x.host, path: x.pathname + x.search }; } catch { return { host: "", path: u }; } };
  const said = (e: NetEntry) => (e.blocked_by_shield ? "Blocked" : e.blocked_by_rule ? "Rule" : e.failed ? "Failed" : e.status ?? "…");
  const size = (n: number | null) => (n == null ? "" : n < 1000 ? `${n} B` : n < 1e6 ? `${(n / 1024).toFixed(0)} KB` : `${(n / 1048576).toFixed(1)} MB`);
  const ms = (n: number | null) => (n == null ? "" : n < 1000 ? `${Math.round(n)} ms` : `${(n / 1000).toFixed(1)} s`);
  const mimeOf = (h: [string, string][]) => h.find((x) => x[0].toLowerCase() === "content-type")?.[1] ?? "";
  const copy = (t: string) => copyText(t) && toast("Copied", "info", undefined, { icon: "copy" });
  function key(e: KeyboardEvent) {
    const i = shown.findIndex((x) => x.req_id === cur), n = e.key === "ArrowDown" ? shown[i + 1] : e.key === "ArrowUp" ? shown[i - 1] : undefined;
    if (n) { e.preventDefault(); look(n); queueMicrotask(() => document.querySelector<HTMLElement>(".reqs [aria-current='true']")?.focus()); }
  }
</script>

<div class="bar">
  <button class="btn" class:primary={!on} onclick={start}><Icon name={on ? "pause" : "play"} size={13} /> {on ? "Stop" : "Record"}</button>
  <input class="field" type="search" bind:value={kept.q} placeholder="Filter by address or status" aria-label="Filter requests" spellcheck="false" />
  <select class="field s" bind:value={kept.method} aria-label="Method"><option value="">Every method</option>{#each methods as m}<option>{m}</option>{/each}{#if kept.method && !methods.includes(kept.method)}<option>{kept.method}</option>{/if}</select>
  <select class="field s" bind:value={kept.type} aria-label="Kind"><option value="">Every kind</option>{#each kinds as k}<option>{k}</option>{/each}{#if kept.type && !kinds.includes(kept.type)}<option>{kept.type}</option>{/if}</select>
  {#if all.length}<button class="btn quiet" onclick={clear}>Clear</button>{/if}
</div>

{#if !all.length}
  <div class="none">{#if on}<p><b>Recording</b></p><p>Use the page, or reload it to see everything it asks for.</p><button class="btn" onclick={() => send({ cmd: "reload", id })}>Reload the page</button>
    {:else}<p><b>See what this page asks for</b></p><p>Requests are recorded and nothing is held back. Then pick some and save them to a file. AI agents that work in this tab can read the list too.</p>{/if}</div>
{:else}
  <div class="two" class:open={!!entry}>
    <div class="left">
      <div class="reqs" onkeydown={key} role="presentation">
        <table>
          <thead><tr><th class="c"><input type="checkbox" checked={every} indeterminate={!every && chosen.length > 0} onchange={tickAll} aria-label="Pick all" /></th><th>Request</th><th class="st">Status</th><th class="x">Kind</th><th class="x r">Size</th><th class="x r">Time</th></tr></thead>
          <tbody>{#each shown as e (e.req_id)}{@const s = short(e.url)}
            <tr class:on={e.req_id === cur}><td class="c"><input type="checkbox" checked={picked.has(e.req_id)} onchange={() => (picked.has(e.req_id) ? picked.delete(e.req_id) : picked.add(e.req_id))} aria-label="Pick {e.method} {s.path}" /></td>
              <td class="u"><button aria-current={e.req_id === cur} title={e.url} onclick={() => look(e)}><b>{e.method}</b><span class="truncate">{s.path}</span><span class="truncate h">{s.host}</span></button></td>
              <td class="st" class:bad={!!e.failed || (e.status ?? 0) >= 400} title={e.failed ?? ""}>{said(e)}</td><td class="x">{kindOf(e)}</td><td class="x r">{size(e.size)}</td><td class="x r">{ms(e.total_ms)}</td></tr>{/each}</tbody>
        </table>
        {#if list.length > MOST}<p class="note">The newest {MOST} of {list.length} are shown. Saving takes them all.</p>{:else if !list.length}<p class="note">Nothing matches the filter.</p>{/if}
      </div>
      <div class="save">
        <select class="field s" bind:value={kept.format} aria-label="File format"><option value="har">HAR</option><option value="json">JSON</option><option value="curl">cURL commands</option><option value="csv">Table (CSV)</option></select>
        {#if kept.format === "har" || kept.format === "json"}<label class="chk"><input type="checkbox" bind:checked={kept.bodies} />Answers</label>{/if}
        {#if kept.format !== "csv"}<label class="chk" title="Off: cookies, sign-in and key headers are left out of the file. Addresses and contents are saved as they are, so look through them before you share it. On: whoever has the file can use your sign-in."><input type="checkbox" bind:checked={kept.secrets} />Cookies and keys</label>{/if}
        <button class="btn primary" disabled={!many} onclick={save}><Icon name="download" size={13} /> Save {picked.size ? `${many} picked` : many === all.length ? `all ${many}` : `these ${many}`}</button>
      </div>
    </div>
    {#if entry}<div class="ed">
      <div class="acts"><b class="mono">{entry.method}</b><span class="addr mono" title={entry.url}>{entry.url}</span><button class="icon-btn" aria-label="Close" title="Close" onclick={() => (cur = "")}><Icon name="x" size={14} /></button></div>
      {#if d}
        <div class="acts">
          {#if feat("api_client")}<button class="btn" onclick={() => fromSeen(d)}>Open in API client</button>{/if}
          <button class="btn quiet" onclick={() => copy(d.curl ?? "")}>Copy as cURL</button>
          {#if feat("request_rules")}<button class="btn quiet" aria-haspopup="menu" onclick={(e) => { const p = entry.url.split(/[?#]/)[0] + "*"; menuAt(e.currentTarget, [
            { label: "Always give this answer…", disabled: d.body?.text === undefined, run: () => makeRule({ pattern: p, action: { kind: "mock", status: entry.status ?? 200, headers: d.res_headers.filter(([k]) => !/^(content-length|content-encoding|transfer-encoding|set-cookie)$/i.test(k)), body: d.body?.text ?? "" } }) },
            { label: "Send it to another server…", run: () => makeRule({ pattern: new URL(entry.url).origin + "/*", action: { kind: "redirect", url: "http://localhost:3000/*" } }) },
            { label: "Delay it…", run: () => makeRule({ pattern: p, action: { kind: "delay", ms: 1000 } }) }, { label: "Block it…", run: () => makeRule({ pattern: p, action: { kind: "block" } }) }]); }}>Make a rule <Icon name="down" size={12} /></button>{/if}
        </div>
        <div class="parts" role="tablist" aria-label="Request">{#each [["answer", "Answer"], ["sent", "Sent"], ["headers", "Headers"]] as const as [v, l]}<button role="tab" aria-selected={part === v} onclick={() => (part = v)}>{l}</button>{/each}</div>
        <div class="out">
          {#if part === "answer"}
            {#if entry.failed}<p class="note">Failed: {entry.failed}</p>
            {:else if d.body?.text !== undefined}{#if d.body.truncated}<p class="note">Only the first 5 MB are shown.</p>{/if}<JsonBox text={d.body.text} kind={entry.mime ?? ""} />
            {:else if d.body?.base64 && /^image\//.test(entry.mime ?? "")}<img alt="The answer" src="data:{entry.mime};base64,{d.body.base64}" />
            {:else}<p class="note">{d.body?.base64 ? "The answer is a file, not text." : d.body_error ? "The browser no longer has this answer." : "No answer yet."}</p>{/if}
          {:else if part === "sent"}{#if d.req_body}<JsonBox text={d.req_body.text} kind={mimeOf(d.req_headers)} />{:else}<p class="note">This request has no body.</p>{/if}
          {:else}{#each [["Answer", d.res_headers], ["Request", d.req_headers]] as const as [t, h]}<h4>{t}</h4><table class="hs"><tbody>{#each h as [k, v]}<tr><th>{k}</th><td>{v}</td></tr>{/each}</tbody></table>{/each}{/if}
        </div>
      {/if}
    </div>{/if}
  </div>
{/if}

<style>
  .bar, .save { display: flex; flex-wrap: wrap; align-items: center; gap: 6px 8px; padding: 6px 10px; flex: none; } .bar { border-bottom: 1px solid var(--border); } .save { border-top: 1px solid var(--border); }
  .bar .btn, .save .btn { display: flex; align-items: center; gap: 6px; } .bar input { flex: 1 1 140px; width: auto; min-width: 100px; } .s { width: auto; flex: none; } .save .btn { margin-left: auto; }
  .chk { display: flex; align-items: center; gap: 6px; font-size: 12px; color: var(--text-muted); white-space: nowrap; }
  .two { flex: 1; min-height: 0; display: grid; } .two.open { grid-template-columns: minmax(220px, 1fr) minmax(0, 1.1fr); } .left { display: flex; flex-direction: column; min-height: 0; min-width: 0; } .open .left { border-right: 1px solid var(--border); }
  :global(.dock.right) .two.open { grid-template-columns: 1fr; grid-template-rows: minmax(0, 1fr) minmax(0, 1.2fr); } :global(.dock.right) .open .left { border-right: 0; border-bottom: 1px solid var(--border); }
  .reqs { flex: 1; min-height: 0; overflow: auto; container-type: inline-size; } table { width: 100%; border-collapse: collapse; table-layout: fixed; font-size: 12px; }
  thead th { position: sticky; top: 0; z-index: 1; height: 28px; padding: 0 8px; text-align: left; font-weight: 500; color: var(--text-muted); background: var(--bar); box-shadow: 0 1px 0 var(--border); }
  td { height: 28px; padding: 0 8px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; color: var(--text-muted); font-variant-numeric: tabular-nums; } tr:hover td { background: var(--surface-2); } tr.on td { background: var(--accent-soft); }
  .c { width: 32px; padding-right: 0; } .st { width: 62px; } .x { width: 66px; } .r { text-align: right !important; } .u { padding: 0; } .bad { color: var(--danger); }
  .u button { display: flex; align-items: center; gap: 8px; width: 100%; height: 28px; padding: 0 8px; text-align: left; color: var(--text); } .u b { flex: none; width: 46px; font: 600 11px var(--mono); color: var(--accent); } .u .truncate { min-width: 0; flex: 0 1 auto; } .u .h { flex: 1 100 auto; color: var(--text-muted); }
  @container (max-width: 520px) { .x { display: none; } }
  .ed { display: flex; flex-direction: column; min-width: 0; min-height: 0; } .acts { display: flex; align-items: center; flex-wrap: wrap; gap: 6px; padding: 6px 10px 0; flex: none; } .acts:first-child { flex-wrap: nowrap; } .addr { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; user-select: text; } .mono { font-family: var(--mono); font-size: 12px; }
  .parts { display: flex; gap: 2px; padding: 0 8px; margin-top: 4px; flex: none; border-bottom: 1px solid var(--border); } .parts button { height: 28px; padding: 0 9px; font-size: 12px; color: var(--text-muted); border-bottom: 2px solid transparent; } .parts button:hover { color: var(--text); } .parts button[aria-selected="true"] { color: var(--text); border-color: var(--accent); }
  .out { flex: 1; min-height: 0; overflow: auto; } img { display: block; max-width: 100%; margin: 12px auto; } h4 { margin: 10px 12px 2px; font-size: 12px; } .hs { font: 12px/1.5 var(--mono); user-select: text; } .hs th { width: 36%; padding: 3px 12px; text-align: left; vertical-align: top; font-weight: 500; color: var(--text-muted); overflow-wrap: anywhere; } .hs td { height: auto; padding: 3px 12px; white-space: normal; overflow-wrap: anywhere; color: var(--text); }
  .note { margin: 0; padding: 10px 12px; font-size: 12px; color: var(--text-muted); }
  .none { margin: auto; padding: 16px; max-width: 420px; text-align: center; color: var(--text-muted); font-size: 12.5px; line-height: 1.5; } .none p { margin: 0 0 6px; } .none b { color: var(--text); font-size: 13px; }
</style>
