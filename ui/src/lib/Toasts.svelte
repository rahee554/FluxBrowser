<script lang="ts">
  import { ui, dl, dismissToast as dismiss, holdToasts, type Toast } from "./ui.svelte";
  import { cutout } from "./ipc.svelte";
  import { progress } from "./downloads";
  import Icon from "./Icon.svelte";
  import { fade } from "svelte/transition";
  import { cubicOut } from "svelte/easing";

  // Messages sit at the top right of the page. Menus and panels that open there are drawn above them.
  const act = (t: Toast, run: () => void) => { run(); dismiss(t.id); };
  const item = (t: Toast) => (t.dl ? dl.items.find((d) => d.id === t.dl) : undefined);
</script>

<div class="stack" class:low={ui.find} role="region" aria-label="Notifications" onpointerenter={() => holdToasts(true)} onpointerleave={() => holdToasts(false)} onfocusin={() => holdToasts(true)} onfocusout={() => holdToasts(false)}>
  {#each ui.toasts as t (t.id)}
    {@const d = item(t)}
    {@const pct = d ? progress([d]) : null}
    <div class="toast" class:err={t.level === "error"} class:tap={!!t.open} role={t.level === "error" ? "alert" : "status"} use:cutout={[ui.toasts.length, ui.find]} out:fade={{ duration: 180, easing: cubicOut }}>
      {#key t.rev}<span class="ic" aria-hidden="true"><Icon name={t.level === "error" ? "warn" : (t.icon ?? "info")} size={16} /></span>{/key}
      <div class="body">
        {#if d || t.title}<b>{d ? (d.kind === "extension" ? "Downloading extension" : "Downloading") : t.title}{#if pct !== null}<span class="pc">{Math.round(pct * 100)}%</span>{/if}</b>{/if}
        {#if t.open}<button class="txt hit" class:truncate={!!d || !!t.title} title={t.text} onclick={() => t.open && act(t, t.open)}>{t.text}</button>
        {:else}{#key t.rev}<span class="txt swap">{t.text}</span>{/key}{/if}
        {#if d}<span class="bar"><i class:any={pct === null} style:width={pct === null ? "35%" : `${pct * 100}%`}></i></span>{/if}
        {#if t.action && t.also}<div class="acts">{@render button(t, t.action, true)}{@render button(t, t.also, false)}</div>{/if}
      </div>
      {#if t.count}{#key t.count}<span class="n" aria-label="{t.count} times">{t.count}</span>{/key}{/if}
      {#if t.action && !t.also}{@render button(t, t.action, true)}{/if}
      <button class="icon-btn x" aria-label="Dismiss" onclick={() => dismiss(t.id)}><Icon name="x" size={14} /></button>
    </div>
  {/each}
</div>
{#snippet button(t: Toast, a: { label: string; run: () => void }, main: boolean)}<button class="act" class:main onclick={() => act(t, a.run)}>{a.label}</button>{/snippet}

<style>
  .stack { position: fixed; right: 22px; top: calc(var(--page-top, 80px) + 12px); z-index: 60; width: min(364px, calc(100vw - 44px)); display: grid; gap: 10px; }
  .stack.low { top: calc(var(--page-top, 80px) + 66px); }
  .stack:empty { display: none; }
  /* Glass: over a page the cutout shows this surface; over pages the browser draws, the blur picks up what is behind. */
  .toast {
    --tint: var(--accent);
    position: relative; isolation: isolate; overflow: hidden; display: flex; align-items: center; gap: 12px; min-height: 60px; padding: 12px 10px 12px 14px; border-radius: var(--radius);
    border: 1px solid light-dark(#c3c8d6, #565a68);
    background: linear-gradient(155deg, light-dark(#ffffffeb, #3a3d49e0), light-dark(#eef1f9e0, #23252de6));
    backdrop-filter: blur(24px) saturate(1.7);
    box-shadow: inset 0 1px 0 light-dark(#ffffff, #ffffff3d), inset 0 -1px 0 light-dark(#0f101a0d, #00000052);
  }
  :global(:root[data-glass]) .toast { border-color: var(--rim); background: var(--sheen), var(--pane); backdrop-filter: blur(22px) saturate(2); box-shadow: var(--edge); }
  .toast.err { --tint: var(--danger); }
  .toast::before { content: ""; position: absolute; z-index: -1; left: -40px; top: -60px; width: 190px; height: 170px; background: radial-gradient(closest-side, color-mix(in srgb, var(--tint) 30%, transparent), transparent); pointer-events: none; }
  .toast > * { animation: in 320ms var(--ease-out) backwards; }
  .toast > .body { animation-delay: 40ms; }
  @keyframes in { from { opacity: 0; transform: translateX(22px); } }
  /* A new text in the same message rises into place while the icon gives a small bounce. */
  .swap { animation: swap 260ms var(--ease-out); }
  @keyframes swap { from { opacity: 0; transform: translateY(9px); } }
  .toast > .ic { animation: bounce 420ms cubic-bezier(0.34, 1.7, 0.5, 1); }
  @keyframes bounce { from { opacity: 0; transform: scale(0.6); } }
  .n { flex: none; min-width: 20px; height: 20px; padding: 0 6px; border-radius: 10px; font-size: 11.5px; font-weight: 600; line-height: 20px; text-align: center; font-variant-numeric: tabular-nums; background: color-mix(in srgb, var(--tint) 18%, transparent); }
  .tap:hover { border-color: color-mix(in srgb, var(--tint) 60%, var(--border-strong)); }
  .ic { flex: none; width: 34px; height: 34px; border-radius: 11px; display: grid; place-items: center; color: var(--tint); background: color-mix(in srgb, var(--tint) 17%, transparent); box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--tint) 22%, transparent); }
  .body { flex: 1; min-width: 0; display: grid; gap: 2px; justify-items: start; }
  b { display: flex; width: 100%; font-weight: 600; }
  .pc { margin-left: auto; font-weight: 500; font-variant-numeric: tabular-nums; color: var(--text-muted); }
  .txt { max-width: 100%; text-align: left; overflow-wrap: anywhere; line-height: 1.45; }
  b + .txt { color: var(--text-muted); }
  /* The whole card is the target; the buttons stay above it. */
  .hit::after { content: ""; position: absolute; inset: 0; border-radius: inherit; }
  .hit:focus-visible { box-shadow: none; } .hit:focus-visible::after { box-shadow: inset 0 0 0 2px var(--accent); border-radius: var(--radius); }
  .bar { width: 100%; height: 5px; margin-top: 5px; border-radius: 3px; background: color-mix(in srgb, var(--text) 13%, transparent); overflow: hidden; }
  .bar i { display: block; height: 100%; border-radius: inherit; background: var(--tint); transition: width 160ms linear; }
  .bar i.any { animation: slide 1.1s var(--ease-in-out) infinite alternate; }
  @keyframes slide { to { transform: translateX(186%); } }
  .acts { display: flex; gap: 6px; margin-top: 7px; }
  .act { position: relative; z-index: 1; height: 28px; padding: 0 12px; border-radius: var(--r-full); font-weight: 600; white-space: nowrap; background: color-mix(in srgb, var(--text) 9%, transparent); }
  .act:hover { background: color-mix(in srgb, var(--text) 16%, transparent); }
  .act.main { color: var(--accent); background: color-mix(in srgb, var(--accent) 16%, transparent); }
  .act.main:hover { background: color-mix(in srgb, var(--accent) 26%, transparent); }
  .x { position: relative; z-index: 1; align-self: center; border-radius: 50%; }
</style>
