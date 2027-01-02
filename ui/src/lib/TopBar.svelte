<script lang="ts">
  import { netTip } from "./netopts";
  import { app, activeTab, isolatedOf, isBusy, isChromePage, newTab, openOwn, openSettings } from "./store.svelte";
  import { ui, menuAt, openMenu, toggleSidebar, type MenuItem } from "./ui.svelte";
  import { send } from "./ipc.svelte";
  import { barMenu, sessionMenu } from "./actions";
  import AddressBar from "./AddressBar.svelte";
  import ShieldButton from "./ShieldButton.svelte";
  import DownloadsButton from "./DownloadsButton.svelte";
  import ExtBar from "./ExtBar.svelte";
  import { hint, runShortcut, withHint } from "./shortcuts";
  import { dock, openDock, toggleDock, type DockTab } from "./dock.svelte";
  import { dev, feat, pinned, shows, DT_SIDES, TOOLS } from "./edition";
  import ProfileButton from "./ProfileButton.svelte";
  import { here, hereColour, profileMenu } from "./profiles.svelte";
  import { pickLayout, splitOf } from "./split.svelte";
  import Icon from "./Icon.svelte";

  const tab = $derived(activeTab(app.s));
  const web = $derived(!!tab && !isChromePage(tab.url));
  const iso = $derived(tab ? isolatedOf(tab) : undefined);
  const loading = $derived(isBusy(tab));
  const fresh = $derived(app.s.update?.state === "ready");
  /** What the dot on the main menu says. */
  const waits = $derived(fresh ? "An update is ready" : app.s.restart ? "Restart Flux to apply your changes" : "");

  /** DevTools in a window of their own have no room for the device button, so it is in the toolbar meanwhile. */
  const alone = $derived(app.s.settings.devtools_side === "window" && !!tab && !!app.s.devtools?.includes(tab.id));

  const go = (id: string, label: string, icon?: string, more: Partial<MenuItem> = {}): MenuItem => ({ label, icon, hint: hint(id), run: () => runShortcut(id), ...more });
  function mainMenu(el: Element) {
    menuAt(el, [
      ...(fresh ? [{ label: "Update now", icon: "reload", hint: `Version ${app.s.update?.version}`, run: () => send({ cmd: "update_install" }) }, { sep: true }]
        : app.s.restart ? [{ label: "Restart now", icon: "reload", hint: "To apply your changes", run: () => send({ cmd: "restart" }) }, { sep: true }] : []),
      go("new_tab", "New tab", "plus"),
      go("new_temp", "New private tab", "private"),
      go("reopen_closed", "Reopen closed tab", "undo", { disabled: !app.s.recently_closed.length }),
      { label: "Profiles", icon: "user", sub: profileMenu() },
      { sep: true },
      go("bookmarks", "Bookmarks", "star"),
      go("history", "History", "history"),
      go("downloads", "Downloads", "download"),
      { label: "Sessions", icon: "layers", run: () => openOwn("about:sessions") },
      { label: "Passwords", icon: "key", run: () => openSettings("Passwords") },
      { label: "Extensions", icon: "puzzle", run: () => openSettings("Extensions") },
      go("clear_data", "Clear browsing data…", "eraser"),
      { sep: true },
      go("split", "Split view", "split", { run: () => { const at = document.querySelector<HTMLElement>("#main-menu"); if (at) pickLayout(at); }, disabled: !tab || tab.locked }),
      { label: "Zoom", icon: "zoom", disabled: !web, sub: [go("zoom_in", "Zoom in", "plus"), go("zoom_out", "Zoom out", "minus"), go("zoom_reset", "Actual size")] },
      go("find", "Find in page", "search", { disabled: !web }),
      go("print", "Print…", "print", { disabled: !web }),
      go("save_page", "Save page as…", "save", { disabled: !web }),
      go("fullscreen", "Full screen", "fullscreen"),
      ...(!dev.on ? [go("devtools", "Inspect page", "code", { disabled: !web })] : []),
      { sep: true },
      dev.on ? { label: "Developer", icon: "code", sub: devItems() } : { label: "Turn on Developer Mode", icon: "code", run: () => send({ cmd: "set_settings", settings: { developer_mode: true } }) },
      go("search_tabs", "Search tabs", "layout"),
      go("task_manager", "Task manager", "activity"),
      go("shortcuts", "Keyboard shortcuts", "keyboard"),
      go("settings", "Settings", "gear"),
    ]);
  }
  function devItems(): MenuItem[] {
    return [
      ...(feat("devtools_shortcut") ? [go("devtools", "DevTools", "code", { disabled: !web }),
        { label: "DevTools position", icon: "dockr", sub: DT_SIDES.map(([v, label, icon]) => ({ label, icon, checked: (app.s.settings.devtools_side ?? "right") === v ? true : undefined, run: () => send({ cmd: "set_settings", settings: { devtools_side: v } }) })) }] : []),
      ...(feat("dock") ? [go("toggle_dock", "Developer dock", "dock", { checked: dock.open })] : []),
      ...(feat("dock") && feat("page_tools") ? [{ label: "Scripts", icon: "code", run: () => openDock("scripts") }, { label: "Check this page", icon: "check", disabled: !web, run: () => openDock("check") }, { label: "Servers on this computer", icon: "server", run: () => openDock("servers") }] : []),
      ...(feat("responsive_toolbar") ? [go("device_mode", "Device mode", "device", { checked: ui.device })] : []),
      { label: "Sidebar", icon: "sidebar", checked: ui.sidebar, run: () => toggleSidebar() },
      { sep: true },
      { label: "Developer settings", icon: "gear", run: () => openSettings("Developer") },
      { label: "Turn off Developer Mode", run: () => send({ cmd: "set_settings", settings: { developer_mode: false } }) },
    ];
  }
  /** Developer tools with a button of their own (Settings > Developer). The one for isolated tabs is in the tab strip. */
  const tools = $derived(TOOLS.filter((t) => t.id !== "isolated_tab" && pinned(t.id)));
  const showing = (id: string) => id !== "devtools" && dock.open && dock.tab === id;
  const use = (id: string) => { if (id === "devtools") runShortcut("devtools"); else if (showing(id)) toggleDock(false); else openDock(id as DockTab); };
  const reloadMenu = (e: MouseEvent) => {
    e.preventDefault();
    menuAt(e.currentTarget as Element, [go("reload", "Reload", "reload"), go("hard_reload", "Reload without the cache")]);
  };
  function ctx(e: MouseEvent) {
    if ((e.target as Element).closest("button, input, label")) return;
    e.preventDefault();
    openMenu(barMenu(), e.clientX, e.clientY);
  }
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<header class="bar" style:--pc={hereColour()} oncontextmenu={ctx}>
  <button class="icon-btn" aria-label="Back" title={withHint("Back", "back")} disabled={!tab?.can_go_back} onclick={() => runShortcut("back")}><Icon name="back" /></button>
  {#if shows("forward")}<button class="icon-btn" aria-label="Forward" title={withHint("Forward", "forward")} disabled={!tab?.can_go_forward} onclick={() => runShortcut("forward")}><Icon name="forward" /></button>{/if}
  {#if shows("reload")}<button class="icon-btn" aria-label={loading ? "Stop" : "Reload"} title={loading ? "Stop loading" : withHint("Reload", "reload")} disabled={!web} oncontextmenu={reloadMenu}
    onclick={() => tab && send(loading ? { cmd: "stop", id: tab.id } : { cmd: "reload", id: tab.id })}><Icon name={loading ? "x" : "reload"} /></button>{/if}

  <AddressBar />
  {#if shows("shield")}<ShieldButton />{/if}
  {#if shows("extensions")}<ExtBar />{/if}
  {#if shows("split")}{@const on = !!splitOf(app.s, tab?.id)}
    <button class="icon-btn pin" class:on aria-label="Split view" title={withHint("Split view: several pages at once", "split")} aria-haspopup="dialog" aria-expanded={!!ui.splitPop} disabled={!tab || tab.locked} onclick={(e) => pickLayout(e.currentTarget)}><Icon name="split" /></button>{/if}
  <DownloadsButton />
  {#if ui.memChip && app.s.metrics.total_mem_mb != null}
    <button class="chip" aria-label="Memory in use: {Math.round(app.s.metrics.total_mem_mb)} MB. Open the task manager" title={withHint("Memory in use. Open the task manager", "task_manager")} onclick={() => (ui.tasks = true)}>{Math.round(app.s.metrics.total_mem_mb)} MB</button>
  {/if}
  {#if iso && shows("session")}<!-- Only an isolated tab has a name here. A normal tab is a normal tab. -->
    <button class="chip" aria-haspopup="menu" aria-label="Isolated tab: {iso.name}" title={["Isolated tab: its own cookies and sign-ins", netTip(iso)].filter(Boolean).join(" · ")} onclick={(e) => menuAt(e.currentTarget, sessionMenu(iso))}>
      <span class="ring" style:color={iso.color}><Icon name="isolated" size={14} /></span>
      <span class="truncate">{iso.name}</span>
      <Icon name="down" size={14} />
    </button>
  {/if}
  {#if feat("responsive_toolbar") && (shows("device") || alone)}
    <button class="icon-btn" class:on={ui.device} aria-pressed={ui.device} aria-label="Device mode" title={withHint("Device mode", "device_mode")} disabled={!web} onclick={() => runShortcut("device_mode")}><Icon name="device" /></button>
  {/if}
  {#each tools as t (t.id)}<button class="icon-btn pin" class:on={showing(t.id)} aria-pressed={t.id === "devtools" ? undefined : showing(t.id)} aria-label={t.label} title={t.id === "devtools" ? withHint(t.label, "devtools") : t.label} disabled={t.id === "devtools" && !web} onclick={() => use(t.id)}><Icon name={t.icon} /></button>{/each}
  {#if feat("dock") && shows("dock")}
    <button class="icon-btn" class:on={dock.open} class:held={!!tab?.net_held} aria-pressed={dock.open} aria-label="Developer dock{tab?.net_held ? `, ${tab.net_held} stopped requests wait` : ''}" title={tab?.net_held ? `${tab.net_held} stopped requests wait` : withHint("Developer dock", "toggle_dock")} onclick={() => toggleDock()}
      oncontextmenu={(e) => { e.preventDefault(); menuAt(e.currentTarget, devItems()); }}><Icon name="dock" /></button>
  {/if}
  <ProfileButton />
  <button id="main-menu" class="icon-btn" class:held={!!waits} aria-label={waits ? `Main menu. ${waits}` : "Main menu"} title={waits || withHint("Main menu", "menu")} aria-haspopup="menu" aria-expanded={!!ui.menu} onclick={(e) => mainMenu(e.currentTarget)}><Icon name="menu" /></button>
</header>

<style>
  .held { position: relative; } .held::after { content: ""; position: absolute; top: 3px; right: 3px; width: 8px; height: 8px; border-radius: 50%; background: var(--warn); }
  .bar { border-bottom: 1px solid var(--border); height: var(--bar-h); display: flex; align-items: center; gap: 2px; padding: 0 8px; background: var(--bar); flex: none; }
  /* In a profile the toolbar carries its colour, so that one always knows where one is. */
  .bar { border-bottom-color: color-mix(in srgb, var(--pc) 45%, transparent); background: linear-gradient(to left, color-mix(in srgb, var(--pc) 9%, transparent), transparent 40%), var(--bar); }
  .bar :global(.icon-btn) { width: 30px; height: 30px; flex: none; }
  .chip { display: flex; align-items: center; gap: 6px; height: 26px; max-width: 150px; margin: 0 4px; padding: 0 8px; border-radius: var(--r-full); border: 1px solid var(--border); color: var(--text-muted); font-variant-numeric: tabular-nums; white-space: nowrap; transition: background var(--dur); }
  .chip:hover { background: var(--surface-2); color: var(--text); }
  .chip .ring { display: grid; flex: none; }
  @media (max-width: 640px) { .chip, .pin, .bar :global(.ext) { display: none; } } /* extensions stay in the puzzle menu */
</style>
