<script lang="ts">
  import type { Cookie, Tab } from "./types";
  import { net } from "./dock.net.svelte";
  import { copyText, send } from "./ipc.svelte";
  import { exportCookies, importCookies } from "./sessionio";
  import { menuAt, toast } from "./ui.svelte";
  import Icon from "./Icon.svelte";

  let { tab }: { tab: Tab } = $props();
  const list = $derived(net.cookies[tab.session_id] ?? []);
  let q = $state("");
  let shown = $state<Record<string, boolean>>({});
  let edit = $state<null | (Cookie & { orig: Cookie | null; session: boolean })>(null);

  const key = (c: Cookie) => `${c.name}|${c.domain}|${c.path}`;
  const rows = $derived(list.filter((c) => !q || (c.name + c.domain).toLowerCase().includes(q.toLowerCase())));
  const refresh = () => send({ cmd: "cookies_list", session_id: tab.session_id });
  $effect(() => { void tab.session_id; refresh(); });

  const exp = (c: Cookie) => c.expires == null ? "Session" : new Date(c.expires * 1000).toLocaleString([], { dateStyle: "medium", timeStyle: "short" });
  function add() {
    let host = ""; try { host = new URL(tab.url).hostname; } catch { /* about:blank */ }
    edit = { name: "", value: "", domain: host, path: "/", expires: null, http_only: false, secure: false, same_site: "Lax", orig: null, session: true };
  }
  function del(c: Cookie) { send({ cmd: "cookie_delete", session_id: tab.session_id, name: c.name, domain: c.domain, path: c.path }); refresh(); }
  function save() {
    if (!edit || !edit.name.trim()) return;
    const { orig, session, ...c } = edit;
    if (session) c.expires = null;
    else if (c.expires == null) c.expires = Math.floor(Date.now() / 1000) + 86400 * 30;
    // identity changed -> remove the old cookie first
    if (orig && key(orig) !== key(c)) send({ cmd: "cookie_delete", session_id: tab.session_id, name: orig.name, domain: orig.domain, path: orig.path });
    send({ cmd: "cookie_set", session_id: tab.session_id, cookie: c });
    edit = null; refresh();
  }
  // The form other cookie tools use, so the text can go straight into one of them.
  const asJson = () => JSON.stringify(rows.map((c) => ({ domain: c.domain, hostOnly: !c.domain.startsWith("."), httpOnly: c.http_only, name: c.name, path: c.path,
    sameSite: ({ Strict: "strict", Lax: "lax", None: "no_restriction" } as Record<string, string>)[c.same_site ?? ""] ?? "unspecified", secure: c.secure, session: c.expires == null, value: c.value, ...(c.expires == null ? {} : { expirationDate: c.expires }) })), null, 2);
  const take = (e: MouseEvent & { currentTarget: Element }) => menuAt(e.currentTarget, [
    { label: "Export as JSON…", icon: "download", run: () => exportCookies(tab.session_id, "json") },
    { label: "Export as cookies.txt…", run: () => exportCookies(tab.session_id, "netscape") },
    { sep: true },
    { label: q ? "Copy the filtered list as JSON" : "Copy the list as JSON", icon: "copy", disabled: !rows.length, run: () => { if (copyText(asJson())) toast("Copied. The text contains your sign-ins: keep it private."); } },
  ]);
  const toLocal = (s: number | null) => s == null ? "" : new Date(s * 1000 - new Date().getTimezoneOffset() * 60000).toISOString().slice(0, 16);
</script>

{#if edit}
  <form class="ed" onsubmit={(e) => { e.preventDefault(); save(); }}>
    <div class="grid">
      <label>Name<input class="field mono" bind:value={edit.name} required /></label>
      <label>Domain<input class="field mono" bind:value={edit.domain} required /></label>
      <label class="full">Value<textarea class="field mono" rows="2" bind:value={edit.value}></textarea></label>
      <label>Path<input class="field mono" bind:value={edit.path} /></label>
      <label>SameSite
        <select class="field" value={edit.same_site ?? ""} onchange={(e) => (edit!.same_site = (e.currentTarget.value || null) as Cookie["same_site"])}>
          <option value="">Unset</option><option>Strict</option><option>Lax</option><option>None</option>
        </select>
      </label>
      <label>Expires
        <span class="exp"><label class="chk"><input type="checkbox" bind:checked={edit.session} />Session</label>
        <input class="field" type="datetime-local" disabled={edit.session} value={toLocal(edit.expires)} onchange={(e) => (edit!.expires = e.currentTarget.value ? Math.floor(new Date(e.currentTarget.value).getTime() / 1000) : null)} /></span>
      </label>
      <div class="flags"><label class="chk"><input type="checkbox" bind:checked={edit.http_only} />HttpOnly</label><label class="chk"><input type="checkbox" bind:checked={edit.secure} />Secure</label></div>
    </div>
    <div class="foot"><span class="sp"></span><button type="button" class="btn" onclick={() => (edit = null)}>Cancel</button><button type="submit" class="btn primary">Save cookie</button></div>
  </form>
{:else}
  <div class="bar">
    <input class="field filter" type="search" placeholder="Filter cookies" aria-label="Filter cookies" bind:value={q} />
    <button class="icon-btn" aria-label="Refresh" title="Refresh" onclick={refresh}><Icon name="reload" size={15} /></button>
    <span class="sp"></span>
    <span class="hint">Values are hidden until you reveal them</span>
    <button class="btn" title="From a JSON file or a cookies.txt file" onclick={() => importCookies(tab.session_id)}><Icon name="upload" size={13} /> Import</button>
    <button class="btn" aria-haspopup="menu" disabled={!list.length} onclick={take}><Icon name="download" size={13} /> Export</button>
    <button class="btn primary" onclick={add}><Icon name="plus" size={13} /> Add</button>
  </div>
  <div class="tbl" role="table" aria-label="Cookies" aria-rowcount={rows.length}>
    <div class="hd row" role="row"><span role="columnheader">Name</span><span role="columnheader">Value</span><span role="columnheader">Domain</span><span role="columnheader">Path</span><span role="columnheader">Expires</span><span role="columnheader">Flags</span><span></span></div>
    <div class="scroll">
      {#each rows as c (key(c))}
        <div class="row" role="row">
          <span class="mono" role="cell" title={c.name}>{c.name}</span>
          <span class="mono val" role="cell">
            {#if shown[key(c)]}<span class="v" title={c.value}>{c.value || "(empty)"}</span>{:else}<span class="mask">••••••••</span>{/if}
            <button class="lnk" aria-label="{shown[key(c)] ? 'Hide' : 'Reveal'} value of {c.name}" onclick={() => (shown[key(c)] = !shown[key(c)])}>{shown[key(c)] ? "hide" : "reveal"}</button>
          </span>
          <span role="cell" class="mut">{c.domain}</span><span role="cell" class="mut mono">{c.path}</span><span role="cell" class="mut">{exp(c)}</span>
          <span role="cell" class="flagsl">{#if c.http_only}<b>HttpOnly</b>{/if}{#if c.secure}<b>Secure</b>{/if}{#if c.same_site}<b>{c.same_site}</b>{/if}</span>
          <span class="ra" role="cell">
            <button class="icon-btn" aria-label="Edit {c.name}" onclick={() => (edit = { ...c, orig: c, session: c.expires == null })}><Icon name="edit" size={14} /></button>
            <button class="icon-btn" aria-label="Delete {c.name}" onclick={() => del(c)}><Icon name="trash" size={14} /></button>
          </span>
        </div>
      {:else}
        <p class="empty">{list.length ? "No cookies match." : "No cookies in this session."}</p>
      {/each}
    </div>
  </div>
{/if}

<style>
  .bar { display: flex; align-items: center; gap: 6px; padding: 5px 8px; border-bottom: 1px solid var(--border); flex: none; }
  .filter { width: 200px; height: 24px; } .sp { flex: 1; } .hint { font-size: 11px; color: var(--text-faint); min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; } .btn { flex: none; }
  .tbl { flex: 1; min-height: 0; display: flex; flex-direction: column; font-size: 12px; }
  .scroll { flex: 1; overflow: auto; }
  .row { display: grid; grid-template-columns: minmax(80px, 1fr) minmax(120px, 1.4fr) minmax(90px, 1fr) 50px 130px minmax(90px, 1fr) 58px; gap: 10px; align-items: center; padding: 0 10px; height: 28px; border-bottom: 1px solid var(--border); }
  .row > span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .hd { height: 22px; font-size: 11px; color: var(--text-faint); text-transform: uppercase; letter-spacing: 0.04em; } .scroll .row:hover { background: var(--surface-2); }
  .mono { font-family: var(--mono); font-size: 11.5px; } .mut { color: var(--text-muted); }
  .val { display: flex; gap: 6px; align-items: center; } .v { overflow: hidden; text-overflow: ellipsis; user-select: text; } .mask { color: var(--text-faint); letter-spacing: 1px; }
  .lnk { font-size: 11px; color: var(--accent); flex: none; } .lnk:hover { text-decoration: underline; }
  .flagsl b { font-weight: 500; font-size: 10px; margin-right: 4px; padding: 1px 5px; border-radius: 3px; background: var(--surface-3); color: var(--text-muted); }
  .ra { display: flex; } .ra .icon-btn { width: 24px; height: 24px; }
  .empty { margin: 28px auto; text-align: center; color: var(--text-faint); }
  .ed { flex: 1; overflow: auto; padding: 10px 12px; display: flex; flex-direction: column; gap: 10px; }
  .grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(200px, 1fr)); gap: 10px 14px; align-items: start; }
  label { display: flex; flex-direction: column; gap: 4px; font-size: 11px; color: var(--text-muted); } .full { grid-column: 1 / -1; }
  textarea.field { height: auto; padding: 6px 9px; resize: vertical; }
  .chk { flex-direction: row; align-items: center; gap: 6px; font-size: 12px; color: var(--text); }
  .exp { display: flex; flex-direction: column; gap: 4px; } .flags { display: flex; gap: 16px; padding-top: 18px; }
  .foot { display: flex; gap: 8px; }
</style>
