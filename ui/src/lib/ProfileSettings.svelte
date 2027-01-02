<script lang="ts">
  import { app } from "./store.svelte";
  import { toast, ui } from "./ui.svelte";
  import { send } from "./ipc.svelte";
  import { ask, faces, goProfile, ICON_RULES, iconRule, LOCK_AFTER, PIN_NOTE, profileInfo, profiles, removeProfile, secretOf, secretProfile, setIconRule } from "./profiles.svelte";
  import { hint } from "./shortcuts";
  import { shows } from "./edition";
  import { toggleButton } from "./actions";
  import type { IconRule } from "./types";
  import Avatar from "./Avatar.svelte";
  import Icon from "./Icon.svelte";

  const normal = $derived(profiles().filter((p) => !secretOf(p)));
  const p = $derived(secretProfile()), sec = $derived(secretOf(p));
  const open = $derived(!!sec && !sec.locked);
  async function change(u: { notify?: boolean; notify_locked?: boolean; lock_after_min?: number }) {
    if (!p) return;
    const e = await ask({ cmd: "profile_update", id: p.id, ...u });
    if (e) toast(e, "error");
  }
</script>

{#snippet sw(label: string, note: string, on: boolean, set: (v: boolean) => void, disabled = false)}
  <div class="set" class:off={disabled}><span class="tx"><span>{label}</span>{#if note}<span class="note">{note}</span>{/if}</span><button class="swt" role="switch" aria-checked={on} aria-label={label} {disabled} onclick={() => set(!on)}><i></i></button></div>
{/snippet}

<section data-k="account person user work separate cookies sign in"><h2>Profiles</h2>
  {#each normal as x (x.id)}
    <div class="set"><Avatar name={x.name} color={x.color} avatar={x.space?.avatar} size={30} /><span class="tx"><span class="truncate">{x.name}</span><span class="note">{profileInfo(x)}</span></span>
      <button class="btn" aria-label="Open {x.name}" onclick={() => goProfile(x)}>Open</button><button class="btn" aria-label="Edit {x.name}" onclick={() => (ui.profileEdit = { id: x.id })}>Edit…</button><button class="btn" aria-label="Delete {x.name}" onclick={() => removeProfile(x)}>Delete…</button></div>
  {/each}
  <div class="set"><span class="tx"><span>{normal.length ? "Add another" : "Keep things apart"}</span><span class="note">A profile has its own tabs, sign-ins, cookies and user agent. Bookmarks, history and settings are shared.</span></span><button class="btn" onclick={() => (ui.profileEdit = {})}>New profile…</button></div>
</section>

{#if normal.length || p}
  {@const list = faces()}
  <section data-k="icons icon pictures toolbar show hide dot message badge"><h2>Pictures in the toolbar</h2>
    {@render sw("Show the profiles in the toolbar", "A click on a picture goes to its tabs. A red dot means that something new waits there.", shows("profiles"), () => toggleButton("profiles"))}
    {#each list as f (f.key)}
      <label class="set" class:off={!shows("profiles")}><Avatar name={f.name} color={f.color} avatar={f.avatar} size={30} lock={f.lock} /><span class="tx"><span class="truncate">{f.name}</span></span>
        <select class="field w" aria-label="Show the picture of {f.name}" disabled={!shows("profiles")} value={iconRule(f.p)} onchange={(e) => setIconRule(f.p, e.currentTarget.value as IconRule)}>{#each ICON_RULES as [v, l]}<option value={v}>{l}</option>{/each}</select></label>
    {/each}
    <div class="set"><span class="tx"><span class="note">While you are in a profile, its own picture is always there. {hint("profiles")} opens the list of profiles from anywhere.</span></span></div>
  </section>
{/if}

<section data-k="secret hidden pin password lock private notifications reload whatsapp messages"><h2>Secret profile</h2>
  {#if !p || !sec}
    <div class="set"><span class="ic"><Icon name="lock" size={18} /></span><span class="tx"><span>Tabs behind a PIN</span><span class="note">It keeps no history and starts locked every time. Its tabs show nothing until you enter the PIN.</span></span><button class="btn primary" onclick={() => (ui.profileEdit = { secret: true })}>Set up…</button></div>
  {:else}
    {@render sw(`Use “${p.name}”`, sec.disabled ? "Off. Its tabs and sign-ins are kept. The PIN switches it on again." : "Switching it off hides it everywhere but here. Nothing is deleted.", !sec.disabled, (v) => (ui.pin = { what: v ? "unlock" : "disable" }))}
    {#if !sec.disabled}
      <div class="set"><Avatar name={p.name} color={p.color} avatar={p.space?.avatar} size={30} lock={!open} /><span class="tx"><span>{open ? "Unlocked" : "Locked"}</span><span class="note">{open ? `${profileInfo(p)}. ${hint("lock_profile")} locks it from anywhere.` : "Unlock it to change its options."}</span></span>
        {#if open}<button class="btn" onclick={() => (ui.profileEdit = { id: p.id })}>Edit…</button><button class="btn primary" onclick={() => send({ cmd: "profile_lock" })}>Lock now</button>
        {:else}<button class="btn primary" onclick={() => (ui.pin = { what: "unlock" })}>Unlock…</button>{/if}</div>
      {@render sw("Notifications", "Sites in it may show them.", !!p.space?.notify, (v) => change({ notify: v }), !open)}
      {@render sw("Keep messages running while it is locked", "WhatsApp, Snapchat and other tabs that bring messages stay open behind the lock, so they do not load again after the PIN. All other tabs close. You are only told that something is new, not what or from which site. While one runs, the files of the profile are not encrypted. After Flux starts, nothing arrives until you unlock it once.", !!p.space?.notify && sec.notify_locked, (v) => change({ notify_locked: v }), !open || !p.space?.notify)}
      <label class="set" class:off={!open}><span class="tx"><span>Lock by itself</span><span class="note">Counted from when you last used it. Its tabs close and load again after the PIN, except those set to “Stay active” and those that “Keep messages running” keeps.</span></span>
        <select class="field w" disabled={!open} value={sec.lock_after_min} onchange={(e) => change({ lock_after_min: +e.currentTarget.value })}>{#each LOCK_AFTER as [v, l]}<option value={v}>{l}</option>{/each}{#if !LOCK_AFTER.some(([v]) => v === sec.lock_after_min)}<option value={sec.lock_after_min}>After {sec.lock_after_min} minutes</option>{/if}</select></label>
      <div class="set"><span class="tx"><span>PIN or password</span><span class="note">{PIN_NOTE}</span></span><button class="btn" onclick={() => (ui.pin = { what: "change" })}>Change…</button></div>
    {/if}
    <div class="set"><span class="tx"><span>Delete it</span><span class="note">Also the way out when the PIN is forgotten.</span></span><button class="btn" onclick={() => removeProfile(p)}>Delete…</button></div>
  {/if}
</section>

<style>
  section { margin-bottom: 24px; } h2 { margin: 0 0 8px; font-size: 13px; font-weight: 600; }
  .set { display: flex; align-items: center; gap: 12px; min-height: 52px; padding: 10px 16px; background: var(--surface); border: 1px solid var(--border); border-bottom-width: 0; }
  h2 + .set { border-radius: var(--radius) var(--radius) 0 0; }
  .set:last-child { border-bottom-width: 1px; border-bottom-left-radius: var(--radius); border-bottom-right-radius: var(--radius); }
  .set.off .tx { color: var(--text-faint); }
  .tx { flex: 1; min-width: 0; display: grid; gap: 2px; } .note { font-size: 12px; line-height: 1.4; color: var(--text-muted); }
  .ic { color: var(--text-muted); display: grid; }
  .w { width: 180px; flex: none; }
</style>
