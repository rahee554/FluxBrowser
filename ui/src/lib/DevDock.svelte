<script lang="ts">
  import { app, activeTab } from "./store.svelte";
  import { dock, persistDock, toggleDock, type DockTab } from "./dock.net.svelte";
  import { runShortcut } from "./shortcuts";
  import { feat } from "./edition";
  import { openSettings } from "./store.svelte";
  import { tools } from "./tools.svelte";
  import Icon from "./Icon.svelte";
  import ApiPanel from "./ApiPanel.svelte";
  import { menuAt } from "./ui.svelte";
  import InterceptPanel from "./InterceptPanel.svelte";
  import RulesPanel from "./RulesPanel.svelte";
  import ConditionsPanel from "./ConditionsPanel.svelte";
  import CookiesPanel from "./CookiesPanel.svelte";
  import ScriptsPanel from "./ScriptsPanel.svelte";
  import CheckPanel from "./CheckPanel.svelte";
  import ServersPanel from "./ServersPanel.svelte";
  import AgentsPanel from "./AgentsPanel.svelte";
  import AskPanel from "./AskPanel.svelte";
  import MomentPanel from "./MomentPanel.svelte";
  import PointsPanel from "./PointsPanel.svelte";

  const tab = $derived(activeTab(app.s));
  const ALL = [
    { id: "agents", label: "Agents", key: "agent_control" }, { id: "ask", label: "Point and ask", key: "page_tools" }, { id: "moment", label: "What happened", key: "page_tools" }, { id: "check", label: "Page check", key: "page_tools" }, { id: "points", label: "Save points", key: "page_tools" },
    { id: "api", label: "API client", key: "api_client" }, { id: "intercept", label: "Interceptor", key: "interceptor" }, { id: "rules", label: "Request rules", key: "request_rules" }, { id: "conditions", label: "Conditions", key: "network_console_panels" }, { id: "cookies", label: "Cookies", key: "cookie_tools" },
    { id: "scripts", label: "Scripts", key: "page_tools" }, { id: "servers", label: "Servers", key: "page_tools" },
  ] as const;
  // Only the tools that are switched on.
  const TABS = $derived<{ id: DockTab; label: string }[]>(ALL.filter((t) => feat(t.key)));
  $effect(() => { if (TABS.length && !TABS.some((t) => t.id === dock.tab)) dock.tab = TABS[0].id; });
  const MIN = 160;

  function drag(e: PointerEvent) {
    const el = e.currentTarget as HTMLElement;
    el.setPointerCapture(e.pointerId);
    const move = (ev: PointerEvent) => {
      if (dock.pos === "bottom") dock.h = Math.max(MIN, Math.min(window.innerHeight - 200, window.innerHeight - ev.clientY));
      else dock.w = Math.max(280, Math.min(window.innerWidth - 300, window.innerWidth - ev.clientX));
    };
    const up = () => { el.removeEventListener("pointermove", move); el.removeEventListener("pointerup", up); persistDock(); };
    el.addEventListener("pointermove", move); el.addEventListener("pointerup", up);
  }
  function key(e: KeyboardEvent) {
    const d = e.key === "ArrowUp" || e.key === "ArrowLeft" ? 24 : e.key === "ArrowDown" || e.key === "ArrowRight" ? -24 : 0;
    if (!d) return;
    e.preventDefault();
    if (dock.pos === "bottom") dock.h = Math.max(MIN, dock.h + d); else dock.w = Math.max(280, dock.w + d);
    persistDock();
  }
  function tabKey(e: KeyboardEvent) {
    const i = TABS.findIndex((t) => t.id === dock.tab), n = e.key === "ArrowRight" ? i + 1 : e.key === "ArrowLeft" ? i - 1 : -1;
    if (n < 0) return;
    dock.tab = TABS[(n + TABS.length) % TABS.length].id;
    queueMicrotask(() => document.getElementById("dk-" + dock.tab)?.focus());
  }
  const setPos = () => { dock.pos = dock.pos === "bottom" ? "right" : "bottom"; persistDock(); };
  // Tabs without room go into the menu behind "»".
  let strip: HTMLElement | undefined = $state(), hidden = $state(false);
  const fit = () => { hidden = !!strip && strip.scrollWidth > strip.clientWidth + 1; };
  $effect(() => { if (!strip) return; void TABS; fit(); const ro = new ResizeObserver(fit); ro.observe(strip); return () => ro.disconnect(); });
  $effect(() => { void dock.pos; void hidden; document.getElementById(`dk-${dock.tab}`)?.scrollIntoView({ block: "nearest", inline: hidden ? "center" : "nearest" }); });
</script>

<section class="dock {dock.pos}" aria-label="Developer dock" style={dock.pos === "bottom" ? `height:${dock.h}px` : `width:${dock.w}px`}>
  <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
  <div class="grip" role="separator" tabindex="0" aria-orientation={dock.pos === "bottom" ? "horizontal" : "vertical"}
    aria-label="Resize developer dock" onpointerdown={drag} onkeydown={key}></div>
  <header>
    <div class="tabs" role="tablist" aria-label="Developer tools" tabindex="-1" onkeydown={tabKey} class:cut={hidden} bind:this={strip}>
      {#each TABS as t}
        <button id="dk-{t.id}" role="tab" aria-selected={dock.tab === t.id} aria-controls="dk-panel" tabindex={dock.tab === t.id ? 0 : -1}
          class:on={dock.tab === t.id} onclick={() => (dock.tab = t.id)}>{t.label}{#if t.id === "conditions" && tab?.net_conditions_active}<i class="cd"></i>{/if}{#if t.id === "intercept" && tab?.net_held != null}<span class="n" class:zero={!tab.net_held}>{tab.net_held || "on"}</span>{/if}{#if t.id === "moment" && tools.moment?.on && tools.moment.tab_id === tab?.id}<i class="cd rec"></i>{/if}</button>
      {/each}
    </div>
    {#if hidden}<button class="icon-btn" aria-label="All tools" title="All tools" aria-haspopup="menu" onclick={(e) => menuAt(e.currentTarget, TABS.map((t) => ({ label: t.label, checked: dock.tab === t.id ? true : undefined, run: () => (dock.tab = t.id) })))}><Icon name="all" size={15} /></button>{/if}
    <span class="sp"></span>
    <!-- Elements, Network, Console and the rest are WebView2's own DevTools. -->
    {#if feat("devtools_shortcut")}<button class="btn quiet" title="Elements, Network, Console (F12)" onclick={() => runShortcut("devtools")}>{dock.pos === "right" ? "DevTools" : "Open DevTools"}</button>{/if}
    <button class="icon-btn" aria-label="Dock to {dock.pos === 'bottom' ? 'right' : 'bottom'}" title="Dock to {dock.pos === 'bottom' ? 'right' : 'bottom'}" onclick={setPos}><Icon name={dock.pos === "bottom" ? "dockr" : "dock"} size={16} /></button>
    <button class="icon-btn" aria-label="Close dock (Ctrl+Shift+E)" title="Close (Ctrl+Shift+E)" onclick={() => toggleDock(false)}><Icon name="x" size={16} /></button>
  </header>
  <div class="panel" id="dk-panel" role="tabpanel" aria-labelledby="dk-{dock.tab}">
    {#if !TABS.length}
      <p class="empty">The tools of the dock are switched off. <button class="btn" onclick={() => openSettings("Developer")}>Developer settings</button></p>
    {:else if dock.tab === "api"}<ApiPanel {tab} />
    {:else if !tab}
      <p class="empty">Open a tab to inspect it.</p>
    {:else if dock.tab === "intercept"}{#key tab.id}<InterceptPanel {tab} />{/key}
    {:else if dock.tab === "rules"}<RulesPanel {tab} />
    {:else if dock.tab === "conditions"}<ConditionsPanel {tab} />
    {:else if dock.tab === "scripts"}<ScriptsPanel {tab} />
    {:else if dock.tab === "check"}{#key tab.id}<CheckPanel {tab} />{/key}
    {:else if dock.tab === "servers"}<ServersPanel />
    {:else if dock.tab === "agents"}<AgentsPanel />
    {:else if dock.tab === "ask"}{#key tab.id}<AskPanel {tab} />{/key}
    {:else if dock.tab === "moment"}{#key tab.id}<MomentPanel {tab} />{/key}
    {:else if dock.tab === "points"}<PointsPanel {tab} />
    {:else}<CookiesPanel {tab} />{/if}
  </div>
</section>

<style>
  .dock { position: relative; flex: none; display: flex; flex-direction: column; min-width: 0; min-height: 0; background: var(--bar); }
  .dock.bottom { border-top: 1px solid var(--border-strong); }
  .dock.right { border-left: 1px solid var(--border-strong); }
  .grip { position: absolute; z-index: 5; }
  .bottom .grip { left: 0; right: 0; top: -3px; height: 6px; cursor: ns-resize; }
  .right .grip { top: 0; bottom: 0; left: -3px; width: 6px; cursor: ew-resize; }
  .grip:hover, .grip:focus-visible { background: var(--accent-soft); box-shadow: none; }
  header { display: flex; align-items: center; height: 36px; padding: 0 6px; border-bottom: 1px solid var(--border); flex: none; }
  .tabs { display: flex; gap: 2px; min-width: 0; overflow-x: auto; overflow-y: hidden; scrollbar-width: none; height: 36px; align-items: center; }
  .tabs.cut { mask-image: linear-gradient(to right, #000 calc(100% - 24px), transparent); }
  .dock.right .tabs button { padding: 0 7px; } .tabs button { flex: none; } header > :global(.btn), header > :global(.icon-btn) { flex: none; }
  .dock.right header > :global(.btn) { padding: 0 8px; }
  .tabs button { position: relative; height: 28px; padding: 0 10px; border-radius: var(--radius-sm); color: var(--text-muted); font-size: 12px; transition: background var(--dur), color var(--dur); }
  .tabs button:hover { background: var(--surface-2); color: var(--text); }
  .tabs button.on { color: var(--text); background: var(--surface-2); }
  .tabs button.on::after { content: ""; position: absolute; left: 10px; right: 10px; bottom: -4px; height: 2px; border-radius: 2px; background: var(--accent); }
  .cd { display: inline-block; width: 5px; height: 5px; margin-left: 5px; vertical-align: 2px; border-radius: 50%; background: var(--warn); } .cd.rec { background: var(--danger); }
  .n { margin-left: 6px; padding: 0 6px; border-radius: var(--r-full); background: var(--warn); color: var(--bg); font-size: 11px; font-weight: 600; line-height: 16px; display: inline-block; } .n.zero { background: var(--accent-soft); color: var(--accent); }
  .sp { flex: 1; }
  .panel { flex: 1; min-height: 0; display: flex; flex-direction: column; position: relative; }
  .empty { margin: auto; color: var(--text-faint); }
</style>
