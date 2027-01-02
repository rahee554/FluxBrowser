<script lang="ts" module>
  const seenTabs = new Set<string>(); // outlives the bar, which goes away in full screen
</script>

<script lang="ts">
  import { untrack } from "svelte";
  import { app, activeTab, agentMark, AGENT_NOTE, isChromePage, tabTitle, visibleTabs, hostOf, isolatedOf, isolatedSessions, lists, newTab, openSettings, pageIcon, sessionOf, siteUrl } from "./store.svelte";
  import { ui, dl, menuAt, toast, type MenuItem } from "./ui.svelte";
  import { copyText, cutout, send } from "./ipc.svelte";
  import type { PermissionKind } from "./types";
  import Icon from "./Icon.svelte";
  import { feat, shows } from "./edition";
  import { secretOf } from "./profiles.svelte";
  import { uaGroups } from "./uas";
  import ZoomButton from "./ZoomButton.svelte";
  import { progress } from "./downloads";
  import { urlDrag, safeDrop } from "./drop";
  import { withHint } from "./shortcuts";

  function star() {
    if (!tab) return;
    const s = sessionOf(app.s, tab.session_id);
    // Bookmarks are shared by all profiles, so nothing private goes there.
    if (s?.temporary || secretOf(s)) toast(`Pages of ${s?.temporary ? "private tabs" : s!.name} are not bookmarked: everyone who opens Flux sees the bookmarks.`);
    else send({ cmd: "toggle_bookmark", id: tab.id });
  }

  let focused = $state(false);
  let draft = $state("");
  let sel = $state(0);
  let input: HTMLInputElement | undefined = $state();
  let skipMouseUp = false;

  const tab = $derived(activeTab(app.s));
  // The start page has an empty address; Settings shows its own.
  const held = $derived(agentMark(tab?.id));
  const url = $derived(tab && tab.url !== "about:blank" ? tab.url : "");
  const web = $derived(!isChromePage(url));
  // Mirrors browser.rs stored_url: bookmarks keep no user:pass@, query or fragment.
  const storedUrl = (u: string) => u.replace(/^(https?:\/\/)[^/?#]*@/i, "$1").split(/[?#]/)[0];
  const bookmarked = $derived(web && lists.bookmarks.some((b) => b.url === storedUrl(url)));
  const source = $derived(url.startsWith("view-source:"));
  const secure = $derived(url.startsWith("https://"));
  // This computer: nothing crosses a network, so http is not a warning (Chrome does the same).
  const local = $derived(/^http:\/\/(localhost|127\.\d+\.\d+\.\d+|\[::1\])(?=[:/]|$)/i.test(url));
  const scheme = $derived(secure ? "https://" : url.startsWith("http://") ? "http://" : "");
  // A page of an extension in the Chrome Web Store: Flux's own install button. The store's button cannot work here.
  const storeId = $derived(/^https:\/\/chromewebstore\.google\.com\/detail\/(?:[^/?#]+\/)?([a-p]{32})(?:[/?#]|$)/.exec(url)?.[1]);
  const theme = $derived(!!storeId && ui.themeUrl === url); // Flux cannot use themes
  const added = $derived((app.s.extensions ?? []).some((e) => e.id === storeId));
  const fetching = $derived(dl.items.filter((d) => d.kind === "extension"));
  const fetched = $derived(progress(fetching));
  // Page zoom for this site (1 = 100%).
  const zoomPct = $derived(url.startsWith("http") ? Math.round((tab?.zoom ?? 1) * 100) : 100);

  // What this site may use. The saved answers arrive after the menu is open, so the rows read them live.
  const PERMS: [PermissionKind, string, string][] = [["camera", "Camera", "camera"], ["microphone", "Microphone", "mic"], ["location", "Location", "place"], ["notifications", "Notifications", "bell"]];
  const same = (a: string, b: string) => { try { return new URL(a).origin === new URL(b).origin; } catch { return false; } };
  function permItems(u: string): MenuItem[] {
    const origin = new URL(u).origin;
    const now = (k: PermissionKind) => ui.permissions?.find((p) => p.kind === k && same(p.origin, origin))?.state ?? "ask";
    return PERMS.map(([kind, label, icon]) => ({
      label, icon, get hint() { return { ask: "Ask", allow: "Allowed", block: "Blocked" }[now(kind)]; },
      sub: (["ask", "allow", "block"] as const).map((state) => ({ label: { ask: "Ask", allow: "Allow", block: "Block" }[state], get checked() { return now(kind) === state; }, run: () => send({ cmd: "permission_set", origin, kind, state }) })),
    }));
  }

  /** Always open this site with another user agent. The page loads again with it. */
  function uaItems(u: string, id: string): MenuItem[] {
    const { user_agents: own = [], site_user_agents: sites = [] } = app.s.settings, host = hostOf(u).replace(/^www\./, "");
    const now = sites.find((x) => x.site === host)?.ua;
    const row = (label: string, ua?: string): MenuItem => ({ label, checked: now === ua, run: () => {
      send({ cmd: "set_settings", settings: { site_user_agents: [...sites.filter((x) => x.site !== host), ...(ua ? [{ site: host, ua }] : [])] } });
      send({ cmd: "reload", id });
    } });
    return [row("Normal"), { sep: true }, ...(own.length ? [...own.map((x) => row(x.name, x.ua)), { sep: true }] : []),
      ...uaGroups().map((g): MenuItem => ({ label: g.name, sub: g.list.map((x) => row(x.label, x.ua)) })), { sep: true }, { label: "All sites…", icon: "gear", run: () => openSettings("Privacy and security") }];
  }
  const icon = $derived(!web ? (url ? pageIcon(url) : "search") : secure ? "lock" : local ? "info" : scheme ? "warn" : source ? "code" : url.startsWith("file:") ? "file" : "puzzle");
  function siteMenu(e: MouseEvent) {
    e.preventDefault();
    if (!web || !tab) { input?.focus(); return; }
    const u = url, asks = !!scheme && !sessionOf(app.s, tab.session_id)?.temporary;
    if (asks) send({ cmd: "permissions_list" });
    menuAt(e.currentTarget as HTMLElement, [
      { label: secure ? "Connection is secure" : local ? "This computer" : scheme ? "Connection is not secure" : source ? "Source of a page" : "Extension page", icon, disabled: true },
      { sep: true },
      { label: "Copy address", icon: "copy", run: () => { if (copyText(u)) toast("Address copied"); else toast("The address could not be copied", "error"); } },
      ...(asks ? [{ label: "Site permissions", icon: "sliders", sub: permItems(u) }] : []),
      ...(scheme ? [{ label: "User agent for this site", icon: "globe", sub: uaItems(u, tab.id) }] : []),
      { label: "Site protection…", icon: "shield", disabled: !scheme, run: () => (ui.shieldPop = true) },
      ...(scheme && !tab.locked ? [{ label: "Clear this site…", icon: "trash", run: () => (ui.clearSite = { tab: tab.id, host: hostOf(u).replace(/^www\./, ""), session: isolatedOf(tab)?.name ?? (feat("isolated_accounts") ? "your normal tabs" : undefined) }) }] : []),
    ]);
  }

  type Sug = { kind: "go" } | { kind: "tab"; id: string; title: string; url: string; from?: string } | { kind: "session"; id: string; title: string; url: string; open: number } | { kind: "closed"; title: string; url: string; session_id: string }
    | { kind: "bookmark" | "history"; title: string; url: string };
  // Suggestions while typing: open tabs, bookmarks, history, recently closed. One entry per URL, few per group.
  const sugs = $derived.by((): Sug[] => {
    const q = draft.trim().toLowerCase();
    if (!focused || !q || draft === url) return [];
    const hit = (a: string, b: string) => a.toLowerCase().includes(q) || b.toLowerCase().includes(q);
    const used = new Set<string>();
    const fresh = <T extends { url: string }>(xs: T[], n: number) => xs.filter((x) => !used.has(x.url) && used.add(x.url)).slice(0, n);
    const tabs = fresh(visibleTabs(app.s).filter((t) => hit(tabTitle(t), t.url)).map((t) => ({ id: t.id, title: tabTitle(t), url: t.url, from: isolatedOf(t)?.name })), 3);
    // Isolated sessions of a matching website, open or not: each is an account of its own. Those of an agent are not the user's.
    const mine = new Set(visibleTabs(app.s).map((t) => t.id)), theirs = new Set(app.s.tabs.filter((t) => !mine.has(t.id)).map((t) => t.session_id));
    const accounts = !feat("isolated_accounts") ? [] : isolatedSessions().filter((s) => s.site && !theirs.has(s.id) && hit(s.name, s.site))
      .sort((a, b) => b.last_used_at - a.last_used_at).slice(0, 5)
      .map((s) => ({ id: s.id, title: s.name, url: siteUrl(s.site!), open: app.s.tabs.filter((t) => t.session_id === s.id).length }));
    const marks = fresh(lists.bookmarks.filter((b) => hit(b.title, b.url)), 3);
    const past = fresh(lists.history.filter((h) => hit(h.title, h.url)), 4);
    const closed = fresh(app.s.recently_closed.filter((c) => hit(c.title, c.url)), 2);
    return [
      { kind: "go" },
      ...tabs.map((t) => ({ kind: "tab" as const, ...t })),
      ...accounts.map((s) => ({ kind: "session" as const, ...s })),
      ...marks.map((b) => ({ kind: "bookmark" as const, title: b.title || b.url, url: b.url })),
      ...past.map((h) => ({ kind: "history" as const, title: h.title || h.url, url: h.url })),
      ...closed.map((c) => ({ kind: "closed" as const, ...c })),
    ];
  });
  $effect(() => { void draft; sel = 0; });
  $effect(() => { if (ui.focusAddress) { ui.focusAddress = 0; input?.focus(); if (ui.addressClear) { draft = ""; ui.addressClear = false; } } });
  // A new blank tab takes the address bar at once, so typing goes straight into it. Each tab is handled once.
  $effect(() => {
    const t = tab;
    if (!t || seenTabs.has(t.id)) return;
    seenTabs.add(t.id);
    if (t.url === "about:blank" && document.activeElement?.tagName !== "INPUT") { ui.addressClear = true; ui.focusAddress++; }
  });

  // Another tab: the bar shows its address and lets go of the keyboard. Another page in the same tab: half-typed text stays.
  let of: string | undefined, was = "";
  $effect(() => {
    const id = tab?.id, u = url;
    untrack(() => {
      if (focused && id !== of) { draft = u; if (u) input?.blur(); }
      else if (focused && draft === was) draft = u;
      of = id; was = u;
    });
  });

  function go(s?: Sug) {
    const x = s ?? sugs[sel] ?? { kind: "go" as const };
    if (x.kind === "tab") send({ cmd: "activate_tab", id: x.id });
    else if (x.kind === "session") {
      send({ cmd: "new_tab", url: x.url, mode: "existing", session_id: x.id });
      if (tab?.url === "about:blank" && !tab.pinned) send({ cmd: "close_tabs", ids: [tab.id] }); // the empty tab it was chosen in
    }
    else if (x.kind === "closed") send({ cmd: "new_tab", url: x.url, mode: "existing", session_id: x.session_id });
    else if (x.kind === "bookmark" || x.kind === "history") { if (tab && !tab.locked) send({ cmd: "navigate", id: tab.id, url: x.url }); else newTab(x.url); }
    else if (!draft.trim()) return;
    else if (tab && !tab.locked) send({ cmd: "navigate", id: tab.id, url: draft.trim() }); // a locked tab stays as it is
    else newTab(draft.trim());
    input?.blur();
  }
  function key(e: KeyboardEvent) {
    if (e.key === "Enter") {
      // Ctrl+Enter: "google" → www.google.com (bare words only)
      const t = draft.trim();
      if (e.ctrlKey && /^[a-z0-9-]+$/i.test(t)) draft = `www.${t}.com`;
      if (e.altKey && draft.trim()) { newTab(draft.trim()); input?.blur(); e.preventDefault(); } // Alt+Enter: in a new tab
      else go();
    }
    else if (e.key === "Escape") { draft = url; input?.blur(); }
    else if (e.key === "ArrowDown" && sugs.length) { sel = (sel + 1) % sugs.length; e.preventDefault(); }
    else if (e.key === "ArrowUp" && sugs.length) { sel = (sel - 1 + sugs.length) % sugs.length; e.preventDefault(); }
  }
</script>

<div class="wrap">
  <div class="addr" class:focused>
    <button class="lock" class:bad={scheme === "http://" && !local} draggable={web} aria-haspopup={web ? "menu" : undefined} tabindex={web ? 0 : -1}
      aria-label={!web ? "Address" : secure ? "Site information: secure connection" : local ? "Site information: this computer" : scheme ? "Site information: connection is not secure" : "Page information"} title={web ? "Site information. Drag to open the address elsewhere" : undefined}
      onclick={siteMenu} ondragstart={(e) => urlDrag(e, url)}><Icon name={icon} size={14} /></button>
    <span class="fld">
    {#if !focused && scheme}<span class="disp" aria-hidden="true">{#if !secure && !local}<span class="sch">{scheme}</span>{/if}<b>{hostOf(url)}</b><span class="rest">{url.slice(scheme.length + hostOf(url).length).replace(/^\/$/, "")}</span></span>{/if}
    <input
      class:masked={!focused && !!scheme}
      bind:this={input}
      value={focused ? draft : url}
      placeholder="Search or enter address"
      aria-label="Address bar" role="combobox" aria-autocomplete="list" aria-expanded={sugs.length > 0} aria-controls="addr-list"
      aria-activedescendant={sugs.length ? `sug-${sel}` : undefined}
      spellcheck="false"
      autocomplete="off"
      onfocus={() => { focused = true; draft = url; skipMouseUp = true; input?.select(); }}
      onmouseup={(e) => { if (skipMouseUp) e.preventDefault(); skipMouseUp = false; }}
      onblur={() => (focused = false)}
      oninput={(e) => (draft = e.currentTarget.value)}
      onkeydown={key}
      ondragstart={(e) => { const t = input?.value.slice(input.selectionStart ?? 0, input.selectionEnd ?? 0) ?? ""; const u = t && safeDrop(t); if (u) urlDrag(e, u); }}
    />
    </span>
    {#if held && tab}<button class="add" class:quiet={held === "paused"} title={held === "working" ? AGENT_NOTE.working + ". The page takes no clicks or keys from you until you take over" : AGENT_NOTE.paused} onclick={() => send({ cmd: "agent_pause", id: tab.id, paused: held === "working" })}><Icon name={held === "working" ? "lock" : "agent"} size={14} />{held === "working" ? "Agent in control. Take over" : "Give back to agent"}</button>{/if}
    {#if theme}<span class="note" title="Themes for Chrome cannot be used in Flux. Extensions can.">Themes are not supported</span>
    {:else if storeId}<button class="add" disabled={added || !!fetching.length} onclick={() => send({ cmd: "ext_install_store", input: url })}><Icon name={added ? "check" : "puzzle"} size={14} />{added ? "Added" : fetching.length ? `Downloading${fetched === null ? "…" : ` ${Math.round(fetched * 100)}%`}` : "Add to Flux"}</button>{/if}
    {#if web && scheme && tab}<ZoomButton id={tab.id} pct={zoomPct} />{/if}
    {#if web && scheme}
      {#if shows("star")}<button class="act star" class:set={bookmarked} aria-pressed={bookmarked} aria-label="Bookmark this page" title={withHint(bookmarked ? "Remove bookmark" : "Bookmark this page", "bookmark")}
        onclick={star}><Icon name="star" /></button>{/if}
    {/if}
  </div>
  {#if sugs.length}
    <ul class="drop popup" id="addr-list" role="listbox" aria-label="Suggestions" use:cutout={sugs.length}>
      {#each sugs as s, i}
        <li id="sug-{i}" role="option" aria-selected={i === sel} class:sel={i === sel} onpointerdown={(e) => { e.preventDefault(); go(s); }} onmouseenter={() => (sel = i)}>
          <span class="k"><Icon name={s.kind === "go" ? "search" : s.kind === "tab" ? "layout" : s.kind === "session" ? "isolated" : s.kind === "bookmark" ? "star" : s.kind === "history" ? "history" : "undo"} /></span>
          {#if s.kind === "go"}
            <span class="truncate">{draft.trim()}</span><span class="tag">Search or open</span>
          {:else}
            <span class="truncate">{s.title}</span><span class="truncate muted u">{hostOf(s.url)}</span>
            {#if s.kind === "tab"}<span class="tag">{s.from ? `${s.from} · ` : ""}Switch to tab</span>{:else if s.kind === "session"}<span class="tag">{s.open ? "New tab in this isolated session" : "Open isolated session"}</span>{:else if s.kind === "closed"}<span class="tag">Reopen</span>{/if}
          {/if}
        </li>
      {/each}
    </ul>
  {/if}
</div>

<style>
  .wrap { position: relative; flex: 1 1 auto; min-width: 120px; margin: 0 6px; }
  .addr { display: flex; align-items: center; gap: 2px; height: 30px; padding: 0 3px; border-radius: var(--r-full); background: var(--surface-2); border: 1px solid transparent; transition: background var(--dur); }
  .addr:hover { background: var(--surface-3); }
  :global(:root[data-glass]) .addr:not(.focused) { box-shadow: inset 0 0 0 1px light-dark(#0f101a0d, #ffffff0d); }
  .addr.focused { background: var(--raised); border-color: var(--accent); box-shadow: inset 0 0 0 1px var(--accent); }
  .fld { position: relative; flex: 1; min-width: 0; height: 100%; display: flex; }
  .disp { position: absolute; inset: 0; padding: 1px 2px; display: flex; align-items: center; white-space: pre; overflow: hidden; pointer-events: none; }
  .disp b { font-weight: 400; }
  .rest { color: var(--text-muted); overflow: hidden; text-overflow: ellipsis; }
  .sch { color: var(--danger); }
  input.masked { color: transparent; }
  .lock, .act { display: grid; place-items: center; height: 24px; min-width: 24px; border-radius: var(--r-full); color: var(--text-muted); flex: none; }
  .lock { width: 26px; }
  .lock.bad { color: var(--danger); }
  .act { padding: 0 6px; font-size: 12px; font-variant-numeric: tabular-nums; }
  .act:hover, .lock:not([tabindex="-1"]):hover { background: var(--border-strong); color: var(--text); }
  .add { display: flex; align-items: center; gap: 6px; height: 24px; padding: 0 11px 0 8px; margin-right: 2px; border-radius: var(--r-full); font-size: 12px; font-weight: 600; white-space: nowrap; font-variant-numeric: tabular-nums; background: var(--accent); color: var(--on-accent); }
  .add:hover:not(:disabled) { background: color-mix(in srgb, var(--accent) 88%, var(--text)); }
  .add:disabled { background: var(--accent-soft); color: var(--accent); }
  .add.quiet { background: var(--accent-soft); color: var(--accent); }
  .add.quiet:hover { background: var(--border-strong); }
  .star.set { color: var(--accent); }
  .star.set :global(svg) { fill: currentColor; animation: star 380ms cubic-bezier(0.34, 1.8, 0.5, 1); }
  @keyframes star { from { transform: scale(0.4) rotate(-50deg); } }
  .note { flex: none; padding: 0 8px; font-size: 12px; color: var(--text-muted); white-space: nowrap; }
  input { flex: 1; min-width: 0; height: 100%; border: 0; background: transparent; box-shadow: none; }
  input:focus-visible { box-shadow: none; outline: 0; }
  input::placeholder { color: var(--text-faint); opacity: 1; }
  .drop { position: absolute; left: 0; right: 0; top: calc(100% + 6px); z-index: 70; list-style: none; margin: 0; padding: 4px; max-height: min(420px, 60vh); overflow-y: auto; }
  li { display: flex; align-items: center; gap: 10px; height: 32px; padding: 0 10px; border-radius: var(--radius-sm); }
  li.sel { background: var(--accent-soft); }
  .k { color: var(--text-muted); display: grid; }
  .u { font-size: 12px; flex: 1; }
  .tag { margin-left: auto; font-size: 11.5px; color: var(--text-muted); white-space: nowrap; }
  li > .truncate:first-of-type { flex: 0 1 auto; }
</style>
