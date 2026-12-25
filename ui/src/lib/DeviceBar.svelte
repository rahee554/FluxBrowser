<script lang="ts">
  import { app, activeTab, tabTitle } from "./store.svelte";
  import { ui } from "./ui.svelte";
  import { send } from "./ipc.svelte";
  import { EMU_PRESETS } from "./emu";
  import Icon from "./Icon.svelte";
  import type { EmuReq } from "./types";

  const ids = $derived.by(() => {
    const own = ui.deviceIds.filter((i) => app.s.tabs.some((t) => t.id === i));
    const a = activeTab(app.s);
    return own.length ? own : a ? [a.id] : [];
  });
  const lead = $derived(app.s.tabs.find((t) => t.id === ids[0]));
  const emu = $derived(lead?.emulation ?? null);
  // select value: preset id, "custom", or "" (off). Emulation.name may be the id or the label.
  const cur = $derived(!emu ? "" : (EMU_PRESETS.find((p) => p.id === emu.name || p.label === emu.name)?.id ?? "custom"));
  let w = $state(390), h = $state(844), dpr = $state(2), mobile = $state(true);
  $effect(() => { if (emu) { w = emu.width; h = emu.height; dpr = emu.device_scale_factor; mobile = emu.mobile; } });
  const valid = $derived(w >= 50 && w <= 10000 && h >= 50 && h <= 10000 && dpr >= 0.5 && dpr <= 8);

  const apply = (emulation: EmuReq | null) => ids.length && send({ cmd: "set_emulation", ids, emulation });
  function pick(v: string) {
    if (!v) apply(null);
    else if (v === "custom") apply({ width: w, height: h, device_scale_factor: dpr, mobile });
    else apply({ preset: v });
  }
  const custom = () => valid && apply({ width: w, height: h, device_scale_factor: dpr, mobile });
  function close() { apply(null); ui.device = false; ui.deviceIds = []; }
</script>

{#if ui.device}
  <div class="dev" role="toolbar" aria-label="Device mode">
    <Icon name="device" size={14} />
    <span class="who truncate">{ids.length > 1 ? `${ids.length} tabs` : lead ? tabTitle(lead) : "No tab"}</span>
    <select class="field sel" aria-label="Device preset" value={cur} disabled={!ids.length} onchange={(e) => pick(e.currentTarget.value)}>
      <option value="">Off</option>
      {#each EMU_PRESETS as p}<option value={p.id}>{p.label}</option>{/each}
      <option value="custom">Custom</option>
    </select>
    {#if cur === "custom"}
      <input class="field n" type="number" aria-label="Width" min="50" max="10000" bind:value={w} onchange={custom} />
      <span class="x">×</span>
      <input class="field n" type="number" aria-label="Height" min="50" max="10000" bind:value={h} onchange={custom} />
      <input class="field n d" type="number" aria-label="Device pixel ratio" step="0.25" min="0.5" max="8" bind:value={dpr} onchange={custom} />
      <span class="x">DPR</span>
      <label class="chk"><input type="checkbox" bind:checked={mobile} onchange={custom} /> Mobile</label>
    {:else if emu}
      <span class="dims">{emu.width} × {emu.height} @{emu.device_scale_factor}x{emu.mobile ? " · touch" : ""}{emu.landscape ? " · landscape" : ""}</span>
    {/if}
    <button class="icon-btn" aria-label="Rotate" title="Rotate" disabled={!emu} onclick={() => apply({ rotate: true })}><Icon name="rotate" size={15} /></button>
    <button class="icon-btn end" aria-label="Close device mode (turns emulation off)" title="Close (turns emulation off)" onclick={close}><Icon name="x" size={14} /></button>
  </div>
{/if}

<style>
  .dev { display: flex; align-items: center; gap: 8px; height: 34px; padding: 0 8px 0 12px; background: linear-gradient(var(--surface-2), var(--surface-2)), var(--bar); border-bottom: 1px solid var(--border); color: var(--text-muted); font-size: 12px; }
  .who { max-width: 180px; }
  .sel { width: 150px; height: 24px; padding: 0 6px; }
  .n { width: 64px; height: 24px; padding: 0 6px; font-variant-numeric: tabular-nums; }
  .n.d { width: 56px; }
  .x { color: var(--text-faint); }
  .dims { font-variant-numeric: tabular-nums; color: var(--text); }
  .chk { display: flex; align-items: center; gap: 5px; }
  .end { margin-left: auto; }
</style>
