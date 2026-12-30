<script lang="ts">
  import { untrack } from "svelte";
  import type { Snippet, Tab } from "./types";
  import { app } from "./store.svelte";
  import { copyText, send } from "./ipc.svelte";
  import { confirmDialog, menuAt, toast } from "./ui.svelte";
  import { api, at, blank, CHECKS, fromCurl, go, judge, load, METHODS, read, ready, toCurl, toFetch, vars, type ApiSaved, type Row } from "./api.svelte";
  import Icon from "./Icon.svelte";
  import JsonBox from "./JsonBox.svelte";
  import RowsEdit from "./RowsEdit.svelte";

  // Requests of the user to an API (docs/IPC.md, "API client"). Flux sends them itself, so CORS does not apply.
  let { tab }: { tab?: Tab } = $props();
  const r = $derived(api.req), a = $derived(api.answer);
  const mine = $derived(app.s.settings.api_requests ?? []);
  const open = $derived(mine.find((s) => s.id === api.id));
  const packed = $derived(JSON.stringify(r));
  const changed = $derived(open ? open.code !== packed || open.name !== api.name.trim() : !!r.url.trim());
  let part = $state<"params" | "headers" | "auth" | "body" | "checks" | "vars" | "more">("params"), side = $state<"saved" | "past">("saved"), view = $state<"body" | "headers" | "checks">("body");

  // The parameters are the part of the address after "?": both can be edited.
  const cut = (u: string): [string, string, string] => { const [b, ...h] = u.split("#"), i = b.indexOf("?"); return [i < 0 ? b : b.slice(0, i), i < 0 ? "" : b.slice(i + 1), h.length ? "#" + h.join("#") : ""]; };
  const plain = (s: string) => { try { return decodeURIComponent(s.replaceAll("+", " ")); } catch { return s; } };
  const wrap = (s: string) => encodeURIComponent(s).replace(/%7B%7B(.*?)%7D%7D/gi, (_, k) => `{{${plain(k)}}}`);
  const split = (u: string): Row[] => cut(u)[1].split("&").filter(Boolean).map((p) => { const i = p.indexOf("="); return i < 0 ? [plain(p), "", true] : [plain(p.slice(0, i)), plain(p.slice(i + 1)), true]; });
  let params = $state<Row[]>([]), from = "";
  $effect(() => { const u = r.url; if (u !== from) untrack(() => { from = u; params = [...split(u), ...params.filter((p) => !p[2])]; }); });
  $effect(() => {
    const own = params.filter((p) => p[2] && (p[0] || p[1])), s = own.map(([k, v]) => wrap(k) + (v ? "=" + wrap(v) : "")).join("&"), same = JSON.stringify(own);
    untrack(() => { if (r.url !== from || JSON.stringify(split(from)) === same) return; const [b, , h] = cut(from); from = b + (s ? "?" + s : "") + h; r.url = from; });
  });

  const failed = $derived(a && !a.error ? r.checks.map((c) => judge(c, a)) : []);
  const bad = $derived(failed.filter((x) => x !== null).length);
  const jsonNow = $derived.by(() => { try { return JSON.parse(a?.body ?? ""); } catch { return undefined; } });
  const bodyWrong = $derived.by(() => { if (r.body.kind !== "json" || !r.body.text.trim() || r.body.text.includes("{{")) return ""; try { JSON.parse(r.body.text); return ""; } catch (e) { return (e as Error).message; } });

  function start() { if (r.url.trim()) { view = r.checks.length ? view : view === "checks" ? "body" : view; go(tab?.id ?? null); } }
  function paste(e: ClipboardEvent) {
    const c = fromCurl(e.clipboardData?.getData("text") ?? "");
    if (c) { e.preventDefault(); leave(() => { load(c); toast("The cURL command is filled in", "info"); }); }
  }
  const newId = () => Array.from(crypto.getRandomValues(new Uint8Array(8)), (b) => b.toString(16).padStart(2, "0")).join("");
  const store = (api_requests: Snippet[]) => send({ cmd: "set_settings", settings: { api_requests } });
  const leave = (then: () => void) => (changed && (open || api.past.every((p) => JSON.stringify(p.req) !== packed)) ? confirmDialog({ title: "Leave without saving?", message: "Your changes to this request are lost.", confirm: "Leave", danger: true, onOk: then }) : then());
  function save() {
    if (!r.url.trim()) return;
    if (!open && mine.length >= 100) return void toast("There is room for 100 requests. Delete one first.", "error");
    const s = { id: open?.id ?? newId(), name: api.name.trim() || `${r.method} ${cut(r.url)[0].replace(/^https?:\/\//, "")}`.slice(0, 60), code: packed };
    store(open ? mine.map((x) => (x.id === s.id ? s : x)) : [...mine, s]);
    api.id = s.id; api.name = s.name;
  }
  const drop = (s: Snippet) => confirmDialog({ title: `Delete “${s.name}”?`, confirm: "Delete", danger: true, onOk: () => { store(mine.filter((x) => x.id !== s.id)); if (api.id === s.id) load(blank()); } });
  const pick = (s: Snippet) => leave(() => { const x = read(s.code); if (x) load(x, s.id, s.name); else toast("This request is damaged and cannot be opened.", "error"); });
  const copyAs = (f: typeof toCurl) => { try { if (copyText(f(ready($state.snapshot(r) as ApiSaved)))) toast("Copied", "info", undefined, { icon: "copy" }); } catch (e) { toast(String(e), "error"); } };
  const tidy = () => { try { r.body.text = JSON.stringify(JSON.parse(r.body.text), null, 2); } catch { /* shown below the field */ } };
  function key(e: KeyboardEvent) { if (e.ctrlKey && e.key === "Enter") { e.preventDefault(); start(); } else if (e.ctrlKey && e.key.toLowerCase() === "s") { e.preventDefault(); save(); } }
  const size = (n: number) => (n < 1024 ? `${n} B` : n < 1 << 20 ? `${(n / 1024).toFixed(1)} KB` : `${(n / (1 << 20)).toFixed(1)} MB`);
  const on = (x: Row[]) => x.filter((h) => h[2] && h[0]).length;
  const PARTS = $derived([["params", "Parameters", on(params)], ["headers", "Headers", on(r.headers)], ["auth", "Sign-in", r.auth.kind === "none" ? 0 : 1], ["body", "Body", r.body.kind === "none" ? 0 : 1], ["checks", "Checks", r.checks.length], ["vars", "Variables", Object.keys(vars()).length], ["more", "Options", 0]] as const);
  const COMMON = ["Accept", "Accept-Language", "Authorization", "Cache-Control", "Content-Type", "Cookie", "If-None-Match", "Origin", "Referer", "User-Agent", "X-API-Key", "X-Requested-With"];
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="wrap" onkeydown={key}>
  <aside>
    <div class="head"><button class="btn" onclick={() => leave(() => load(blank()))}><Icon name="plus" size={13} />New</button><span class="sp"></span>
      <div class="seg" role="radiogroup" aria-label="List">{#each [["saved", "Saved"], ["past", "History"]] as const as [v, l]}<button role="radio" aria-checked={side === v} onclick={() => (side = v)}>{l}</button>{/each}</div></div>
    <ul>
      {#if side === "saved"}{#each mine as s (s.id)}<li class:on={s.id === api.id}><button class="go truncate" onclick={() => pick(s)}>{s.name}</button><button class="icon-btn" aria-label="Delete {s.name}" title="Delete" onclick={() => drop(s)}><Icon name="trash" size={13} /></button></li>
        {:else}<li class="none">Requests you save appear here.</li>{/each}
      {:else}{#each api.past as p (p.at)}<li><button class="go" title={p.name} onclick={() => leave(() => load(p.req))}><b class:bad={!p.status || p.status >= 400}>{p.status ?? "failed"}</b><span class="truncate">{p.name}</span></button></li>
        {:else}<li class="none">What you send appears here until you close Flux.</li>{/each}{/if}
    </ul>
  </aside>

  <div class="work">
    <form class="line" onsubmit={(e) => { e.preventDefault(); start(); }}>
      <input class="field mono me" list="api-methods" bind:value={r.method} aria-label="Method" maxlength="20" spellcheck="false" onfocus={(e) => e.currentTarget.select()} />
      <input class="field mono url" bind:value={r.url} onpaste={paste} placeholder={"https://api.example.com/items, or paste a cURL command"} aria-label="Address" spellcheck="false" />
      {#if api.waits}<button type="button" class="btn" onclick={() => (api.waits = 0)}>Cancel</button>{:else}<button class="btn primary" type="submit" title="Send (Ctrl+Enter)" disabled={!r.url.trim()}>Send</button>{/if}
      <button type="button" class="btn" title="Save (Ctrl+S)" disabled={!changed} onclick={save}>Save</button>
      <button type="button" class="icon-btn" aria-label="More" title="More" aria-haspopup="menu" onclick={(e) => menuAt(e.currentTarget, [{ label: "Copy as cURL", icon: "copy", disabled: !r.url.trim(), run: () => copyAs(toCurl) }, { label: "Copy as JavaScript (fetch)", icon: "code", disabled: !r.url.trim(), run: () => copyAs(toFetch) }, ...(tab && /^https?:/.test(tab.url) ? [{ label: "Use the address of this page", icon: "globe", run: () => (r.url = tab.url) }] : [])])}><Icon name="more" size={15} /></button>
    </form>
    <datalist id="api-methods">{#each METHODS as m}<option value={m}></option>{/each}</datalist><datalist id="api-headers">{#each COMMON as h}<option value={h}></option>{/each}</datalist>

    <div class="parts" role="tablist" aria-label="Request">{#each PARTS as [v, l, n]}<button role="tab" aria-selected={part === v} onclick={() => (part = v)}>{l}{#if n}<span class="n">{n}</span>{/if}</button>{/each}</div>
    <div class="edit" role="tabpanel">
      {#if part === "params"}<RowsEdit rows={params} what="parameter" />
      {:else if part === "headers"}<RowsEdit rows={r.headers} what="header" list="api-headers" />
      {:else if part === "auth"}
        <div class="seg" role="radiogroup" aria-label="Sign-in">{#each [["none", "None"], ["bearer", "Bearer token"], ["basic", "Name and password"]] as const as [v, l]}<button role="radio" aria-checked={r.auth.kind === v} onclick={() => (r.auth.kind = v)}>{l}</button>{/each}</div>
        {#if r.auth.kind === "bearer"}<label>Token<input class="field mono" bind:value={r.auth.token} placeholder={"{{token}}"} autocomplete="off" spellcheck="false" /></label>
        {:else if r.auth.kind === "basic"}<div class="two"><label>Name<input class="field mono" bind:value={r.auth.user} autocomplete="off" spellcheck="false" /></label><label>Password<input class="field mono" type="password" bind:value={r.auth.pass} autocomplete="off" /></label></div>{/if}
      {:else if part === "body"}
        <div class="head flat"><div class="seg" role="radiogroup" aria-label="Kind of body">{#each [["none", "None"], ["json", "JSON"], ["form", "Form"], ["text", "Text"]] as const as [v, l]}<button role="radio" aria-checked={r.body.kind === v} onclick={() => { r.body.kind = v; if (v !== "none" && r.method === "GET") r.method = "POST"; }}>{l}</button>{/each}</div>
          {#if r.body.kind === "json"}<button class="btn quiet" disabled={!r.body.text.trim() || !!bodyWrong} onclick={tidy}>Tidy up</button>{/if}</div>
        {#if r.body.kind === "form"}<RowsEdit rows={r.body.form} what="field" />
        {:else if r.body.kind !== "none"}<textarea class="field mono" bind:value={r.body.text} spellcheck="false" aria-label="Body" placeholder={r.body.kind === "json" ? '{ "name": "{{name}}" }' : ""}></textarea>{#if bodyWrong}<p class="note bad">Not valid JSON: {bodyWrong}</p>{/if}{/if}
      {:else if part === "checks"}
        {#each r.checks as c, i}<div class="chk"><select class="field" bind:value={c.what} aria-label="What to check">{#each CHECKS as [v, l]}<option value={v}>{l}</option>{/each}</select>
          {#if c.what === "path" || c.what === "header"}<input class="field mono" bind:value={c.key} placeholder={c.what === "path" ? "data.items[0].id" : "content-type"} aria-label={c.what === "path" ? "Path" : "Name of the header"} spellcheck="false" />{/if}
          <input class="field mono" bind:value={c.value} placeholder={c.what === "status" ? "200 or 2xx" : c.what === "time" ? "500" : c.what === "text" ? "text" : "value; empty = is there"} aria-label="Expected value" spellcheck="false" />
          <button class="icon-btn" aria-label="Remove this check" title="Remove" onclick={() => r.checks.splice(i, 1)}><Icon name="x" size={13} /></button></div>{/each}
        <div class="head flat"><button class="btn" onclick={() => r.checks.push(r.checks.length ? { what: "path", key: "", value: "" } : { what: "status", key: "", value: "200" })}><Icon name="plus" size={13} />Add a check</button><span class="note">Each answer is tested against them.</span></div>
      {:else if part === "vars"}
        <textarea class="field mono" value={app.s.settings.api_vars ?? ""} spellcheck="false" aria-label="Variables" placeholder={"base=http://localhost:3000\ntoken=…"} onchange={(e) => send({ cmd: "set_settings", settings: { api_vars: e.currentTarget.value } })}></textarea>
        <p class="note">One per line. Write {"{{base}}"} in the address, a header, the sign-in or the body to use it. {app.s.update?.copy === "portable" ? "This portable copy keeps them as plain text beside Flux, so do not put real keys here." : "They are kept encrypted on this computer."} AI agents cannot read them.</p>
      {:else}
        <label class="tick"><input type="checkbox" bind:checked={r.cookies} disabled={!tab} /><span>With the cookies of this tab<span class="note">As if the page had asked. They go only to the address above, not to where it redirects.</span></span></label>
        <label class="tick"><input type="checkbox" bind:checked={r.follow} /><span>Follow redirects</span></label>
        <label class="tick"><input type="checkbox" bind:checked={r.any_cert} /><span>Accept any certificate<span class="note">Only for servers of your own: nobody checks who answers.</span></span></label>
        <label class="tick"><input class="field num" type="number" min="1" max="300" bind:value={r.timeout_s} /><span>seconds until it is given up</span></label>
      {/if}
    </div>

    <div class="answer" aria-live="polite">
      {#if api.waits}<p class="mid">Waiting for the answer…</p>
      {:else if !a}<p class="mid">The answer appears here.</p>
      {:else if a.error}<p class="mid bad"><Icon name="warn" size={14} /> {a.error}</p>
      {:else}
        <div class="sum"><b class:bad={a.status! >= 400} class:ok={a.status! < 300}>{a.status} {a.reason}</b><span title="First byte after {Math.round(a.first_ms ?? 0)} ms">{Math.round(a.ms)} ms</span><span>{size(a.size ?? 0)}</span>
          <span class="sp"></span><div class="parts in" role="tablist" aria-label="Answer">{#each [["body", "Body", 0], ["headers", "Headers", a.headers?.length ?? 0], ["checks", "Checks", 0]] as const as [v, l, n]}<button role="tab" aria-selected={view === v} onclick={() => (view = v)}>{l}{#if n}<span class="n">{n}</span>{/if}{#if v === "checks" && r.checks.length}<span class="n" class:no={bad} class:yes={!bad}>{r.checks.length - bad}/{r.checks.length}</span>{/if}</button>{/each}</div></div>
        {#if a.broke || a.cut}<p class="note pad">{a.cut ? "Only the first 5 MB are shown." : `The answer stopped early: ${a.broke}`}</p>{/if}
        <div class="out">
          {#if view === "body"}
            {#if a.picture}<img alt="The answer" src="data:{(a.kind ?? "").split(";")[0]};base64,{a.picture}" />
            {:else if a.binary}<p class="mid">The answer is a file of {size(a.size ?? 0)}, not text.</p>
            {:else}<JsonBox text={a.body ?? ""} kind={a.kind} />{/if}
          {:else if view === "headers"}
            {#if a.hops?.length}<p class="note pad">{#each a.hops as h}{h.status} {h.url} → {/each}{a.url}</p>{/if}
            <table><tbody>{#each a.headers ?? [] as [k, v]}<tr><th>{k}</th><td>{v}</td></tr>{/each}</tbody></table>
          {:else}
            {#each r.checks as c, i}<p class="res" class:bad={failed[i] !== null}><Icon name={failed[i] === null ? "check" : "x"} size={13} />{CHECKS.find((x) => x[0] === c.what)?.[1]} {c.key} {c.value}{#if failed[i] !== null}<span class="note">{failed[i]}</span>{:else if c.what === "path" && !c.value.trim()}<span class="note">{JSON.stringify(at(jsonNow, c.key))?.slice(0, 80)}</span>{/if}</p>
            {:else}<p class="mid">No checks yet. <button class="btn quiet" onclick={() => (part = "checks")}>Add one</button></p>{/each}
          {/if}
        </div>
      {/if}
    </div>
  </div>
</div>

<style>
  .wrap { flex: 1; min-height: 0; display: flex; container-type: inline-size; } aside { width: 210px; flex: none; display: flex; flex-direction: column; border-right: 1px solid var(--border); } .work { flex: 1; min-width: 0; min-height: 0; display: flex; flex-direction: column; }
  .head { display: flex; align-items: center; gap: 6px; padding: 6px 8px; flex: none; flex-wrap: wrap; } .head.flat { padding: 0; } .head .btn { display: flex; align-items: center; gap: 5px; } .sp { flex: 1; }
  ul { list-style: none; margin: 0; padding: 0 6px 6px; overflow-y: auto; min-height: 0; } li { display: flex; align-items: center; border-radius: var(--radius-sm); font-size: 12px; } li:hover, li.on { background: var(--surface-2); } li.none { padding: 8px 6px; color: var(--text-muted); background: none; }
  .go { flex: 1; min-width: 0; height: 28px; padding: 0 8px; text-align: left; } span.truncate { min-width: 0; } button.go:has(b) { display: flex; align-items: center; gap: 8px; } .go b { flex: none; width: 38px; font: 600 11px var(--mono); color: var(--ok); } li .icon-btn { width: 24px; height: 24px; opacity: 0; } li:hover .icon-btn, li .icon-btn:focus-visible { opacity: 1; }
  .line { display: flex; flex-wrap: wrap; gap: 6px; padding: 8px; flex: none; } .me { width: 92px; flex: none; font-weight: 600; } .url { flex: 1 1 200px; width: auto; min-width: 140px; } .mono { font-family: var(--mono); font-size: 12px; }
  .parts { display: flex; gap: 2px; padding: 0 8px; flex: none; overflow-x: auto; scrollbar-width: none; border-bottom: 1px solid var(--border); } .parts button { flex: none; height: 30px; padding: 0 9px; font-size: 12px; color: var(--text-muted); border-bottom: 2px solid transparent; }
  .parts button:hover { color: var(--text); } .parts button[aria-selected="true"] { color: var(--text); border-color: var(--accent); } .parts.in { border: 0; padding: 0; }
  .n { margin-left: 5px; padding: 0 5px; border-radius: var(--r-full); background: var(--surface-2); color: var(--text-muted); font-size: 10.5px; line-height: 15px; display: inline-block; } .n.no { background: var(--danger); color: var(--on-accent); } .n.yes { background: var(--ok); color: var(--bg); }
  .edit { flex: 0 1 auto; max-height: 45%; min-height: 60px; overflow: auto; display: flex; flex-direction: column; gap: 8px; padding: 8px; } .edit .seg { align-self: flex-start; }
  label { display: flex; flex-direction: column; gap: 4px; font-size: 12px; color: var(--text-muted); } .two { display: grid; grid-template-columns: 1fr 1fr; gap: 8px; }
  .tick { flex-direction: row; align-items: flex-start; gap: 8px; color: var(--text); font-size: 12.5px; } .tick > span { display: grid; gap: 1px; } .num { width: 70px; }
  textarea.field { width: 100%; height: auto; min-height: 96px; padding: 8px 10px; resize: vertical; line-height: 1.5; } .note { margin: 0; font-size: 12px; color: var(--text-muted); } .bad { color: var(--danger) !important; } .ok { color: var(--ok); } .pad { padding: 6px 12px 0; overflow-wrap: anywhere; }
  .chk { display: flex; gap: 6px; } .chk select { flex: none; width: 150px; } .chk input { flex: 1; min-width: 60px; } .chk .field { height: 28px; font-size: 12px; } .chk .icon-btn { width: 24px; height: 28px; }
  .answer { flex: 1 1 0; min-height: 90px; display: flex; flex-direction: column; border-top: 1px solid var(--border); } .mid { margin: auto; padding: 16px; font-size: 12.5px; color: var(--text-muted); text-align: center; overflow-wrap: anywhere; }
  .sum { display: flex; align-items: center; gap: 12px; padding: 0 8px 0 12px; min-height: 32px; flex: none; font-size: 12px; color: var(--text-muted); font-variant-numeric: tabular-nums; } .sum b { font-weight: 600; color: var(--text); } .sum b.ok { color: var(--ok); }
  .out { flex: 1; min-height: 0; overflow: auto; border-top: 1px solid var(--border); } img { display: block; max-width: 100%; margin: 12px auto; }
  table { width: 100%; border-collapse: collapse; font: 12px/1.5 var(--mono); user-select: text; } th, td { padding: 4px 12px; text-align: left; vertical-align: top; border-bottom: 1px solid var(--border); overflow-wrap: anywhere; } th { width: 34%; font-weight: 500; color: var(--text-muted); }
  .res { display: flex; align-items: center; gap: 8px; margin: 0; padding: 6px 12px; font-size: 12.5px; color: var(--ok); } .res .note { overflow-wrap: anywhere; }
  @container (max-width: 640px) { .wrap > aside { width: 150px; } }
  :global(.dock.right) .wrap { flex-direction: column; } :global(.dock.right) .wrap > aside { width: auto; max-height: 22%; border-right: 0; border-bottom: 1px solid var(--border); }
</style>
