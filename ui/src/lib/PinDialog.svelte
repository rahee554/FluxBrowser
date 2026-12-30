<script lang="ts">
  import { untrack } from "svelte";
  import { ui, toast } from "./ui.svelte";
  import { cutout, modal } from "./ipc.svelte";
  import { ask, secretProfile } from "./profiles.svelte";
  import Avatar from "./Avatar.svelte";
  import UnlockForm from "./UnlockForm.svelte";

  // Unlock, switch off, or change the PIN of the secret profile.
  const what = $derived(ui.pin?.what);
  const p = $derived(secretProfile());
  let pin = $state(""), next = $state(""), again = $state(""), error = $state(""), busy = $state(false);
  $effect(() => { if (ui.pin) untrack(() => { pin = next = again = error = ""; }); });
  const close = () => { if (!busy) ui.pin = null; };
  const ready = $derived(!!pin && (what !== "change" || ([...next].length >= 4 && next === again)));
  async function go(e: SubmitEvent) {
    e.preventDefault();
    if (!ready || busy) return;
    busy = true; error = "";
    const err = await ask(what === "change" ? { cmd: "profile_password", old: pin, new: next } : { cmd: "profile_disable", password: pin });
    busy = false;
    if (err) { error = err; pin = ""; return; }
    ui.pin = null;
    toast(what === "change" ? "The PIN was changed" : "The secret profile is off. Switch it on again in Settings.");
  }
</script>

{#if ui.pin && p}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="scrim" onpointerdown={(e) => e.target === e.currentTarget && close()}>
    <div class="dlg popup" use:cutout={[what, error]} use:modal={"input"} role="dialog" tabindex="-1" aria-modal="true" aria-label={what === "unlock" ? `Unlock ${p.name}` : what === "change" ? "Change the PIN" : `Switch off ${p.name}`} onkeydown={(e) => e.key === "Escape" && close()}>
      {#if what === "unlock"}
        <Avatar name={p.name} color={p.color} avatar={p.space?.avatar} size={56} lock />
        <h2>Unlock {p.name}</h2>
        <UnlockForm open={ui.pin.open} ondone={() => (ui.pin = null)} />
        <button class="btn quiet" onclick={close}>Cancel</button>
      {:else}
        <form onsubmit={go}>
          <h2>{what === "change" ? "Change the PIN" : `Switch off ${p.name}?`}</h2>
          {#if what === "disable"}<p class="muted">Its tabs close and it disappears from the window. Nothing is deleted: switch it on again in Settings with the PIN.</p>{/if}
          <label>{what === "change" ? "The PIN now" : "PIN or password"}<input class="field" type="password" bind:value={pin} autocomplete="off" maxlength="128" aria-invalid={!!error} /></label>
          {#if what === "change"}
            <label>New PIN or password<input class="field" type="password" bind:value={next} autocomplete="new-password" maxlength="128" placeholder="At least 4 characters" /></label>
            <label>New one again<input class="field" type="password" bind:value={again} autocomplete="new-password" maxlength="128" aria-invalid={!!again && again !== next} /></label>
          {/if}
          {#if error || (again && again !== next)}<p class="bad" role="alert">{error || "The two entries are not the same."}</p>{/if}
          <div class="acts"><button class="btn" type="button" onclick={close}>Cancel</button><button class="btn primary" disabled={!ready || busy}>{busy ? "Checking…" : what === "change" ? "Change" : "Switch off"}</button></div>
        </form>
      {/if}
    </div>
  </div>
{/if}

<style>
  .scrim { z-index: 126; padding-top: 18vh; }
  .dlg { width: min(360px, calc(100vw - 32px)); padding: 20px; display: grid; justify-items: center; gap: 12px; }
  form { display: grid; gap: 10px; width: 100%; }
  h2 { margin: 0; font-size: 14px; font-weight: 600; } p { margin: 0; line-height: 1.45; }
  label { display: grid; gap: 4px; font-size: 12px; color: var(--text-muted); }
  .bad { font-size: 12px; color: var(--danger); }
  .acts { display: flex; justify-content: flex-end; gap: 8px; margin-top: 4px; }
</style>
