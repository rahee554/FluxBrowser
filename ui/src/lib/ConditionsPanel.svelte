<script lang="ts">
  import type { NetPreset, Tab } from "./types";
  import { conds, defaultCond } from "./dock.net.svelte";
  import { radios, send } from "./ipc.svelte";
  import { feat } from "./edition";

  let { tab }: { tab: Tab } = $props();
  const PRESETS: { id: NetPreset; label: string; hint: string }[] = [
    { id: "none", label: "None", hint: "No throttling" }, { id: "offline", label: "Offline", hint: "All requests fail" },
    { id: "slow3g", label: "Slow 3G", hint: "400 kbps, 400 ms" }, { id: "fast3g", label: "Fast 3G", hint: "1.6 Mbps, 150 ms" },
    { id: "4g", label: "4G", hint: "9 Mbps, 60 ms" }, { id: "custom", label: "Custom", hint: "Set your own" },
  ];
  const UAS = [
    { id: "desktop", label: "Desktop Chrome", ua: "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0.0.0 Safari/537.36" },
    { id: "iphone", label: "iPhone Safari", ua: "Mozilla/5.0 (iPhone; CPU iPhone OS 17_5 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.5 Mobile/15E148 Safari/604.1" },
    { id: "android", label: "Android Chrome", ua: "Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0.0.0 Mobile Safari/537.36" },
    { id: "bot", label: "Googlebot", ua: "Mozilla/5.0 (compatible; Googlebot/2.1; +http://www.google.com/bot.html)" },
  ];
  // Conditions are write-only in the contract, so the last chosen values are remembered per tab in memory.
  const c = $derived(conds[tab.id] ?? defaultCond());
  const uaPreset = $derived(c.ua == null ? "" : UAS.find((u) => u.ua === c.ua)?.id ?? "custom");

  function apply(patch: Partial<typeof c>) {
    const n = { ...c, ...patch };
    conds[tab.id] = n;
    send({ cmd: "net_conditions", id: tab.id, preset: n.preset, ...(n.preset === "custom" ? { down_kbps: n.down, up_kbps: n.up, latency_ms: n.lat } : {}), disable_cache: n.noCache, user_agent: feat("per_tab_ua") ? n.ua : null });
  }
  function pickUa(v: string) { apply({ ua: v === "" ? null : v === "custom" ? (c.ua ?? "") : UAS.find((u) => u.id === v)!.ua }); }
  const reset = () => apply({ ...defaultCond() });
  const active = $derived(c.preset !== "none" || c.noCache || c.ua != null);
</script>

<div class="wrap">
  <section>
    <h3>Network throttling</h3>
    <div class="seg" role="radiogroup" aria-label="Throttling preset" use:radios>
      {#each PRESETS as p}
        <button role="radio" aria-checked={c.preset === p.id} class:on={c.preset === p.id} title={p.hint} onclick={() => apply({ preset: p.id })}>{p.label}</button>
      {/each}
    </div>
    <p class="hint">{PRESETS.find((p) => p.id === c.preset)?.hint}. Applies to this tab only.</p>
    {#if c.preset === "custom"}
      <div class="row3">
        <label>Download (kbps)<input class="field" type="number" min="0" value={c.down} onchange={(e) => apply({ down: +e.currentTarget.value })} /></label>
        <label>Upload (kbps)<input class="field" type="number" min="0" value={c.up} onchange={(e) => apply({ up: +e.currentTarget.value })} /></label>
        <label>Latency (ms)<input class="field" type="number" min="0" value={c.lat} onchange={(e) => apply({ lat: +e.currentTarget.value })} /></label>
      </div>
    {/if}
  </section>
  <section>
    <h3>Cache</h3>
    <label class="chk"><input type="checkbox" checked={c.noCache} onchange={(e) => apply({ noCache: e.currentTarget.checked })} />Disable cache</label>
  </section>
  {#if feat("per_tab_ua")}<section>
    <h3>User-Agent</h3>
    <select class="field" aria-label="User-Agent preset" value={uaPreset} onchange={(e) => pickUa(e.currentTarget.value)}>
      <option value="">Browser default</option>
      {#each UAS as u}<option value={u.id}>{u.label}</option>{/each}
      <option value="custom">Custom…</option>
    </select>
    {#if uaPreset !== ""}
      <input class="field mono" aria-label="User-Agent string" value={c.ua ?? ""} onchange={(e) => apply({ ua: e.currentTarget.value })} />
    {/if}
  </section>{/if}
  <div class="foot">
    <span class="state" class:on={tab.net_conditions_active}>{tab.net_conditions_active ? "Conditions active on this tab" : "No conditions active"}</span>
    <button class="btn" disabled={!active} onclick={reset}>Reset all</button>
  </div>
</div>

<style>
  .wrap { padding: 12px 14px; overflow: auto; display: grid; grid-template-columns: repeat(auto-fit, minmax(300px, 1fr)); align-content: start; gap: 14px 24px; }
  h3 { margin: 0 0 6px; font-size: 11px; text-transform: uppercase; letter-spacing: 0.05em; color: var(--text-faint); font-weight: 600; }
  section { display: flex; flex-direction: column; gap: 6px; }
  .seg { display: inline-flex; align-self: flex-start; padding: 2px; gap: 2px; border-radius: var(--radius); background: var(--surface-2); border: 1px solid var(--border); flex-wrap: wrap; }
  .seg button { height: 24px; padding: 0 12px; border-radius: 6px; color: var(--text-muted); font-size: 12px; }
  .seg button:hover { color: var(--text); }
  .seg button.on { background: var(--raised); color: var(--text); box-shadow: 0 1px 2px light-dark(#0f101a1f, #00000066), 0 0 0 1px var(--border); }
  .hint { margin: 0; font-size: 12px; color: var(--text-faint); }
  .row3 { display: grid; grid-template-columns: repeat(3, 1fr); gap: 10px; }
  label { display: flex; flex-direction: column; gap: 4px; font-size: 11px; color: var(--text-muted); }
  .chk { flex-direction: row; align-items: center; gap: 6px; font-size: 12px; color: var(--text); }
  .mono { font-family: var(--mono); font-size: 11.5px; }
  .foot { grid-column: 1 / -1; display: flex; align-items: center; justify-content: space-between; padding-top: 8px; border-top: 1px solid var(--border); }
  .state { font-size: 12px; color: var(--text-faint); } .state.on { color: var(--warn); }
  .btn:disabled { opacity: 0.4; }
</style>
