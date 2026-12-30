<script lang="ts">
  import type { TabState } from "./types";
  // Signature dot. States: active = filled + ring, loading = spinning ring, suspended/unloaded = hollow,
  // crashed/error = warning triangle, background = small filled dot (group/session colour).
  let { state, color = null, thumb = undefined }: { state: TabState; color?: string | null; thumb?: string } = $props();
  const c = $derived(color ?? "var(--dot-neutral)");
</script>

{#if state === "crashed" || state === "error"}
  <span class="dot warn" aria-hidden="true">
    <svg viewBox="0 0 12 12" width="12" height="12"><path d="M6 1.2 11.2 10.4H.8z" fill="var(--danger)" /><path d="M6 4.6v2.7M6 8.6v.1" stroke="#fff" stroke-width="1.2" stroke-linecap="round" /></svg>
  </span>
{:else}
  <span class="dot {state}" style:--c={c} aria-hidden="true">{#if state === "idle" && thumb}<img class="pv" src={thumb} alt="" />{/if}</span>
{/if}

<style>
  /* min 8px; background = small solid, active = solid + ring, loading = arc, suspended = hollow ring, unloaded = dotted ring */
  .dot { flex: none; position: relative; width: max(8px, var(--dot-size)); height: max(8px, var(--dot-size)); border-radius: 50%; background: var(--c); opacity: 0.7; box-shadow: 0 0 0 1px var(--surface); transition: all var(--dur) var(--ease); }
  .dot.active { opacity: 1; }
  .dot.active::after { content: ""; position: absolute; inset: -3px; border-radius: 50%; border: 1.5px solid var(--c); }
  .dot.loading { background: transparent; box-sizing: border-box; min-width: 10px; min-height: 10px; border: 2px solid color-mix(in srgb, var(--c) 30%, transparent); border-top-color: var(--c); opacity: 1; animation: spin 0.7s linear infinite; }
  :global(:root[data-motion="less"]) .dot.loading { animation: none !important; border-color: var(--c); }
  .dot.suspended { background: transparent; border: 1.5px solid var(--c); opacity: 0.8; }
  .dot.frozen { background: color-mix(in srgb, var(--c) 45%, #8fb4e0); box-shadow: 0 0 0 1px var(--surface), 0 0 0 2.5px color-mix(in srgb, #8fb4e0 55%, transparent); opacity: 0.85; }
  .dot.idle { background: transparent; border: 1.5px solid var(--c); opacity: 0.65; }
  .dot.unloaded { background: transparent; border: 1.5px dotted var(--c); opacity: 0.8; box-shadow: none; }
  .pv { display: none; position: absolute; left: 14px; top: -6px; z-index: 5; width: 160px; border-radius: 6px; border: 1px solid var(--border); box-shadow: 0 6px 20px #0006; pointer-events: none; }
  .dot:hover .pv { display: block; }
  .warn { display: inline-grid; place-items: center; width: 12px; height: 12px; margin: -2px; }
</style>
