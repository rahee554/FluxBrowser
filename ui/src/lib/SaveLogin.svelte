<script lang="ts">
  import { fly } from "svelte/transition";
  import { hostOf } from "./store.svelte";
  import { ui } from "./ui.svelte";
  import { cutout, send } from "./ipc.svelte";
  import { askHere, logins } from "./logins.svelte";
  import { calm } from "./edition";
  import SiteLetter from "./SiteLetter.svelte";
  import Icon from "./Icon.svelte";

  // After a sign-in: keep the password? The page goes on meanwhile, and nothing is saved without a click.
  const q = $derived(askHere());
  let name = $state(""), ready = $state(false);
  $effect(() => { void q?.ask; name = q?.username ?? ""; ready = false; const t = setTimeout(() => (ready = true), 400); return () => clearTimeout(t); });
  const answer = (a: "save" | "never" | "no") => { if (!q || !(ready || a === "no")) return; send({ cmd: "login_save", ask: q.ask!, answer: a, ...(a === "save" ? { username: name.trim() } : {}) }); logins.ask = null; };
</script>

<svelte:window onkeydown={(e) => { if (e.key === "Escape" && q && !ui.menu && !ui.dialog) answer("no"); }} />
{#if q}
  <div class="save popup" role="alertdialog" tabindex="-1" aria-label={q.update ? "Change the saved password?" : "Save this password?"} use:cutout={q.ask} in:fly={{ y: calm() ? 0 : -8, duration: calm() ? 0 : 200 }}>
  <form onsubmit={(e) => { e.preventDefault(); answer("save"); }}>
    <header><SiteLetter name={q.origin} size={32} /><div><b>{q.update ? "Change the saved password?" : "Save this password?"}</b><span class="note truncate" title={q.origin}>{hostOf(q.origin)}</span></div>
      <button type="button" class="icon-btn" aria-label="Not now" title="Not now" onclick={() => answer("no")}><Icon name="x" size={14} /></button></header>
    <label>Username<input class="field" bind:value={name} maxlength="512" spellcheck="false" autocomplete="off" readonly={q.update} /></label>
    <div class="acts">{#if !q.update}<button type="button" class="btn quiet" disabled={!ready} onclick={() => answer("never")}>Never here</button>{/if}<span></span>
      <button type="button" class="btn" onclick={() => answer("no")}>Not now</button><button class="btn primary" disabled={!ready}>{q.update ? "Change" : "Save"}</button></div>
  </form>
  </div>
{/if}

<style>
  .save { position: fixed; right: calc(var(--page-right, 0px) + 18px); top: calc(var(--page-top, 80px) + 8px); z-index: 59; width: 332px; max-width: calc(100vw - 24px); padding: 14px; }
  form { display: grid; gap: 12px; }
  header { display: flex; align-items: center; gap: 10px; } header div { flex: 1; min-width: 0; display: grid; gap: 1px; } header .icon-btn { flex: none; align-self: start; width: 24px; height: 24px; }
  b { font-weight: 600; } .note { font-size: 12px; color: var(--text-muted); }
  label { display: grid; gap: 4px; font-size: 12px; color: var(--text-muted); }
  .acts { display: flex; gap: 8px; } .acts span { flex: 1; }
</style>
