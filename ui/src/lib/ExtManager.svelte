<script lang="ts">
  import { app, newTab } from "./store.svelte";
  import { menuAt } from "./ui.svelte";
  import { copyExt, copyTargets, extItems, revokeExt } from "./actions";
  import { send } from "./ipc.svelte";
  import { feat } from "./edition";
  import { COMPAT } from "./extcompat";
  import type { ExtInfo, ExtIsolated, Session } from "./types";
  import { isLocked } from "./profiles.svelte";
  import Icon from "./Icon.svelte";

  let input = $state("");
  let open = $state<string | null>(null);
  const exts = $derived(app.s.extensions ?? []);
  const accounts = $derived(app.s.sessions.filter((s) => !s.temporary && !s.home && !isLocked(s)));
  const targets = $derived(copyTargets().map((s) => s.id));
  const share = $derived(!!app.s.settings.ext_share);
  function add() { const v = input.trim(); if (v) { send({ cmd: "ext_install_store", input: v }); input = ""; } }
  const SRC = { store: "Chrome Web Store", file: "from a file", unpacked: "from a folder" } as const;
  /** What starts it in an isolated session by itself. */
  const WAKES = { everywhere: "It works on every page, so it runs in every profile and isolated session. Each one starts its own copy, which uses memory.", logins: "Starts when a page there asks you to sign in, or when you click its button. Until then it uses no memory.", sites: "Starts when you open a site there that it is made for, or when you click its button. Until then it uses no memory.", click: "Starts after you click its button there. Until then it uses no memory." };
  /** Another website for it, as typed. Rust cuts an address down to its website and says when it is none. */
  function addSite(e: ExtInfo, form: HTMLFormElement) {
    const f = form.elements[0] as HTMLInputElement, v = f.value.split(/[\s,]+/).filter(Boolean);
    if (v.length) { send({ cmd: "ext_set_sites", id: e.id, sites: [...e.sites, ...v] }); f.value = ""; }
  }
  /** In a profile it may run unless it is unticked; an isolated session gets it once something there calls for it. */
  const on = (e: ExtInfo, s: Session) => !e.off_sessions.includes(s.id) && (!!s.space || !e.waiting.includes(s.id));
  const keyed = $derived(exts.filter((e) => e.enabled && e.shortcuts.length));
  let asks = $state("");
  const ask = (id: string) => { asks = id; send({ cmd: "ext_ask_key", on: !!id }); };
  const KEYS: Record<string, string> = { ArrowLeft: "Left", ArrowRight: "Right", ArrowUp: "Up", ArrowDown: "Down", Comma: "Comma", Period: "Period", Home: "Home", End: "End", PageUp: "PageUp", PageDown: "PageDown", Space: "Space", Insert: "Insert", Delete: "Delete" };
  /** The keys that were pressed for a shortcut. Rust says when they cannot be used. Tab, Enter and Escape work as ever. */
  function pressed(ev: KeyboardEvent, id: string, name: string) {
    if (ev.key === "Escape") { ev.preventDefault(); ev.stopPropagation(); return ask(""); }
    if (!ev.ctrlKey && !ev.altKey) return;
    ev.preventDefault(); ev.stopPropagation();
    const k = KEYS[ev.code] ?? /^(?:Key|Digit)(.)$/.exec(ev.code)?.[1];
    if (!k) return;
    send({ cmd: "ext_set_key", id, name, key: (ev.ctrlKey ? "Ctrl+" : "") + (ev.altKey ? "Alt+" : "") + (ev.shiftKey ? "Shift+" : "") + k });
    ask("");
  }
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

{#if exts.length && targets.length}
  <div class="share"><span>Copy from Main<span class="muted">Lets an extension take its sign-in and settings from Main into another profile or session, so you set it up once. This switch copies nothing yet: go to the other profile, right-click the extension and choose “Copy sign-in and settings from Main…”.</span></span>
    <button class="swt" role="switch" aria-checked={share} aria-label="Copy from Main" onclick={() => send({ cmd: "set_settings", settings: { ext_share: !share } })}><i></i></button></div>
{/if}

{#if !exts.length}
  <div class="none"><Icon name="puzzle" size={32} /><p>No extensions yet.</p></div>
{:else}
  <ul>
    {#each exts as e (e.id)}
      <li>
        <div class="top">
          {#if e.icon}<img src={e.icon} class:dim={!e.enabled} alt="" width="32" height="32" />{:else}<span class="ph">{e.name.slice(0, 1).toUpperCase()}</span>{/if}
          <div class="nm"><b class="truncate">{e.name}</b><span class="muted meta">{e.version}, {SRC[e.source]}</span></div>
          <button class="icon-btn" aria-label="Reload {e.name}" title="Reload" disabled={!e.enabled} onclick={() => send({ cmd: "ext_reload", id: e.id })}><Icon name="reload" /></button>
          <button class="icon-btn" aria-label="More for {e.name}" title="More" aria-haspopup="menu" onclick={(ev) => menuAt(ev.currentTarget, more(e))}><Icon name="more" /></button>
          <button class="swt" role="switch" aria-checked={e.enabled} aria-label="{e.name} on" onclick={() => send({ cmd: "ext_set_enabled", id: e.id, enabled: !e.enabled })}><i></i></button>
        </div>
        {#if e.description}<p class="muted">{e.description}</p>{/if}
          <button class="det" aria-expanded={open === e.id} onclick={() => (open = open === e.id ? null : e.id)}>
            {#if e.compat !== "full"}<span class={e.compat}><Icon name="warn" size={14} /></span>{/if}{e.compat === "full" ? "Where it works" : COMPAT[e.compat]}{#if e.sites.length}<span class="muted truncate">Only on {e.sites.join(", ")}</span>{/if}<Icon name={open === e.id ? "up" : "down"} size={14} /></button>
          {#if open === e.id}
            {#if e.reasons.length}<ul class="why">{#each e.reasons as r}<li>{r}</li>{/each}</ul>{/if}
            <div class="sites" role="group" aria-label="Websites {e.name} works on">
              <span>Websites<span class="muted">{e.sites.length ? "It runs only while one of these is open, and stops two minutes after the last one is closed. That gives its memory back." + (e.source === "unpacked" ? " It comes from a folder of yours, which Flux does not change: while it runs, it reaches other websites too." : "") : "It works on every website. Add one to keep it to that one, and to run it only while it is open."}</span></span>
              {#if e.sites.length}<div class="chips">{#each e.sites as s (s)}<span class="chip">{s}<button aria-label="Remove {s}" title="Remove" onclick={() => send({ cmd: "ext_set_sites", id: e.id, sites: e.sites.filter((x) => x !== s) })}><Icon name="x" size={12} /></button></span>{/each}</div>{/if}
              <form onsubmit={(ev) => { ev.preventDefault(); addSite(e, ev.currentTarget); }}><input class="field" placeholder="example.com" aria-label="Another website for {e.name}" spellcheck="false" autocomplete="off" /><button class="btn" type="submit">Add</button></form>
            </div>
            {#if e.enabled && (feat("isolated_accounts") || accounts.length > 1)}
              <label class="iso"><span>In profiles and isolated tabs<span class="muted">{e.isolated === "needed" ? (e.sites.length ? "Starts when one of its websites is open there." : WAKES[e.wakes]) : e.isolated === "always" ? "Runs in every profile and isolated session" + (e.sites.length ? " where one of its websites is open." : ". Each one starts its own copy, which uses memory.") : "Starts after you click its button there. Until then it uses no memory."}</span></span>
                <select class="field" value={e.isolated} onchange={(ev) => send({ cmd: "ext_set_isolated", id: e.id, mode: ev.currentTarget.value as ExtIsolated })}><option value="needed">When it is needed</option><option value="always">Always</option><option value="click">When I click it</option></select></label>
            {/if}
            {#if accounts.length > 1}
              <fieldset disabled={!e.enabled}><legend>{app.s.sessions.some((s) => s.space) ? "Profiles and sessions it works in" : "Sessions it works in"}</legend>
                {#each accounts as s (s.id)}<div class="acc"><label><input type="checkbox" checked={on(e, s)} onchange={(ev) => send({ cmd: "ext_set_session", id: e.id, session_id: s.id, enabled: ev.currentTarget.checked })} /><i style:background={s.color ?? "var(--dot-neutral)"}></i>{s.name}{#if e.waiting.includes(s.id)}<span class="muted">{!s.space ? "not started yet" : e.isolated === "click" || e.wakes === "click" ? "starts when you click it" : "starts when needed"}</span>{/if}</label>{#if e.copied.includes(s.id)}<button class="btn" aria-label="Revoke the copy of {e.name} in {s.name}" onclick={() => revokeExt(e, s)}>Revoke…</button>{:else if share && targets.includes(s.id) && on(e, s)}<button class="btn" aria-label="Copy {e.name} from Main to {s.name}" onclick={() => copyExt(e, s)}>Copy from Main…</button>{/if}</div>{/each}
              </fieldset>
            {/if}
          {/if}
      </li>
    {/each}
  </ul>
  {#if keyed.length}
    <h2>Keyboard shortcuts</h2>
    <p class="muted how">Click a shortcut, then press its keys: Ctrl or Alt with another key. They work where the extension runs.</p>
    <ul>
      {#each keyed as e (e.id)}
        <li class="keys">
          <div class="top">{#if e.icon}<img src={e.icon} alt="" width="20" height="20" />{/if}<b class="truncate">{e.name}</b></div>
          {#each e.shortcuts as k (k.name)}{@const me = e.id + k.name}
            <div class="key"><span>{k.title}</span>
              <button class="btn" class:asks={asks === me} aria-label="{k.title}: {asks === me ? 'press the keys' : k.key || 'not set'}" onclick={() => ask(asks === me ? "" : me)} onblur={() => { if (asks === me) ask(""); }} onkeydown={(ev) => { if (asks === me) pressed(ev, e.id, k.name); }}>{asks === me ? "Press the keys" : k.key || "Not set"}</button>
              <button class="icon-btn" class:gone={!k.key} disabled={!k.key} aria-label="Remove the keys of {k.title}" title="Remove" onclick={() => send({ cmd: "ext_set_key", id: e.id, name: k.name, key: "" })}><Icon name="x" size={14} /></button></div>
          {/each}
        </li>
      {/each}
    </ul>
  {/if}
{/if}

<style>
  h2 { margin: 28px 0 4px; font-size: 13px; font-weight: 600; } .how { margin: 0 0 12px; }
  .keys { display: grid; gap: 4px; } .keys .top { margin-bottom: 4px; }
  .key { display: flex; align-items: center; gap: 8px; min-height: 34px; } .key > span { flex: 1; min-width: 0; } .key .btn { min-width: 130px; flex: none; } .key .gone { visibility: hidden; }
  .asks { border-color: var(--accent); color: var(--accent); }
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
  .sites { display: grid; gap: 8px; margin-top: 10px; } .sites > span { display: grid; gap: 2px; } .sites .muted { font-size: 12px; line-height: 1.4; }
  .sites form { display: flex; gap: 8px; } .sites .field { flex: 1; max-width: 280px; }
  .chips { display: flex; flex-wrap: wrap; gap: 6px; }
  .chip { display: inline-flex; align-items: center; gap: 4px; height: 26px; padding: 0 4px 0 10px; border-radius: 13px; background: var(--surface-3); font-size: 12.5px; }
  .chip button { display: grid; place-items: center; width: 18px; height: 18px; border-radius: 50%; color: var(--text-muted); } .chip button:hover { background: var(--surface-2); color: var(--text); }
  .det { display: flex; align-items: center; gap: 6px; height: 26px; margin-top: 8px; font-size: 12px; color: var(--text-muted); border-radius: var(--radius-sm); }
  .det:hover { color: var(--text); }
  .det span { display: grid; } .partial { color: var(--warn); } .limited { color: var(--danger); }
  .why { gap: 4px; margin: 4px 0 0; padding-left: 20px; list-style: disc; font-size: 12px; color: var(--text-muted); }
  fieldset { border: 0; margin: 10px 0 0; padding: 0; display: grid; gap: 6px; } legend { font-size: 12px; font-weight: 600; margin-bottom: 6px; }
  .share { display: flex; align-items: center; gap: 16px; margin-bottom: 20px; } .share > span { flex: 1; display: grid; gap: 2px; } .share .muted { font-size: 12px; line-height: 1.4; }
  .acc { display: flex; align-items: center; gap: 12px; min-height: 28px; } .acc label { flex: 1; min-width: 0; } .acc .btn { flex: none; }
  fieldset label { display: flex; align-items: center; gap: 8px; } fieldset i { width: 8px; height: 8px; border-radius: 50%; }
</style>
