<script lang="ts">
  import { tick } from "svelte";
  import { ask } from "./profiles.svelte";
  import Icon from "./Icon.svelte";

  // One field for the PIN, on the page of a locked tab and in the dialog.
  let { open = false, focus = true, ondone }: { /** Go to the tabs of the profile afterwards. */ open?: boolean; focus?: boolean; ondone?: () => void } = $props();
  let pin = $state(""), error = $state(""), busy = $state(false), shake = $state(0);
  let input: HTMLInputElement | undefined = $state();
  async function go(e: SubmitEvent) {
    e.preventDefault();
    if (!pin || busy) return;
    busy = true; error = "";
    const err = await ask({ cmd: "profile_unlock", password: pin, open });
    busy = false; pin = "";
    if (!err) return ondone?.();
    error = err; shake++;
    await tick(); input?.focus();
  }
</script>

<form onsubmit={go}>
  {#key shake}<div class="line" class:no={!!error}>
    <input class="field" type="password" bind:this={input} bind:value={pin} placeholder="PIN or password" aria-label="PIN or password of the secret profile" aria-invalid={!!error} aria-describedby="pin-err"
      autocomplete="off" maxlength="128" readonly={busy} {@attach (i) => { if (focus || shake) (i as HTMLElement).focus(); }} />
    <button class="btn primary" disabled={!pin || busy}>{#if busy}Checking…{:else}<Icon name="unlock" size={14} />Unlock{/if}</button>
  </div>{/key}
  <p id="pin-err" role="alert">{error}</p>
</form>

<style>
  form { display: grid; gap: 8px; width: 100%; max-width: 320px; }
  .line { display: flex; gap: 8px; }
  .field { height: 34px; font-size: 14px; letter-spacing: 0.08em; } .field::placeholder { letter-spacing: 0; }
  .btn { display: flex; align-items: center; justify-content: center; gap: 6px; height: 34px; min-width: 96px; }
  .no { animation: no 260ms var(--ease-out); } .no .field { border-color: var(--danger); }
  @keyframes no { 25% { transform: translateX(-5px); } 50% { transform: translateX(4px); } 75% { transform: translateX(-2px); } }
  p { margin: 0; min-height: 17px; font-size: 12px; color: var(--danger); text-align: center; }
</style>
