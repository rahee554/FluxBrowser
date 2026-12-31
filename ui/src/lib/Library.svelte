<script lang="ts">
  import { app, activeTab, newTab, hostOf, lists } from "./store.svelte";
  import { cutout, leaveRow, modal, send } from "./ipc.svelte";
  import { ui, openMenu } from "./ui.svelte";
  import Icon from "./Icon.svelte";

  let q = $state("");
  let shown = $state(200);
  const tab = $derived(activeTab(app.s));
  const isB = $derived(ui.library === "bookmarks");
  const close = () => (ui.library = null);
  $effect(() => { void [q, isB]; shown = 200; });

  interface Row { id: string; url: string; title: string; at?: number; icon?: string | null }
  const rows = $derived.by((): Row[] => {
    const n = q.trim().toLowerCase();
    const all: Row[] = isB ? lists.bookmarks.map((b) => ({ id: b.id, url: b.url, title: b.title, icon: b.favicon })) : lists.history;
    return n ? all.filter((h) => h.title.toLowerCase().includes(n) || h.url.toLowerCase().includes(n)) : all;
  });
  const day = (at: number) => {
    const d = new Date(at), now = new Date(), days = Math.round((new Date(now.toDateString()).getTime() - new Date(d.toDateString()).getTime()) / 864e5);
    return days === 0 ? "Today" : days === 1 ? "Yesterday" : d.toLocaleDateString(undefined, { weekday: "long", day: "numeric", month: "long" });
  };
  const time = (at: number) => new Date(at).toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit" });

  function open(e: MouseEvent, url: string) {
    if (e.ctrlKey || e.button === 1) return newTab(url); // the list stays open
    if (tab) send({ cmd: "navigate", id: tab.id, url }); else newTab(url);
    close();
  }
  function menu(e: MouseEvent, r: Row) {
    e.preventDefault();
    openMenu([
      { label: "Open in new tab", icon: "plus", run: () => { newTab(r.url); close(); } },
      { label: "Open in private tab", icon: "private", run: () => { send({ cmd: "new_tab", url: r.url, mode: "temporary" }); close(); } },
      ...(isB ? [{ sep: true }, { label: "Remove bookmark", icon: "trash", run: () => send({ cmd: "remove_bookmark", id: r.id }) }] : [{ sep: true },
        { label: "Remove from history", icon: "trash", run: () => send({ cmd: "history_remove", id: r.id }) },
        { label: `Remove everything from ${hostOf(r.url).replace(/^www\./, "")}`, icon: "trash", danger: true, run: () => send({ cmd: "history_remove_site", url: r.url }) }]),
    ], e.clientX, e.clientY);
  }
  function tabKey(e: KeyboardEvent) {
    if (e.key !== "ArrowLeft" && e.key !== "ArrowRight") return;
    ui.library = isB ? "history" : "bookmarks";
    queueMicrotask(() => document.querySelector<HTMLElement>('.lib [role="tab"][aria-selected="true"]')?.focus());
  }
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="scrim" onpointerdown={(e) => e.target === e.currentTarget && close()}>
  <div class="lib popup" use:cutout use:modal={"input"} role="dialog" aria-modal="true" aria-label={isB ? "Bookmarks" : "History"} tabindex="-1" onkeydown={(e) => e.key === "Escape" && !ui.menu && !ui.dialog && close()}>
    <header>
      <div class="tabs" role="tablist" tabindex="-1" onkeydown={tabKey}>
        <button role="tab" aria-selected={isB} tabindex={isB ? 0 : -1} onclick={() => (ui.library = "bookmarks")}>Bookmarks</button>
        <button role="tab" aria-selected={!isB} tabindex={isB ? -1 : 0} onclick={() => (ui.library = "history")}>History</button>
      </div>
      <button class="icon-btn" aria-label="Close" title="Close (Esc)" onclick={close}><Icon name="x" /></button>
    </header>
    <div class="bar">
      <input class="field" type="search" placeholder={isB ? "Search bookmarks" : "Search history"} aria-label={isB ? "Search bookmarks" : "Search history"} bind:value={q} />
      {#if !isB}<button class="btn" onclick={() => { close(); ui.clearData = true; }}>Clear history…</button>{/if}
    </div>
    {#if rows.length}
      <ul>
        {#each rows.slice(0, shown) as r, i (r.id)}
          {#if r.at && (i === 0 || day(r.at) !== day(rows[i - 1].at ?? 0))}<li class="day">{day(r.at)}</li>{/if}
          <li>
            <button class="row" onclick={(e) => open(e, r.url)} onauxclick={(e) => e.button === 1 && open(e, r.url)} oncontextmenu={(e) => menu(e, r)} title={r.url}>
              {#if r.at}<span class="muted tm">{time(r.at)}</span>{:else if r.icon}<img src={r.icon} alt="" width="16" height="16" />{:else}<span class="muted ic"><Icon name="globe" /></span>{/if}
              <span class="truncate t">{r.title || r.url}</span><span class="truncate muted h">{hostOf(r.url)}</span>
            </button>
            {#if isB}<button class="icon-btn" aria-label="Remove bookmark {r.title}" title="Remove bookmark" onclick={(e) => { leaveRow(e.currentTarget, document.querySelector<HTMLElement>(".lib input")); send({ cmd: "remove_bookmark", id: r.id }); }}><Icon name="x" size={14} /></button>{/if}
          </li>
        {/each}
        {#if rows.length > shown}<li class="morel"><button class="btn quiet" onclick={() => (shown += 300)}>Show more</button></li>{/if}
      </ul>
    {:else}
      <p class="empty muted">{q ? "Nothing matches your search." : isB ? "No bookmarks yet. Press Ctrl+D on a page to add one." : "No history yet. Private tabs are never listed here."}</p>
    {/if}
  </div>
</div>

<style>
  .scrim { z-index: 100; padding-top: 10vh; }
  .lib { width: min(640px, calc(100vw - 32px)); height: min(620px, 78vh); display: flex; flex-direction: column; padding: 12px; gap: 10px; }
  header { display: flex; align-items: center; justify-content: space-between; }
  .tabs { display: flex; gap: 2px; padding: 2px; border-radius: var(--radius); background: var(--surface-2); }
  .tabs button { height: 28px; padding: 0 14px; border-radius: var(--radius-sm); color: var(--text-muted); }
  .tabs button[aria-selected="true"] { background: var(--pick); color: var(--text); box-shadow: 0 1px 2px light-dark(#0f101a26, #00000040); }
  .tabs button:focus-visible { box-shadow: var(--focus); }
  .bar { display: flex; gap: 8px; }
  ul { list-style: none; margin: 0 -6px 0 0; padding: 0 6px 0 0; overflow-y: auto; flex: 1; }
  li { display: flex; align-items: center; gap: 2px; }
  .day { position: sticky; top: 0; z-index: 1; background: var(--raised); padding: 10px 8px 6px; font-weight: 600; font-size: 12.5px; }
  .row { flex: 1; min-width: 0; display: flex; align-items: center; gap: 12px; height: 34px; padding: 0 8px; text-align: left; border-radius: var(--radius-sm); }
  .row:hover { background: var(--surface-2); }
  .row:focus-visible { box-shadow: inset var(--focus); }
  .t { flex: 1; }
  .h { max-width: 34%; font-size: 12px; }
  .tm { width: 56px; font-size: 12px; font-variant-numeric: tabular-nums; flex: none; }
  .ic { display: grid; }
  img { border-radius: 3px; flex: none; }
  .empty { margin: auto; }
  .morel { justify-content: center; padding: 8px; }
</style>
