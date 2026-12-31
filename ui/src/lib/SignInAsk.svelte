<script lang="ts">
  import { app, sessionOf } from "./store.svelte";
  import { ui } from "./ui.svelte";
  import { cutout, send } from "./ipc.svelte";
  import Icon from "./Icon.svelte";

  // A website sent this tab to the sign-in of Google, Microsoft, …, and isolated tabs hold accounts there: which one? A question of the
  // page itself (PermissionAsk) goes first, it stands in the same place.
  const q = $derived(ui.asks.some((a) => a.tab === app.s.active_tab_id) ? undefined : ui.signIns.find((a) => a.tab === app.s.active_tab_id));
  const rows = $derived((q?.sessions ?? []).flatMap((id, i) => { const s = sessionOf(app.s, id); return s ? [{ id, here: i === 0, name: s.site ? s.name : "Normal tabs", color: s.color }] : []; }));
  const answer = (session: string | null) => { if (q) send({ cmd: "sign_in_with", tab: q.tab, session }); };
  // Buttons do nothing for a moment, so that a click meant for the page is not an answer.
  let ready = $state(false);
  const key = $derived(q ? q.tab + q.provider : "");
  $effect(() => { void key; ready = false; const t = setTimeout(() => (ready = true), 400); return () => clearTimeout(t); });
</script>

<svelte:window onkeydown={(e) => { if (e.key === "Escape" && q && !ui.menu && !ui.dialog) answer(null); }} />
{#if q}
  <div class="ask popup" role="alertdialog" aria-live="polite" aria-label="Which session do you want to sign in with? Press F6 to answer." use:cutout={key + rows.length}>
    <header><b>Sign in with {q.provider}</b>
      <button class="icon-btn" aria-label="Go on here" title="Go on here" onclick={() => answer(null)}><Icon name="x" size={14} /></button></header>
    <p class="muted">Which session do you want to use for {q.site}?</p>
    <div class="list">
      {#each rows as r (r.id)}
        <button class="row" disabled={!ready} onclick={() => answer(r.here ? null : r.id)}>
          <i style:background={r.color ?? "var(--dot-neutral)"}></i>
          <span class="truncate">{r.name}<small class="muted">{r.here ? "Go on here" : `Opens ${q.site} there. Sign in again on that page.`}</small></span>
        </button>
      {/each}
    </div>
  </div>
{/if}

<style>
  .ask { position: fixed; left: 104px; top: calc(var(--page-top, 80px) + 8px); z-index: 59; width: 348px; max-width: calc(100vw - 24px); padding: 14px; animation: in 240ms var(--ease-out) backwards; }
  @media (max-width: 460px) { .ask { left: 12px; } }
  @keyframes in { from { opacity: 0; transform: translateY(-8px); } }
  header { display: flex; align-items: center; } header .icon-btn { margin-left: auto; flex: none; width: 24px; height: 24px; }
  b { font-weight: 600; }
  p { margin: 4px 0 12px; }
  .list { display: grid; gap: 6px; max-height: 50vh; overflow-y: auto; }
  .row { display: flex; align-items: center; gap: 12px; padding: 8px 12px; border-radius: var(--r-full); text-align: left; color: var(--text); background: var(--surface-2); transition: background var(--dur), opacity var(--dur-slow); }
  .row:hover:not(:disabled) { background: var(--surface-3); }
  .row:disabled { opacity: 0.6; }
  .row i { flex: none; width: 10px; height: 10px; border-radius: 50%; }
  .row span { min-width: 0; font-weight: 600; }
  .row small { display: block; margin-top: 1px; font-weight: 400; white-space: normal; }
</style>
