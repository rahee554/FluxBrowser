<script lang="ts">
  import { untrack } from "svelte";
  import { ui } from "./ui.svelte";
  import { app, colourName, PALETTE } from "./store.svelte";
  import { cutout, modal, radios, send } from "./ipc.svelte";
  import { ask, LOCK_AFTER, PIN_NOTE, secretOf, secretProfile } from "./profiles.svelte";
  import { look } from "./edition";
  import { uaName } from "./uas";
  import UaSelect from "./UaSelect.svelte";
  import Avatar, { AVATARS } from "./Avatar.svelte";
  import Icon from "./Icon.svelte";

  // A new profile, or the options of one that exists.
  const p = $derived(app.s.sessions.find((s) => s.space && s.id === ui.profileEdit?.id));
  let secret = $state(false), name = $state(""), avatar = $state(""), color = $state(PALETTE[0]), ua = $state(""), later = $state(true), notify = $state(true);
  let notifyLocked = $state(false), after = $state(15), pin = $state(""), again = $state("");
  let error = $state(""), busy = $state(false);
  // Load the form once per open (untrack: state pushes must not reset edits).
  $effect(() => {
    const e = ui.profileEdit;
    if (!e) return;
    untrack(() => {
      const x = p, sec = secretOf(x);
      if (e.main) { secret = busy = false; name = "Main"; color = look().main_color; avatar = look().main_avatar ?? ""; error = ""; return; }
      if (e.id && !x) { ui.profileEdit = null; return; }
      secret = x ? !!sec : !!e.secret && !secretProfile();
      name = x?.name ?? (secret ? "Secret" : ""); color = x?.color ?? PALETTE[(app.s.sessions.filter((s) => s.space).length + 1) % PALETTE.length];
      avatar = x ? x.space?.avatar ?? "" : secret ? "ninja" : "";
      ua = x?.user_agent ?? ""; later = !x?.space?.ua_fixed; notify = x?.space?.notify ?? true;
      notifyLocked = sec?.notify_locked ?? false; after = sec?.lock_after_min ?? 15; pin = again = error = ""; busy = false;
    });
  });
  // Locked while its options are open: what is behind the PIN goes, this window too.
  $effect(() => { if (secretOf(p)?.locked) ui.profileEdit = null; });
  const main = $derived(!!ui.profileEdit?.main);
  const fixed = $derived(!!p?.space?.ua_fixed);
  function kind(v: boolean) { if (v === secret) return; secret = v; if (!name.trim() || name === "Secret") name = v ? "Secret" : ""; if (!avatar || avatar === "ninja") avatar = v ? "ninja" : ""; }
  const pinBad = $derived(!secret || p ? "" : pin && [...pin].length < 4 ? "Use at least 4 characters." : again && pin !== again ? "The two entries are not the same." : "");
  const ready = $derived(!!name.trim() && (p || !secret || ([...pin].length >= 4 && pin === again)));
  const close = () => { if (!busy) ui.profileEdit = null; };
  async function save(e: SubmitEvent) {
    e.preventDefault();
    if (!ready || busy) return;
    if (main) { send({ cmd: "set_settings", settings: { interface: { main_color: color, main_avatar: avatar } } }); ui.profileEdit = null; return; }
    busy = true; error = "";
    const err = await ask(p
      ? { cmd: "profile_update", id: p.id, name: name.trim(), color, avatar, notify, ...(fixed ? {} : { user_agent: ua || null, ua_fixed: !later }), ...(secret ? { notify_locked: notifyLocked, lock_after_min: after } : {}) }
      : { cmd: "profile_create", name: name.trim(), color, avatar: avatar || null, user_agent: ua || null, ua_fixed: !later, notify, secret: secret ? { password: pin, notify_locked: notifyLocked, lock_after_min: after } : null });
    busy = false;
    if (err) error = err; else ui.profileEdit = null;
  }
</script>

{#snippet sw(label: string, note: string, on: boolean, change: (v: boolean) => void)}
  <div class="opt"><span class="tx"><span>{label}</span>{#if note}<span class="note">{note}</span>{/if}</span><button type="button" class="swt" role="switch" aria-checked={on} aria-label={label} onclick={() => change(!on)}><i></i></button></div>
{/snippet}

{#if ui.profileEdit}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="scrim" onpointerdown={(e) => e.target === e.currentTarget && close()}>
    <div class="dlg popup" use:cutout={[secret, error, pinBad]} use:modal={main ? ".sw button" : ".name"} role="dialog" tabindex="-1" aria-modal="true" aria-label={p ? `Edit ${p.name}` : "New profile"} onkeydown={(e) => e.key === "Escape" && close()}>
      <form onsubmit={save}>
        <header><Avatar name={main ? "" : name} {color} {avatar} size={44} lock={secret} />
          <div><h2>{main ? "Main" : p ? `Edit ${p.name}` : secret ? "New secret profile" : "New profile"}</h2><p class="note">{main ? "The tabs you start with. The window takes this colour while they are in front, unless you chose another accent." : secret ? "Tabs and sign-ins behind a PIN. Nothing it opens goes into your history." : "Its own tabs, sign-ins and cookies. Bookmarks, history and settings are shared."}</p></div></header>
        <div class="body">
          {#if !main && !p && !secretProfile()}
            <div class="seg" role="radiogroup" aria-label="Kind of profile" use:radios>
              <button type="button" role="radio" aria-checked={!secret} onclick={() => kind(false)}><Icon name="user" size={14} />Normal</button>
              <button type="button" role="radio" aria-checked={secret} onclick={() => kind(true)}><Icon name="lock" size={14} />Secret</button>
            </div>
          {/if}
          {#if !main}<label>Name<input class="field name" bind:value={name} maxlength="40" placeholder="For example: Work" spellcheck="false" /></label>{/if}
          <div class="sw" role="radiogroup" aria-label="Colour" use:radios>
            {#each PALETTE as c}<button type="button" class="s" class:sel={c === color} style:background={c} role="radio" aria-checked={c === color} aria-label={colourName(c)} title={colourName(c)} onclick={() => (color = c)}></button>{/each}
          </div>
          <div class="pics" role="radiogroup" aria-label="Picture" use:radios>
            {#each [["", main ? "None" : "First letter"], ...AVATARS] as [k, l]}<button type="button" class="pic" role="radio" aria-checked={k === avatar} aria-label={l} title={l} onclick={() => (avatar = k)}><Avatar name={main ? "" : name || "A"} {color} avatar={k} size={32} /></button>{/each}
          </div>
          {#if secret && !p}
            <div class="two">
              <label>PIN or password<input class="field" type="password" bind:value={pin} autocomplete="new-password" maxlength="128" placeholder="At least 4 characters" aria-describedby="pin-bad" /></label>
              <label>Again<input class="field" type="password" bind:value={again} autocomplete="new-password" maxlength="128" aria-describedby="pin-bad" /></label>
            </div>
            {#if pinBad}<p id="pin-bad" class="bad" role="alert">{pinBad}</p>{/if}
          {/if}
          {#if !main}
          <div class="lbl">User agent
            {#if fixed}<span class="fix"><Icon name="lock" size={13} /><b>{uaName(ua, app.s.settings.user_agents)}</b>, chosen for good when it was set</span>
            {:else}<UaSelect label="User agent" value={ua} onpick={(v) => (ua = v)} />{/if}
          </div>
          <div class="card">
            {#if !fixed}{@render sw("Let me change the user agent later", later ? "" : p ? "After you save, it stays as it is for good." : "It stays as it is for good.", later, (v) => (later = v))}{/if}
            {@render sw("Notifications", "Sites in this profile may show them.", notify, (v) => (notify = v))}
            {#if secret}
              {#if notify}{@render sw("Keep messages running while locked", notifyLocked ? "Tabs that bring messages stay open, so they do not load again after the PIN. Notifications only say that something is new. Some sites, such as web mail, send their own, and those show their text. The pages stay loaded for this, so the files are only encrypted when Flux closes." : "Nothing arrives while it is locked, and its tabs load again after the PIN.", notifyLocked, (v) => (notifyLocked = v))}{/if}
              <label class="opt"><span class="tx"><span>Lock by itself</span><span class="note">Counted from when you last used it. Flux also starts with it locked.</span></span>
                <select class="field w" bind:value={after}>{#each LOCK_AFTER as [v, l]}<option value={v}>{l}</option>{/each}{#if !LOCK_AFTER.some(([v]) => v === after)}<option value={after}>After {after} minutes</option>{/if}</select></label>
            {/if}
          </div>
          {#if secret && !p}<p class="note">{PIN_NOTE}</p>{/if}
          {/if}
        </div>
        {#if error}<p class="bad" role="alert">{error}</p>{/if}
        <div class="acts"><button class="btn" type="button" onclick={close}>Cancel</button><button class="btn primary" disabled={!ready || busy}>{busy ? "One moment…" : p || main ? "Save" : "Create"}</button></div>
      </form>
    </div>
  </div>
{/if}

<style>
  .scrim { z-index: 100; padding-top: 7vh; }
  .dlg { width: min(460px, calc(100vw - 32px)); padding: 18px; }
  form { display: flex; flex-direction: column; gap: 14px; max-height: calc(100vh - 7vh - 56px); }
  header { display: flex; align-items: center; gap: 12px; }
  .pics { display: grid; grid-template-columns: repeat(10, 1fr); gap: 4px 2px; }
  .pic { display: grid; place-items: center; aspect-ratio: 1; border-radius: 50%; width: 100%; max-width: 40px; justify-self: center; } .pic:hover { background: var(--surface-2); } .pic[aria-checked="true"] { box-shadow: inset 0 0 0 2px var(--text); } .pic:focus-visible { box-shadow: inset 0 0 0 2px var(--accent); }
  .body { flex: 0 1 auto; min-height: 0; display: grid; gap: 12px; overflow: hidden auto; margin: 0 -18px; padding: 2px 18px; }
  h2 { margin: 0 0 2px; font-size: 14px; font-weight: 600; } p { margin: 0; }
  label, .lbl { display: grid; gap: 4px; font-size: 12px; color: var(--text-muted); }
  .two { display: grid; grid-template-columns: 1fr 1fr; gap: 10px; }
  .note { font-size: 12px; line-height: 1.4; color: var(--text-muted); } .bad { font-size: 12px; color: var(--danger); }
  .fix { display: flex; align-items: center; gap: 6px; min-height: 28px; font-size: 13px; } .fix b { color: var(--text); font-weight: 600; margin-right: -6px; }
  .card { border: 1px solid var(--border); border-radius: var(--radius); }
  .opt { display: flex; align-items: center; gap: 14px; min-height: 44px; padding: 8px 12px; font-size: 13px; color: var(--text); } .opt + .opt { border-top: 1px solid var(--border); }
  .tx { flex: 1; min-width: 0; display: grid; gap: 1px; } .w { width: 168px; flex: none; }
  .seg button { flex: 1; display: flex; align-items: center; justify-content: center; gap: 6px; }
  .sw { display: flex; gap: 8px; padding: 4px; }
  .s { width: 24px; height: 24px; border-radius: 50%; border: 2px solid transparent; background-clip: padding-box; }
  .s.sel { box-shadow: 0 0 0 2px var(--raised), 0 0 0 4px var(--text); } .s:focus-visible { box-shadow: 0 0 0 2px var(--raised), 0 0 0 4px var(--accent); }
  .acts { display: flex; justify-content: flex-end; gap: 8px; }
  @media (max-width: 460px) { .two { grid-template-columns: 1fr; } }
</style>
