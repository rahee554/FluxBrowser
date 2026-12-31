<script lang="ts">
  import { app, activeTab, iconFails, newTab, hostOf, lists, siteIcon } from "./store.svelte";
  import { send } from "./ipc.svelte";
  import { ui, menuAt, openMenu } from "./ui.svelte";
  import { hint } from "./shortcuts";
  import type { Bookmark } from "./types";
  import Icon from "./Icon.svelte";

  // Click opens in this tab; middle-click or Ctrl+click opens a new tab. Entries that do not fit go into the "more" menu.
  const marks = $derived(lists.bookmarks);
  const tab = $derived(activeTab(app.s));
  const shown = $derived(marks.length > 0 && app.s.settings.show_bookmarks_bar !== false);
  let row: HTMLElement | undefined = $state();
  let fit = $state(Infinity);
  $effect(() => {
    void marks.length;
    if (!row) return;
    const measure = () => {
      const edge = row!.getBoundingClientRect().right;
      const n = [...row!.children].filter((c) => c.getBoundingClientRect().right <= edge + 0.5).length;
      fit = n;
    };
    const ro = new ResizeObserver(measure);
    ro.observe(row);
    measure();
    return () => ro.disconnect();
  });
  const hidden = $derived(marks.slice(fit));

  const go = (url: string) => (tab ? send({ cmd: "navigate", id: tab.id, url }) : newTab(url));
  const open = (e: MouseEvent, url: string) => (e.button === 1 || e.ctrlKey ? newTab(url) : go(url));
  function menu(e: MouseEvent, b: Bookmark) {
    e.preventDefault();
    e.stopPropagation();
    openMenu([
      { label: "Open", run: () => go(b.url) },
      { label: "Open in new tab", icon: "plus", run: () => newTab(b.url) },
      { label: "Open in private tab", icon: "private", run: () => send({ cmd: "new_tab", url: b.url, mode: "temporary" }) },
      { sep: true },
      { label: "Remove bookmark", icon: "trash", run: () => send({ cmd: "remove_bookmark", id: b.id }) },
      { label: "All bookmarks", icon: "star", hint: hint("bookmarks"), run: () => (ui.library = "bookmarks") },
    ], e.clientX, e.clientY);
  }
  function barCtx(e: MouseEvent) {
    e.preventDefault();
    openMenu([
      { label: "All bookmarks", icon: "star", hint: hint("bookmarks"), run: () => (ui.library = "bookmarks") },
      { label: "Hide bookmarks bar", hint: hint("toggle_bookmarks_bar"), run: () => send({ cmd: "set_settings", settings: { show_bookmarks_bar: false } }) },
    ], e.clientX, e.clientY);
  }
</script>

{#if shown}
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <nav class="bbar" aria-label="Bookmarks bar" oncontextmenu={barCtx}>
    <div class="list" bind:this={row}>
      {#each marks as b, i (b.id)}
        <button class="bm" class:out={i >= fit} tabindex={i >= fit ? -1 : 0} aria-hidden={i >= fit} title={b.title ? `${b.title}\n${b.url}` : b.url} onauxclick={(e) => e.button === 1 && open(e, b.url)} onclick={(e) => open(e, b.url)} oncontextmenu={(e) => menu(e, b)}>
          {#if siteIcon(b.favicon)}<img src={b.favicon} alt="" width="16" height="16" onerror={iconFails} />{:else}<Icon name="globe" size={14} />{/if}
          <span class="truncate">{b.title || hostOf(b.url)}</span>
        </button>
      {/each}
    </div>
    {#if hidden.length}
      <button class="more" aria-label="{hidden.length} more bookmarks" title="More bookmarks" aria-haspopup="menu" onclick={(e) => menuAt(e.currentTarget, hidden.slice(0, 30).map((b) => ({ label: b.title || hostOf(b.url), icon: "globe", run: () => go(b.url) })))}>»</button>
    {/if}
  </nav>
{/if}

<style>
  .bbar { display: flex; align-items: center; height: 32px; padding: 0 8px 2px; background: var(--bar); border-bottom: 1px solid var(--border); margin-top: -1px; flex: none; min-width: 0; }
  .list { display: flex; gap: 2px; flex: 1; min-width: 0; overflow: hidden; }
  .bm { display: flex; align-items: center; gap: 7px; flex: none; max-width: 180px; height: 26px; padding: 0 8px; border-radius: var(--radius-sm); color: var(--text-muted); font-size: 12.5px; }
  .bm:hover, .more:hover { background: var(--surface-2); color: var(--text); }
  .bm.out { visibility: hidden; }
  .bm img { flex: none; border-radius: 3px; }
  .bm:focus-visible, .more:focus-visible { box-shadow: inset var(--focus); }
  .more { flex: none; width: 28px; height: 26px; border-radius: var(--radius-sm); color: var(--text-muted); font-size: 15px; }
</style>
