<script lang="ts">
  import { app, hostOf, iconFails, iconPlate, isChromePage, isolatedSessions, pageIcon, sessionOf, siteIcon, tabTitle } from "./store.svelte";
  import { menuAt, openMenu, ui, type MenuItem } from "./ui.svelte";
  import { send } from "./ipc.svelte";
  import { closeWithUndo, goMain, newIsolated, openSession, sessionMenu, tabMenu } from "./actions";
  import { exportMenu } from "./sessionio";
  import { netTip } from "./netopts";
  import { feat } from "./edition";
  import { goProfile, here, isLocked, mainFace, profiles, secretOf } from "./profiles.svelte";
  import type { Session, Tab } from "./types";
  import Avatar from "./Avatar.svelte";
  import Icon from "./Icon.svelte";

  // The Sessions tab: every set of sign-ins (the normal tabs, isolated websites, profiles, private tabs) with its open tabs.
  interface Part { key: string; kind: "main" | "isolated" | "profile" | "private"; name: string; note: string; x?: Session; tabs: Tab[] }
  let q = $state("");
  let shut = $state<Record<string, boolean>>({});
  const s = $derived(app.s);
  const words = (n: number) => (n === 1 ? "1 tab" : `${n} tabs`);
  /** The part a tab belongs to. One with a DNS server of its own is listed where it came from. */
  function keyOf(t: Tab) {
    const own = sessionOf(s, t.session_id), x = own?.home ? sessionOf(s, own.home) ?? own : own;
    return own?.temporary ? "private" : x?.space || iso.some((i) => i.id === x?.id) ? x!.id : "main";
  }
  const iso = $derived(isolatedSessions());
  const parts = $derived.by((): Part[] => {
    const by = new Map<string, Tab[]>();
    for (const t of s.tabs) { const k = keyOf(t); by.set(k, [...(by.get(k) ?? []), t]); }
    const of = (k: string) => by.get(k) ?? [];
    const note = (...l: (string | undefined)[]) => l.filter(Boolean).join(" · ");
    const isolated = iso.map((x): Part => ({ key: x.id, kind: "isolated", name: x.name, x, tabs: of(x.id), note: note("Isolated", x.site && x.site !== x.name ? x.site : "", netTip(x)) }));
    return [
      { key: "main", kind: "main", name: "Main", note: "Your normal tabs", tabs: of("main") },
      ...profiles().map((x): Part => ({ key: x.id, kind: "profile", name: x.name, x, tabs: isLocked(x) ? [] : of(x.id), note: note(isLocked(x) ? "Profile, locked" : "Profile", netTip(x)) })),
      ...isolated.sort((a, b) => +!a.tabs.length - +!b.tabs.length || a.name.localeCompare(b.name, undefined, { numeric: true })),
      ...(of("private").length ? [{ key: "private", kind: "private" as const, name: "Private tabs", note: "Each keeps its sign-ins until it closes", tabs: of("private") }] : []),
    ];
  });
  // A search that finds the session shows all its tabs, else only those it finds.
  const found = $derived.by(() => {
    const n = q.trim().toLowerCase();
    if (!n) return parts;
    return parts.map((p) => (`${p.name} ${p.note}`.toLowerCase().includes(n) ? p : { ...p, tabs: p.tabs.filter((t) => !t.locked && `${tabTitle(t)} ${t.url}`.toLowerCase().includes(n)) })).filter((p) => p.tabs.length || `${p.name} ${p.note}`.toLowerCase().includes(n));
  });

  function add(p: Part) {
    if (p.kind === "private") return send({ cmd: "new_tab", mode: "temporary" });
    if (p.kind === "isolated") { goMain(); return send({ cmd: "new_tab", mode: "existing", session_id: p.x!.id }); }
    if (here()?.id !== p.x?.id) goProfile(p.x);
    send({ cmd: "new_tab", mode: "shared" });
  }
  function menu(p: Part): MenuItem[] {
    const x = p.x, shutAll: MenuItem[] = p.tabs.length ? [{ sep: true }, { label: `Close ${p.tabs.length === 1 ? "its tab" : `its ${p.tabs.length} tabs`}`, icon: "x", run: () => closeWithUndo(p.tabs.map((t) => t.id)) }] : [];
    if (p.kind === "isolated") return sessionMenu(x!, [...exportMenu(x!), ...shutAll]);
    if (isLocked(x)) return [{ label: "Unlock…", icon: "unlock", run: () => goProfile(x) }];
    return [
      { label: p.kind === "private" ? "New private tab" : `New tab in ${p.name}`, icon: "plus", run: () => add(p) },
      ...(p.kind === "private" ? [] : [{ label: `Edit ${p.name}…`, icon: "edit", run: () => { ui.profileEdit = x ? { id: x.id } : { main: true }; } }]),
      ...(secretOf(x) ? [{ label: `Lock ${p.name} now`, icon: "lock", run: () => send({ cmd: "profile_lock" }) }] : []),
      ...shutAll,
    ];
  }
  const ctx = (e: MouseEvent, items: MenuItem[]) => { e.preventDefault(); openMenu(items, e.clientX, e.clientY); };
</script>

<div class="own-page"><div class="col">
  <h1>Sessions</h1>
  <p class="muted intro">Each one has its own cookies and sign-ins. {parts.length === 1 ? "1 session" : `${parts.length} sessions`}, {words(parts.reduce((n, p) => n + p.tabs.length, 0))} open.</p>
  <div class="tools"><input class="field" type="search" placeholder="Search sessions and tabs" aria-label="Search sessions and tabs" bind:value={q} />
    {#if feat("isolated_accounts") && !here()}<button class="btn" onclick={() => newIsolated()}>New isolated tab</button>{/if}
    <button class="btn" onclick={() => (ui.profileEdit = {})}>New profile…</button></div>
  {#each found as p (p.key)}{@const locked = isLocked(p.x)}{@const open = !!q.trim() || !shut[p.key]}
    <section class="card" aria-label={p.name}>
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div class="hd" oncontextmenu={(e) => ctx(e, menu(p))}>
        {#if p.kind === "main"}<Avatar {...mainFace()} size={28} />{:else if p.kind === "profile"}<Avatar name={p.name} color={p.x!.color} avatar={p.x!.space?.avatar} size={28} lock={locked} />
        {:else}<span class="mark" style:color={p.x?.color ?? "var(--text-muted)"}><Icon name={p.kind === "private" ? "private" : "isolated"} size={18} /></span>{/if}
        <span class="tx"><h2 class="truncate">{p.name}</h2><span class="muted note truncate">{p.note}</span></span>
        {#if locked}<button class="btn" onclick={() => goProfile(p.x)}>Unlock…</button>
        {:else}
          {#if p.tabs.length}<button class="cnt muted" aria-expanded={open} aria-label="{words(p.tabs.length)} in {p.name}" onclick={() => (shut[p.key] = !shut[p.key])}>{words(p.tabs.length)}<span class="chev" class:open><Icon name="down" size={14} /></span></button>
          {:else if p.kind === "isolated"}<button class="btn" title="Opens {p.x!.site ?? 'a new tab'}, signed in as before" onclick={() => openSession(p.x!)}>Open</button>
          {:else}<span class="muted cnt">No tabs</span>{/if}
          <button class="icon-btn" aria-label="New tab in {p.name}" title={p.kind === "private" ? "New private tab" : `New tab in ${p.name}`} onclick={() => add(p)}><Icon name="plus" /></button>
        {/if}
        <button class="icon-btn" aria-label="More for {p.name}" title="More" aria-haspopup="menu" onclick={(e) => menuAt(e.currentTarget, menu(p))}><Icon name="more" /></button>
      </div>
      {#if open && p.tabs.length}
        <ul>{#each p.tabs as t (t.id)}
          <li class:rest={["idle", "suspended", "unloaded", "frozen"].includes(t.state)}>
            <button class="go" title={isChromePage(t.url) ? undefined : t.url} aria-current={t.id === s.active_tab_id ? "true" : undefined} onclick={() => send({ cmd: "activate_tab", id: t.id })} oncontextmenu={(e) => ctx(e, tabMenu(t))} onauxclick={(e) => e.button === 1 && closeWithUndo([t.id])}>
              <span class="fv">{#if siteIcon(t.favicon) && !isChromePage(t.url)}<img src={t.favicon} alt="" onerror={iconFails} width="16" height="16" draggable="false" style={iconPlate(t)} />{:else}<Icon name={t.locked ? "lock" : pageIcon(t.url)} size={15} />{/if}</span>
              <span class="truncate">{tabTitle(t)}</span>
              <span class="muted host truncate">{t.id === s.active_tab_id ? "This tab" : isChromePage(t.url) ? "" : hostOf(t.url)}</span>
            </button>
            <button class="icon-btn" aria-label="Close {tabTitle(t)}" title="Close tab" onclick={() => closeWithUndo([t.id])}><Icon name="x" size={14} /></button>
          </li>{/each}</ul>
      {/if}
    </section>
  {:else}<p class="muted empty">Nothing matches your search.</p>{/each}
</div></div>

<style>
  .intro { margin: -8px 0 16px; }
  section { margin-bottom: 12px; }
  .hd { display: flex; align-items: center; gap: 4px; min-height: 52px; padding: 8px 8px 8px 14px; }
  .mark { display: grid; place-items: center; width: 28px; height: 28px; flex: none; }
  .tx { flex: 1; min-width: 0; display: grid; padding-left: 8px; } h2 { margin: 0; }
  .note { font-size: 12px; }
  .cnt { display: flex; align-items: center; gap: 4px; flex: none; height: 28px; padding: 0 8px; border-radius: var(--radius-sm); font-size: 12px; font-variant-numeric: tabular-nums; }
  button.cnt:hover { background: var(--surface-2); color: var(--text); }
  .chev { display: grid; transition: transform var(--dur) var(--ease); } .chev.open { transform: rotate(180deg); }
  ul { padding: 4px; border-top: 1px solid var(--border); }
  li { display: flex; align-items: center; border-radius: var(--radius-sm); padding-right: 4px; } li:hover { background: var(--surface-2); }
  .go { display: flex; align-items: center; gap: 10px; flex: 1; min-width: 0; height: 34px; padding: 0 8px 0 14px; text-align: left; border-radius: var(--radius-sm); }
  .rest .go { color: var(--text-muted); } .rest .fv { opacity: 0.6; }
  .fv { display: grid; place-items: center; flex: none; width: 16px; height: 16px; color: var(--text-muted); } img { border-radius: 3px; }
  .host { flex: 0 0 auto; max-width: 40%; margin-left: auto; font-size: 12px; }
</style>
