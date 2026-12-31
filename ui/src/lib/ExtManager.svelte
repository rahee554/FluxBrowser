<script lang="ts">
  import { app, newTab } from "./store.svelte";
  import { menuAt } from "./ui.svelte";
  import { extItems } from "./actions";
  import { send } from "./ipc.svelte";
  import { dev, feat } from "./edition";
  import { COMPAT } from "./extcompat";
  import type { ExtInfo, ExtIsolated } from "./types";
  import { isLocked } from "./profiles.svelte";
  import Icon from "./Icon.svelte";

  let input = $state("");
  let open = $state<string | null>(null);
  const exts = $derived(app.s.extensions ?? []);
  const accounts = $derived(app.s.sessions.filter((s) => !s.temporary && !isLocked(s)));
  function add() { const v = input.trim(); if (v) { send({ cmd: "ext_install_store", input: v }); input = ""; } }
  const SRC = { store: "Chrome Web Store", file: "from a file", unpacked: "from a folder" } as const;
  /** What starts it in an isolated session by itself. */
  const WAKES = { everywhere: "It works on every page, so it runs in every isolated session. Each one starts its own copy, which uses memory.", logins: "Starts in a session when one of its pages asks you to sign in, or when you click its button.", sites: "Starts in a session when you open a site it is made for, or when you click its button.", click: "Starts in a session after you click its button there." };
  // This is already the page to manage them.
  const more = (e: ExtInfo) => extItems(e).filter((i) => i.label !== "Manage extensions");
</script>

<div class="acts">
  <button class="btn primary" onclick={() => newTab("https://chromewebstore.google.com/")}>Open Chrome Web Store</button>
  <button class="btn" onclick={() => send({ cmd: "ext_install_file", path: null })}>Install from file…</button>
  {#if feat("load_unpacked_extensions")}<button class="btn" onclick={() => send({ cmd: "ext_load_unpacked", path: null })}>Load unpacked…</button>{/if}
  <button class="btn" disabled={!exts.some((e) => e.source === "store")} onclick={() => send({ cmd: "ext_update" })}>Check for updates</button>
</div>
<form class="link" onsubmit={(e) => { e.preventDefault(); add(); }}>
  <input class="field" placeholder="Or paste a Chrome Web Store link or ID" aria-label="Chrome Web Store link or ID" bind:value={input} />
  <button class="btn" type="submit" disabled={!input.trim()}>Add</button>
</form>

{#if !exts.length}
  <div class="none"><Icon name="puzzle" size={32} /><p>No extensions yet.</p></div>
{:else}
  <ul>
    {#each exts as e (e.id)}
      <li>
        <div class="top">
          {#if e.icon}<img src={e.icon} class:dim={!e.enabled} alt="" width="32" height="32" />{:else}<span class="ph">{e.name.slice(0, 1).toUpperCase()}</span>{/if}
          <div class="nm"><b class="truncate">{e.name}</b><span class="muted meta">{e.version}, {SRC[e.source]}</span></div>
          <button class="icon-btn" aria-label="More for {e.name}" title="More" aria-haspopup="menu" onclick={(ev) => menuAt(ev.currentTarget, more(e))}><Icon name="more" /></button>
          <button class="swt" role="switch" aria-checked={e.enabled} aria-label="{e.name} on" onclick={() => send({ cmd: "ext_set_enabled", id: e.id, enabled: !e.enabled })}><i></i></button>
        </div>
        {#if e.description}<p class="muted">{e.description}</p>{/if}
        {#if e.compat !== "full" || dev.on || feat("isolated_accounts")}
          <button class="det" aria-expanded={open === e.id} onclick={() => (open = open === e.id ? null : e.id)}>
            {#if e.compat !== "full"}<span class={e.compat}><Icon name="warn" size={14} /></span>{/if}{COMPAT[e.compat]}<Icon name={open === e.id ? "up" : "down"} size={14} /></button>
          {#if open === e.id}
            {#if e.reasons.length}<ul class="why">{#each e.reasons as r}<li>{r}</li>{/each}</ul>{/if}
            {#if feat("isolated_accounts") && e.enabled}
              <label class="iso"><span>In isolated tabs<span class="muted">{e.isolated === "needed" ? WAKES[e.wakes] : e.isolated === "always" ? "Runs in every isolated session. Each one starts its own copy, which uses memory." : "Starts in a session after you click its button there."}</span></span>
                <select class="field" value={e.isolated} onchange={(ev) => send({ cmd: "ext_set_isolated", id: e.id, mode: ev.currentTarget.value as ExtIsolated })}><option value="needed">When it is needed</option><option value="always">Always</option><option value="click">When I click it</option></select></label>
            {/if}
            {#if feat("isolated_accounts") && accounts.length > 1}
              <fieldset disabled={!e.enabled}><legend>Sessions it works in</legend>
                {#each accounts as s (s.id)}<label><input type="checkbox" checked={!e.off_sessions.includes(s.id) && !e.waiting.includes(s.id)} onchange={(ev) => send({ cmd: "ext_set_session", id: e.id, session_id: s.id, enabled: ev.currentTarget.checked })} /><i style:background={s.color ?? "var(--dot-neutral)"}></i>{s.name}{#if e.waiting.includes(s.id)}<span class="muted">not started yet</span>{/if}</label>{/each}
              </fieldset>
            {/if}
          {/if}
        {/if}
      </li>
    {/each}
  </ul>
{/if}

<style>
  .acts, .link { display: flex; gap: 8px; flex-wrap: wrap; margin-bottom: 12px; }
  .link { margin-bottom: 20px; }
  .link .field { flex: 1; }
  .none { display: grid; justify-items: center; gap: 4px; padding: 40px 0; color: var(--text-muted); }
  ul { list-style: none; margin: 0; padding: 0; display: grid; gap: 10px; }
  ul:not(.why) > li { padding: 14px 16px; background: var(--surface); border: 1px solid var(--border); border-radius: var(--radius); }
  .top { display: flex; align-items: center; gap: 12px; }
  img { border-radius: 6px; } .dim { opacity: 0.5; filter: grayscale(1); }
  .nm { flex: 1; min-width: 0; display: grid; } .meta { font-size: 12px; }
  .ph { width: 32px; height: 32px; display: grid; place-items: center; border-radius: 6px; background: var(--surface-3); font-weight: 600; }
  p { margin: 10px 0 0; line-height: 1.45; }
  .iso { display: flex; align-items: center; gap: 12px; margin-top: 10px; } .iso > span { flex: 1; display: grid; gap: 2px; } .iso .muted { font-size: 12px; line-height: 1.4; } .iso select { width: 180px; flex: none; }
  .det { display: flex; align-items: center; gap: 6px; height: 26px; margin-top: 8px; font-size: 12px; color: var(--text-muted); border-radius: var(--radius-sm); }
  .det:hover { color: var(--text); }
  .det span { display: grid; } .partial { color: var(--warn); } .limited { color: var(--danger); }
  .why { gap: 4px; margin: 4px 0 0; padding-left: 20px; list-style: disc; font-size: 12px; color: var(--text-muted); }
  fieldset { border: 0; margin: 10px 0 0; padding: 0; display: grid; gap: 6px; } legend { font-size: 12px; font-weight: 600; margin-bottom: 6px; }
  fieldset label { display: flex; align-items: center; gap: 8px; } fieldset i { width: 8px; height: 8px; border-radius: 50%; }
</style>
