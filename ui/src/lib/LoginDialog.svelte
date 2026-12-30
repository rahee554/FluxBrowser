<script lang="ts">
  import { hostOf } from "./store.svelte";
  import { cutout, modal } from "./ipc.svelte";
  import { logins, makePassword, prove, putLogin, scopes } from "./logins.svelte";
  import Icon from "./Icon.svelte";

  // Add or change a saved password, or the PIN before one of the secret profile is shown.
  const x = $derived(logins.edit?.login);
  const pin = $derived(logins.pin);
  let url = $state(""), name = $state(""), pass = $state(""), scope = $state(""), error = $state(""), busy = $state(false), seen = $state(false), code = $state("");
  $effect.pre(() => { const l = logins.edit?.login; url = l?.origin ?? ""; name = l?.username ?? ""; scope = l?.scope ?? ""; pass = error = ""; seen = busy = false; });
  $effect.pre(() => { void logins.pin; code = ""; });
  const site = $derived(/^https?:\/\//i.test(url.trim()) ? url.trim() : `https://${url.trim()}`);
  const ready = $derived(!!url.trim() && (!!pass || !!x));
  const close = () => { logins.edit = null; logins.pin = null; pass = ""; };
  async function save(e: SubmitEvent) {
    e.preventDefault();
    if (pin) { if (code) prove({ ...pin.cmd, pin: code }); return; }
    if (!ready || busy) return;
    busy = true;
    error = (await putLogin({ cmd: "login_put", scope, url: site, username: name.trim(), ...(x ? { login_id: x.id } : {}), ...(pass ? { password: pass } : {}) })) ?? "";
    busy = false;
    if (!error) close();
  }
</script>

{#if logins.edit || pin}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="scrim" onpointerdown={(e) => e.target === e.currentTarget && close()}>
    <div class="dlg popup" use:cutout={[error, pin]} use:modal={"input:not([readonly])"} role="dialog" tabindex="-1" aria-modal="true" aria-label={pin ? "PIN" : x ? "Edit password" : "Add password"} onkeydown={(e) => e.key === "Escape" && close()}>
      <form onsubmit={save}>
        {#if pin}
          <h2>These passwords belong to the secret profile</h2>
          <label>PIN or password<input class="field" type="password" bind:value={code} autocomplete="off" maxlength="128" aria-invalid={!!pin.error} /></label>
          {#if pin.error}<p class="bad" role="alert">{pin.error}</p>{/if}
        {:else}
          <h2>{x ? hostOf(x.origin) : "Add a password"}</h2>
          <label>Website<input class="field" bind:value={url} readonly={!!x} placeholder="example.com" maxlength="2048" spellcheck="false" autocomplete="off" /></label>
          <label>Username or email<input class="field" bind:value={name} maxlength="512" spellcheck="false" autocomplete="off" /></label>
          <label>{x ? "New password" : "Password"}<span class="line"><input class="field" type={seen ? "text" : "password"} bind:value={pass} maxlength="4096" spellcheck="false" autocomplete="new-password" placeholder={x ? "Leave empty to keep the old one" : ""} />
            <button type="button" class="icon-btn" aria-label={seen ? "Hide" : "Show"} title={seen ? "Hide" : "Show"} onclick={() => (seen = !seen)}><Icon name={seen ? "eyeoff" : "eye"} size={16} /></button>
            <button type="button" class="btn" onclick={() => { pass = makePassword(); seen = true; }}>Suggest</button></span></label>
          {#if !x && scopes().length > 1}<label>Profile<select class="field" bind:value={scope}>{#each scopes() as p (p.id)}<option value={p.id}>{p.name}</option>{/each}</select></label>{/if}
          {#if error}<p class="bad" role="alert">{error}</p>{/if}
        {/if}
        <div class="acts"><button class="btn" type="button" onclick={close}>Cancel</button><button class="btn primary" disabled={pin ? !code : !ready || busy}>{pin ? "Continue" : "Save"}</button></div>
      </form>
    </div>
  </div>
{/if}

<style>
  .scrim { z-index: 110; padding-top: 14vh; }
  .dlg { width: min(400px, calc(100vw - 32px)); padding: 18px; }
  form { display: grid; gap: 12px; } h2 { margin: 0; font-size: 14px; font-weight: 600; overflow-wrap: anywhere; } p { margin: 0; }
  label { display: grid; gap: 4px; font-size: 12px; color: var(--text-muted); }
  .line { display: flex; align-items: center; gap: 6px; } .line .field { flex: 1; min-width: 0; }
  .bad { font-size: 12px; color: var(--danger); } .acts { display: flex; justify-content: flex-end; gap: 8px; margin-top: 4px; }
</style>
