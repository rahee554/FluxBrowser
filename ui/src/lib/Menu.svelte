<script lang="ts">
  import { tick } from "svelte";
  import { ui, closeMenu } from "./ui.svelte";
  import { send } from "./ipc.svelte";
  import MenuList from "./MenuList.svelte";

  let box: HTMLElement | undefined = $state();
  let pos = $state({ x: 0, y: 0 });

  $effect(() => {
    const m = ui.menu;
    if (!m || !box) return;
    const place = () => {
      const w = box!.offsetWidth, h = box!.offsetHeight;
      pos = { x: Math.max(4, Math.min(m.x, window.innerWidth - w - 4)), y: Math.max(4, Math.min(m.y, window.innerHeight - h - 4)) };
    };
    place();
    const ro = new ResizeObserver(place);
    ro.observe(box);
    box.querySelector<HTMLElement>("button:not([disabled])")?.focus({ preventScroll: true });
    return () => ro.disconnect();
  });
  // A right-click beside an open menu opens the menu of what is there, instead of only closing this one.
  async function next(e: MouseEvent) {
    e.preventDefault(); closeMenu();
    await tick();
    const { clientX, clientY } = e;
    document.elementFromPoint(clientX, clientY)?.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX, clientY, button: 2 }));
  }
  function escape() {
    const back = ui.menu?.opener;
    closeMenu();
    if (back && back !== document.body && back.isConnected) back.focus();
    else send({ cmd: "focus_page" });
  }
</script>

<svelte:window onblur={() => window.ipc && closeMenu()} onresize={closeMenu} />
{#if ui.menu}
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="backdrop" onpointerdown={(e) => e.button !== 2 && closeMenu()} oncontextmenu={next}></div>
  {#key ui.menu}
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div class="host" bind:this={box} style:left="{pos.x}px" style:top="{pos.y}px" onkeydown={(e) => { if (e.key === "Escape") { e.stopPropagation(); escape(); } else if (e.key === "Tab") { e.preventDefault(); escape(); } }}>
      <MenuList items={ui.menu.items} {pos} />
    </div>
  {/key}
{/if}

<style>
  .backdrop { position: fixed; inset: 0; z-index: 130; }
  .host { position: fixed; z-index: 131; }
</style>
