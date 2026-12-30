<script lang="ts">
  import { tick } from "svelte";
  import { cubicIn } from "svelte/easing";
  import { ui, dl, dismissToast as dismiss, holdToasts, setStay, type Toast } from "./ui.svelte";
  import { glide, moveRoom } from "./ipc.svelte";
  import { progress } from "./downloads";
  import { calm, look } from "./edition";
  import { lens } from "./glass";
  import { askHere } from "./logins.svelte";
  import Icon from "./Icon.svelte";

  // Messages float over the page at the side chosen in Settings. Menus and panels that open there are drawn above them.
  const act = (t: Toast, run: () => void) => { run(); dismiss(t.id); };
  const item = (t: Toast) => (t.dl ? dl.items.find((d) => d.id === t.dl) : undefined);
  const place = $derived(look().toast_place);
  $effect(() => setStay(look().toast_stay));

  // They come from the nearest edge and leave by it. The hole in the page is larger meanwhile (moveRoom).
  const FAR = 36, IN = 420, OUT = 220;
  const way = (): [number, number] => (place.endsWith("left") ? [-FAR, 0] : place.endsWith("right") ? [FAR, 0] : [0, place === "top" ? -FAR : FAR]);
  const room = ([x, y]: [number, number]) => [Math.max(4, -x), Math.max(4, -y), Math.max(4, x), Math.max(4, y)];
  function arrive(card: HTMLElement) {
    card.classList.remove("wait");
    if (calm()) return;
    const [x, y] = way();
    moveRoom(card.parentElement!, room([x, y]), IN);
    card.animate([{ opacity: 0, transform: `translate(${x}px, ${y}px) scale(0.96)` }, { opacity: 1, offset: 0.45 }, { opacity: 1, transform: "none" }], { duration: IN, easing: "cubic-bezier(0.22, 1.12, 0.36, 1)" });
  }
  function go(card: HTMLElement) {
    if (calm()) return { duration: 0 };
    const [x, y] = way();
    moveRoom(card.parentElement!, room([x, y]), OUT + 40);
    return { duration: OUT, easing: cubicIn, css: (t: number, u: number) => `opacity:${t};transform:translate(${x * u}px, ${y * u}px) scale(${1 - 0.04 * u})` };
  }

  // When one of several leaves, the others slide into its place.
  let stack: HTMLElement | undefined = $state();
  let tops = new Map<string, number>();
  const slots = () => [...(stack?.children ?? [])] as HTMLElement[];
  const note = () => (tops = new Map(slots().map((s) => [s.dataset.id!, s.offsetTop + (stack?.offsetTop ?? 0)])));
  $effect(() => { void ui.toasts.length; void tick().then(note); });
  function closeUp() {
    const was = tops;
    note();
    if (calm()) return;
    for (const s of slots()) {
      const by = (was.get(s.dataset.id!) ?? 0) - (tops.get(s.dataset.id!) ?? 0);
      if (!was.has(s.dataset.id!) || Math.abs(by) < 2) continue;
      moveRoom(s, [0, Math.max(0, -by), 0, Math.max(0, by)], 300);
      s.firstElementChild?.animate([{ transform: `translateY(${by}px)` }, { transform: "none" }], { duration: 280, easing: "cubic-bezier(0.16, 1, 0.3, 1)" });
    }
  }
</script>

<div class="stack {place}" class:low={ui.find} class:lower={!!askHere()} bind:this={stack} role="region" aria-label="Notifications" onpointerenter={() => holdToasts(true)} onpointerleave={() => holdToasts(false)} onfocusin={() => holdToasts(true)} onfocusout={() => holdToasts(false)}>
  {#each ui.toasts as t (t.id)}
    {@const d = item(t)}
    {@const pct = d ? progress([d]) : null}
    <div class="slot" data-id={t.id} use:glide={{ key: [ui.toasts.length, ui.find, place, !!askHere()], shown: () => { const c = stack?.querySelector<HTMLElement>(`[data-id="${t.id}"] > .toast`); if (c) arrive(c); } }}>
    <div class="toast wait" class:err={t.level === "error"} class:tap={!!t.open} role={t.level === "error" ? "alert" : "status"} use:lens out:go onoutroend={() => void tick().then(closeUp)}>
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
    </div>
  {/each}
</div>
{#snippet button(t: Toast, a: { label: string; run: () => void }, main: boolean)}<button class="act" class:main onclick={() => act(t, a.run)}>{a.label}</button>{/snippet}

<style>
  .stack { position: fixed; z-index: 60; width: min(348px, calc(100vw - 32px)); display: grid; gap: 8px; top: calc(var(--page-top, 80px) + 12px); right: calc(var(--page-right, 0px) + 18px); }
  .stack:is(.top_left, .bottom_left) { right: auto; left: calc(var(--page-left, 0px) + 14px); }
  .stack:is(.top, .bottom) { right: auto; left: 50%; margin-left: max(-174px, calc(16px - 50vw)); }
  .stack:is(.bottom_left, .bottom, .bottom_right) { top: auto; bottom: calc(var(--page-bottom, 0px) + 14px); }
  .stack.low:is(.top_right, .top) { top: calc(var(--page-top, 80px) + 66px); }
  .stack.lower.top_right { top: calc(var(--page-top, 80px) + 190px); } /* below the question to save a password */
  .stack:empty { display: none; }
  /* The hole in the page has the shape of the slot; the card in it moves. */
  .slot { border-radius: calc(var(--radius) + 6px); }
  .toast {
    --tint: var(--accent);
    position: relative; isolation: isolate; overflow: hidden; display: flex; align-items: center; gap: 11px; min-height: 52px; padding: 9px 8px 9px 12px; border-radius: inherit;
    border: 1px solid var(--border-strong); background: var(--raised);
  }
  .toast.wait { opacity: 0; }
  /* Liquid glass: thin enough to see the page through it. The lens (glass.ts) bends the page along the rim; light catches the edge. */
  :global(:root[data-glass]) .toast {
    border-color: transparent;
    background: linear-gradient(160deg, light-dark(#ffffffb8, #ffffff17), transparent 46%), light-dark(#f2f4faa3, #1a1c24b5);
    backdrop-filter: blur(16px) saturate(1.9); backdrop-filter: var(--lens, ) blur(7px) saturate(1.8);
    box-shadow: inset 0 0 0 1px light-dark(#ffffff8c, #ffffff1f), inset 1.5px 1.5px 1px -0.5px light-dark(#ffffff, #ffffff8f), inset -1.5px -1.5px 1px -0.5px light-dark(#ffffffcc, #ffffff40), inset 0 -10px 18px -12px light-dark(#0f101a1f, #00000066), inset 0 0 0 1.5px light-dark(#0f101a14, #00000040);
  }
  .toast.err { --tint: var(--danger); }
  /* A new text in the same message rises into place while the icon gives a small bounce. */
  .swap { animation: swap 260ms var(--ease-out); }
  @keyframes swap { from { opacity: 0; transform: translateY(9px); } }
  .n { flex: none; min-width: 20px; height: 20px; padding: 0 6px; border-radius: 10px; font-size: 11.5px; font-weight: 600; line-height: 20px; text-align: center; font-variant-numeric: tabular-nums; background: color-mix(in srgb, var(--tint) 18%, transparent); }
  .ic { flex: none; width: 30px; height: 30px; border-radius: 50%; display: grid; place-items: center; color: var(--tint); background: color-mix(in srgb, var(--tint) 18%, transparent); }
  .body { flex: 1; min-width: 0; display: grid; gap: 2px; justify-items: start; }
  b { display: flex; width: 100%; font-weight: 600; }
  .pc { margin-left: auto; font-weight: 500; font-variant-numeric: tabular-nums; color: var(--text-muted); }
  .txt { max-width: 100%; text-align: left; overflow-wrap: anywhere; line-height: 1.45; }
  b + .txt { color: color-mix(in srgb, var(--text) 82%, transparent); }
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
