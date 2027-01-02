<script lang="ts">
  import { cubicInOut, quintOut } from "svelte/easing";
  import { dev, feat, look, pinned, shows, acct, calm } from "./edition";
  import { uaName } from "./uas";
  import { dnsName } from "./dns";
  import { app, newTab, visibleTabs, sessionOf, groupOf, tabTitle, isBusy, agentMark, agentSays, isChromePage, hostOf, iconFails, iconPlate, isolatedOf, ownPage, pageIcon, siteIcon } from "./store.svelte";
  import { ui, toggleSidebar, openMenu, menuAt, type MenuItem } from "./ui.svelte";
  import { cutout, send } from "./ipc.svelte";
  import { uaItems, dnsItems, barMenu, groupMenu, pickTab, tabMenu, targetIds, closeWithUndo, newIsolated, newTabModeItems } from "./actions";
  import type { Group, Tab } from "./types";
  import DevButton from "./DevButton.svelte";
  import Icon from "./Icon.svelte";
  import Logo from "./Logo.svelte";
  import { isUrlDrag, dropUrl } from "./drop";
  import { askShot, mem, pictureOf, shotOf } from "./shots.svelte";
  import { withHint } from "./shortcuts";
  import { onColour } from "./theme";
  import { carry, faces, giveTabs, takesTabs, visitor } from "./profiles.svelte";
  import { drag, put, splitOf, tabsOf } from "./split.svelte";

  type Item = { kind: "label"; g: Group; key: string; count: number } | { kind: "tab"; t: Tab; g?: Group; last?: boolean; /** Its place in the joined tabs of a split. */ join?: "first" | "mid" | "end"; front?: boolean };

  const mode = $derived(app.s.settings.tab_mode);
  // Tabs of the main account (the first one) carry no mark; the others show their colour on the icon.
  const ASLEEP = ["idle", "suspended", "unloaded", "frozen"];
  /** Slow, offline or no cache. Another user agent has a mark of its own. */
  const slowed = (t: Tab) => { const c = t.net_conditions; return !!t.net_conditions_active && (!c || c.preset !== "none" || c.disable_cache); };
  const dnsOf = (t: Tab) => sessionOf(app.s, t.session_id)?.dns_server ?? null;
  /** A tab of a profile that was brought to the main ones carries the colour of its profile. */
  const guest = (t: Tab) => visitor(t);
  const isPrivate = (t: Tab) => !!sessionOf(app.s, t.session_id)?.temporary;
  const tabs = $derived(visibleTabs(app.s));
  const items = $derived.by(() => {
    const out: Item[] = [];
    let prev: string | null = null;
    for (const t of tabs) {
      const g = groupOf(app.s, t.group_id);
      if (g && g.id !== prev) out.push({ kind: "label", g, key: `g${g.id}${out.some((x) => x.kind === "label" && x.g.id === g.id) ? t.id : ""}`, count: tabs.filter((x) => x.group_id === g.id).length });
      prev = g?.id ?? null;
      if (g?.collapsed && t.id !== app.s.active_tab_id) continue;
      out.push({ kind: "tab", t, g });
    }
    // Where the line under a group ends.
    out.forEach((x, i) => { if (x.kind === "tab" && x.g) { const n = out[i + 1]; x.last = !(n?.kind === "tab" && n.g?.id === x.g.id); } });
    for (let i = 0; i < out.length; ) {
      const x = out[i], ids = x.kind === "tab" ? tabsOf(splitOf(app.s, x.t.id)?.root ?? { tile: { tab: "" } }) : [];
      let n = i;
      for (let y = out[n]; y?.kind === "tab" && ids.includes(y.t.id); y = out[n]) n++;
      for (let k = i; n - i > 1 && k < n; k++) { const y = out[k]; if (y.kind === "tab") { y.join = k === i ? "first" : k === n - 1 ? "end" : "mid"; y.front = ids.includes(app.s.active_tab_id ?? ""); } }
      i = Math.max(n, i + 1);
    }
    return out;
  });

  let scroller: HTMLElement | undefined = $state();
  let fadeL = $state(false), fadeR = $state(false);
  function fades() {
    if (!scroller) return;
    fadeL = scroller.scrollLeft > 1;
    fadeR = scroller.scrollLeft + scroller.clientWidth < scroller.scrollWidth - 1;
  }
  $effect(() => {
    if (!scroller) return;
    const ro = new ResizeObserver(fades);
    ro.observe(scroller);
    return () => ro.disconnect();
  });
  $effect(() => { void items.length; queueMicrotask(fades); });
  const reveal = (e: FocusEvent) => (e.currentTarget as HTMLElement).scrollIntoView({ inline: "nearest", block: "nearest" });

  // While Ctrl+Tab is held: the tab it will go to (flip.ts). One in a closed group is marked on the group.
  const chosen = $derived(ui.flip ? app.s.tabs.find((t) => t.id === ui.flip!.ids[ui.flip!.at]) : undefined);
  const inShut = (g: Group) => g.collapsed && chosen?.group_id === g.id && chosen.id !== app.s.active_tab_id;
  $effect(() => {
    void app.s.active_tab_id; void chosen?.id;
    queueMicrotask(() => { (scroller?.querySelector(".flip") ?? scroller?.querySelector('[aria-selected="true"]'))?.scrollIntoView({ inline: "nearest", block: "nearest" }); fades(); });
  });

  // ---- selection / activation
  function click(e: MouseEvent, t: Tab) {
    tip = null;
    if (moved) return; // the end of a drag
    pickTab(e, t, tabs);
  }
  function aux(e: MouseEvent, t: Tab) {
    if (e.button === 1) { e.preventDefault(); shut(t, targetIds(t)); }
  }
  // Closing with the mouse: the tabs keep their width, so the next one slides under the pointer and can be closed too.
  // They take the free room a second after the last click, or when the pointer leaves the strip.
  let hold = $state(0), room = $state(0), holdTimer: ReturnType<typeof setTimeout> | undefined;
  function shut(t: Tab, ids: string[]) {
    leave();
    const all = [...(scroller?.querySelectorAll<HTMLElement>(".tab:not(.thin)") ?? [])].filter((x) => !x.inert);
    const w = all[0]?.getBoundingClientRect().width ?? 0, rest = all.filter((x) => !ids.includes(x.dataset.id ?? "")).length;
    if (scroller && w && rest) {
      const { scrollWidth: full, clientWidth: seen, scrollLeft: at } = scroller, gone = (all.length - rest) * w;
      // The last tab has no right neighbour: the others grow just enough to bring their last close button to the same place.
      if (all.at(-1)?.dataset.id === t.id) hold = Math.min(Math.max(w, w + (gone - full + seen) / rest), Math.max(w, mode === "compact" ? 160 : look().tab_width));
      else { hold = w; if (at > 0) room += Math.max(0, at + seen + gone - full); } // a scrolled strip stays where it is
      clearTimeout(holdTimer);
      holdTimer = setTimeout(release, 1000);
    }
    closeWithUndo(ids);
  }
  function release() { clearTimeout(holdTimer); hold = room = 0; }
  function ctx(e: MouseEvent, t: Tab) {
    e.preventDefault(); tip = null;
    openMenu(tabMenu(t), e.clientX, e.clientY);
  }
  function key(e: KeyboardEvent, t: Tab) {
    const els = [...(scroller?.querySelectorAll<HTMLElement>('[role="tab"]') ?? [])];
    const i = els.indexOf(e.currentTarget as HTMLElement);
    const to = (n: number) => { els[Math.max(0, Math.min(els.length - 1, n))]?.focus(); e.preventDefault(); };
    if (e.key === "ArrowRight") to(i + 1);
    else if (e.key === "ArrowLeft") to(i - 1);
    else if (e.key === "Home") to(0);
    else if (e.key === "End") to(els.length - 1);
    else if (e.key === "Enter" || e.key === " ") { send({ cmd: "activate_tab", id: t.id }); e.preventDefault(); }
    else if (e.key === "ContextMenu" || (e.key === "F10" && e.shiftKey)) { const r = (e.currentTarget as HTMLElement).getBoundingClientRect(); openMenu(tabMenu(t), r.left, r.bottom); e.preventDefault(); }
    else if (e.key === "Delete") {
      // The keyboard moves to the nearest tab that stays open.
      const gone = targetIds(t);
      [...els.slice(i + 1), ...els.slice(0, i).reverse()].find((x) => !gone.includes(x.dataset.id ?? ""))?.focus();
      closeWithUndo(gone);
    }
  }
  function wheel(e: WheelEvent) {
    if (scroller && Math.abs(e.deltaY) > Math.abs(e.deltaX)) { scroller.scrollLeft += e.deltaY; e.preventDefault(); }
  }
  function dbl(e: MouseEvent) {
    if (!hold && empty(e)) send({ cmd: "window", action: "toggle_maximize" });
  }
  const empty = (e: MouseEvent) => { const c = (e.target as HTMLElement).classList; return c.contains("row") || c.contains("fill") || c.contains("scroller"); };
  const winAct = (action: "minimize" | "toggle_maximize" | "close") => send({ cmd: "window", action });
  const stripMenu = (e: MouseEvent) => { if (empty(e)) { e.preventDefault(); openMenu(barMenu(), e.clientX, e.clientY); } };
  const addMenu = (e: MouseEvent) => { e.preventDefault(); menuAt(e.currentTarget as HTMLElement, newTabModeItems()); };
  let held = false, wait: ReturnType<typeof setTimeout>;
  const press = (e: PointerEvent) => { const el = e.currentTarget as HTMLElement; held = false; clearTimeout(wait); if (e.button === 0) wait = setTimeout(() => { held = true; menuAt(el, newTabModeItems()); }, 450); };
  const letGo = () => clearTimeout(wait);
  const maxed = $derived(!!app.s.window?.maximized);

  // ---- group label
  const labelMenu = (e: MouseEvent, g: Group) => { e.preventDefault(); openMenu(groupMenu(g), e.clientX, e.clientY); };

  // ---- moving a tab: it follows the pointer, and the others slide aside to make room
  interface Move { id: string; key: string; from: number; w: number; x: number; scroll: number; slots: { l: number; w: number }[]; lo: number; hi: number; min: number; max: number }
  let mv = $state.raw<Move | null>(null);
  let dx = $state(0), to = $state(0), into = $state<string | null>(null), landing = $state(false); // landing = back to where it was
  let dropped = $state<string | null>(null);
  let moved = false; // a click follows the release of a dragged tab
  const order = $derived(items.map((x) => (x.kind === "label" ? "g" + x.g.id : x.t.id + (x.g?.id ?? ""))).join());
  // With the new order from Rust the offsets end, and the tabs glide on from where they were drawn (above).
  const on = $derived(mv && mv.key === order ? mv : null);
  function offset(i: number): string | undefined {
    if (!on) return undefined;
    const by = i === on.from ? dx : i > on.from && i <= to ? -on.w : i < on.from && i >= to ? on.w : 0;
    return by ? `translateX(${by}px)` : undefined;
  }
  /** The group a tab joins at this place. At the end of a group it is in or out by how far it is pulled. */
  function groupAt(m: Move, at: number, slot: number): string | null {
    const rest = items.filter((_, i) => i !== m.from), prev = rest[at - 1], next = rest[at], me = items[m.from];
    const g = prev?.kind === "label" ? prev.g : prev?.g;
    if (!g || g.collapsed) return null;
    if (next?.kind === "tab" && next.g?.id === g.id) return g.id;
    return m.slots[m.from].l + dx - slot < (me.kind === "tab" && me.g?.id === g.id ? 14 : -14) ? g.id : null;
  }
  const slotOf = (m: Move, at: number) => (at > m.from ? m.slots[at].l + m.slots[at].w - m.w : m.slots[at].l);
  function grab(e: PointerEvent, t: Tab, i: number) {
    moved = false;
    if (e.button !== 0 || mv || e.ctrlKey || e.shiftKey || (e.target as Element).closest("button") || !scroller) return;
    const el = e.currentTarget as HTMLElement, box = scroller, x0 = e.clientX, y0 = e.clientY;
    let x = x0, raf = 0, m: Move | null = null;
    // Held over the page for a moment, the tab goes side by side with what is there (SplitDrop.svelte).
    let hover: ReturnType<typeof setTimeout> | undefined;
    const over = (ev: PointerEvent) => {
      // On the picture of a profile in the toolbar: it goes there, with the others that are selected.
      const face = m && carry.ids.length ? document.elementsFromPoint(ev.clientX, ev.clientY).map((x) => x.closest<HTMLElement>("[data-face]")).find(Boolean)?.dataset.face : undefined;
      carry.over = face && takesTabs(face === "main" ? undefined : app.s.sessions.find((s) => s.id === face), carry.ids) ? face : null;
      const top = document.querySelector("main.page")?.getBoundingClientRect().top ?? Infinity;
      if (!m || t.locked || ev.clientY < top + 10) { clearTimeout(hover); hover = undefined; drag.id = ""; drag.to = null; return; }
      drag.x = ev.clientX; drag.y = ev.clientY;
      hover ??= setTimeout(() => { drag.id = t.id; }, 220);
    };
    const follow = () => {
      if (!m) return;
      if (mv !== m || m.key !== order) return stop(); // a tab opened or closed meanwhile
      // Held at an edge of a long strip: it scrolls.
      const b = box.getBoundingClientRect();
      if (box.scrollWidth > box.clientWidth) box.scrollLeft += x < b.left + 28 ? -9 : x > b.right - 28 ? 9 : 0;
      const l = m.slots[m.from].l;
      dx = Math.max(m.min, Math.min(m.max, l + x - m.x + box.scrollLeft - m.scroll)) - l;
      // A neighbour makes room as soon as the tab covers half of it, and a hand that shakes there does not send it to and fro.
      const mid = (k: number) => m!.slots[k].l + m!.slots[k].w / 2, was = to;
      let n = m.from;
      while (n < m.hi && l + dx + m.w > mid(n + 1) + (n + 1 <= was ? -6 : 6)) n++;
      while (n > m.lo && l + dx < mid(n - 1) + (n - 1 >= was ? 6 : -6)) n--;
      to = n;
      into = t.pinned ? t.group_id : groupAt(m, n, slotOf(m, n));
      raf = requestAnimationFrame(follow);
    };
    const move = (ev: PointerEvent) => {
      if (!(ev.buttons & 1)) return stop(); // let go outside the tab
      x = ev.clientX;
      over(ev);
      if (m || (Math.abs(x - x0) < 5 && ev.clientY - y0 < 14)) return;
      leave();
      const base = box.getBoundingClientRect().left - box.scrollLeft;
      const slots = [...box.children].map((c) => { const r = c.getBoundingClientRect(); return { l: r.left - base, w: r.width }; });
      if (slots.length !== items.length || !el.isConnected) return stop();
      // Pinned tabs stay among the pinned ones.
      const pins = items.filter((it) => it.kind === "tab" && it.t.pinned).length ? items.findLastIndex((it) => it.kind === "tab" && it.t.pinned) + 1 : 0;
      const lo = t.pinned ? 0 : pins, hi = t.pinned ? pins - 1 : items.length - 1;
      m = { id: t.id, key: order, from: i, w: slots[i].w, x: x0, scroll: box.scrollLeft, slots, lo, hi, min: slots[lo].l, max: slots[hi].l + slots[hi].w - slots[i].w };
      el.setPointerCapture(ev.pointerId);
      moved = true; landing = false; dx = 0; to = i; into = t.group_id;
      mv = m;
      const ids = targetIds(t);
      if (faces().some((f) => takesTabs(f.p, ids))) carry.ids = ids;
      raf = requestAnimationFrame(follow);
    };
    const quiet = () => {
      carry.ids = []; carry.over = null;
      cancelAnimationFrame(raf); clearTimeout(hover); drag.id = "";
      for (const [k, f] of heard) window.removeEventListener(k, f as EventListener);
      window.removeEventListener("keydown", esc, true);
    };
    const stop = () => { quiet(); if (m && mv === m) { landing = true; dx = 0; to = m.from; setTimeout(() => { if (mv === m) mv = null; }, 230); } };
    const esc = (ev: KeyboardEvent) => { if (ev.key === "Escape" && m) { ev.preventDefault(); ev.stopPropagation(); stop(); } };
    const up = () => {
      const beside = drag.id === t.id ? drag.to : null, away = !!drag.id, face = carry.over, ids = carry.ids;
      quiet();
      if (!m) return;
      if (face) { stop(); giveTabs(face, ids); return; }
      if (away) { stop(); if (beside) put(t.id, beside); drag.to = null; return; }
      if (mv !== m || m.key !== order) { if (mv === m) mv = null; return; }
      const done = m, at = to, g = into;
      if (at === done.from && g === t.group_id) return stop();
      const next = items.filter((_, k) => k !== done.from)[at], rest = app.s.tabs.filter((y) => y.id !== done.id);
      const before = !next ? -1 : rest.findIndex((y) => (next.kind === "tab" ? y.id === next.t.id : y.group_id === next.g.id));
      dropped = done.id;
      send({ cmd: "move_tab", id: done.id, index: before < 0 ? rest.length : before, group_id: g });
      setTimeout(() => { if (dropped === done.id) dropped = null; }, 340);
      setTimeout(() => { if (mv === done) mv = null; }, 400);
    };
    // On the window: a quick hand is off the tab before the pointer is captured.
    const heard: [string, unknown][] = [["pointermove", move], ["pointerup", up], ["pointercancel", stop]];
    for (const [k, f] of heard) window.addEventListener(k, f as EventListener);
    window.addEventListener("keydown", esc, true);
  }

  // ---- addresses dropped from a page or another program
  let drop: { id: string; after: boolean } | null = $state(null);
  // urlTab = highlighted tab, urlEnd = strip/plus target.
  let urlTab: string | null = $state(null), urlEnd = $state<string | null>(null);
  const clearUrl = () => { urlTab = urlEnd = drop = null; };
  // URL dropped between tabs: open a new tab, then move it once its id shows up in state.
  let gapOpen = $state<{ before: Set<string>; target: string; after: boolean; group: string | null } | null>(null);
  $effect(() => {
    if (!gapOpen) return;
    const nt = app.s.tabs.find((t) => !gapOpen!.before.has(t.id));
    if (!nt) return;
    const { target, after, group } = gapOpen;
    gapOpen = null;
    const rest = app.s.tabs.filter((t) => t.id !== nt.id);
    send({ cmd: "move_tab", id: nt.id, index: rest.findIndex((t) => t.id === target) + (after ? 1 : 0), group_id: group });
  });
  function urlOverTab(e: DragEvent, t: Tab) {
    e.preventDefault(); e.stopPropagation();
    if (e.dataTransfer) e.dataTransfer.dropEffect = "copy";
    // Outer edge of a tab = insertion point between tabs; the middle navigates this tab.
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect(), edge = Math.min(22, r.width * 0.25);
    const x = e.clientX - r.left;
    if (x < edge || x > r.width - edge) { drop = { id: t.id, after: x > r.width / 2 }; urlTab = null; }
    else { drop = null; urlTab = t.id; }
    urlEnd = null;
  }
  function urlDropTab(e: DragEvent, t: Tab) {
    e.preventDefault(); e.stopPropagation();
    const url = dropUrl(e), gap = drop?.id === t.id ? drop : null;
    clearUrl();
    if (!url) return;
    if (gap) {
      gapOpen = { before: new Set(app.s.tabs.map((x) => x.id)), target: t.id, after: gap.after, group: t.group_id };
      setTimeout(() => (gapOpen = null), 4000);
      newTab(url);
    } else { send({ cmd: "navigate", id: t.id, url }); send({ cmd: "activate_tab", id: t.id }); }
  }
  function urlOverEnd(e: DragEvent, k: string) {
    if (!isUrlDrag(e)) return;
    e.preventDefault(); e.stopPropagation();
    if (e.dataTransfer) e.dataTransfer.dropEffect = "copy";
    urlEnd = k; urlTab = null; drop = null;
  }
  function urlDropEnd(e: DragEvent, k: "end" | "plus" | "ring") {
    if (!isUrlDrag(e)) return;
    e.preventDefault(); e.stopPropagation();
    const url = dropUrl(e); clearUrl();
    if (!url) return;
    const a = app.s.tabs.find((x) => x.id === app.s.active_tab_id);
    if (k === "plus" && a && dev.on) send({ cmd: "new_tab", url, mode: "shared", session_id: a.session_id });
    else if (k === "ring") newIsolated(url);
    else newTab(url);
  }
  // ---- hover card: a picture of the page, what it is, and the memory it takes
  let tip = $state<{ id: string; x: number; y: number } | null>(null);
  const tipTab = $derived(tip && app.s.tabs.find((t) => t.id === tip!.id));
  let tipTimer: ReturnType<typeof setTimeout> | undefined;
  let tipSeen = 0;
  function enter(e: MouseEvent, t: Tab) {
    if (!look().tab_preview || hold) return;
    const el = e.currentTarget as HTMLElement;
    clearTimeout(tipTimer);
    const warm = tip !== null || Date.now() - tipSeen < 600; // from tab to tab without waiting again
    tipTimer = setTimeout(() => {
      if (mv || ui.menu || ui.dialog || !el.isConnected) return;
      const r = el.getBoundingClientRect();
      tip = { id: t.id, x: Math.max(8, Math.min(r.left, window.innerWidth - 296)), y: r.bottom + 2 };
      if (!isChromePage(t.url) && !ASLEEP.includes(t.state)) send({ cmd: "tab_mem", id: t.id });
    }, warm ? 40 : 450);
  }
  const leave = () => { clearTimeout(tipTimer); if (tip) tipSeen = Date.now(); tip = null; };
  $effect(() => { if (ui.menu || ui.dialog) leave(); });
  // A tab grows in and shrinks out, and its neighbours slide with it. Tabs restored at start do not animate.
  let live = false;
  // The logo greets every new tab.
  let hello = $state(0), known = new Set<string>();
  $effect(() => {
    const ids = tabs.map((t) => t.id);
    if (live && ids.some((i) => !known.has(i))) hello++;
    known = new Set(ids);
  });
  $effect(() => { if (tabs.length) setTimeout(() => (live = true), 400); });
  let swapped = 0;
  $effect.pre(() => { void app.s.active_workspace_id; swapped = performance.now(); });
  function grow(node: HTMLElement, _?: unknown, { direction }: { direction?: "in" | "out" | "both" } = {}) {
    // `|global`, because each tab stands in an {#if} of its own, where Svelte plays no others. That also covers what
    // should not move: the strip itself coming and going, and the tabs of another profile taking its place.
    if (!live || calm() || performance.now() - swapped < 150 || (direction === "out" && tabs.some((t) => t.id === node.dataset.id))) return { duration: 0 };
    const w = node.getBoundingClientRect().width;
    return {
      duration: direction === "out" ? 140 : 200,
      easing: direction === "out" ? cubicInOut : quintOut,
      css: (t: number) => `flex:0 0 ${w * t}px;min-width:0;width:${w * t}px;overflow:hidden;opacity:${Math.min(1, t * 1.6)};transform:translateY(${(1 - t) * 6}px)`,
    };
  }
  // ---- a new order
  // A dropped tab is already on its way; one that is moved by a command starts from rest.
  const GLIDE = "cubic-bezier(0.25, 0.8, 0.25, 1)", START = "cubic-bezier(0.4, 0.05, 0.15, 1)";
  // However the order changes (dropped, by key, from a menu, pinned), every tab glides from where it is drawn to its place.
  const slides = new WeakMap<Element, Animation>();
  let shownIds = "";
  let was: { ids: string; at: Map<Element, number> } | null = null;
  const idSet = () => tabs.map((t) => t.id).sort().join();
  $effect.pre(() => {
    void order;
    was = scroller && live && !calm() ? { ids: shownIds, at: new Map([...scroller.children].map((c) => [c, c.getBoundingClientRect().left])) } : null;
  });
  $effect(() => {
    void order;
    const old = was, ids = idSet();
    was = null; shownIds = ids;
    if (!old || !scroller || old.ids !== ids) return; // opened and closed tabs have their own animation (`grow`)
    const all = [...scroller.children].filter((c) => old.at.has(c));
    for (const c of all) slides.get(c)?.cancel();
    const by = all.map((c) => old.at.get(c)! - c.getBoundingClientRect().left);
    all.forEach((c, i) => {
      if (Math.abs(by[i]) > 0.5) slides.set(c, c.animate([{ transform: `translateX(${by[i]}px)` }, { transform: "none" }], { duration: 300, easing: dropped ? GLIDE : START }));
    });
  });
  const stateLabel = (s: string) => ({ loading: "Loading", suspended: "Asleep", frozen: "Paused", idle: "Asleep", unloaded: "Not loaded yet", crashed: "Stopped working", error: "Stopped working" } as Record<string, string>)[s] ?? "";
  // One short line under the title: the site, then only what is unusual about the tab.
  const detail = (t: Tab) => t.locked ? `${sessionOf(app.s, t.session_id)?.name ?? "Secret profile"}: enter the PIN to see it` : [agentSays(t.id), isChromePage(t.url) ? "" : hostOf(t.url), sessionOf(app.s, t.session_id)?.temporary ? "Private" : isolatedOf(t) ? `Isolated, ${isolatedOf(t)!.name}` : dev.on ? sessionOf(app.s, t.session_id)?.name : "", groupOf(app.s, t.group_id)?.name, dev.on && t.user_agent ? uaName(t.user_agent, app.s.settings.user_agents) : "", dev.on && dnsOf(t) ? `DNS: ${dnsName(dnsOf(t))}` : "", t.muted ? "Muted" : t.audible ? "Playing sound" : "", stateLabel(t.state), t.keep_awake ? "Stays active" : "", guest(t) ? `From ${guest(t)!.name}` : ""].filter(Boolean).join(" · ");
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="row" role="presentation" oncontextmenu={stripMenu} ondblclick={dbl} onpointerleave={release} onmousedown={(e) => e.button === 0 && !hold && empty(e) && send({ cmd: "window", action: "drag" })} onpointerenter={askShot} ondragover={(e) => urlOverEnd(e, "end")} ondragleave={(e) => e.currentTarget === e.target && clearUrl()} ondrop={(e) => urlDropEnd(e, "end")}>
  {#if !maxed}
    <div class="rz w" onmousedown={(e) => { e.stopPropagation(); send({ cmd: "window", action: "drag_resize_nw" }); }}></div>
    <div class="rz n" onmousedown={(e) => { e.stopPropagation(); send({ cmd: "window", action: "drag_resize_n" }); }}></div>
    <div class="rz e" onmousedown={(e) => { e.stopPropagation(); send({ cmd: "window", action: "drag_resize_ne" }); }}></div>
  {/if}
  <span class="mark" aria-hidden="true">{#key hello}<Logo size={16} play={hello > 0} />{/key}</span>
  {#if dev.on && shows("sidebar")}<button class="icon-btn sb" class:on={ui.sidebar} aria-label="Toggle sidebar" aria-pressed={ui.sidebar} title="Sidebar" onclick={() => toggleSidebar()}><Icon name="sidebar" /></button>{/if}
  <div class="scroller" class:url-end={urlEnd === "end"} class:moving={!!on} class:hold={hold > 0} style:--hold="{hold}px" style:padding-right={room ? `${8 + room}px` : undefined} role="tablist" aria-label="Tabs" bind:this={scroller} onwheel={wheel} onscroll={() => { leave(); fades(); }}
    class:fl={fadeL} class:fr={fadeR}>
    {#each items as it, i (it.kind === "label" ? it.key : it.t.id)}
      {#if it.kind === "label"}
        <button class="glabel" class:shut={it.g.collapsed} class:flip={inShut(it.g)} style="--gc:{it.g.color};--on:{onColour(it.g.color)}" style:transform={offset(i)} aria-expanded={!it.g.collapsed} aria-label="Group {it.g.name}, {it.count} tabs"
          onclick={() => send({ cmd: "update_group", id: it.g.id, collapsed: !it.g.collapsed })}
          oncontextmenu={(e) => labelMenu(e, it.g)}>
          <span class="chip">{#if mode !== "dots"}<span class="truncate">{it.g.name}</span>{/if}{#if it.g.collapsed}<span class="cnt">{it.count}</span>{/if}</span>
        </button>
      {:else}
        {@const t = it.t}
        {@const sess = sessionOf(app.s, t.session_id)}
        {@const mark = agentMark(t.id)}
        {@const held = on?.id === t.id}
        {@const grp = held ? groupOf(app.s, into) : it.g}
        {@const iso = isolatedOf(t)}
        {@const small = mode === "dots" || t.pinned || !!t.icon_only}
        {@const ring = !!iso && small && !mark && !isBusy(t) && t.state !== "crashed" && t.state !== "error" && !(t.favicon && !isChromePage(t.url)) && !ownPage(t.url)}<!-- no room for the mark at the right -->
        <div
          in:grow|global out:grow|global
          class="tab {mode}" class:pinned={t.pinned} class:thin={small} class:active={t.id === app.s.active_tab_id} class:selected={ui.selection.includes(t.id)} class:flip={chosen?.id === t.id}
          class:grp={!!grp} class:last={!!it.g && it.last} class:lift={held} class:landing={held && landing} class:dropped={dropped === t.id && !held} class:url-target={urlTab === t.id}
          class:join={!!it.join} class:first={it.join === "first"} class:end={it.join === "end"} class:front={it.front}
          class:drop-before={drop?.id === t.id && !drop.after} class:drop-after={drop?.id === t.id && drop.after}
          style="--gc:{grp?.color ?? 'transparent'}" style:transform={offset(i)}
          role="tab" data-id={t.id} tabindex={t.id === app.s.active_tab_id ? 0 : -1} aria-selected={t.id === app.s.active_tab_id}
          aria-label={[tabTitle(t), detail(t), t.pinned && "Pinned"].filter(Boolean).join(", ")}
          onpointerdown={(e) => grab(e, t, i)}
          onclick={(e) => click(e, t)} onauxclick={(e) => aux(e, t)}
          oncontextmenu={(e) => ctx(e, t)} onkeydown={(e) => key(e, t)}
          onmouseenter={(e) => enter(e, t)} onmouseleave={leave} onfocus={reveal} onmousedown={(e) => { leave(); if (e.button === 1) e.preventDefault(); }}
          ondragover={(e) => isUrlDrag(e) && urlOverTab(e, t)} ondrop={(e) => isUrlDrag(e) && urlDropTab(e, t)}
        >
          <span class="in">
            <span class="fav" class:faded={!t.locked && ASLEEP.includes(t.state)}>
              {#if mark && small}<span class="held" class:paused={mark === "paused"}><Icon name="agent" size={13} /></span>
              {:else if t.locked}<span class="ic" style:color={sess?.color}><Icon name="lock" size={15} /></span>
              {:else if isBusy(t)}{#if siteIcon(t.favicon)}<img class="mid" src={t.favicon} alt="" onerror={iconFails} draggable="false" />{/if}<svg class="fav-spin" width="16" height="16" viewBox="0 0 16 16" role="img" aria-label="Loading"><circle cx="8" cy="8" r="6" fill="none" stroke="var(--accent-soft)" stroke-width="2" /><path d="M8 2a6 6 0 0 1 6 6" fill="none" stroke="var(--accent)" stroke-width="2" stroke-linecap="round" /></svg>
              {:else if t.state === "crashed" || t.state === "error"}<span class="ic bad"><Icon name="warn" size={15} /></span>
              {:else if siteIcon(t.favicon) && !isChromePage(t.url)}<img src={t.favicon} alt="" onerror={iconFails} width="16" height="16" draggable="false" style={iconPlate(t)} />
              {:else if ring}<span class="ic" style:color={iso?.color}><Icon name="isolated" size={15} /></span>
              {:else}<span class="ic"><Icon name={isPrivate(t) && small && !ownPage(t.url) ? "private" : pageIcon(t.url)} size={15} /></span>{/if}
              {#if !t.locked && (guest(t) || iso) && !ring}<i class="who" class:alt={iso && !small} style:background={guest(t)?.color ?? iso?.color ?? "var(--dot-neutral)"} aria-hidden="true"></i>{/if}
              {#if t.news}<i class="flag news" title="New messages"></i>
              {:else if dev.on && (slowed(t) || (small && (t.user_agent || dnsOf(t))))}<i class="flag" title={slowed(t) ? "Network conditions active" : "Another user agent or DNS server"}></i>
              {:else if dev.on && t.emulation}<i class="flag emu" title="Device emulation: {t.emulation.name}" aria-label="Device emulation active"></i>{/if}
              {#if small && (t.audible || t.muted)}<i class="tone" title={t.muted ? "Muted" : "Playing sound"}><Icon name={t.muted ? "muted" : "speaker"} size={9} /></i>{/if}
            </span>
            {#if !small}
              {#if mark}<span class="held" class:paused={mark === "paused"} title={agentSays(t.id)}><Icon name="agent" size={13} /></span>{/if}
              <span class="title truncate">{tabTitle(t)}</span>
              {#if t.audible || t.muted}<button class="snd" tabindex="-1" aria-label={t.muted ? "Unmute tab" : "Mute tab"} title={t.muted ? "Unmute tab" : "Mute tab"} onclick={(e) => { e.stopPropagation(); send({ cmd: "mute_tabs", ids: [t.id], muted: !t.muted }); }}><Icon name={t.muted ? "muted" : "speaker"} size={14} /></button>{/if}
              {#if (dev.on && (t.user_agent || dnsOf(t))) || isPrivate(t) || iso}<span class="marks">
                {#if dev.on && t.user_agent}<button class="mk" tabindex="-1" aria-label="User agent of this tab" title="User agent: {uaName(t.user_agent, app.s.settings.user_agents)}" onclick={(e) => { e.stopPropagation(); menuAt(e.currentTarget, uaItems(t)); }}><Icon name="idcard" size={14} /></button>{/if}
                {#if dev.on && dnsOf(t)}<button class="mk" tabindex="-1" aria-label="DNS server of this tab" title="DNS server: {dnsName(dnsOf(t))}" onclick={(e) => { e.stopPropagation(); menuAt(e.currentTarget, dnsItems([t.id])); }}><Icon name="server" size={14} /></button>{/if}
                {#if iso}<span class="mk" style:color={iso.color} title="Isolated tab, {iso.name}: its own cookies and sign-ins"><Icon name="isolated" size={14} /></span>{/if}
                {#if isPrivate(t)}<span class="mk" title="Private tab"><Icon name="private" size={14} /></span>{/if}
              </span>{/if}
              <button class="x" tabindex="-1" aria-label="Close tab" title={withHint("Close tab", "close_tab")} onclick={(e) => { e.stopPropagation(); shut(t, [t.id]); }}><Icon name="x" size={14} /></button>
            {/if}
          </span>
          <i class="sep" aria-hidden="true"></i>
        </div>
      {/if}
    {/each}
  </div>
  <div class="add">
    <!-- Right-click, or keep it pressed, for the other kinds of tab. -->
    <button class="icon-btn" aria-label="New tab" title="{withHint("New tab", "new_tab")}. Ctrl+click for an isolated tab, right-click for more" onclick={(e) => { if (held) held = false; else if (e.ctrlKey) newIsolated(); else newTab(); }} oncontextmenu={addMenu}
      onpointerdown={press} onpointerup={letGo} onpointerleave={letGo}
      class:url-target={urlEnd === "plus"} ondragover={(e) => urlOverEnd(e, "plus")} ondrop={(e) => urlDropEnd(e, "plus")}><Icon name="plus" /></button>
    {#if pinned("isolated_tab")}
    <button class="icon-btn" aria-label="New isolated tab" title="New isolated tab: its own cookies and sign-ins" onclick={() => newIsolated()} oncontextmenu={addMenu}
      class:url-target={urlEnd === "ring"} ondragover={(e) => urlOverEnd(e, "ring")} ondrop={(e) => urlDropEnd(e, "ring")}><Icon name="plus-session" /></button>
    {/if}
  </div>
  <div class="fill"></div>
  <div class="win">
    {#if dev.on}<DevButton />{/if}
    <button class="wb" aria-label="Minimize" title="Minimize" onclick={() => winAct("minimize")}><Icon name="min" size={14} /></button>
    <button class="wb" title={maxed ? "Restore" : "Maximize"} aria-label={maxed ? "Restore" : "Maximize"} onclick={() => winAct("toggle_maximize")}><Icon name={maxed ? "restore" : "max"} size={14} /></button>
    <button class="wb close" title="Close" aria-label="Close window" onclick={() => winAct("close")}><Icon name="x" size={16} /></button>
  </div>
</div>

{#if tip && tipTab}
  {@const t = tipTab}
  {@const pic = shotOf(t)}
  {@const m = mem[t.id]}
  <div class="tip popup" style:left="{tip.x}px" style:top="{tip.y}px" role="tooltip" use:cutout={[tip.x, tip.y]}>
    {#key t.id}
      {#if pic}<div class="pic"><img class:soft={pictureOf(t) === "blur"} src={pic} alt="" /></div>{/if}
      <div class="tx">
        <div class="tt">{tabTitle(t)}</div>
        {#if detail(t)}<div class="tm truncate">{detail(t)}</div>{/if}
        {#if m && !ASLEEP.includes(t.state)}<div class="tr"><Icon name="activity" size={14} />Memory: {m.mb} MB{#if m.tabs > 1}<span class="tm">, shared by {m.tabs} tabs</span>{/if}</div>{/if}
      </div>
    {/key}
  </div>
{/if}

<style>
  .row { position: relative; }
  .rz { position: absolute; top: 0; height: 4px; z-index: 5; }
  .rz.n { left: 6px; right: 6px; cursor: ns-resize; }
  .rz.w { left: 0; width: 6px; height: 6px; cursor: nwse-resize; }
  .rz.e { right: 0; width: 6px; height: 6px; cursor: nesw-resize; }
  /* The 4px gap above the tabs belongs to the tabs (tab padding-top, transparent), so it is clickable and draggable. */
  .row { display: flex; align-items: stretch; background: var(--bg); padding: 0 0 0 6px; height: calc(var(--strip-h) + 4px); }
  .scroller { display: flex; align-items: stretch; flex: 0 1 auto; min-width: 0; padding: 0 8px; overflow-x: auto; overflow-y: hidden; scrollbar-width: none; }
  .scroller.fl { mask-image: linear-gradient(to right, transparent, #000 20px); }
  .scroller.fr { mask-image: linear-gradient(to left, transparent, #000 20px); }
  .scroller.fl.fr { mask-image: linear-gradient(to right, transparent, #000 20px, #000 calc(100% - 20px), transparent); }
  .scroller::-webkit-scrollbar { display: none; }
  .fill { flex: 1 0 40px; min-width: 40px; }
  .mark { align-self: center; display: grid; margin: 4px 6px 3px 2px; flex: none; }
  .sb { align-self: center; width: 28px; height: 26px; margin: 4px 4px 3px 0; flex: none; }
  .win { display: flex; align-self: flex-start; height: calc(var(--strip-h) + 4px); flex: none; }
  .win .wb { width: 46px; height: 100%; display: grid; place-items: center; color: var(--text-muted); transition: background var(--dur); }
  .win .wb:hover { background: var(--surface-3); color: var(--text); }
  .win .wb.close:hover { background: #e81123; color: #fff; }
  .win .wb:focus-visible { box-shadow: inset var(--focus); }
  .add { display: flex; align-items: center; flex: none; gap: 2px; margin: 4px 0 5px -4px; align-self: stretch; }
  /* The same shape and height as a tab next to it. */
  .add .icon-btn { width: calc(var(--strip-h) - 5px); height: calc(var(--strip-h) - 5px); border-radius: var(--radius); }

  /* Tabs are rounded pills on the window colour. The space around a pill still belongs to its tab, so it can be clicked. */
  .tab { position: relative; width: var(--tab-w); flex: 0 1 auto; min-width: 56px; padding: 4px 1px 5px; outline: none; container-type: inline-size; }
  .tab.compact { width: 160px; min-width: 48px; }
  .scroller:not(.hold) > .tab { transition: width 200ms var(--ease-out); }
  .scroller.hold > .tab:not(.thin) { flex: none; min-width: 0; width: var(--hold); }
  .tab.thin { flex: none; min-width: 0; width: 38px; }
  .in { position: relative; display: flex; align-items: center; justify-content: flex-start; gap: 8px; height: 100%; padding: 0 10px; border-radius: var(--radius); transition: background var(--dur) var(--ease-out), box-shadow var(--dur) var(--ease-out); }
  .tab.thin .in { justify-content: center; padding: 0; }
  .tab:hover .in { background: color-mix(in srgb, var(--surface) 55%, transparent); }
  .tab.active { z-index: 2; }
  .tab.active { --pill: light-dark(var(--surface), var(--d-surface-3)); }
  .tab.active .in { background: var(--pill); box-shadow: 0 0 0 0.5px light-dark(#0f101a14, #ffffff14), 0 1px 3px light-dark(#0f101a1f, #00000059); }
  :global(:root[data-glass]) .tab.active:not(.selected) .in { background: light-dark(#ffffffe0, #ffffff1a); box-shadow: var(--edge), inset 0 0 0 1px light-dark(#ffffff80, #ffffff0f), 0 1px 3px light-dark(#0f101a24, #00000066); }
  .tab.selected .in { background: var(--accent-soft); box-shadow: inset 0 0 0 1.5px var(--accent); }
  .tab.active.selected .in { background: color-mix(in srgb, var(--accent) 10%, var(--surface)); }
  /* Ctrl+Tab is held: letting go of it opens this tab. */
  .tab.flip.flip .in { background: color-mix(in srgb, var(--accent) 22%, var(--surface)); }
  .tab.flip .in::after { content: ""; position: absolute; left: 50%; bottom: 2px; width: min(28px, 60%); height: 3px; margin-left: calc(min(28px, 60%) / -2); border-radius: 2px; background: var(--accent); }
  .tab.flip .title { color: var(--text); }
  .glabel.flip .chip { box-shadow: 0 0 0 2px var(--bg), 0 0 0 4px var(--accent); }
  /* The tabs of a split are one pill. All of them are visible, so all are lit; the one with the keyboard more. */
  .tab.join { padding-left: 0; padding-right: 0; }
  .tab.join.first { padding-left: 1px; } .tab.join.end { padding-right: 1px; }
  .tab.join .in { border-radius: 0; background: color-mix(in srgb, var(--surface-3) 60%, transparent); }
  .tab.join.first .in { border-radius: var(--radius) 0 0 var(--radius); } .tab.join.end .in { border-radius: 0 var(--radius) var(--radius) 0; }
  .tab.join.front .in { background: light-dark(#ffffffa6, #ffffff17); }
  .tab.join.active .in { background: var(--pill); box-shadow: inset 0 -2px 0 var(--accent), 0 1px 3px light-dark(#0f101a1f, #00000059); }
  .tab.join:not(.end) .sep { opacity: 1; } .tab.join.end .sep { opacity: 0; }
  .fav { position: relative; display: grid; place-items: center; flex: none; width: 16px; height: 16px; }
  .fav.faded > :not(i) { opacity: 0.5; }
  /* Account colour, on the corner of the icon. */
  .who { position: absolute; right: -4px; bottom: -4px; width: var(--dot-size); height: var(--dot-size); border-radius: 50%; }
  /* The icon at the right says it, unless the tab is too narrow for it. */
  .who.alt { display: none; }
  .flag { position: absolute; right: -3px; top: -3px; width: 6px; height: 6px; border-radius: 50%; background: var(--warn); }
  /* The gap around a dot is cut out of the icon, not painted: on glass there is no colour that matches what lies behind it.
     The mask is 3px larger than the icon on every side, for the colour behind it (iconPlate). */
  .fav { --all: linear-gradient(#000, #000); }
  .fav:has(> .who:not(.alt)) { --cut-who: var(--at-who); }
  .fav:has(> .flag) { --cut-flag: radial-gradient(circle at 19px 3px, transparent 4.5px, #000 5px); }
  .fav:has(> .who) { --at-who: radial-gradient(circle at calc(23px - var(--dot-size) / 2) calc(23px - var(--dot-size) / 2), transparent calc(var(--dot-size) / 2 + 1.5px), #000 calc(var(--dot-size) / 2 + 2px)); }
  .fav:has(> i) > :is(img, .ic) { mask: var(--cut-who, var(--all)) -3px -3px / 22px 22px no-repeat border-box no-clip, var(--cut-flag, var(--all)) -3px -3px / 22px 22px no-repeat border-box no-clip; mask-composite: intersect; }
  .tone { position: absolute; right: -7px; top: -6px; display: grid; place-items: center; width: 13px; height: 13px; border-radius: 50%; color: var(--text); background: var(--surface-3); }
  .flag.emu { background: var(--accent); } .flag.news { width: 7px; height: 7px; background: var(--danger); animation: pop 220ms var(--ease-out); }
  .sep { position: absolute; right: 0; top: 50%; height: 14px; margin-top: -8px; width: 1px; background: var(--border-strong); pointer-events: none; transition: opacity var(--dur); }
  .tab.active .sep, .tab:hover .sep, .tab:has(+ .tab:hover) .sep, .tab:has(+ .tab.active) .sep, .tab.pinned .sep, .tab.last .sep, .scroller > :last-child .sep { opacity: 0; }
  .title { flex: 1; font-size: 12.5px; color: var(--text-muted); text-overflow: clip; mask-image: linear-gradient(to right, #000 calc(100% - 16px), transparent); transition: color var(--dur) var(--ease-out); }
  .tab.active .title { color: var(--text); }
  /* Moving a tab. */
  /* Stronger than the width transition above, which would otherwise be the only one. */
  .scroller.moving > .tab.tab, .scroller.moving > .glabel { transition: transform 280ms cubic-bezier(0.25, 0.8, 0.25, 1); will-change: transform; }
  .scroller.moving > .tab.tab.lift { transition: none; z-index: 4; }
  .scroller.moving > .tab.tab.lift.landing { transition: transform 220ms cubic-bezier(0.25, 0.8, 0.25, 1); }
  .tab.dropped { z-index: 4; }
  .tab.lift .in { background: light-dark(#ffffff, #3b3d47); box-shadow: 0 0 0 0.5px light-dark(#0f101a1f, #ffffff2e), 0 4px 14px light-dark(#0f101a33, #00000080); }
  .scroller.moving .sep, .scroller.moving .x { opacity: 0 !important; }
  .ic { display: grid; flex: none; width: 16px; place-items: center; color: var(--text-muted); }
  .ic.bad { color: var(--danger); }
  /* An agent is at work in this tab: its icon on a soft plate that breathes three times. Nothing here may move
     without end: that keeps the graphics card drawing 60 pictures a second for as long as an agent works. Opacity,
     not colour: a colour paints the bar anew for every step, which left 26 MB of garbage. */
  .held { display: grid; place-items: center; flex: none; width: 20px; height: 20px; border-radius: 6px; color: var(--accent); background: var(--accent-soft); position: relative; }
  .held::after { content: ""; position: absolute; inset: 0; border-radius: inherit; background: var(--accent); opacity: 0; animation: breathe 1.6s ease-in-out 3; }
  .held.paused { color: var(--text-muted); background: none; }
  .held.paused::after { animation: none; }
  @keyframes breathe { 50% { opacity: 0.28; } }
  @media (prefers-reduced-motion: reduce) { .held::after { animation: none; } }
  .snd { display: grid; place-items: center; flex: none; width: 24px; height: 24px; margin-right: 18px; border-radius: var(--r-full); color: var(--text-muted); }
  .snd:has(+ .marks) { margin-right: 0; }
  .marks { display: flex; flex: none; margin-right: 18px; }
  .mk { display: grid; place-items: center; width: 20px; height: 24px; border-radius: var(--r-full); color: var(--text-muted); } button.mk:hover { background: var(--surface-3); color: var(--text); }
  .snd:hover { background: var(--surface-3); color: var(--text); }
  .tab.url-target .in { outline: 2px solid var(--accent); outline-offset: -2px; background: var(--accent-soft); }
  .scroller.url-end { box-shadow: inset -2px 0 0 var(--accent); }
  .add .icon-btn.url-target { outline: 2px solid var(--accent); outline-offset: -2px; background: var(--accent-soft); }
  /* A group is its name in the group colour and one line under all of its tabs. The tabs themselves look like any other. */
  .tab.grp::after, .glabel::after { content: ""; position: absolute; left: 0; right: 0; bottom: 1px; height: var(--group-line); background: var(--gc); pointer-events: none; }
  .tab.grp.last::after { right: 3px; border-radius: 0 2px 2px 0; }
  .tab.last { margin-right: 6px; }
  .tab + .glabel { margin-left: 4px; }
  .tab.drop-before::before, .tab.drop-after::before { content: ""; position: absolute; top: 4px; bottom: 5px; width: 2px; border-radius: 1px; background: var(--accent); z-index: 2; }
  .tab.drop-before::before { left: -1px; }
  .tab.drop-after::before { right: -1px; }
  .x { position: absolute; right: 4px; top: 50%; margin-top: -12px; display: grid; place-items: center; width: 24px; height: 24px; border-radius: var(--r-full); color: var(--text-faint); opacity: 0; transition: opacity var(--dur), background var(--dur); background: transparent; }
  .tab:hover .x, .tab:focus-within .x, .tab.active .x { opacity: 1; }
  .tab:hover .title, .tab:focus-within .title, .tab.active .title { mask-image: linear-gradient(to right, #000 calc(100% - 30px), transparent calc(100% - 22px)); }
  .x:hover { background: var(--surface-3); color: var(--text); }
  /* Narrow tabs (Chrome): inactive ones drop the close button, very narrow ones drop the title. */
  @container (max-width: 90px) { .marks { display: none; } .who.alt { display: block; } .fav:has(> .who.alt) { --cut-who: var(--at-who); } .snd { margin-right: 18px !important; } .scroller:not(.hold) .tab:not(.active) .x { display: none; } .tab:not(.active) .title { mask-image: linear-gradient(to right, #000 calc(100% - 12px), transparent); } }
  @container (max-width: 64px) { .tab:not(.active) .title { display: none; } .tab:not(.active) .in { justify-content: center; padding: 0; } }
  img { border-radius: 3px; }
  .fav > :is(.mid, .fav-spin) { grid-area: 1 / 1; } .mid { width: 9px; height: 9px; border-radius: 2px; } /* the icon within the ring while the page loads */
  .fav-spin { flex: none; width: 16px; height: 16px; animation: spin 0.8s linear infinite; }

  .glabel { position: relative; display: flex; align-items: center; flex: none; padding: 4px 3px 5px 2px; }
  .glabel::after { left: 4px; border-radius: 2px 0 0 2px; }
  .glabel.shut { margin-right: 4px; }
  .glabel.shut::after { display: none; }
  .chip { display: flex; align-items: center; gap: 6px; height: 22px; min-width: 14px; max-width: 130px; padding: 0 8px; border-radius: var(--radius-sm); background: var(--gc); color: var(--on); font-size: 12px; font-weight: 600; transition: filter var(--dur); }
  .glabel:hover .chip { filter: brightness(1.08); }
  .glabel:focus-visible { box-shadow: none; }
  .glabel:focus-visible .chip { box-shadow: 0 0 0 2px var(--bg), 0 0 0 4px var(--accent); }
  .cnt { min-width: 16px; padding: 0 4px; border-radius: 8px; background: color-mix(in srgb, var(--on) 20%, transparent); font-size: 11px; line-height: 16px; text-align: center; font-variant-numeric: tabular-nums; }

  .tip { position: fixed; z-index: 60; width: 288px; overflow: hidden; pointer-events: none; }
  .tip > * { animation: card 180ms var(--ease-out); }
  @keyframes card { from { opacity: 0; transform: translateY(-4px); } }
  .pic { height: 162px; overflow: hidden; border-bottom: 1px solid var(--border); }
  .pic img { display: block; width: 100%; height: 100%; object-fit: cover; object-position: top; }
  .pic .soft { filter: blur(8px); transform: scale(1.12); }
  .tx { display: grid; gap: 3px; padding: 10px 12px 11px; }
  .tt { font-weight: 600; line-height: 1.35; overflow-wrap: anywhere; display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 2; line-clamp: 2; overflow: hidden; }
  .tm { font-size: 12px; color: var(--text-muted); }
  .tr { display: flex; align-items: center; gap: 6px; margin-top: 3px; font-size: 12px; font-variant-numeric: tabular-nums; } .tr .tm { margin-left: -6px; }
</style>
