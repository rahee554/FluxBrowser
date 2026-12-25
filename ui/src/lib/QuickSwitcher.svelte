<script lang="ts">
  import { app, visibleTabs, sessionOf, groupOf, tabTitle } from "./store.svelte";
  import { ui } from "./ui.svelte";
  import { cutout, modal, send } from "./ipc.svelte";
  import Dot from "./Dot.svelte";

  let q = $state("");
  let sel = $state(0);

  function score(hay: string, needle: string): number {
    hay = hay.toLowerCase();
    const i = hay.indexOf(needle);
    if (i >= 0) return 100 - i;
    let p = 0, s = 0;
    for (const ch of needle) { const j = hay.indexOf(ch, p); if (j < 0) return -1; s += j === p ? 2 : 1; p = j + 1; }
    return s;
  }
  const results = $derived.by(() => {
    const needle = q.trim().toLowerCase();
    const tabs = visibleTabs(app.s);
    if (!needle) return [...tabs].sort((a, b) => b.last_active_at - a.last_active_at).slice(0, 12);
    return tabs
      .map((t) => ({ t, s: score(`${tabTitle(t)} ${t.url} ${sessionOf(app.s, t.session_id)?.name ?? ""} ${groupOf(app.s, t.group_id)?.name ?? ""}`, needle) }))
      .filter((x) => x.s >= 0).sort((a, b) => b.s - a.s).slice(0, 12).map((x) => x.t);
  });

  $effect(() => { if (ui.switcher) { q = ""; sel = 0; } });
  $effect(() => { void q; sel = 0; });
  const host = (u: string) => { try { return new URL(u).hostname.replace(/^www\./, "") || u; } catch { return u; } };
  const close = () => (ui.switcher = false);
  function go(i = sel) {
    const t = results[i];
    if (t) { send({ cmd: "activate_tab", id: t.id }); close(); }
  }
  function key(e: KeyboardEvent) {
    if (e.key === "ArrowDown") { sel = Math.min(sel + 1, results.length - 1); e.preventDefault(); }
    else if (e.key === "ArrowUp") { sel = Math.max(sel - 1, 0); e.preventDefault(); }
    else if (e.key === "Enter") go();
  }
</script>

{#if ui.switcher}
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="scrim" onpointerdown={(e) => e.target === e.currentTarget && close()}>
    <div class="box popup" use:cutout={results.length} use:modal={".in"} role="dialog" aria-modal="true" tabindex="-1" aria-label="Search tabs" onkeydown={(e) => e.key === "Escape" && close()}>
      <input class="in" bind:value={q} onkeydown={key} placeholder="Search open tabs" aria-label="Search tabs" role="combobox" aria-expanded="true" aria-controls="sw-list" aria-activedescendant={results.length ? `sw-${sel}` : undefined} />
      <ul role="listbox" id="sw-list" aria-label="Tabs">
        {#each results as t, i (t.id)}
          <li id="sw-{i}" role="option" aria-selected={i === sel} class:sel={i === sel} onmouseenter={() => (sel = i)} onclick={() => go(i)} onkeydown={null}>
            <Dot state={t.state} thumb={t.thumb} color={groupOf(app.s, t.group_id)?.color ?? sessionOf(app.s, t.session_id)?.color} />
            <span class="t truncate">{tabTitle(t)}</span>
            <span class="u truncate muted">{host(t.url)}</span>
            {#if groupOf(app.s, t.group_id)}<span class="g"><i style:background={groupOf(app.s, t.group_id)?.color}></i>{groupOf(app.s, t.group_id)?.name}</span>{/if}
          </li>
        {:else}
          <li class="empty muted">No matching tabs</li>
        {/each}
      </ul>
    </div>
  </div>
{/if}

<style>
  .scrim { z-index: 100; padding-top: 12vh; }
  .box { width: min(560px, calc(100vw - 32px)); overflow: hidden; }
  .in { width: 100%; height: 42px; padding: 0 14px; border: 0; border-bottom: 1px solid color-mix(in srgb, var(--border) 50%, transparent); background: transparent; font-size: 14px; }
  .in:focus-visible { box-shadow: none; outline: 0; }
  ul { list-style: none; margin: 0; padding: 4px; max-height: 340px; overflow: auto; }
  li { display: flex; align-items: center; gap: 10px; height: 32px; padding: 0 10px; border-radius: var(--radius-sm); }
  li.sel { background: var(--accent-soft); }
  .t { flex: 1; }
  .u { max-width: 34%; font-size: 12px; }
  .g { display: flex; align-items: center; gap: 5px; font-size: 11.5px; color: var(--text-muted); white-space: nowrap; }
  .g i { width: 6px; height: 6px; border-radius: 50%; }
  .empty { justify-content: center; }
</style>
