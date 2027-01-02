<script lang="ts" module>
  let shown = 0; // a change of side replaces the panel: only the last one to go gives the room back
</script>

<script lang="ts">
  import { onMount } from "svelte";
  import { app } from "./store.svelte";
  import { send } from "./ipc.svelte";
  import type { DevtoolsSide } from "./types";
  import { DT_SIDES, feat } from "./edition";
  import { ui } from "./ui.svelte";
  import { runShortcut, withHint } from "./shortcuts";
  import Icon from "./Icon.svelte";

  // WebView2's own DevTools, a native window: this keeps the room for it beside the page (docs/IPC.md, devtools_area).
  let { side }: { side: Exclude<DevtoolsSide, "window"> } = $props();
  const ls = (k: string, d: number) => { try { return Number(localStorage.getItem(k)) || d; } catch { return d; } };
  let w = $state(ls("dl.dt.w", 480)), h = $state(ls("dl.dt.h", 320));
  const keep = () => { try { localStorage.setItem("dl.dt.w", String(Math.round(w))); localStorage.setItem("dl.dt.h", String(Math.round(h))); } catch { /* ignore */ } };
  const setW = (v: number) => (w = Math.max(280, Math.min(window.innerWidth - 240, v)));
  const setH = (v: number) => (h = Math.max(140, Math.min(window.innerHeight - 200, v)));

  let slot: HTMLElement | undefined = $state();
  let last = "";
  function measure() {
    if (!slot) return;
    const r = slot.getBoundingClientRect(), a = { x: Math.round(r.left), y: Math.round(r.top), w: Math.round(r.width), h: Math.round(r.height) };
    const key = Object.values(a).join();
    if (key !== last) { last = key; send({ cmd: "devtools_area", ...a }); }
  }
  onMount(() => {
    shown++;
    const ro = new ResizeObserver(measure);
    ro.observe(slot!);
    ro.observe(document.querySelector(".page")!); // it moves when the bars or another panel change
    window.addEventListener("resize", measure);
    measure();
    return () => {
      ro.disconnect();
      window.removeEventListener("resize", measure);
      shown--;
      queueMicrotask(() => { if (!shown) send({ cmd: "devtools_area", x: 0, y: 0, w: 0, h: 0 }); });
    };
  });

  function drag(e: PointerEvent) {
    const el = e.currentTarget as HTMLElement, x0 = e.clientX, y0 = e.clientY, w0 = w, h0 = h;
    el.setPointerCapture(e.pointerId);
    const move = (ev: PointerEvent) => { if (side === "bottom") setH(h0 + y0 - ev.clientY); else setW(w0 + (side === "right" ? x0 - ev.clientX : ev.clientX - x0)); };
    const up = () => { el.removeEventListener("pointermove", move); el.removeEventListener("lostpointercapture", up); keep(); };
    el.addEventListener("pointermove", move); el.addEventListener("lostpointercapture", up);
  }
  function key(e: KeyboardEvent) {
    const grow = { bottom: "ArrowUp", right: "ArrowLeft", left: "ArrowRight" }[side], less = { bottom: "ArrowDown", right: "ArrowRight", left: "ArrowLeft" }[side];
    const d = e.key === grow ? 24 : e.key === less ? -24 : 0;
    if (!d) return;
    e.preventDefault();
    if (side === "bottom") setH(h + d); else setW(w + d);
    keep();
  }
  const pick = (s: DevtoolsSide) => send({ cmd: "set_settings", settings: { devtools_side: s } });
</script>

<section class={side} aria-label="DevTools" style={side === "bottom" ? `height:${h}px` : `width:${w}px`}>
  <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
  <div class="grip" role="separator" tabindex="0" aria-orientation={side === "bottom" ? "horizontal" : "vertical"} aria-label="Resize DevTools" onpointerdown={drag} onkeydown={key}></div>
  <header>
    {#if feat("responsive_toolbar")}<!-- WebView2's DevTools have no device button of their own --><button class="icon-btn first" class:on={ui.device} aria-pressed={ui.device} aria-label="Device mode" title={withHint("Device mode: phone and tablet sizes", "device_mode")} onclick={() => runShortcut("device_mode")}><Icon name="device" size={15} /></button>{/if}
    <span>DevTools</span>
    {#each DT_SIDES as [s, label, icon] (s)}<button class="icon-btn" class:on={s === side} aria-pressed={s === "window" ? undefined : s === side} aria-label="DevTools position: {label}" title={label} onclick={() => pick(s)}><Icon name={icon} size={14} /></button>{/each}
    <button class="icon-btn" aria-label="Close DevTools" title="Close DevTools (F12)" onclick={() => app.s.active_tab_id && send({ cmd: "devtools_close", id: app.s.active_tab_id })}><Icon name="x" size={14} /></button>
  </header>
  <div class="slot" bind:this={slot}></div>
</section>

<style>
  section { position: relative; flex: none; display: flex; flex-direction: column; min-width: 0; min-height: 0; background: var(--bar); }
  .right { border-left: 1px solid var(--border); } .left { border-right: 1px solid var(--border); } .bottom { border-top: 1px solid var(--border); }
  header { flex: none; display: flex; align-items: center; gap: 2px; height: 30px; padding: 0 6px 0 12px; }
  header span { flex: 1; font-size: 12px; font-weight: 600; color: var(--text-muted); }
  header .icon-btn { width: 24px; height: 24px; } header .first { margin: 0 6px 0 -6px; }
  .slot { flex: 1; min-height: 0; }
  /* The page and the DevTools are native windows above this: the grip needs room of its own. */
  .right { padding-left: 8px; } .left { padding-right: 8px; } .bottom { padding-top: 4px; }
  .grip { position: absolute; z-index: 2; touch-action: none; }
  .grip::after { content: ""; position: absolute; inset: 0; margin: auto; border-radius: 2px; background: var(--border-strong); transition: background var(--dur), transform var(--dur); }
  .right .grip::after, .left .grip::after { width: 3px; height: 36px; } .bottom .grip::after { width: 36px; height: 3px; }
  .grip:hover::after, .grip:active::after, .grip:focus-visible::after { background: var(--accent); transform: scale(1.35); }
  .grip:focus-visible { box-shadow: none; }
  .right .grip { left: 0; top: 0; bottom: 0; width: 8px; cursor: ew-resize; } .left .grip { right: 0; top: 0; bottom: 0; width: 8px; cursor: ew-resize; }
  .bottom .grip { left: 0; right: 0; top: 0; height: 8px; cursor: ns-resize; }
</style>
