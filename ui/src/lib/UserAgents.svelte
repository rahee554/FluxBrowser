<script lang="ts">
  import { app } from "./store.svelte";
  import { feat } from "./edition";
  import { leaveRow, send } from "./ipc.svelte";
  import type { SettingsPatch } from "./types";
  import { uaName } from "./uas";
  import UaSelect from "./UaSelect.svelte";

  const s = $derived(app.s.settings);
  const saved = $derived(s.user_agents ?? []), sites = $derived(s.site_user_agents ?? []);
  const set = (settings: SettingsPatch) => send({ cmd: "set_settings", settings });
  let site = $state(""), siteUa = $state(""), name = $state(""), ua = $state("");
  // Rust cleans the address up; a rule for the same site is replaced.
  function addSite() { if (site.trim() && siteUa) { set({ site_user_agents: [...sites, { site: site.trim(), ua: siteUa }] }); site = siteUa = ""; } }
  function addUa() { if (name.trim() && ua) { set({ user_agents: [...saved, { name: name.trim(), ua }] }); name = ua = ""; } }
</script>

<section data-k="ua user agent browser identity mobile iphone googlebot template"><h2>User agent</h2>
  <div class="set"><span class="tx"><span>In every tab</span><span class="note">What Flux tells sites it is. Some sites show another version for it. Reload an open page to get its other version.{#if feat("per_tab_ua")}{" "}For one tab only, right-click the tab.{/if}</span></span>
    <span class="w"><UaSelect label="User agent in every tab" value={s.user_agent ?? ""} onpick={(v) => set({ user_agent: v || null })} /></span></div>
  {#if s.user_agent}<div class="set"><code title={s.user_agent}>{s.user_agent}</code></div>{/if}
</section>

<section data-k="ua user agent site domain always url"><h2>User agent for single sites</h2>
  {#each sites as x (x.site)}
    <div class="set"><span class="tx"><b class="truncate">{x.site}</b><span class="note truncate" title={x.ua}>{uaName(x.ua, saved)}</span></span>
      <span class="w"><UaSelect label="User agent for {x.site}" value={x.ua} normal="Normal (remove)" onpick={(v) => set({ site_user_agents: v ? sites.map((y) => (y.site === x.site ? { ...y, ua: v } : y)) : sites.filter((y) => y.site !== x.site) })} /></span>
      <button class="btn" aria-label="Remove {x.site}" onclick={(e) => { leaveRow(e.currentTarget); set({ site_user_agents: sites.filter((y) => y.site !== x.site) }); }}>Remove</button></div>
  {/each}
  <form class="set wide" onsubmit={(e) => { e.preventDefault(); addSite(); }}><span class="tx"><span>Add a site</span><span class="note">Flux always opens it with this user agent. A domain includes its subdomains. Add a path for one part of a site.</span></span>
    <span class="line"><input class="field" bind:value={site} placeholder="example.com or example.com/shop" aria-label="Site" maxlength="300" spellcheck="false" />
      <UaSelect label="User agent for the site" value={siteUa} normal="Choose a user agent…" onpick={(v) => (siteUa = v)} />
      <button class="btn" type="submit" disabled={!site.trim() || !siteUa}>Add</button></span></form>
</section>

<section data-k="ua user agent saved own custom"><h2>Your own user agents</h2>
  {#each saved as x (x.name)}
    <div class="set"><span class="tx"><b class="truncate">{x.name}</b><span class="note truncate mono" title={x.ua}>{x.ua}</span></span><button class="btn" aria-label="Remove {x.name}" onclick={(e) => { leaveRow(e.currentTarget); set({ user_agents: saved.filter((y) => y.name !== x.name) }); }}>Remove</button></div>
  {/each}
  <form class="set wide" onsubmit={(e) => { e.preventDefault(); addUa(); }}><span class="tx"><span>Save one under a name</span><span class="note">It then appears in every list of user agents.</span></span>
    <span class="line"><input class="field name" bind:value={name} placeholder="Name" aria-label="Name" maxlength="40" /><input class="field mono" bind:value={ua} placeholder="Mozilla/5.0 …" aria-label="User agent text" maxlength="512" spellcheck="false" />
      <button class="btn" type="submit" disabled={!name.trim() || !ua.trim() || saved.length >= 20}>Save</button></span></form>
</section>

<style>
  section { margin-bottom: 24px; } h2 { margin: 0 0 8px; font-size: 13px; font-weight: 600; }
  .set { display: flex; align-items: center; gap: 16px; min-height: 52px; padding: 10px 16px; background: var(--surface); border: 1px solid var(--border); border-bottom-width: 0; }
  h2 + .set { border-radius: var(--radius) var(--radius) 0 0; }
  .set:last-child { border-bottom-width: 1px; border-bottom-left-radius: var(--radius); border-bottom-right-radius: var(--radius); }
  .wide { flex-direction: column; align-items: stretch; gap: 10px; }
  .tx { flex: 1; min-width: 0; display: grid; gap: 2px; } b { font-weight: 600; }
  .note { font-size: 12px; line-height: 1.4; color: var(--text-muted); } .mono { font-family: var(--mono); font-size: 11.5px; }
  code { font: 11.5px/1.5 var(--mono); color: var(--text-muted); overflow-wrap: anywhere; user-select: text; }
  .w { width: 210px; flex: none; } .line { display: flex; gap: 8px; align-items: start; } .line > input { flex: 1; min-width: 0; } .line .name { flex: 0 0 150px; }
</style>
