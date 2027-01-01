<script lang="ts">
  import { app, groupOf, iconFails, iconPlate, isolatedOf, siteIcon, tabTitle } from "./store.svelte";
  import { ui } from "./ui.svelte";
  import { cutout, modal } from "./ipc.svelte";
  import { flipDone, flipOff, flipTo } from "./flip";
  import { pictureOf, shotOf } from "./shots.svelte";
  import type { Tab } from "./types";
  import Icon from "./Icon.svelte";

  // Ctrl+Tab held down: the tabs as pictures, like Alt+Tab in Windows. Letting go of Ctrl goes to the chosen one (flip.ts).
  const f = $derived(ui.flip);
  const tabs = $derived((f?.ids ?? []).map((id) => app.s.tabs.find((t) => t.id === id)).filter((t): t is Tab => !!t));
  const host = (u: string) => { try { return new URL(u).hostname.replace(/^www\./, ""); } catch { return ""; } };
  let grid = $state<HTMLElement>();
  $effect(() => { void f?.at; grid?.children[f?.at ?? 0]?.scrollIntoView({ block: "nearest" }); });

  function key(e: KeyboardEvent) {
    if (!f) return;
    const row = grid ? getComputedStyle(grid).gridTemplateColumns.split(" ").length : 1;
    const by = { ArrowRight: 1, ArrowLeft: -1, ArrowDown: row, ArrowUp: -row }[e.key];
    if (by) { flipTo(Math.max(0, Math.min(tabs.length - 1, f.at + by))); e.preventDefault(); e.stopPropagation(); }
    else if (e.key === "Enter" || e.key === " ") { flipDone(); e.preventDefault(); }
    else if (e.key === "Escape") { flipOff(); e.stopPropagation(); }
  }
</script>

{#if f?.shown && tabs.length}
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="scrim" onpointerdown={(e) => e.target === e.currentTarget && flipOff()}>
    <div class="box popup" use:cutout={tabs.length} use:modal={"[aria-selected=true]"} role="dialog" aria-modal="true" aria-label="Switch to a tab" tabindex="-1" onkeydown={key}>
      <div class="grid" bind:this={grid} role="listbox" aria-label="Tabs" style:--n={Math.min(tabs.length, tabs.length <= 4 ? 4 : 5)}>
        {#each tabs as t, i (t.id)}
          {@const pic = shotOf(t)}
          {@const mark = groupOf(app.s, t.group_id)?.color ?? null}
          <button role="option" aria-selected={i === f.at} tabindex={i === f.at ? 0 : -1} title={t.locked ? "Locked" : tabTitle(t)} onclick={() => { flipTo(i); flipDone(); }}>
            <span class="pic">
              {#if pic}<img class:soft={pictureOf(t) === "blur"} src={pic} alt="" draggable="false" />
              {:else if t.locked}<Icon name="lock" size={26} />
              {:else if siteIcon(t.favicon)}<img class="ico" src={t.favicon} alt="" onerror={iconFails} draggable="false" style={iconPlate(t)} />
              {:else}<Icon name="globe" size={26} />{/if}
            </span>
            <span class="ln">{#if siteIcon(t.favicon) && pic}<img onerror={iconFails} src={t.favicon} alt="" width="14" height="14" style={iconPlate(t)} />{/if}<span class="truncate">{t.locked ? "Locked" : tabTitle(t)}</span>{#if isolatedOf(t)}<span class="iso" role="img" aria-label="Isolated tab" style:color={isolatedOf(t)!.color}><Icon name="isolated" size={13} /></span>{/if}{#if mark}<i style:background={mark}></i>{/if}</span>
          </button>
        {/each}
      </div>
      <p class="truncate">{tabs[f.at] && !tabs[f.at].locked ? host(tabs[f.at].url) || "Flux" : ""}</p>
    </div>
  </div>
{/if}

<style>
  .scrim { z-index: 110; place-items: center; }
  .box { max-width: calc(100vw - 48px); max-height: calc(100vh - 96px); display: flex; flex-direction: column; border-radius: calc(var(--radius) + 6px); }
  .grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(180px, 1fr)); width: min(calc(var(--n) * 204px + 16px), calc(100vw - 50px)); gap: 8px; padding: 12px 12px 4px; overflow: hidden auto; }
  /* minmax(0, …): a wide picture or a long title must not make the card wider than its place. */
  button { display: grid; grid-template-columns: minmax(0, 1fr); gap: 7px; min-width: 0; padding: 6px 6px 7px; border-radius: calc(var(--radius) + 2px); text-align: left; color: var(--text-muted); }
  button:hover { background: var(--surface-2); color: var(--text); }
  button[aria-selected="true"] { background: var(--accent-soft); color: var(--text); box-shadow: inset 0 0 0 2px var(--accent); }
  button:focus-visible:not([aria-selected="true"]) { box-shadow: none; }
  .pic { display: grid; grid-template: minmax(0, 1fr) / minmax(0, 1fr); place-items: center; height: 104px; overflow: hidden; border-radius: var(--radius); background: var(--surface-2); color: var(--text-faint); }
  .pic img { width: 100%; height: 100%; object-fit: cover; object-position: top; }
  .pic .soft { filter: blur(5px); transform: scale(1.12); }
  .pic .ico { width: 32px; height: 32px; }
  .ln { display: flex; min-width: 0; align-items: center; gap: 7px; font-size: 12.5px; padding: 0 2px; }
  .ln img { border-radius: 3px; flex: none; }
  .iso { display: grid; flex: none; margin-left: auto; }
  .ln i { flex: none; width: 7px; height: 7px; margin-left: auto; border-radius: 50%; }
  .ln .iso + i { margin-left: 0; }
  p { margin: 0; padding: 6px 18px 11px; font-size: 12px; color: var(--text-muted); text-align: center; min-height: 34px; }
</style>
