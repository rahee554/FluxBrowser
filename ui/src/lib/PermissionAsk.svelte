<script lang="ts">
  import { app, hostOf } from "./store.svelte";
  import { ui } from "./ui.svelte";
  import { cutout, send } from "./ipc.svelte";
  import type { PermissionKind } from "./types";
  import Icon from "./Icon.svelte";

  // A page asks for something, as in Chrome. One question at a time; camera and microphone are asked together.
  const WANT: Record<PermissionKind, [string, string]> = {
    camera: ["camera", "Use your camera"], microphone: ["mic", "Use your microphone"], location: ["place", "Know your location"],
    notifications: ["bell", "Show notifications"], clipboard: ["copy", "See what you copied"], other: ["info", "Use another feature"],
  };
  const MEDIA = ["camera", "microphone"];
  const mine = $derived(ui.asks.filter((a) => a.tab === app.s.active_tab_id));
  const q = $derived(mine[0]);
  // The same thing asked twice is one line.
  const all = $derived(q ? mine.filter((a, i) => a.origin === q.origin && (a.kind === q.kind || (MEDIA.includes(q.kind) && MEDIA.includes(a.kind))) && mine.findIndex((b) => b.origin === a.origin && b.kind === a.kind) === i) : []);
  const answer = (a: "always" | "visit" | "block" | "dismiss") => { for (const x of all) send({ cmd: "permission_answer", id: x.id, answer: a }); };
  // Buttons do nothing for a moment, so that a click meant for the page is not an answer.
  let ready = $state(false);
  const key = $derived(all.map((a) => a.id).join());
  $effect(() => { void key; ready = false; const t = setTimeout(() => (ready = true), 400); return () => clearTimeout(t); });
</script>

<svelte:window onkeydown={(e) => { if (e.key === "Escape" && q && !ui.menu && !ui.dialog) answer("dismiss"); }} />
{#if q}
  <div class="ask popup" role="alertdialog" aria-live="assertive" aria-label="{hostOf(q.origin)} asks for permission. Press F6 to answer." use:cutout={key}>
    <header><b class="truncate" title={q.origin}>{hostOf(q.origin)}</b><span class="muted">wants to</span>
      <button class="icon-btn" aria-label="Not now" title="Not now" onclick={() => answer("dismiss")}><Icon name="x" size={14} /></button></header>
    <ul>{#each all as a (a.id)}<li><Icon name={WANT[a.kind][0]} size={18} />{WANT[a.kind][1]}</li>{/each}</ul>
    <div class="acts">
      <button class="opt" disabled={!ready} onclick={() => answer("visit")}>Allow until I close this site</button>
      {#if !q.private}<button class="opt" disabled={!ready} onclick={() => answer("always")}>Always allow on this site</button>{/if}
      <button class="opt no" disabled={!ready} onclick={() => answer("block")}>{q.private ? "Block" : "Never allow"}</button>
    </div>
  </div>
{/if}

<style>
  .ask { position: fixed; left: 104px; top: calc(var(--page-top, 80px) + 8px); z-index: 59; width: 328px; max-width: calc(100vw - 24px); padding: 14px; }
  @media (max-width: 460px) { .ask { left: 12px; } }
  .ask > * { animation: in 240ms var(--ease-out) backwards; }
  .ask > ul { animation-delay: 30ms; } .ask > .acts { animation-delay: 60ms; }
  @keyframes in { from { opacity: 0; transform: translateY(-8px); } }
  header { display: flex; align-items: center; gap: 5px; } header .icon-btn { margin-left: auto; flex: none; width: 24px; height: 24px; }
  b { font-weight: 600; }
  ul { list-style: none; margin: 10px 0 14px; padding: 0; display: grid; gap: 10px; }
  li { display: flex; align-items: center; gap: 12px; } li :global(svg) { color: var(--accent); }
  .acts { display: grid; gap: 6px; }
  .opt { height: 34px; border-radius: var(--r-full); font-weight: 600; color: var(--accent); background: var(--accent-soft); transition: background var(--dur), opacity var(--dur-slow); }
  .opt:hover:not(:disabled) { background: color-mix(in srgb, var(--accent) 24%, transparent); }
  .opt:disabled { opacity: 0.6; }
  .opt.no { color: var(--text); background: var(--surface-2); } .opt.no:hover:not(:disabled) { background: var(--surface-3); }
</style>
