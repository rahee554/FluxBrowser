<script lang="ts">
  import { acct } from "./edition";
  import { app, activeTab, sessionOf, openSettings } from "./store.svelte";
  import { ui } from "./ui.svelte";
  import { cutout, send } from "./ipc.svelte";
  import Icon from "./Icon.svelte";

  const tab = $derived(activeTab(app.s));
  const host = $derived.by(() => { try { const u = new URL(tab?.url ?? ""); return /^https?:$/.test(u.protocol) ? u.hostname : ""; } catch { return ""; } });
  const down = $derived(app.s.shield_sites_disabled ?? []);
  const siteDown = $derived(!!host && down.some((h) => host === h || host.endsWith("." + h)));
  const sess = $derived(tab ? sessionOf(app.s, tab.session_id) : undefined);
  const globalOn = $derived(app.s.settings.shields?.enabled ?? true);
  const cosmetic = $derived(app.s.settings.shields?.cosmetic ?? true);
  const on = $derived(sess?.shields ?? globalOn);
  const blocked = $derived(tab?.shield_blocked ?? app.s.shield_stats?.per_tab[tab?.id ?? ""] ?? 0);
  const total = $derived(app.s.shield_stats?.total_blocked ?? 0);
  const active = $derived(on && !siteDown);
  const n = (v: number) => (v > 999 ? "999+" : String(v));
  let wrap: HTMLElement | undefined = $state();
  let btn: HTMLElement | undefined = $state();
  const close = () => (ui.shieldPop = false);
</script>

<svelte:window onkeydown={(e) => { if (e.key === "Escape" && ui.shieldPop) { close(); btn?.focus(); } }} onpointerdown={(e) => { if (ui.shieldPop && !wrap?.contains(e.target as Node)) close(); }} onblur={() => window.ipc && ui.shieldPop && close()} />
<div class="wrap" bind:this={wrap}>
  <button bind:this={btn} class="icon-btn sh" class:off={!active} aria-haspopup="dialog" aria-expanded={ui.shieldPop} disabled={!host}
    aria-label="Shields{active ? "" : " (off)"}, {blocked} blocked" title="Shields: {blocked} blocked on this page" onclick={() => (ui.shieldPop = !ui.shieldPop)}>
    <Icon name="shield" size={16} />
    {#if active && blocked > 0}<span class="badge">{n(blocked)}</span>{/if}
  </button>
  {#if ui.shieldPop}
    <div class="pop popup" use:cutout role="dialog" aria-label="Shields">
      <div class="hd"><Icon name="shield" size={15} /><b>Shields</b></div>
      {#if host}
        <div class="row">
          <div class="grow"><div class="host truncate">{host}</div><div class="muted sub">{siteDown ? "Off" : "On"} for this site</div></div>
          <button class="swt" role="switch" aria-checked={!siteDown} aria-label="Shields for {host}" onclick={() => send({ cmd: "shield_site", host, enabled: siteDown })}><i></i></button>
        </div>
      {:else}<p class="muted sub">Shields apply to http and https pages.</p>{/if}
      <div class="row">
        <div class="grow"><div class="host">Ad blocking</div><div class="muted sub">Blocks ads and trackers in every tab</div></div>
        <button class="swt" role="switch" aria-checked={globalOn} aria-label="Ad blocking" onclick={() => send({ cmd: "set_settings", settings: { shields: { enabled: !globalOn } } })}><i></i></button>
      </div>
      <div class="row">
        <div class="grow"><div class="host">Hide empty ad spaces</div><div class="muted sub">Removes the gaps blocked ads leave</div></div>
        <button class="swt" role="switch" aria-checked={cosmetic} aria-label="Hide empty ad spaces" disabled={!globalOn} onclick={() => send({ cmd: "set_settings", settings: { shields: { cosmetic: !cosmetic } } })}><i></i></button>
      </div>
      {#if !globalOn || sess?.shields === false}
        <p class="warn sub">Shields are off {sess?.shields === false ? `for ${acct} “${sess.name}”` : "everywhere"}.</p>
      {/if}
      <dl>
        <dt>Blocked on this page</dt><dd>{blocked.toLocaleString()}</dd>
        <dt>Blocked since Flux started</dt><dd>{total.toLocaleString()}</dd>
      </dl>
      <p class="muted sub">Changes apply when the page reloads.</p>
      <button class="link" onclick={() => { close(); openSettings("Privacy and security"); }}>Privacy settings</button>
    </div>
  {/if}
</div>

<style>
  .wrap { position: relative; margin-left: 2px; }
  .sh { position: relative; }
  .sh.off { color: var(--text-faint); }
  .badge { position: absolute; top: -1px; right: -4px; min-width: 14px; height: 14px; padding: 0 3px; border-radius: 7px; background: var(--accent); color: var(--on-accent); font-size: 10px; line-height: 14px; font-weight: 600; text-align: center; font-variant-numeric: tabular-nums; }
  .pop { position: absolute; right: 0; top: calc(100% + 6px); z-index: 91; width: 300px; padding: 12px 14px; }
  .hd { display: flex; align-items: center; gap: 6px; margin-bottom: 10px; }
  .row { display: flex; align-items: center; gap: 10px; padding: 8px 0; border-top: 1px solid var(--border); }
  .grow { flex: 1; min-width: 0; }
  .host { font-weight: 600; }
  .sub { font-size: 12px; margin: 2px 0 0; line-height: 1.4; }
  .warn { color: var(--warn); }
  dl { display: grid; grid-template-columns: 1fr auto; gap: 6px 12px; margin: 6px 0 4px; padding-top: 10px; border-top: 1px solid var(--border); font-size: 12.5px; }
  dt { color: var(--text-muted); } dd { margin: 0; font-variant-numeric: tabular-nums; font-weight: 600; }
  .link { margin-top: 8px; color: var(--accent); font-size: 12.5px; }
  .link:hover { text-decoration: underline; }
</style>
