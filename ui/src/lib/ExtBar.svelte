<script lang="ts">
  import { app, activeTab, sessionOf, newTab, openSettings } from "./store.svelte";
  import { ui, menuAt } from "./ui.svelte";
  import { cutout, leaveRow, send } from "./ipc.svelte";
  import { extItems, forSite, removeExt } from "./actions";
  import Icon from "./Icon.svelte";
  import type { ExtInfo } from "./types";

  const exts = $derived(app.s.extensions ?? []);
  const tab = $derived(activeTab(app.s));
  // WebView2 runs no extension in a private tab.
  const priv = $derived(!!tab && !!sessionOf(app.s, tab.session_id)?.temporary);
  const off = (e: ExtInfo) => !e.enabled || priv || !forSite(e, tab) || (!!tab && e.off_sessions.includes(tab.session_id));
  /** Not started yet in this isolated session: a click starts it (OD-047). */
  const waits = (e: ExtInfo) => !!tab && e.waiting.includes(tab.session_id);
  // An extension that is off has no place in the toolbar.
  const pinned = $derived(exts.filter((e) => e.pinned && !off(e)));

  // A popup is a native view above the chrome: clicking anywhere in the chrome closes it (Rust toggles on the same icon).
  let openId: string | null = null;
  function closePopup() { if (openId) { openId = null; send({ cmd: "ext_close_popup" }); } }
  // Resting on the button prepares an empty popup view, so the press only has to load the page.
  let rest: ReturnType<typeof setTimeout> | undefined;
  const hover = () => { clearTimeout(rest); if (tab) rest = setTimeout(() => send({ cmd: "ext_popup_warm" }), 60); };
  const leave = () => clearTimeout(rest);
  function press(e: ExtInfo, ev: PointerEvent) { if (ev.button === 0 && e.has_popup) run(e, ev.currentTarget as Element); }
  function run(e: ExtInfo, el: Element, focus = false) {
    clearTimeout(rest); // used now: a view made ready after this press would be in the way
    if (off(e) || !tab) return;
    if (e.has_popup || e.has_click) { const r = el.getBoundingClientRect(); if (e.has_popup) openId = e.id; send({ cmd: "ext_popup", id: e.id, x: Math.round(r.right), y: Math.round(r.bottom + 2), focus }); }
    else if (e.has_options) send({ cmd: "ext_options", id: e.id });
  }

  // The list behind the puzzle button: use, show or hide, and remove. Turning off is in the right-click menu and in Settings.
  let list = $state(false);
  let wrap: HTMLElement | undefined = $state();
  let btn: HTMLElement | undefined = $state();
  const usable = (e: ExtInfo) => !off(e) && !!tab && (e.has_popup || !!e.has_click || e.has_options);
  function use(e: ExtInfo) { list = false; if (btn) run(e, btn, true); }
  const ctx = (e: ExtInfo, ev: MouseEvent) => { ev.preventDefault(); ev.stopPropagation(); list = false; menuAt(ev.currentTarget as Element, extItems(e)); };
</script>

<svelte:window onkeydown={(ev) => { if (ev.key !== "Escape") return; if (openId) closePopup(); if (list && !ui.dialog) { list = false; btn?.focus(); } }}
  onpointerdown={(ev) => { const t = ev.target as Element; if (openId && !t.closest?.(".ext")) closePopup(); if (list && !wrap?.contains(t)) list = false; }} onblur={() => { if (window.ipc) list = false; }} />
{#snippet face(e: ExtInfo, size: number)}{#if e.icon}<img src={e.icon} alt="" width={size} height={size} draggable="false" />{:else}<span class="ph" style:width="{size}px" style:height="{size}px">{e.name.slice(0, 1).toUpperCase()}</span>{/if}{/snippet}
{#each pinned as e (e.id)}
  <button class="icon-btn ext" class:waits={waits(e)} aria-label={e.name} title={waits(e) ? `${e.name}: starts in this session when you click it` : e.name} disabled={!tab}
    onpointerenter={hover} onpointerleave={leave} onpointerdown={(ev) => press(e, ev)}
    onclick={(ev) => { if (!e.has_popup || !ev.detail) run(e, ev.currentTarget, true); }} oncontextmenu={(ev) => ctx(e, ev)}>{@render face(e, 16)}</button>
{/each}
<div class="wrap" bind:this={wrap}>
  <button class="icon-btn" bind:this={btn} aria-haspopup="dialog" aria-expanded={list} aria-label="Extensions" title="Extensions" onpointerenter={hover} onpointerleave={leave} onclick={() => (list = !list)}><Icon name="puzzle" /></button>
  {#if list}
    <div class="pop popup" role="dialog" aria-label="Extensions" use:cutout={exts.length}>
      <header><b>Extensions</b><button class="btn quiet" onclick={() => { list = false; newTab("https://chromewebstore.google.com/"); }}>Get more</button></header>
      {#if exts.length}
        {#if priv}<p class="muted">Extensions do not run in private tabs. Shields do.</p>{/if}
        <ul>
          {#each exts as e (e.id)}
            <li class:off={!e.enabled} title={e.enabled ? (waits(e) ? `${e.name}: starts in this session when you click it` : e.name) : `${e.name} is turned off. Right-click to turn it on`} oncontextmenu={(ev) => ctx(e, ev)}>
              <button class="use" disabled={!usable(e)} onclick={() => use(e)}>{@render face(e, 20)}<span class="truncate">{e.name}</span>{#if waits(e)}<span class="muted wait">Not started here</span>{:else if e.enabled && !priv && !forSite(e, tab)}<span class="muted wait truncate">Only on {e.sites[0]}{e.sites.length > 1 ? ` and ${e.sites.length - 1} more` : ""}</span>{/if}</button>
              <button class="icon-btn del" aria-label="Remove {e.name}" title="Remove" onclick={(ev) => { leaveRow(ev.currentTarget, btn); list = false; removeExt(e); }}><Icon name="trash" size={14} /></button>
              <button class="icon-btn" class:on={e.pinned} disabled={!e.enabled} aria-pressed={e.pinned} aria-label="Show {e.name} in the toolbar" title={e.pinned ? "Hide from the toolbar" : "Show in the toolbar"} onclick={() => send({ cmd: "ext_pin", id: e.id, pinned: !e.pinned })}><Icon name="pin" size={14} /></button>
            </li>
          {/each}
        </ul>
      {:else}<p class="muted">No extensions yet.</p>{/if}
      <button class="all" onclick={() => { list = false; openSettings("Extensions"); }}><Icon name="gear" size={16} />Manage extensions</button>
    </div>
  {/if}
</div>

<style>
  img { object-fit: contain; }
  .ext.waits { opacity: 0.45; } .ext.waits:hover { opacity: 1; }
  .wait { margin-left: auto; flex: none; max-width: 150px; font-size: 12px; }
  .ph { font-size: 11px; font-weight: 700; display: grid; place-items: center; border-radius: 4px; background: var(--surface-3); }
  .wrap { position: relative; flex: none; }
  .pop { position: absolute; right: 0; top: calc(100% + 6px); z-index: 91; width: 340px; padding: 6px; }
  .use:disabled { pointer-events: none; } /* or the row would not get its right-click */
  .pop > * { animation: fade 160ms var(--ease-out); }
  header { display: flex; align-items: center; justify-content: space-between; padding: 4px 2px 6px 10px; }
  ul { list-style: none; margin: 0; padding: 0; max-height: min(420px, 55vh); overflow-y: auto; }
  li { display: flex; align-items: center; gap: 2px; padding-right: 8px; border-radius: var(--radius-sm); }
  li:hover, li:focus-within { background: var(--surface-2); }
  .use { flex: 1; min-width: 0; display: flex; align-items: center; gap: 12px; height: 40px; padding: 0 10px; text-align: left; border-radius: var(--radius-sm); }
  li.off .use { opacity: 0.5; } li.off .use :global(img) { filter: grayscale(1); }
  /* Only for the row the user is at. Still there for the keyboard, and where nothing can hover. */
  .del { opacity: 0; }
  li:hover .del, li:has(:focus-visible) .del { opacity: 1; }
  @media (hover: none) { .del { opacity: 1; } }
  p { margin: 6px 10px 14px; }
  .all { display: flex; align-items: center; gap: 14px; width: 100%; height: 38px; margin-top: 6px; padding: 0 12px; border-top: 1px solid var(--border); color: var(--text-muted); }
  .all:hover { color: var(--text); background: var(--surface-2); }
</style>
