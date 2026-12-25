<script lang="ts">
  import { app, colourName, PALETTE, sessionOf, groupOf, tabTitle } from "./store.svelte";
  import { ui, confirmDialog, openMenu, menuAt } from "./ui.svelte";
  import { radios, send } from "./ipc.svelte";
  import { renameTabDialog } from "./actions";
  import Icon from "./Icon.svelte";
  import { netTip, proxyHost } from "./netopts";
  import Dot from "./Dot.svelte";
  import { importSession, sessionMenu } from "./sessionio";
  import { dev, acct, Acct } from "./edition";

  const s = $derived(app.s);
  let openSec = $state<Record<string, boolean>>({ workspaces: true, groups: true, sessions: true, tabs: false, closed: false });
  let palette = $state<string | null>(null); // "g:<id>" | "s:<id>"
  let q = $state("");
  let fSession = $state("");
  let fGroup = $state("");


  const wsGroups = $derived(s.groups.filter((g) => g.workspace_id === s.active_workspace_id));
  const wsTabs = $derived(s.tabs.filter((t) => t.workspace_id === s.active_workspace_id));
  const found = $derived(wsTabs.filter((t) =>
    (!q || `${tabTitle(t)} ${t.url}`.toLowerCase().includes(q.toLowerCase())) &&
    (!fSession || t.session_id === fSession) && (!fGroup || t.group_id === (fGroup === "none" ? null : fGroup))));

  const prompt = (title: string, value: string, confirm: string, onOk: (v: string) => void) =>
    confirmDialog({ title, input: { value }, confirm, onOk });

  function newSession() {
    confirmDialog({ title: `New ${acct}`, message: `${dev.on ? "A session is a separate profile" : "An account is a separate sign-in space"} with its own cookies and storage.`, input: { value: "", placeholder: `${Acct} name` }, colors: PALETTE[s.sessions.length % PALETTE.length], confirm: "Create",
      onOk: (name, color) => send({ cmd: "create_session", name, color }) });
  }
  function delSession(id: string, name: string, n: number) {
    confirmDialog({ title: `Delete ${acct} “${name}”?`, danger: true, confirm: `Delete ${acct}`,
      message: `This closes its ${n} tab${n === 1 ? "" : "s"} and permanently wipes this profile's cookies, logins, local storage and cache. It cannot be undone. Groups and other ${acct}s are not affected.`,
      onOk: () => send({ cmd: "delete_session", id }) });
  }
  function clearSession(id: string, name: string) {
    confirmDialog({ title: `Clear data for “${name}”?`, danger: true, confirm: "Clear data",
      message: `Removes cookies, site storage and cache for this ${acct} only. Its tabs stay open and you will be signed out of its sites.`,
      onOk: () => send({ cmd: "clear_session_data", id }) });
  }
</script>

{#snippet head(key: string, title: string, icon: string, count?: number)}
  <button class="sh" aria-expanded={openSec[key]} onclick={() => (openSec[key] = !openSec[key])}>
    <span class="chev" class:open={openSec[key]}><Icon name="right" size={12} /></span>
    <Icon name={icon} size={14} /><span class="st">{title}</span>
    {#if count !== undefined}<span class="count">{count}</span>{/if}
  </button>
{/snippet}

{#snippet swatches(pick: (c: string) => void, cur: string | null)}
  <div class="swatches" role="radiogroup" aria-label="Colour" use:radios>
    {#each PALETTE as c}
      <button style:background={c} class:sel={c === cur} role="radio" aria-checked={c === cur} aria-label={colourName(c)} title={colourName(c)} onclick={() => pick(c)}></button>
    {/each}
  </div>
{/snippet}

<aside class="side" aria-label="Sidebar">
  <section>
    {@render head("workspaces", "Workspaces", "folder", s.workspaces.length)}
    {#if openSec.workspaces}
      <ul>
        {#each s.workspaces as w (w.id)}
          <li class:cur={w.id === s.active_workspace_id}>
            <button class="main" onclick={() => send({ cmd: "switch_workspace", id: w.id })}><span class="truncate">{w.name}</span></button>
            <button class="icon-btn mini" aria-label="Rename workspace" onclick={() => prompt("Rename workspace", w.name, "Rename", (name) => send({ cmd: "update_workspace", id: w.id, name }))}><Icon name="edit" size={14} /></button>
            <button class="icon-btn mini" aria-label="Delete workspace" disabled={s.workspaces.length < 2}
              onclick={() => confirmDialog({ title: `Delete workspace “${w.name}”?`, message: "Its tabs and groups are removed. Sessions are kept.", confirm: "Delete", danger: true, onOk: () => send({ cmd: "delete_workspace", id: w.id }) })}><Icon name="trash" size={14} /></button>
          </li>
        {/each}
      </ul>
      <button class="add" onclick={() => prompt("New workspace", "", "Create", (name) => send({ cmd: "create_workspace", name }))}><Icon name="plus" size={14} />New workspace</button>
    {/if}
  </section>

  <section>
    {@render head("groups", "Groups", "layers", wsGroups.length)}
    {#if openSec.groups}
      <ul>
        {#each wsGroups as g (g.id)}
          <li class:dim={!wsTabs.some((t) => t.group_id === g.id)}>
            <button class="sw" aria-label="Change colour of {g.name}" style:background={g.color} onclick={() => (palette = palette === "g:" + g.id ? null : "g:" + g.id)}></button>
            <span class="main plain truncate">{g.name}</span>
            <span class="count">{wsTabs.filter((t) => t.group_id === g.id).length}</span>
            <button class="icon-btn mini" aria-label="Rename group" onclick={() => prompt("Rename group", g.name, "Rename", (name) => send({ cmd: "update_group", id: g.id, name }))}><Icon name="edit" size={14} /></button>
            <button class="icon-btn mini" aria-label="Delete group" title="Delete group (tabs and sessions are kept)" onclick={() => send({ cmd: "delete_group", id: g.id, close_tabs: false })}><Icon name="trash" size={14} /></button>
          </li>
          {#if palette === "g:" + g.id}{@render swatches((c) => { send({ cmd: "update_group", id: g.id, color: c }); palette = null; }, g.color)}{/if}
        {:else}<li class="empty muted">No groups yet</li>{/each}
      </ul>
    {/if}
  </section>

  <section>
    <div class="hrow">
      {@render head("sessions", `${Acct}s`, "user", s.sessions.length)}
      <button class="icon-btn mini imp" aria-label="Restore {acct}" title={dev.on ? "Import session…" : "Restore account…"} onclick={importSession}><Icon name="upload" size={14} /></button>
    </div>
    {#if openSec.sessions}
      <ul class="cap">
        {#each s.sessions as x (x.id)}
          {@const n = s.tabs.filter((t) => t.session_id === x.id).length}
          <li title={netTip(x)} oncontextmenu={(e) => { e.preventDefault(); openMenu(sessionMenu(x), e.clientX, e.clientY); }}>
            <button class="sw" class:temp={x.temporary} aria-label="Change colour of {x.name}" style:background={x.color ?? "var(--dot-neutral)"} onclick={() => (palette = palette === "s:" + x.id ? null : "s:" + x.id)}></button>
            <span class="main plain truncate">{x.name}</span>{#if x.temporary}<span class="tmp">temp</span>{/if}
            {#if dev.on && x.user_agent}<span class="tmp nb" title="Custom User-Agent">UA</span>{/if}
            {#if dev.on && x.proxy}<span class="tmp nb" title="Proxy {proxyHost(x.proxy)}"><Icon name="globe" size={10} />{proxyHost(x.proxy)}</span>{/if}
            <span class="count" title="{n} tabs">{n}</span>
            <button class="icon-btn mini" aria-label="More session actions" title={dev.on ? "Export, cookies…" : "Back up…"} aria-haspopup="menu" onclick={(e) => menuAt(e.currentTarget, sessionMenu(x))}><Icon name="more" size={14} /></button>
            <button class="icon-btn mini" aria-label="{Acct} settings" title="{Acct} settings…" onclick={() => (ui.sessionEdit = x.id)}><Icon name="sliders" size={14} /></button>
            <button class="icon-btn mini" aria-label="Rename {acct}" onclick={() => prompt("Rename session", x.name, "Rename", (name) => send({ cmd: "update_session", id: x.id, name }))}><Icon name="edit" size={14} /></button>
            <button class="icon-btn mini" aria-label="Clear {acct} data" title="Clear cookies and storage" onclick={() => clearSession(x.id, x.name)}><Icon name="eraser" size={14} /></button>
            <button class="icon-btn mini" aria-label="Delete {acct}" onclick={() => delSession(x.id, x.name, n)}><Icon name="trash" size={14} /></button>
          </li>
          {#if palette === "s:" + x.id}{@render swatches((c) => { send({ cmd: "update_session", id: x.id, color: c }); palette = null; }, x.color)}{/if}
        {/each}
      </ul>
      <button class="add" onclick={newSession}><Icon name="plus" size={14} />New {acct}</button>
    {/if}
  </section>

  <section>
    {@render head("tabs", "Tabs", "search", wsTabs.length)}
    {#if openSec.tabs}
      <input class="field" placeholder="Filter tabs" aria-label="Filter tabs" bind:value={q} />
      <div class="filters">
        <select class="field" aria-label="Filter by {acct}" bind:value={fSession}>
          <option value="">All {acct}s</option>{#each s.sessions as x}<option value={x.id}>{x.name}</option>{/each}
        </select>
        <select class="field" aria-label="Filter by group" bind:value={fGroup}>
          <option value="">All groups</option><option value="none">No group</option>{#each wsGroups as g}<option value={g.id}>{g.name}</option>{/each}
        </select>
      </div>
      <ul>
        {#each found as t (t.id)}
          <li class:cur={t.id === s.active_tab_id}>
            <button class="main tabrow" onclick={() => send({ cmd: "activate_tab", id: t.id })} oncontextmenu={(e) => { e.preventDefault(); renameTabDialog(t); }}>
              <Dot state={t.state} color={groupOf(s, t.group_id)?.color ?? sessionOf(s, t.session_id)?.color} />
              <span class="truncate">{tabTitle(t)}</span>
            </button>
          </li>
        {:else}<li class="empty muted">No tabs match</li>{/each}
      </ul>
    {/if}
  </section>

  <section>
    {@render head("closed", "Recently closed", "clock", s.recently_closed.length)}
    {#if openSec.closed}
      <ul>
        {#each s.recently_closed as c}
          <li><button class="main tabrow" title={c.url} onclick={() => send({ cmd: "new_tab", url: c.url, mode: "existing", session_id: c.session_id })}>
            <span class="truncate">{c.title || c.url}</span><span class="muted sn">{sessionOf(s, c.session_id)?.name ?? ""}</span></button></li>
        {:else}<li class="empty muted">Nothing closed recently</li>{/each}
      </ul>
    {/if}
  </section>

</aside>

<style>
  .side { width: var(--sidebar-w); flex: none; height: 100%; overflow-y: auto; background: var(--surface); border-right: 1px solid var(--border); padding: 4px 0 12px; }
  section { padding: 2px 8px; border-bottom: 1px solid var(--border); }
  section:last-child { border-bottom: 0;  }
  .sh { display: flex; align-items: center; gap: 6px; width: 100%; height: 28px; padding: 0 4px; border-radius: var(--radius-sm); color: var(--text-muted); }
  .sh:hover { background: var(--surface-2); color: var(--text); }
  .st { font-weight: 600; font-size: 12px; flex: 1; text-align: left; }
  .chev { display: grid; transition: transform var(--dur) var(--ease); }
  .chev.open { transform: rotate(90deg); }
  .count { font-size: 11px; color: var(--text-muted); background: var(--surface-3); padding: 0 6px; border-radius: 8px; min-width: 18px; text-align: center; }
  ul.cap { max-height: 30vh; overflow-y: auto; }
  ul { list-style: none; margin: 2px 0 4px; padding: 0; }
  li { display: flex; align-items: center; gap: 4px; min-height: 28px; padding: 0 2px 0 4px; border-radius: var(--radius-sm); }
  li:hover { background: var(--surface-2); }
  li.cur { background: var(--accent-soft); }
  li.empty { padding: 4px 6px; font-size: 12px; }
  .main { flex: 1; min-width: 0; text-align: left; height: 26px; display: flex; align-items: center; }
  .main.plain { cursor: default; }
  .tabrow { gap: 8px; }
  .sn { font-size: 11px; margin-left: auto; white-space: nowrap; }
  .tmp { font-size: 10px; padding: 0 5px; border-radius: 4px; border: 1px dashed var(--border-strong); color: var(--text-muted); }
  .nb { display: inline-flex; align-items: center; gap: 2px; border-style: solid; max-width: 90px; overflow: hidden; white-space: nowrap; text-transform: none; }
  li.dim { opacity: 0.55; }
  .hrow { display: flex; align-items: center; }
  .hrow .sh { flex: 1; }
  .hrow .imp { width: 22px; opacity: 1; flex: none; }
  .mini { width: 0; height: 24px; opacity: 0; overflow: hidden; }
  li:hover .mini, li:focus-within .mini { width: 24px; opacity: 1; }
  .sw { width: 12px; height: 12px; border-radius: 50%; flex: none; margin: 0 2px; }
  .sw.temp { background: transparent !important; border: 1.5px dashed var(--dot-neutral); }
  .swatches { display: flex; gap: 6px; padding: 2px 8px 6px 22px; }
  .swatches button { width: 24px; height: 24px; border-radius: 50%; }
  .swatches button.sel { box-shadow: 0 0 0 2px var(--surface), 0 0 0 4px var(--text-muted); }
  .add { display: flex; align-items: center; gap: 6px; height: 26px; padding: 0 6px; margin-bottom: 4px; color: var(--text-muted); border-radius: var(--radius-sm); }
  .add:hover { background: var(--surface-2); color: var(--text); }
  .filters { display: grid; grid-template-columns: 1fr 1fr; gap: 6px; margin: 6px 0 2px; }
  .filters .field { padding: 0 4px; }
  section > .field { margin-top: 4px; }
</style>
