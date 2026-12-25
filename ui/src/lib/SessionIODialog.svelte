<script lang="ts">
  import { ui } from "./ui.svelte";
  import { dev } from "./edition";
  import { app, sessionOf } from "./store.svelte";
  import { cutout, modal, send } from "./ipc.svelte";
  import { pickFile, SESSION_FILTER } from "./sessionio";

  let pass = $state(""), confirm = $state(""), plain = $state(false), cookies = $state(true), tabs = $state(true);
  const io = $derived(ui.sessionIO);
  const exp = $derived(io?.mode === "export" ? io : null);
  const sess = $derived(exp ? sessionOf(app.s, exp.id) : undefined);

  $effect(() => {
    if (!ui.sessionIO) return;
    pass = confirm = ""; plain = false; cookies = tabs = true;
  });

  // Rough hint only: length plus character classes. Rust enforces >= 8.
  const strength = $derived.by(() => {
    if (!pass) return null;
    const k = [/[a-z]/, /[A-Z]/, /\d/, /[^\w\s]/].filter((r) => r.test(pass)).length;
    if (pass.length < 8) return { t: "Too short (minimum 8 characters)", c: "bad" };
    if (pass.length >= 14 || (pass.length >= 10 && k >= 3)) return { t: "Strong", c: "good" };
    return { t: "Fair: longer is better, a few words works well", c: "fair" };
  });
  const mismatch = $derived(!!confirm && confirm !== pass);
  const canExport = $derived(!!exp && (plain || (pass.length >= 8 && pass === confirm)) && (cookies || tabs));
  const close = () => (ui.sessionIO = null);

  function doExport() {
    if (!exp || !canExport) return;
    const id = exp.id, include = { cookies, tabs }, passphrase = plain ? undefined : pass, plaintext = plain;
    close();
    pickFile("export", SESSION_FILTER, (path) => send({ cmd: "session_export", id, path, include, ...(plaintext ? { plaintext: true } : { passphrase }) }));
  }
  function doImport() {
    if (io?.mode !== "import") return;
    const path = io.path, passphrase = pass || undefined;
    close();
    send({ cmd: "session_import", path, passphrase });
  }
  function key(e: KeyboardEvent) {
    if (e.key === "Escape") close();
    else if (e.key === "Enter" && e.target instanceof HTMLInputElement && e.target.type !== "checkbox") (exp ? doExport : doImport)();
  }
</script>

{#if io}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="scrim" onpointerdown={(e) => e.target === e.currentTarget && close()}>
    <div class="dlg popup" use:cutout use:modal={"input"} role="dialog" tabindex="-1" aria-modal="true" aria-label={exp ? (dev.on ? "Export session" : "Back up account") : (dev.on ? "Import session" : "Restore account")} onkeydown={key}>
      {#if exp}
        <h2>{dev.on ? "Export session" : "Back up account"}{sess ? ` “${sess.name}”` : ""}</h2>
        <div class="chks">
          <label class="chk"><input type="checkbox" bind:checked={cookies} /> Include cookies (logins)</label>
          <label class="chk"><input type="checkbox" bind:checked={tabs} /> Include open tabs</label>
        </div>
        {#if !plain}
          <label>Passphrase<input class="field" type="password" autocomplete="new-password" bind:value={pass} aria-describedby="pw-hint" /></label>
          <label>Confirm passphrase<input class="field" type="password" autocomplete="new-password" bind:value={confirm} aria-invalid={mismatch} /></label>
          <p id="pw-hint" class="hint {mismatch ? 'bad' : strength?.c ?? ''}" role="status">{mismatch ? "Passphrases do not match" : strength?.t ?? "Encrypted with Argon2id and XChaCha20-Poly1305. If you lose the passphrase the file cannot be opened."}</p>
        {/if}
        {#if dev.on}<label class="chk"><input type="checkbox" bind:checked={plain} /> Export unencrypted</label>{/if}
        {#if dev.on && plain}<p class="warnbox" role="alert">This file is a login credential. Anyone who gets it can sign in as you to every site in these cookies, no password needed. Store it like a password manager export and delete it after use.</p>{/if}
      {:else if io.mode === "import"}
        <h2>{dev.on ? "Import session" : "Restore account"}</h2>
        <p class="muted note truncate" title={io.path}>{io.path}</p>
        <label>Passphrase <span class="faint">(leave empty if the file is unencrypted)</span><input class="field" type="password" autocomplete="off" bind:value={pass} /></label>
        <p class="muted note">Creates a new {dev.on ? "session" : "account"} with the file's cookies and tabs. Only import files you trust: they set cookies{dev.on ? ", User-Agent and proxy" : ""}.</p>
      {/if}
      <div class="acts">
        <button class="btn" onclick={close}>Cancel</button>
        {#if exp}<button class="btn {plain ? 'danger' : 'primary'}" disabled={!canExport} onclick={doExport}>{plain ? "Export unencrypted…" : "Choose file…"}</button>
        {:else}<button class="btn primary" onclick={doImport}>Import</button>{/if}
      </div>
    </div>
  </div>
{/if}

<style>
  .scrim { z-index: 100; padding-top: 10vh; }
  .dlg { width: min(420px, calc(100vw - 32px)); padding: 16px; display: grid; gap: 10px; }
  h2 { margin: 0; font-size: 14px; font-weight: 600; }
  label { display: grid; gap: 4px; font-size: 12px; color: var(--text-muted); }
  .chks { display: grid; gap: 6px; }
  .chk { display: flex; align-items: center; gap: 8px; color: var(--text); font-size: 13px; }
  .faint { color: var(--text-faint); }
  .note, .hint { margin: 0; font-size: 12px; line-height: 1.4; }
  .hint { color: var(--text-muted); }
  .hint.bad { color: var(--danger); } .hint.fair { color: var(--warn); } .hint.good { color: var(--ok); }
  .warnbox { margin: 0; padding: 8px 10px; font-size: 12px; line-height: 1.45; color: var(--danger); border: 1px solid var(--danger); border-radius: var(--radius-sm); background: color-mix(in srgb, var(--danger) 8%, transparent); }
  .acts { display: flex; justify-content: flex-end; gap: 8px; margin-top: 2px; }
</style>
