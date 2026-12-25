<script lang="ts">
  import { app, activeTab, isChromePage, openSettings, sessionOf } from "./store.svelte";
  import { ui, toggleSidebar } from "./ui.svelte";
  import { cutout, send } from "./ipc.svelte";
  import { dock } from "./dock.svelte";
  import { dev, feat, FEATURES } from "./edition";
  import { hint, runShortcut } from "./shortcuts";
  import { openIsolated } from "./actions";
  import Icon from "./Icon.svelte";

  // The Dev button in the tab strip and its panel: open a tool, or switch each feature on or off.
  let open = $state(false);
  let wrap: HTMLElement | undefined = $state();
  let btn: HTMLElement | undefined = $state();
  const tab = $derived(activeTab(app.s));
  const web = $derived(!!tab && !isChromePage(tab.url));
  const sess = $derived(tab && sessionOf(app.s, tab.session_id));
  const agent = $derived(app.s.agent);
  const close = (back = false) => { open = false; if (back) btn?.focus(); };
  const tools = $derived([
    ...(feat("devtools_shortcut") ? [{ id: "devtools", label: "DevTools", icon: "code", on: false, off: !web }] : []),
    ...(feat("responsive_toolbar") ? [{ id: "device_mode", label: "Device", icon: "device", on: ui.device, off: !web }] : []),
    ...(feat("dock") ? [{ id: "toggle_dock", label: "Dock", icon: "dock", on: dock.open, off: false }] : []),
    { id: "toggle_sidebar", label: "Sidebar", icon: "sidebar", on: ui.sidebar, off: false },
  ]);
  const label = $derived(agent?.active ? "Developer Mode. An agent is using Flux now" : agent ? "Developer Mode. Agent control is on" : "Developer Mode");
  // The first control takes the keyboard when the panel opens.
  const first = (el: HTMLElement) => el.querySelector<HTMLElement>("button")?.focus({ preventScroll: true });
</script>

<svelte:window onkeydown={(e) => { if (e.key === "Escape" && open) { e.preventDefault(); close(true); } }} onpointerdown={(e) => { if (open && !wrap?.contains(e.target as Node)) close(); }} onblur={() => window.ipc && open && close()} />
<div class="wrap" bind:this={wrap}>
  <button bind:this={btn} class="devb" class:live={agent?.active} aria-label={label} title={label} aria-haspopup="dialog" aria-expanded={open} onclick={() => (open = !open)}>
    <Icon name={agent?.active ? "agent" : "code"} size={14} /><span>{agent?.active ? "Agent" : "Dev"}</span>{#if agent}<i class="dot"></i>{/if}
  </button>
  {#if open}
    <div class="pop popup" use:cutout use:first role="dialog" aria-label="Developer Mode">
      <label class="hd"><b>Developer Mode</b>
        <button class="swt" role="switch" aria-checked={dev.on} aria-label="Developer Mode" onclick={() => { close(); send({ cmd: "set_settings", settings: { developer_mode: false } }); }}><i></i></button></label>
      <div class="tools">
        {#each tools as t (t.id)}
          <button class:on={t.on} aria-pressed={t.id === "devtools" ? undefined : t.on} disabled={t.off} title={hint(t.id) || undefined}
            onclick={() => { close(); if (t.id === "toggle_sidebar") toggleSidebar(); else runShortcut(t.id); }}><Icon name={t.icon} size={18} />{t.label}</button>
        {/each}
      </div>
      {#if feat("isolated_accounts")}
        <div class="sess">
          <p><i style:background={sess?.color ?? "var(--dot-neutral)"}></i><span class="truncate" title="Cookies, storage and sign-ins of this tab">This tab: {sess?.name ?? "no session"}</span></p>
          <div><button onclick={() => { close(); send({ cmd: "new_tab", mode: "isolated" }); }}><Icon name="plus-session" size={15} />New isolated tab</button>
            <button disabled={!web} title="Open this page again without its cookies and sign-ins" onclick={() => { close(); if (tab) openIsolated(tab); }}><Icon name="copy" size={15} />This page, isolated</button></div>
        </div>
      {/if}
      <div class="list">
        {#each FEATURES as f (f.key)}
          {@const on = feat(f.key)}
          <label title={f.note}><span>{f.label}</span>
            <button class="swt" role="switch" aria-checked={on} aria-label={f.label} onclick={() => send({ cmd: "set_settings", settings: { developer: { [f.key]: !on } } })}><i></i></button></label>
        {/each}
      </div>
      <button class="more" onclick={() => { close(); openSettings("Developer"); }}>{feat("agent_control") ? "Developer settings and agent setup" : "Developer settings"}<Icon name="right" size={14} /></button>
    </div>
  {/if}
</div>

<style>
  .wrap { position: relative; align-self: center; margin: 0 8px; }
  .devb { display: flex; align-items: center; gap: 5px; height: 24px; padding: 0 9px 0 7px; border-radius: var(--r-full); font-size: 12px; font-weight: 600; color: var(--accent); background: var(--accent-soft); transition: background var(--dur), color var(--dur); }
  .devb:hover, .devb[aria-expanded="true"] { background: color-mix(in srgb, var(--accent) 24%, transparent); }
  .devb.live, .devb.live:hover { background: var(--accent); color: var(--on-accent); }
  .dot { width: 6px; height: 6px; border-radius: 50%; background: currentColor; }
  .live .dot { animation: beat 1.2s var(--ease-in-out) infinite alternate; }
  @keyframes beat { to { opacity: 0.25; } }
  @media (prefers-reduced-motion: reduce) { .live .dot { animation: none; } }
  .pop { position: absolute; right: 0; top: calc(100% + 6px); z-index: 91; width: 296px; padding: 6px; }
  .hd { display: flex; align-items: center; justify-content: space-between; padding: 6px 10px 10px; font-size: 13px; }
  .tools { display: grid; grid-auto-flow: column; grid-auto-columns: 1fr; gap: 4px; padding: 0 4px 8px; }
  .tools button { display: grid; justify-items: center; gap: 5px; padding: 9px 2px 8px; border-radius: var(--radius-sm); background: var(--surface-2); color: var(--text-muted); font-size: 11.5px; transition: background var(--dur), color var(--dur); }
  .tools button:hover:not(:disabled) { background: var(--surface-3); color: var(--text); }
  .tools button.on { background: var(--accent-soft); color: var(--accent); }
  .tools button:disabled { opacity: 0.45; }
  .sess { padding: 8px 4px; border-top: 1px solid var(--border); }
  .sess p { display: flex; align-items: center; gap: 8px; margin: 0 0 7px; padding: 0 6px; font-size: 12.5px; }
  .sess i { flex: none; width: 8px; height: 8px; border-radius: 50%; }
  .sess div { display: grid; grid-template-columns: 1fr 1fr; gap: 4px; }
  .sess button { display: flex; align-items: center; justify-content: center; gap: 6px; height: 30px; border-radius: var(--radius-sm); background: var(--surface-2); color: var(--text-muted); font-size: 11.5px; transition: background var(--dur), color var(--dur); }
  .sess button:hover:not(:disabled) { background: var(--surface-3); color: var(--text); }
  .sess button:disabled { opacity: 0.45; }
  .list { padding: 4px 0; border-top: 1px solid var(--border); border-bottom: 1px solid var(--border); max-height: calc(100vh - 320px); min-height: 96px; overflow-y: auto; }
  .list label { display: flex; align-items: center; justify-content: space-between; height: 32px; padding: 0 10px; border-radius: var(--radius-sm); }
  .list label:hover { background: var(--surface-2); }
  .more { display: flex; align-items: center; justify-content: space-between; width: 100%; height: 32px; margin-top: 4px; padding: 0 10px; border-radius: var(--radius-sm); color: var(--text-muted); }
  .more:hover { background: var(--surface-2); color: var(--text); }
</style>
