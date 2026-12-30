<script lang="ts">
  import { app, groupOf, iconPlate, isChromePage, PALETTE, sessionOf, tabTitle, visibleTabs } from "./store.svelte";
  import { ui, confirmDialog, menuAt, openMenu, toggleSidebar, type MenuItem } from "./ui.svelte";
  import { send } from "./ipc.svelte";
  import { closeWithUndo, groupMenu, pickTab, tabMenu, targetIds } from "./actions";
  import { exportMenu, importSession } from "./sessionio";
  import { netTip } from "./netopts";
  import { dev, feat } from "./edition";
  import { uaName } from "./uas";
  import { dnsName } from "./dns";
  import type { Group, Session, Tab } from "./types";
  import { here } from "./profiles.svelte";
  import Icon from "./Icon.svelte";

  // One list of the open tabs in their groups, and below it the sessions. Everything one can do with a row is in its menu
  // (the three dots or a right-click), so rows stay quiet.
  const s = $derived(app.s);
  let q = $state(""), only = $state(""); // text and session the tab list is narrowed to
  let shut = $state<Record<string, boolean>>({ closed: true }), unused = $state(false);
  const ws = $derived(s.workspaces.find((w) => w.id === s.active_workspace_id));
  const many = $derived(feat("isolated_accounts") || s.sessions.filter((x) => !x.temporary).length > 1);
  const main = $derived(s.sessions.find((x) => !x.temporary && !x.space)?.id);
  const tabs = $derived(visibleTabs(s));
  $effect(() => { if (only && !s.sessions.some((x) => x.id === only)) only = ""; });
  const found = $derived(tabs.filter((t) => (!q.trim() || `${tabTitle(t)} ${t.url}`.toLowerCase().includes(q.trim().toLowerCase())) && (!only || t.session_id === only)));
  const parts = $derived.by(() => {
    const out: { g?: Group; tabs: Tab[] }[] = [];
    for (const t of found) {
      const g = groupOf(s, t.group_id), last = out.at(-1);
      if (last && last.g?.id === g?.id) last.tabs.push(t); else out.push({ g, tabs: [t] });
    }
    return out;
  });
  const count = (id: string) => s.tabs.filter((t) => t.session_id === id).length;
  // Profiles have a menu of their own.
  const used = $derived(s.sessions.filter((x) => !x.space && (x.id === main || count(x.id))));
  const spare = $derived(s.sessions.filter((x) => !x.space && x.id !== main && !count(x.id)));
  const words = (n: number) => (n === 1 ? "1 tab" : `${n} tabs`);

  const prompt = (title: string, value: string, confirm: string, onOk: (v: string) => void) => confirmDialog({ title, input: { value }, confirm, onOk });
  const newWorkspace = () => prompt("New workspace", "", "Create", (name) => send({ cmd: "create_workspace", name }));
  function workspaces(e: MouseEvent) {
    menuAt(e.currentTarget as Element, [
      ...s.workspaces.filter((w) => !s.sessions.some((x) => x.space?.workspace_id === w.id)).map((w): MenuItem => ({ label: w.name, checked: w.id === s.active_workspace_id, run: () => send({ cmd: "switch_workspace", id: w.id }) })),
      { sep: true },
      { label: "New workspace…", icon: "plus", run: newWorkspace },
      ...(ws && !here() ? [{ label: "Rename this one…", icon: "edit", run: () => prompt("Rename workspace", ws.name, "Rename", (name) => send({ cmd: "update_workspace", id: ws.id, name })) },
        { label: "Delete this one…", icon: "trash", disabled: s.workspaces.length - s.sessions.filter((x) => x.space).length < 2, run: () => confirmDialog({ title: `Delete workspace “${ws.name}”?`, message: "Its tabs and groups close. Sessions stay.", confirm: "Delete", danger: true, onOk: () => send({ cmd: "delete_workspace", id: ws.id }) }) }] : []),
    ]);
  }
  const open = (x: Session) => send({ cmd: "new_tab", mode: "existing", session_id: x.id });
  const sessMenu = (x: Session): MenuItem[] => [
    { label: "New tab in this session", icon: "plus", run: () => open(x) },
    ...(count(x.id) ? [{ label: only === x.id ? "Show the tabs of all sessions" : "Show only its tabs", icon: "search", run: () => (only = only === x.id ? "" : x.id) }] : []),
    { sep: true },
    ...(x.temporary ? [] : [{ label: "Session settings…", icon: "sliders", run: () => (ui.sessionEdit = x.id) } as MenuItem, ...exportMenu(x), { sep: true } as MenuItem]),
    { label: "Clear its data…", icon: "eraser", run: () => confirmDialog({ title: `Clear data for “${x.name}”?`, danger: true, confirm: "Clear data",
      message: "Removes the cookies, site data and cache of this session only. Its tabs stay open and you are signed out of its sites.", onOk: () => send({ cmd: "clear_session_data", id: x.id }) }) },
    { label: "Delete session…", icon: "trash", disabled: x.id === main, run: () => remove([x]) },
  ];
  function remove(l: Session[]) {
    const n = l.reduce((a, x) => a + count(x.id), 0);
    confirmDialog({ title: l.length === 1 ? `Delete session “${l[0].name}”?` : `Delete ${l.length} sessions?`, danger: true, confirm: "Delete",
      message: `${l.length > 1 ? `${l.map((x) => x.name).join(", ")}. ` : ""}${n ? `${words(n)} close. ` : ""}Cookies, sign-ins and site data are deleted for good.`,
      onOk: () => l.forEach((x) => send({ cmd: "delete_session", id: x.id })) });
  }
  const newSession = () => confirmDialog({ title: "New session", message: "Its tabs have their own cookies and sign-ins, so you can use a site as someone else.",
    input: { value: "", placeholder: "For example: Work" }, colors: PALETTE[s.sessions.length % PALETTE.length], confirm: "Create", onOk: (name, color) => send({ cmd: "create_session", name, color }) });
  const ctx = (e: MouseEvent, items: MenuItem[]) => { e.preventDefault(); openMenu(items, e.clientX, e.clientY); };
</script>

{#snippet head(k: string, title: string, note: string)}
  <button class="sh" aria-expanded={!shut[k]} onclick={() => (shut[k] = !shut[k])}><span class="chev" class:open={!shut[k]}><Icon name="right" size={12} /></span>{title}<span class="n">{note}</span></button>
{/snippet}

{#snippet tabRow(t: Tab)}{@const x = sessionOf(s, t.session_id)}
  <li class="row" class:cur={t.id === s.active_tab_id} class:picked={ui.selection.includes(t.id)} class:rest={["idle", "suspended", "unloaded", "frozen"].includes(t.state)}>
    <button class="go" title={isChromePage(t.url) ? undefined : t.url} aria-current={t.id === s.active_tab_id ? "true" : undefined} onclick={(e) => pickTab(e, t, found)} oncontextmenu={(e) => ctx(e, tabMenu(t))} onauxclick={(e) => e.button === 1 && closeWithUndo(targetIds(t))}>
      <span class="fv">{#if t.favicon && !isChromePage(t.url)}<img src={t.favicon} alt="" width="16" height="16" draggable="false" style={iconPlate(t)} />{:else}<Icon name={t.locked ? "lock" : t.url === "about:settings" ? "gear" : "globe"} size={15} />{/if}</span>
      <span class="truncate">{tabTitle(t)}</span>
      {#if many && t.session_id !== main && !only}<span class="tag truncate" style:--c={x?.color ?? "var(--dot-neutral)"}>{x?.name ?? ""}</span>{/if}
      {#if dev.on && t.user_agent}<span class="muted has" title="User agent: {uaName(t.user_agent, s.settings.user_agents)}"><Icon name="idcard" size={14} /></span>{/if}
      {#if dev.on && x?.dns_server}<span class="muted has" title="DNS server: {dnsName(x.dns_server)}"><Icon name="server" size={14} /></span>{/if}
      {#if x?.temporary}<span class="muted has" title="Private tab"><Icon name="private" size={14} /></span>{/if}
    </button>
    <button class="icon-btn mini" tabindex="-1" aria-label="Close {tabTitle(t)}" onclick={() => closeWithUndo([t.id])}><Icon name="x" size={13} /></button>
  </li>
{/snippet}

{#snippet sessRow(x: Session)}{@const n = count(x.id)}
  <li class="row" class:sel={only === x.id}>
    <button class="go" title={["Open a new tab in this session", netTip(x)].filter(Boolean).join("\n")} onclick={() => (n ? (only = only === x.id ? "" : x.id) : open(x))} oncontextmenu={(e) => ctx(e, sessMenu(x))} aria-pressed={only === x.id}>
      <i class="dot" class:temp={x.temporary} style:background={x.color ?? "var(--dot-neutral)"}></i><span class="truncate">{x.name}</span>
      {#if x.proxy || x.user_agent}<span class="muted has"><Icon name="sliders" size={12} /></span>{/if}
      <span class="muted cnt">{n ? words(n) : ""}</span>
    </button>
    <button class="icon-btn mini" aria-label="New tab in {x.name}" title="New tab in this session" onclick={() => open(x)}><Icon name="plus" size={14} /></button>
    <button class="icon-btn mini" aria-label="More for {x.name}" title="More" aria-haspopup="menu" onclick={(e) => menuAt(e.currentTarget, sessMenu(x))}><Icon name="more" size={14} /></button>
  </li>
{/snippet}

<aside class="side" aria-label="Sidebar">
  <header>
    <button class="ws" aria-haspopup="menu" title="Workspaces: separate sets of tabs" onclick={workspaces}><Icon name="folder" size={15} /><span class="truncate">{ws?.name ?? "Workspace"}</span><Icon name="down" size={13} /></button>
    <button class="icon-btn" aria-label="Close the sidebar" title="Close the sidebar" onclick={() => toggleSidebar(false)}><Icon name="x" size={14} /></button>
  </header>
  <div class="find"><Icon name="search" size={14} /><input class="field" type="search" placeholder="Search {words(tabs.length)}" aria-label="Search tabs" bind:value={q} /></div>

  <div class="scroll">
    {#if only}<button class="only" onclick={() => (only = "")} title="Show the tabs of all sessions">Only {sessionOf(s, only)?.name}<Icon name="x" size={12} /></button>{/if}
    {#each parts as p, i (`${p.g?.id ?? ""} ${p.tabs[0].id}`)}
      {#if p.g}{@const g = p.g}
        <div class="row grp" style:--c={g.color}>
          <button class="go" aria-expanded={!g.collapsed} onclick={() => send({ cmd: "update_group", id: g.id, collapsed: !g.collapsed })} oncontextmenu={(e) => ctx(e, groupMenu(g))}>
            <span class="chev" class:open={!g.collapsed}><Icon name="right" size={12} /></span><b class="truncate">{g.name}</b><span class="muted cnt">{words(p.tabs.length)}</span></button>
          <button class="icon-btn mini" aria-label="More for {g.name}" title="More" aria-haspopup="menu" onclick={(e) => menuAt(e.currentTarget, groupMenu(g))}><Icon name="more" size={14} /></button>
        </div>
      {/if}
      {#if !p.g?.collapsed || q}<ul class:in={!!p.g} style:--c={p.g?.color}>{#each p.tabs as t (t.id)}{@render tabRow(t)}{/each}</ul>{/if}
    {:else}<p class="muted none">{q || only ? "No tab matches." : "No open tabs."}</p>{/each}
  </div>

  {#if many}
    <section>
      <div class="hr">{@render head("sessions", "Sessions", "")}
        <button class="icon-btn" aria-label="Import a session" title="Import a session…" onclick={importSession}><Icon name="upload" size={14} /></button>
        <button class="icon-btn" aria-label="New session" title="New session…" onclick={newSession}><Icon name="plus" size={15} /></button></div>
      {#if !shut.sessions}
        <p class="muted note">Each has its own cookies and sign-ins. Click one to see only its tabs.</p>
        <ul class="cap">{#each used as x (x.id)}{@render sessRow(x)}{/each}
          {#if spare.length}
            <li class="row"><button class="go muted" aria-expanded={unused} onclick={() => (unused = !unused)}><span class="chev" class:open={unused}><Icon name="right" size={12} /></span>{spare.length} without tabs</button>
              <button class="btn quiet" onclick={() => remove(spare)}>Delete…</button></li>
            {#if unused}{#each spare as x (x.id)}{@render sessRow(x)}{/each}{/if}
          {/if}</ul>
      {/if}
    </section>
  {/if}
  {#if s.recently_closed.length}
    <section>{@render head("closed", "Recently closed", String(s.recently_closed.length))}
      {#if !shut.closed}<ul class="cap">{#each s.recently_closed as c}
        <li class="row"><button class="go" title={c.url} onclick={() => send({ cmd: "new_tab", url: c.url, mode: "existing", session_id: c.session_id })}><span class="fv"><Icon name="undo" size={14} /></span><span class="truncate">{c.title || c.url}</span></button></li>{/each}</ul>{/if}
    </section>
  {/if}
</aside>

<style>
  .side { width: var(--sidebar-w); flex: none; height: 100%; display: flex; flex-direction: column; background: var(--bar); border-right: 1px solid var(--border); }
  header { display: flex; align-items: center; gap: 4px; padding: 8px 8px 0; }
  .ws { display: flex; align-items: center; gap: 8px; flex: 1; min-width: 0; height: 32px; padding: 0 8px; border-radius: var(--radius-sm); font-size: 13px; font-weight: 600; text-align: left; } .ws .truncate { flex: 0 1 auto; }
  .ws:hover { background: var(--surface-2); }
  .find { position: relative; padding: 6px 8px 8px; color: var(--text-muted); } .find > :global(svg) { position: absolute; left: 17px; top: 14px; pointer-events: none; } .find .field { height: 30px; padding-left: 30px; border-radius: var(--r-full); }
  .scroll { flex: 1; min-height: 90px; overflow-y: auto; padding: 0 8px 8px; }
  ul { list-style: none; margin: 0; padding: 0; } ul.in { margin: 0 0 6px 9px; padding-left: 6px; border-left: 2px solid var(--c); } ul.cap { max-height: 32vh; overflow-y: auto; }
  .row { display: flex; align-items: center; border-radius: var(--radius-sm); padding-right: 4px; } .row:hover { background: var(--surface-2); } .row.cur { background: var(--accent-soft); } .row.sel { background: var(--accent-soft); } .row.picked { background: var(--accent-soft); box-shadow: inset 0 0 0 1.5px var(--accent); }
  .go { display: flex; align-items: center; gap: 9px; flex: 1; min-width: 0; height: 32px; padding: 0 6px 0 8px; text-align: left; font-size: 12.5px; border-radius: var(--radius-sm); }
  .rest .go { color: var(--text-muted); } .rest .fv { opacity: 0.6; }
  .fv { display: grid; place-items: center; flex: none; width: 16px; height: 16px; color: var(--text-muted); } img { border-radius: 3px; }
  .tag { flex: 0 1 auto; margin-left: auto; max-width: 84px; padding: 0 7px; border-radius: var(--r-full); font-size: 11px; line-height: 18px; color: var(--text); background: color-mix(in srgb, var(--c) 28%, transparent); }
  .cnt { flex: none; margin-left: auto; font-size: 11.5px; font-variant-numeric: tabular-nums; } .has { display: grid; }
  /* The buttons of a row take their place only when it is pointed at or focused. */
  .mini { width: 0; height: 24px; flex: none; opacity: 0; overflow: hidden; } .row:hover .mini, .row:focus-within .mini { width: 24px; opacity: 1; } .row:hover .cnt, .row:focus-within .cnt { display: none; }
  .grp { margin-top: 6px; } .grp b { font-weight: 600; } .grp .chev { color: var(--c); }
  .chev { display: grid; flex: none; transition: transform var(--dur) var(--ease); } .chev.open { transform: rotate(90deg); }
  .only { display: inline-flex; align-items: center; gap: 6px; height: 24px; margin: 0 0 6px; padding: 0 10px; border-radius: var(--r-full); background: var(--accent-soft); font-size: 12px; }
  section { flex: none; padding: 4px 8px; border-top: 1px solid var(--border); }
  .hr { display: flex; align-items: center; gap: 2px; }
  .sh { display: flex; align-items: center; gap: 8px; flex: 1; width: 100%; height: 32px; padding: 0 8px; border-radius: var(--radius-sm); font-size: 12.5px; font-weight: 600; text-align: left; } .sh:hover { background: var(--surface-2); }
  .sh .n { margin-left: auto; font-weight: 400; color: var(--text-muted); font-size: 11.5px; }
  .dot { width: 10px; height: 10px; margin: 0 3px; border-radius: 50%; flex: none; } .dot.temp { background: transparent !important; border: 1.5px dashed var(--dot-neutral); }
  .note { margin: 0 8px 6px; font-size: 11.5px; line-height: 1.4; } .none { margin: 12px 8px; font-size: 12.5px; }
</style>
