<script lang="ts">
  import { tick } from "svelte";
  import { app, activeTab, hostOf, isolatedOf, lists, newTab, sessionOf } from "./store.svelte";
  import { send } from "./ipc.svelte";
  import { openMenu, ui } from "./ui.svelte";
  import { hint } from "./shortcuts";
  import { anyMenu } from "./actions";
  import Icon from "./Icon.svelte";
  import Logo from "./Logo.svelte";
  import Customise from "./Customise.svelte";
  import { background } from "./background";
  import type { Tab } from "./types";
  import { secretOf } from "./profiles.svelte";

  // Drawn by the chrome for a new tab, and when no tab is open. No page process is started for it.
  /** `on`: in a split, the tab of this tile. */
  let { on }: { on?: Tab } = $props();
  const tab = $derived(on ?? activeTab(app.s));
  const priv = $derived(!!tab && !!sessionOf(app.s, tab.session_id)?.temporary);
  // The secret profile keeps nothing either, and what the main tabs visited is not shown in it.
  const sec = $derived(tab ? secretOf(sessionOf(app.s, tab.session_id)) && sessionOf(app.s, tab.session_id) : undefined);
  const iso = $derived(tab ? isolatedOf(tab) : undefined);
  const go = (url: string) => (tab ? send({ cmd: "navigate", id: tab.id, url }) : newTab(url));
  let q = $state("");
  const search = () => { const v = q.trim(); if (v) { q = ""; go(v); } };

  const show = $derived(app.s.settings.new_tab ?? { search: true, clock: false, bookmarks: true, visited: true, recent: false, dim: 30 });
  interface Tile { url: string; title: string; host: string; icon?: string | null }
  // Read only when the history changes, not with each change of a tab.
  const often = $derived.by(() => {
    if (priv || sec || !show.visited) return [];
    const by = new Map<string, Tile & { n: number }>();
    for (const h of lists.history.slice(0, 1500)) {
      const host = hostOf(h.url), t = by.get(host);
      if (t) t.n++; else if (/^https?:/i.test(h.url)) by.set(host, { url: new URL("/", h.url).href, title: name(host), host, n: 1 });
    }
    return [...by.values()].sort((a, b) => b.n - a.n).slice(0, 12);
  });
  // Bookmarks first, then the sites visited most often. One tile per site.
  const tiles = $derived.by(() => {
    if (priv || sec) return [];
    const out: Tile[] = [], seen = new Set<string>();
    const add = (t: Tile) => { if (!seen.has(t.host) && /^https?:/i.test(t.url)) { seen.add(t.host); out.push(t); } };
    if (show.bookmarks) for (const b of lists.bookmarks.slice(0, show.visited ? 4 : 8)) add({ url: b.url, title: b.title || hostOf(b.url), host: hostOf(b.url), icon: b.favicon });
    for (const t of often) add({ ...t, icon: app.s.tabs.find((x) => hostOf(x.url) === t.host)?.favicon });
    return out.slice(0, 8);
  });
  const recent = $derived(show.recent && !priv && !sec ? app.s.recently_closed.filter((r, i, all) => /^https?:/i.test(r.url) && all.findIndex((x) => x.url === r.url) === i).slice(0, 5) : []);

  // The clock runs only while it is on the screen, and ticks once a minute.
  let now = $state(new Date());
  $effect(() => {
    if (!show.clock) return;
    let t: ReturnType<typeof setTimeout>;
    const step = () => { now = new Date(); t = setTimeout(step, 60000 - (Date.now() % 60000) + 20); };
    step();
    return () => clearTimeout(t);
  });
  /** "www.google.com" -> "google.com" */
  function name(host: string) { return host.replace(/^www\./, ""); }
  function menu(e: MouseEvent, t: Tile) {
    e.preventDefault();
    openMenu([
      { label: "Open", run: () => go(t.url) },
      { label: "Open in new tab", icon: "plus", run: () => newTab(t.url) },
      { label: "Open in private tab", icon: "private", run: () => send({ cmd: "new_tab", url: t.url, mode: "temporary" }) },
    ], e.clientX, e.clientY);
  }
  function pageMenu(e: MouseEvent) {
    if (e.defaultPrevented || (e.target as Element).closest("input")) return;
    e.preventDefault();
    openMenu(anyMenu(priv || sec ? [] : [{ label: "Customise this page…", icon: "paint", run: () => (custom = true) }]), e.clientX, e.clientY);
  }
  const bg = $derived(priv || sec ? undefined : background(app.s.settings.page_background, app.s.background_rev));
  const live = $derived(!priv && !sec && app.s.settings.page_background?.startsWith("live:") ? app.s.settings.page_background.slice(5) : "");
  const dim = $derived(app.s.settings.page_background === "image" && !priv ? show.dim / 100 : 0);
  let custom = $state(false);
  let edit: HTMLElement | undefined = $state();
  const closeCustom = async () => { custom = false; await tick(); edit?.focus(); };
</script>

{#if live}{#await import("./LiveWallpaper.svelte") then { default: Live }}<Live name={live} />{/await}{/if}
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="start" oncontextmenu={pageMenu} class:pic={!!bg} class:open={custom} style:background={live ? "none" : bg?.css} style:color-scheme={bg?.tone} style:--dim={dim}>
  <div class="col">
    {#if priv}<span class="pi"><Icon name="private" size={48} /></span><h1>Private tab</h1>
      <p class="muted">Pages you open here are not saved in your history. Cookies and site data are deleted when you close the tab.</p>
    {:else if sec}<span class="pi" style:color={sec.color}><Icon name="lock" size={44} /></span><h1>{sec.name}</h1>
      <p class="muted">What you open here stays out of your history. {hint("lock_profile")} locks these tabs at once.</p>
    {:else if iso}<span class="pi" style:color={iso.color}><Icon name="isolated" size={44} /></span><h1>Isolated tab</h1>
      <p class="muted">{iso.site ? `${iso.name} has its own cookies and sign-ins.` : "The website you open here gets its own cookies and sign-ins."} Your other tabs do not see them.</p>
    {:else if show.clock}<div class="clock"><time>{now.toLocaleTimeString([], { hour: "numeric", minute: "2-digit" })}</time><span>{now.toLocaleDateString([], { weekday: "long", day: "numeric", month: "long" })}</span></div>
    {:else}{#key tab?.id}<Logo size={64} play word />{/key}{/if}
    {#if show.search || priv || sec}<form class="sbox" onsubmit={(e) => { e.preventDefault(); search(); }}>
      <Icon name="search" size={16} />
      <input bind:value={q} placeholder="Search or enter address" aria-label="Search or enter address" autocomplete="off" spellcheck="false" />
    </form>{/if}
    {#if tiles.length}
      <ul class="tiles" aria-label="Your sites">
        {#each tiles as t (t.host)}
          <li><button class="tile" title={t.url} onclick={(e) => (e.ctrlKey ? newTab(t.url) : go(t.url))} onauxclick={(e) => e.button === 1 && newTab(t.url)} oncontextmenu={(e) => menu(e, t)}>
            <span class="fav" aria-hidden="true">{#if t.icon}<img src={t.icon} alt="" width="24" height="24" />{:else}{name(t.host)[0]?.toUpperCase()}{/if}</span><span class="truncate">{t.title}</span></button></li>
        {/each}
      </ul>
    {:else if !priv && !sec && (show.bookmarks || show.visited)}
      <p class="muted">Sites you visit appear here. Press <kbd>{hint("focus_address")}</kbd> to go to the address bar from any page, or <button class="lnk" onclick={() => (ui.shortcuts = true)}>see all shortcuts</button>.</p>
    {/if}
    {#if recent.length}
      <div class="recent"><h2>Recently closed</h2>
        {#each recent as r (r.url)}<button class="truncate" title={r.url} onclick={() => go(r.url)}><Icon name="undo" size={14} /><span class="truncate">{r.title || hostOf(r.url)}</span><span class="muted">{name(hostOf(r.url))}</span></button>{/each}
      </div>
    {/if}
  </div>
  {#if !priv && !sec && !custom}<button class="edit" bind:this={edit} aria-haspopup="dialog" onclick={() => (custom = true)}><Icon name="paint" size={14} />Customise</button>{/if}
</div>
{#if custom}
  <aside class="side" aria-label="Customise the new tab page">
    <header><b>Customise</b><button class="icon-btn" aria-label="Close" {@attach (b) => (b as HTMLElement).focus()} onclick={closeCustom}><Icon name="x" /></button></header>
    <div class="scroll"><Customise panel /></div>
  </aside>
{/if}
<svelte:window onkeydown={(e) => { if (custom && e.key === "Escape") { void closeCustom(); e.preventDefault(); } }} />

<style>
  .start { position: absolute; inset: 0; display: grid; justify-items: center; align-content: start; overflow-y: auto; padding: max(48px, 16vh) 24px 24px; }
  .start.open { right: 332px; }
  .start { color: var(--text); }
  .start.pic::before { content: ""; position: absolute; inset: 0; background: #000; opacity: var(--dim, 0); pointer-events: none; }
  .col, .edit { position: relative; }
  .clock { display: grid; justify-items: center; gap: 4px; } .clock time { font-size: 64px; font-weight: 300; line-height: 1; letter-spacing: -0.02em; font-variant-numeric: tabular-nums; } .clock span { font-size: 14px; }
  /* On a picture, boxes are glass and text sits on a plate, so it reads on any picture. */
  .pic .sbox, .pic .fav { background: light-dark(#ffffffc7, #1c1e25a8); border-color: light-dark(#ffffff, #ffffff33); backdrop-filter: blur(18px) saturate(1.5); color: var(--text); }
  :global(:root[data-glass]) .pic .sbox:not(:focus-within), :global(:root[data-glass]) .pic .fav, :global(:root[data-glass]) .pic .clock, :global(:root[data-glass]) .pic .recent, :global(:root[data-glass]) .edit { box-shadow: var(--edge); }
  :global(:root[data-glass]) .pic .sbox, :global(:root[data-glass]) .pic .fav, :global(:root[data-glass]) .pic .clock { background: var(--sheen), light-dark(#ffffffa6, #0d0e128c); backdrop-filter: blur(28px) saturate(1.7); }
  .pic .tile > .truncate { padding: 2px 9px; border-radius: 10px; background: light-dark(#ffffff94, #1417208c); backdrop-filter: blur(12px); text-shadow: none; }
  .pic .clock, .pic .col > p, .pic .recent { padding: 10px 16px; border-radius: var(--radius); background: light-dark(#ffffffc7, #141720a8); backdrop-filter: blur(18px) saturate(1.5); text-shadow: none; }
  .pic .tile, .pic .clock, .pic p, .pic .recent button { color: var(--text); }
  .recent { width: 100%; margin-top: 10px; display: grid; gap: 2px; } h2 { margin: 0 0 4px 10px; font-size: 12px; font-weight: 600; color: var(--text-muted); } .pic h2 { color: var(--text); }
  .recent button { display: flex; align-items: center; gap: 10px; height: 34px; padding: 0 10px; border-radius: var(--radius); text-align: left; } .recent button:hover { background: color-mix(in srgb, var(--text) 9%, transparent); }
  .recent .muted { margin-left: auto; font-size: 12px; } .pic .recent .muted { color: inherit; }
  .edit { position: absolute; right: 16px; bottom: 16px; display: flex; align-items: center; gap: 7px; height: 32px; padding: 0 14px 0 11px; border-radius: var(--radius); font-size: 12.5px; color: var(--text); background: light-dark(#ffffffb8, #24262eb0); border: 1px solid light-dark(#00000014, #ffffff24); backdrop-filter: blur(16px); }
  .edit:hover { background: var(--raised); }
  .side { position: absolute; top: 0; right: 0; bottom: 0; width: 332px; display: flex; flex-direction: column; background: var(--bar); border-left: 1px solid var(--border); animation: slide 220ms var(--ease-out); }
  @keyframes slide { from { transform: translateX(40px); opacity: 0; } }
  .side header { display: flex; align-items: center; justify-content: space-between; padding: 12px 10px 8px 18px; font-size: 14px; }
  .scroll { overflow-y: auto; padding: 4px 18px 24px; }
  .col { display: flex; flex-direction: column; align-items: center; gap: 18px; width: min(560px, 100%); }
  h1 { margin: 0; font-size: 20px; font-weight: 600; }
  p { margin: 0; text-align: center; max-width: 420px; line-height: 1.6; }
  .pi { color: var(--text-muted); }
  .sbox { display: flex; align-items: center; gap: 10px; width: 100%; height: 44px; padding: 0 16px; border-radius: var(--r-full); background: var(--surface); border: 1px solid var(--border-strong); color: var(--text-muted); }
  .sbox:focus-within { border-color: var(--accent); box-shadow: inset 0 0 0 1px var(--accent); }
  .sbox input { flex: 1; min-width: 0; height: 100%; border: 0; background: transparent; color: var(--text); font-size: 14px; }
  .sbox input::placeholder { color: var(--text-muted); opacity: 1; } .pic .sbox input::placeholder { color: var(--text); }
  .sbox input:focus-visible { box-shadow: none; outline: 0; }
  .tiles { list-style: none; margin: 10px 0 0; padding: 0; display: grid; grid-template-columns: repeat(4, minmax(0, 1fr)); gap: 8px; width: 100%; }
  .tile { display: flex; flex-direction: column; align-items: center; gap: 8px; width: 100%; padding: 12px 6px; border-radius: var(--radius); font-size: 12px; color: var(--text-muted); }
  .tile:hover { background: color-mix(in srgb, var(--text) 7%, transparent); color: var(--text); }
  .tile .truncate { max-width: 100%; }
  .fav { width: 44px; height: 44px; border-radius: 50%; display: grid; place-items: center; font-weight: 600; font-size: 16px; color: var(--text); background: var(--surface); border: 1px solid var(--border); }
  .fav img { border-radius: 4px; }
  @media (max-width: 700px) { .side { width: 100%; border-left: 0; } .start.open { visibility: hidden; } }
  .lnk { color: var(--accent); } .lnk:hover { text-decoration: underline; }
</style>
