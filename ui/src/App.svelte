<script lang="ts">
  import { onMount, untrack, type Component } from "svelte";
  import { openSettings, app, isChromePage, ownPage, takeState } from "./lib/store.svelte";
  import { ui, procs, toast, confirmDialog, openMenu } from "./lib/ui.svelte";
  import { send, listen, recut, under, onBehind, dropUnder } from "./lib/ipc.svelte";
  import type { Msg, Tab } from "./lib/types";
  import TopBar from "./lib/TopBar.svelte";
  import BookmarksBar from "./lib/BookmarksBar.svelte";
  import TabStrip from "./lib/TabStrip.svelte";
  import BulkBar from "./lib/BulkBar.svelte";
  import Menu from "./lib/Menu.svelte";
  import Dialog from "./lib/Dialog.svelte";
  import { onFilePicked } from "./lib/sessionio";
  import ErrorPage from "./lib/ErrorPage.svelte";
  import { applyAccent } from "./lib/theme";
  import { accentNow } from "./lib/profiles.svelte";
  import StartPage from "./lib/StartPage.svelte";
  import LockPage from "./lib/LockPage.svelte";
  import { dropApi } from "./lib/api.keep.svelte";
  import { flipDone } from "./lib/flip";
  import { onProfileResult } from "./lib/profiles.svelte";
  import Splits from "./lib/Splits.svelte";
  import SplitPicker from "./lib/SplitPicker.svelte";
  import SplitDrop from "./lib/SplitDrop.svelte";
  import { drag, splitOf } from "./lib/split.svelte";
  import FindBar from "./lib/FindBar.svelte";
  import { dropCards, onDownloads } from "./lib/downloads";
  import { dock } from "./lib/dock.svelte";
  import { look, dev, feat, calm } from "./lib/edition";
  import PermissionAsk from "./lib/PermissionAsk.svelte";
  import SignInAsk from "./lib/SignInAsk.svelte";
  import SaveLogin from "./lib/SaveLogin.svelte";
  import LoginOffer from "./lib/LoginOffer.svelte";
  import { logins, onLogin } from "./lib/logins.svelte";
  import { askShot, dropShots, mem, onShot } from "./lib/shots.svelte";
  import Toasts from "./lib/Toasts.svelte";
  import Icon from "./lib/Icon.svelte";
  import { anyMenu } from "./lib/actions";
  import { handleKey, runShortcut } from "./lib/shortcuts";

  let page: HTMLElement | undefined = $state();
  const active = $derived(app.s.tabs.find((t) => t.id === app.s.active_tab_id));
  const split = $derived(active?.locked ? undefined : splitOf(app.s, active?.id));
  const full = $derived(!!app.s.window?.fullscreen);
  const bare = $derived(ui.focus || full); // the bars are hidden

  // Panels that most sessions never open are separate chunks, loaded on first use and kept.
  type Load = () => Promise<{ default: Component }>;
  const chunks: Record<string, Load> = {
    settings: () => import("./lib/Settings.svelte"), downloads: () => import("./lib/Downloads.svelte"), sessions: () => import("./lib/Sessions.svelte"), library: () => import("./lib/Library.svelte"), tasks: () => import("./lib/TaskManager.svelte"),
    shortcuts: () => import("./lib/ShortcutsDialog.svelte"), clearData: () => import("./lib/ClearData.svelte"), switcher: () => import("./lib/QuickSwitcher.svelte"), flip: () => import("./lib/TabFlip.svelte"),
    extPrompt: () => import("./lib/ExtPrompt.svelte"), sessionEdit: () => import("./lib/SessionDialog.svelte"), sessionIO: () => import("./lib/SessionIODialog.svelte"),
    profiles: () => import("./lib/ProfilesDialog.svelte"), profileEdit: () => import("./lib/ProfileDialog.svelte"), pin: () => import("./lib/PinDialog.svelte"), login: () => import("./lib/LoginDialog.svelte"),
    agentAsk: () => import("./lib/AgentAsk.svelte"),
    sidebar: () => import("./lib/Sidebar.svelte"), device: () => import("./lib/DeviceBar.svelte"), dock: () => import("./lib/DevDock.svelte"),
    devtools: () => import("./lib/Devtools.svelte") as unknown as ReturnType<Load>, extPanel: () => import("./lib/ExtPanel.svelte"),
  };
  let got = $state.raw<Record<string, Component>>({});
  let missed = $state.raw<Record<string, boolean>>({}); // chunks that failed to load
  const asked = new Set<string>();
  function need(k: string) {
    if (asked.has(k)) return;
    asked.add(k);
    missed = { ...missed, [k]: false };
    chunks[k]().then((m) => (got = { ...got, [k]: m.default }), (e) => {
      asked.delete(k);
      missed = { ...missed, [k]: true };
      console.error("panel failed to load", k, e);
      toast("This panel could not be opened. Try again.", "error");
    });
  }
  const dtSide = $derived(app.s.settings.devtools_side ?? "right");
  const shownOwn = (url: string) => app.s.tabs.some((t) => t.url === url && (t.id === active?.id || !!split));
  const want = $derived<Record<string, boolean>>({
    settings: shownOwn("about:settings"), downloads: shownOwn("about:downloads"), sessions: shownOwn("about:sessions"), library: !!ui.library, tasks: ui.tasks, shortcuts: ui.shortcuts, clearData: ui.clearData || !!ui.clearSite, switcher: ui.switcher, flip: !!ui.flip,
    extPrompt: !!app.s.ext_prompt, sessionEdit: !!ui.sessionEdit, sessionIO: !!ui.sessionIO, profiles: ui.profiles, profileEdit: !!ui.profileEdit, pin: !!ui.pin, login: !!logins.edit || !!logins.pin,
    agentAsk: !!ui.agentAsk,
    sidebar: dev.on && ui.sidebar && !bare, device: feat("responsive_toolbar") && ui.device && !bare, dock: feat("dock") && dock.open && !bare,
    devtools: feat("devtools_shortcut") && !!active && !!app.s.devtools?.includes(active.id) && dtSide !== "window",
    extPanel: !!app.s.ext_panel && !full,
  });
  $effect(() => { for (const k in want) if (want[k]) need(k); });
  // DevTools in a window of their own: say once where else they can be.
  let toldWindow = false;
  $effect(() => {
    if (toldWindow || dtSide !== "window" || !app.s.devtools?.length) return;
    toldWindow = true;
    untrack(() => toast("DevTools opened in a window of their own.", "info", { label: "Put beside the page", run: () => send({ cmd: "set_settings", settings: { devtools_side: "right" } }) }));
  });

  // Network, console and cookie messages belong to the developer dock.
  let onDockMsg: (m: Msg) => boolean = () => false;
  let dropWatch: (ids: Set<string>) => void = () => {};
  let dropOff: () => void = () => {};
  let dockReady = false;
  $effect(() => {
    if (!dev.on || dockReady) return;
    dockReady = true;
    import("./lib/dock.net.svelte").then((d) => { onDockMsg = d.onDockMsg; dropWatch = d.dropWatch; dropOff = d.dropOff; }, () => (dockReady = false));
  });

  const tools = $derived(JSON.stringify([dev.on, app.s.settings.developer]));
  $effect(() => { void tools; untrack(() => dropOff()); });

  // The window is already on screen, empty, in its theme and glass. With the first state the bars and the page come in.
  function opened() {
    const c = document.documentElement.classList;
    if (!c.contains("boot")) return;
    c.replace("boot", "opening");
    setTimeout(() => c.remove("opening"), 600);
  }

  function receive(m: Msg) {
    if (onDockMsg(m)) return;
    switch (m.type) {
      case "state": {
        // Large lists that did not change arrive empty and are named in `stale`: keep the ones we have.
        const next = m.state;
        takeState(next, m.stale ?? []);
        opened();
        const open = new Set(next.tabs.filter((t) => !t.locked).map((t) => t.id));
        dropShots(open); dropWatch(open); dropApi(open); // nothing of a tab stays behind the lock
        if (ui.selection.some((i) => !open.has(i))) ui.selection = ui.selection.filter((i) => open.has(i));
        break;
      }
      case "tab_patch": {
        const t = app.s.tabs.find((x) => x.id === m.id);
        if (t) Object.assign(t, m.fields);
        break;
      }
      case "permission_asks": ui.asks = m.items; break;
      case "sign_in_asks": ui.signIns = m.items; break;
      case "tab_shot": void onShot(m.id, m.rev); break;
      case "tab_mem": mem[m.id] = { mb: m.mb, tabs: m.tabs }; break;
      case "store_theme": ui.themeUrl = m.url; break;
      case "behind": void onBehind(m.rev); break;
      case "permissions": ui.permissions = m.items; break;
      case "metrics": app.s.metrics = m.metrics; break;
      case "processes": procs.p = m; break;
      case "find_result": if (m.id === app.s.active_tab_id) ui.findHit = { index: m.index, count: m.count }; break;
      case "downloads": {
        onDownloads(m.items);
        break;
      }
      case "shortcut": if (m.action === "unlock_profile") ui.pin = { what: "unlock", open: true }; else if (m.action === "flip_done") flipDone(); else if (m.action === "ext_shortcuts") openSettings("Extensions#Keyboard shortcuts"); else if (m.action === "extensions") openSettings("Extensions"); else runShortcut(m.action); break;
      case "profile_result": onProfileResult(m.ok, m.error); break;
      case "confirm_external":
        confirmDialog({ title: "Open another app?", message: `This page wants to open:\n${m.url}\n\nWhere such links open: Settings, Privacy and security.`, confirm: "Open", onOk: () => send({ cmd: "open_external", id: m.id, url: m.url }) });
        break;
      case "file_picked": onFilePicked(m); break;
      case "toast": toast(m.text, m.level); break;
      default: onLogin(m);
    }
  }

  // Rust catches shortcuts first (in the chrome too); this runs for what reaches the document.
  function onKey(e: KeyboardEvent) {
    if (e.defaultPrevented) return;
    if (e.key === "Escape" && ui.focus && !ui.menu && !ui.dialog) { ui.focus = false; return; }
    if (e.ctrlKey || e.metaKey || e.altKey || e.shiftKey || /^F\d/.test(e.key)) handleKey(e);
  }

  // Full screen (F11) and focus mode hide the bars. The thin strip at the top brings them back while the pointer is there.
  let peek = $state(false);
  let peekTimer: ReturnType<typeof setTimeout> | undefined;
  const show = (on: boolean) => { clearTimeout(peekTimer); if (on) peek = true; else peekTimer = setTimeout(() => { if (!ui.menu && !document.activeElement?.closest(".bars")) peek = false; }, 500); };
  $effect(() => { if (!bare) peek = false; });
  $effect(() => { if (ui.focusAddress && bare) peek = true; });
  $effect(() => { if (full) toast("Full screen. Press F11 to leave."); });

  $effect(() => { if (ui.downloads) untrack(dropCards); });

  // The find bar belongs to one page: it closes when another tab or another page is shown.
  let findOn = "";
  $effect(() => {
    const at = `${active?.id} ${active?.url.split("#")[0]}`;
    if (at !== findOn) { findOn = at; ui.find = false; }
  });

  // A picture for the hover card, once the page has settled.
  $effect(() => {
    void [active?.id, active?.url];
    if (active?.state !== "active") return;
    const t = setTimeout(askShot, 700);
    return () => clearTimeout(t);
  });

  // ---- layout protocol: report page-area insets (logical px) whenever they change
  let last = "";
  function measure() {
    if (!page) return;
    const r = page.getBoundingClientRect();
    const top = Math.round(r.top), left = Math.round(r.left);
    const right = Math.round(window.innerWidth - r.right), bottom = Math.round(window.innerHeight - r.bottom);
    const key = `${top},${left},${right},${bottom}`;
    if (key !== last) { last = key; for (const [k, v] of Object.entries({ top, left, right, bottom })) document.documentElement.style.setProperty(`--page-${k}`, `${v}px`); send({ cmd: "layout", top, left, right, bottom }); recut(); } // what floats over the page moved with it
  }
  onMount(() => {
    listen(receive);
    send({ cmd: "ready", patches: true });
    const ro = new ResizeObserver(measure);
    if (page) ro.observe(page);
    window.addEventListener("resize", measure);
    measure();
    return () => { ro.disconnect(); window.removeEventListener("resize", measure); };
  });
  $effect(() => { void [want.sidebar, bare, peek, ui.selection.length > 1, dock.open, dock.pos, want.device, got]; requestAnimationFrame(measure); });

  // ---- settings -> root attributes
  $effect(() => {
    const st = app.s.settings, root = document.documentElement;
    if (st.theme === "system") root.removeAttribute("data-theme"); else root.dataset.theme = st.theme;
    root.dataset.shade = st.dark_shade ?? "dark";
    applyAccent(accentNow(), st.dark_shade);
    const l = look();
    root.dataset.corners = l.corners; root.dataset.density = l.density; root.dataset.motion = calm() ? "less" : "full";
    root.style.setProperty("--tab-w", `${l.tab_width}px`);
    root.toggleAttribute("data-glass", !!app.s.glass_on);
    root.style.setProperty("--dot-size", `${st.dot_size}px`);
    root.style.setProperty("--group-line", `${st.group_line_px}px`);
  });

  // A page picture belongs to one page.
  const shown = $derived(active && [active.id, active.url, active.state, !!active.error].join(" "));
  $effect.pre(() => { void shown; untrack(dropUnder); });

  /** A right-click always opens a menu: this one where a part of Flux has none of its own. Text fields keep Windows' menu. */
  function anyCtx(e: MouseEvent) {
    if (e.defaultPrevented || !(e.target instanceof Element) || e.target.closest("input, textarea, select, [contenteditable], dialog, [role='dialog'], [role='menu']")) return;
    e.preventDefault();
    openMenu(anyMenu(), e.clientX, e.clientY);
  }
  const failed = (what: string) => (e: unknown) => console.error(what, e);
</script>

<svelte:window onkeydown={onKey} oncontextmenu={anyCtx} />

{#snippet broken(_e: unknown, reset: () => void)}
  <div class="state"><p>This part of Flux stopped working.</p><button class="btn" onclick={reset}>Try again</button></div>
{/snippet}

{#snippet shownIn(t: Tab)}{@render pageOf(t)}{/snippet}
{#snippet pageOf(t: Tab | undefined)}
  {#if under.src && t?.id === app.s.active_tab_id}<!-- An emulated device has its own size: its picture is not stretched over the page area. --><img class="under" src={under.src} alt="" aria-hidden="true" style:width={t?.emulation && `${t.emulation.width}px`} style:height={t?.emulation && `${t.emulation.height}px`} />{/if}
  {#if t?.locked}
    {#key t.id}<LockPage tab={t} />{/key}
  {:else if t && ownPage(t.url)}{@const k = t.url.slice(6)}{@const name = ownPage(t.url)![0]}
    {#if got[k]}{@const Own = got[k]}<svelte:boundary onerror={failed(k)}>{#key t.id + k}<Own />{/key}{#snippet failed(e, reset)}{@render broken(e, reset)}{/snippet}</svelte:boundary>
    {:else if missed[k]}<div class="state" role="alert"><p>{name} could not be opened.</p><button class="btn" onclick={() => need(k)}>Try again</button></div>
    {:else}<p class="muted wait">Opening {name.toLowerCase()}…</p>{/if}
  {:else if !t || isChromePage(t.url)}
    <svelte:boundary onerror={failed("start page")}><StartPage on={t} />{#snippet failed(e, reset)}{@render broken(e, reset)}{/snippet}</svelte:boundary>
  {:else if t.error}
    {#key t.id}<ErrorPage tab={t} />{/key}
  {:else if t.state === "crashed" || t.state === "error"}
    <div class="state"><span class="bad"><Icon name="warn" size={32} /></span><h1>This page stopped working</h1><p class="muted">Your other tabs are not affected.</p>
      <button class="btn primary" onclick={() => send({ cmd: "reload_tabs", ids: [t.id] })}>Reload</button></div>
  {:else if t.state === "idle" || t.state === "suspended" || t.state === "unloaded"}
    <div class="state"><h1>This tab is asleep</h1><p class="muted">It was put to sleep to save memory.</p>
      <button class="btn primary" onclick={() => send({ cmd: "tab_lifecycle", ids: [t.id], action: "wake" })}>Wake up</button></div>
  {/if}
  {#if ui.find && t && t.id === app.s.active_tab_id && !isChromePage(t.url)}<FindBar />{/if}
{/snippet}

<div class="app">
  {#if bare && !peek}<div class="strip" role="presentation" onpointerenter={() => show(true)}></div>{/if}
  {#if !bare || peek}
    <div class="bars" role="presentation" onpointerenter={() => bare && show(true)} onpointerleave={() => bare && show(false)}>
      <TabStrip />
      <TopBar />
      <BookmarksBar />
      {#if want.device && got.device}{@const Device = got.device}<svelte:boundary onerror={failed("device bar")}><Device />{#snippet failed()}{/snippet}</svelte:boundary>{/if}
      <BulkBar />
    </div>
  {/if}
  <div class="body">
    {#if dtSide === "left"}{@render devtools("left")}{/if}
    {#if want.sidebar && got.sidebar}{@const Side = got.sidebar}<svelte:boundary onerror={failed("sidebar")}><Side />{#snippet failed(e, reset)}{@render broken(e, reset)}{/snippet}</svelte:boundary>{/if}
    <div class="col">
      <main class="page" bind:this={page} aria-label="Page">
        {#if split}<Splits {split} content={shownIn} />{:else}{@render pageOf(active)}{/if}
        {#if drag.id}<SplitDrop />{/if}
      </main>
      {#if dtSide === "bottom"}{@render devtools("bottom")}{/if}
      {#if want.dock && got.dock && dock.pos === "bottom"}{@render devDock()}{/if}
    </div>
    {#if dtSide === "right"}{@render devtools("right")}{/if}
    {#if want.dock && got.dock && dock.pos === "right"}{@render devDock()}{/if}
    {@render panel("extPanel")}
  </div>
</div>

{#snippet devtools(side: "left" | "right" | "bottom")}
  {#if want.devtools && got.devtools}{@const Tools = got.devtools as unknown as Component<{ side: typeof side }>}<svelte:boundary onerror={failed("devtools")}><Tools {side} />{#snippet failed()}{/snippet}</svelte:boundary>{/if}
{/snippet}
{#snippet devDock()}
  {@const Dock = got.dock}
  <svelte:boundary onerror={failed("developer dock")}><Dock />{#snippet failed(e, reset)}{@render broken(e, reset)}{/snippet}</svelte:boundary>
{/snippet}
{#snippet panel(k: string)}
  {#if want[k] && got[k]}{@const Panel = got[k]}<svelte:boundary onerror={failed(k)}><Panel />{#snippet failed()}{/snippet}</svelte:boundary>{/if}
{/snippet}

<Menu />
<Dialog />
{#each ["library", "tasks", "shortcuts", "clearData", "switcher", "flip", "extPrompt", "sessionEdit", "sessionIO", "profiles", "profileEdit", "pin", "login", "agentAsk"] as k (k)}{@render panel(k)}{/each}
{#if ui.splitPop}<SplitPicker />{/if}
<PermissionAsk />
<SignInAsk />
<LoginOffer />
<SaveLogin />
<Toasts />
{#if !window.ipc}<div class="mock-pill">Mock backend: run <code>cargo run -p flux</code> for the real browser</div>{/if}

<style>
  .app { height: 100%; display: flex; flex-direction: column; }
  .bars { flex: none; }
  .strip { height: 4px; flex: none; background: var(--bg); }
  .body { flex: 1; min-height: 0; display: flex; }
  .col { flex: 1; min-width: 0; min-height: 0; display: flex; flex-direction: column; }
  .page { position: relative; flex: 1; min-height: 0; min-width: 0; overflow: clip; background: var(--bg); display: grid; place-items: center; }
  .under { position: absolute; left: 0; top: 0; width: 100%; height: 100%; max-width: none; }
  .state { display: grid; justify-items: center; gap: 10px; padding: 24px; text-align: center; }
  .state h1 { margin: 4px 0 0; font-size: 16px; font-weight: 600; }
  .state p { margin: 0 0 6px; }
  .bad { color: var(--danger); }
  .wait { animation: fade 150ms 300ms backwards; } /* only seen when it takes long */
  .mock-pill { position: fixed; left: 50%; bottom: 8px; transform: translateX(-50%); z-index: 9999; padding: 4px 10px; border-radius: 999px; font-size: 11px; background: #000c; color: #fff; pointer-events: none; }
</style>
