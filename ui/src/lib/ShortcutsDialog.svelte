<script lang="ts">
  import { ui } from "./ui.svelte";
  import { cutout, modal } from "./ipc.svelte";
  import Icon from "./Icon.svelte";
  import { shortcuts } from "./shortcuts";

  let q = $state("");
  const rows = $derived(shortcuts().filter((s) => s.keys.length && `${s.label} ${s.group} ${s.keys.join(" ")}`.toLowerCase().includes(q.trim().toLowerCase())));
  const groups = $derived([...new Set(rows.map((s) => s.group))]);
  const close = () => (ui.shortcuts = false);
</script>

{#if ui.shortcuts}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="scrim" onpointerdown={(e) => e.target === e.currentTarget && close()}>
    <div class="dlg popup" use:cutout use:modal={"input"} role="dialog" tabindex="-1" aria-modal="true" aria-label="Keyboard shortcuts" onkeydown={(e) => e.key === "Escape" && close()}>
      <header><h2>Keyboard shortcuts</h2><button class="icon-btn" aria-label="Close" title="Close (Esc)" onclick={close}><Icon name="x" /></button></header>
      <input class="field" bind:value={q} placeholder="Search shortcuts" aria-label="Search shortcuts" />
      <div class="list">
        {#each groups as g}
          <h3>{g}</h3>
          {#each rows.filter((s) => s.group === g) as s}
            <div class="r"><span>{s.label}</span><span class="keys">{#each s.keys as k}<kbd>{k}</kbd>{/each}</span></div>
          {/each}
        {:else}<p class="muted">No matching shortcuts.</p>{/each}
      </div>
    </div>
  </div>
{/if}

<style>
  .scrim { z-index: 100; padding-top: 10vh; }
  .dlg { width: min(560px, calc(100vw - 32px)); max-height: 76vh; padding: 16px; display: grid; grid-template-rows: auto auto 1fr; gap: 10px; }
  header { display: flex; align-items: center; justify-content: space-between; }
  h2 { margin: 0; font-size: 14px; font-weight: 600; }
  h3 { margin: 10px 0 2px; font-size: 12px; font-weight: 600; color: var(--text-muted); }
  .list { overflow-y: auto; min-height: 0; }
  .r { display: flex; justify-content: space-between; gap: 12px; padding: 4px 0; font-size: 12.5px; }
  .keys { display: flex; gap: 6px; flex: none; }
</style>
