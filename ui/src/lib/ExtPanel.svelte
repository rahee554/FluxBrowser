<script lang="ts">
  import { onMount } from "svelte";
  import { app } from "./store.svelte";
  import { send } from "./ipc.svelte";
  import { extItems } from "./actions";
  import { menuAt } from "./ui.svelte";
  import Icon from "./Icon.svelte";

  // The side panel of an extension is its own page in a native view: this keeps the room for it beside the page
  // (docs/IPC.md, ext_panel_area), with its name and the cross.
  const ext = $derived(app.s.extensions?.find((e) => e.id === app.s.ext_panel));
  const MIN = 300; // what Chrome's side panel is at least; pages are made for it
  const stored = () => { try { return Number(localStorage.getItem("dl.xp.w")) || 380; } catch { return 380; } };
  const fit = (v: number) => Math.max(MIN, Math.min(window.innerWidth - 320, v));
  let asked = $state(stored()), room = $state(window.innerWidth);
  const w = $derived(Math.max(MIN, Math.min(room - 320, asked)));
  const keep = () => { try { localStorage.setItem("dl.xp.w", String(Math.round(asked))); } catch { /* ignore */ } };

  let slot: HTMLElement | undefined = $state();
  let last = "";
  function measure() {
    room = window.innerWidth;
    if (!slot) return;
    const r = slot.getBoundingClientRect(), a = { x: Math.round(r.left), y: Math.round(r.top), w: Math.round(r.width), h: Math.round(r.height) };
    const key = Object.values(a).join();
    if (key !== last) { last = key; send({ cmd: "ext_panel_area", ...a }); }
  }
  onMount(() => {
    const ro = new ResizeObserver(measure);
    ro.observe(slot!);
    ro.observe(document.querySelector(".page")!); // it moves when the bars or another panel change
    window.addEventListener("resize", measure);
    measure();
    return () => {
      ro.disconnect();
      window.removeEventListener("resize", measure);
      send({ cmd: "ext_panel_area", x: 0, y: 0, w: 0, h: 0 });
    };
  });

  function drag(e: PointerEvent) {
    const el = e.currentTarget as HTMLElement, x0 = e.clientX, w0 = w;
    el.setPointerCapture(e.pointerId);
    const move = (ev: PointerEvent) => { asked = fit(w0 + x0 - ev.clientX); };
    const up = () => { el.removeEventListener("pointermove", move); el.removeEventListener("lostpointercapture", up); keep(); };
    el.addEventListener("pointermove", move); el.addEventListener("lostpointercapture", up);
  }
  function key(e: KeyboardEvent) {
    const d = e.key === "ArrowLeft" ? 24 : e.key === "ArrowRight" ? -24 : 0;
    if (!d) return;
    e.preventDefault();
    asked = fit(w + d);
    keep();
  }
</script>

<aside aria-label="{ext?.name ?? "Extension"} side panel" style="width:{w}px">
  <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
  <div class="grip" role="separator" tabindex="0" aria-orientation="vertical" aria-label="Resize the side panel" onpointerdown={drag} onkeydown={key}></div>
  <header role="group" aria-label="Side panel" oncontextmenu={(e) => { if (ext) { e.preventDefault(); e.stopPropagation(); menuAt(e.currentTarget, extItems(ext)); } }}>
    {#if ext?.icon}<img src={ext.icon} alt="" width="16" height="16" draggable="false" />{/if}
    <span class="truncate">{ext?.name ?? "Extension"}</span>
    <button class="icon-btn" aria-label="Close side panel" title="Close side panel" onclick={() => send({ cmd: "ext_panel_close" })}><Icon name="x" size={14} /></button>
  </header>
  <div class="slot" bind:this={slot}></div>
</aside>

<style>
  aside { position: relative; flex: none; display: flex; flex-direction: column; min-width: 0; min-height: 0; padding-left: 8px; background: var(--surface); border-left: 1px solid var(--border); }
  header { flex: none; display: flex; align-items: center; gap: 8px; height: 34px; padding: 0 6px 0 6px; }
  header span { flex: 1; min-width: 0; font-size: 12px; font-weight: 600; }
  header img { object-fit: contain; }
  header .icon-btn { width: 24px; height: 24px; }
  .slot { flex: 1; min-height: 0; margin: 0 6px 6px 0; } /* its corners are rounded in Rust: PANEL_ROUND in webviews.rs */
  /* The page and the panel are native windows above this: the grip needs room of its own. */
  .grip { position: absolute; z-index: 2; left: 0; top: 0; bottom: 0; width: 8px; touch-action: none; cursor: ew-resize; }
  .grip::after { content: ""; position: absolute; inset: 0; margin: auto; width: 3px; height: 36px; border-radius: 2px; background: var(--border-strong); transition: background var(--dur), transform var(--dur); }
  .grip:hover::after, .grip:active::after, .grip:focus-visible::after { background: var(--accent); transform: scale(1.35); }
  .grip:focus-visible { box-shadow: none; }
</style>
