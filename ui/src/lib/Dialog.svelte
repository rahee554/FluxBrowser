<script lang="ts">
  import { ui } from "./ui.svelte";
  import { cutout, modal, radios } from "./ipc.svelte";
  import { PALETTE, colourName } from "./store.svelte";
  import { UA_PRESETS, uaPresetOf } from "./netopts";
  import { dev } from "./edition";

  let value = $state("");
  let color = $state(PALETTE[0]);

  $effect.pre(() => {
    const d = ui.dialog;
    if (d) { value = d.input?.value ?? ""; color = d.colors || PALETTE[0]; }
  });
  const close = () => (ui.dialog = null);
  function ok() {
    const d = ui.dialog;
    if (!d || (d.input && !d.ua && !value.trim())) return;
    close();
    d.onOk(value.trim(), color);
  }
</script>

{#if ui.dialog}
  {@const d = ui.dialog}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="scrim" onpointerdown={(e) => e.target === e.currentTarget && close()}>
    <div class="dlg popup" use:cutout use:modal={d.input ? "input" : d.danger ? ".acts .btn" : ".acts .btn:last-child"} role="dialog" tabindex="-1" aria-modal="true" aria-label={d.title}
      onkeydown={(e) => { if (e.key === "Escape") close(); if (e.key === "Enter" && !(e.target instanceof HTMLButtonElement)) ok(); }}>
      <h2>{d.title}</h2>
      {#if d.message}<p class="muted">{d.message}</p>{/if}
      {#if dev.on && d.ua}
        <select class="field" aria-label="User-Agent preset" value={uaPresetOf(value.trim())} onchange={(e) => { const p = UA_PRESETS.find((x) => x.id === e.currentTarget.value); if (p && p.id !== "custom") value = p.ua; }}>
          {#each UA_PRESETS as p}<option value={p.id}>{p.label}</option>{/each}
        </select>
      {/if}
      {#if d.input}<input class="field" bind:value placeholder={d.input.placeholder} aria-label={d.input.placeholder || d.title} onfocus={(e) => e.currentTarget.select()} />{/if}
      {#if d.colors !== undefined}
        <div class="sw" role="radiogroup" aria-label="Colour" use:radios>
          {#each PALETTE as c}
            <button class="s" class:sel={c === color} style:background={c} role="radio" aria-checked={c === color} aria-label={colourName(c)} title={colourName(c)} onclick={() => (color = c)}></button>
          {/each}
        </div>
      {/if}
      <div class="acts">
        <button class="btn" onclick={close}>Cancel</button>
        <button class="btn {d.danger ? 'danger' : 'primary'}" onclick={ok}>{d.confirm}</button>
      </div>
    </div>
  </div>
{/if}

<style>
  /* Above every other panel: a confirm opened from one must not hide behind it. */
  .scrim { z-index: 125; padding-top: 16vh; }
  .dlg { width: min(400px, calc(100vw - 32px)); padding: 16px; display: grid; gap: 10px; }
  h2 { margin: 0; font-size: 14px; font-weight: 600; }
  p { margin: 0; line-height: 1.45; overflow-wrap: anywhere; white-space: pre-line; }
  h2 { overflow-wrap: anywhere; }
  .acts { display: flex; justify-content: flex-end; gap: 8px; margin-top: 4px; }
  .sw { display: flex; gap: 8px; padding: 4px; }
  .s { width: 24px; height: 24px; border-radius: 50%; border: 2px solid transparent; background-clip: padding-box; }
  .s.sel { box-shadow: 0 0 0 2px var(--raised), 0 0 0 4px var(--text); }
  .s:focus-visible { box-shadow: 0 0 0 2px var(--raised), 0 0 0 4px var(--accent); }
</style>
