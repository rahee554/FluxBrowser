<script lang="ts">
  import { app, activeTab, openSettings } from "./store.svelte";
  import { ui, menuAt } from "./ui.svelte";
  import { send } from "./ipc.svelte";
  import Icon from "./Icon.svelte";
  import type { ExtInfo } from "./types";

  const exts = $derived(app.s.extensions ?? []);
  const tab = $derived(activeTab(app.s));
  const off = (e: ExtInfo) => !e.enabled || (!!tab && e.off_sessions.includes(tab.session_id));
  const pinned = $derived(exts.filter((e) => e.pinned));

  // A popup is a native view above the chrome: clicking anywhere in the chrome closes it (Rust toggles on the same icon).
  let openId: string | null = null;
  function closePopup() { if (openId) { openId = null; send({ cmd: "ext_close_popup" }); } }
  // Resting on the button prepares an empty popup view, so the press only has to load the page.
  let rest: ReturnType<typeof setTimeout> | undefined;
  const hover = () => { clearTimeout(rest); if (tab) rest = setTimeout(() => send({ cmd: "ext_popup_warm" }), 60); };
  const leave = () => clearTimeout(rest);
  function press(e: ExtInfo, ev: PointerEvent) { if (ev.button === 0 && e.has_popup) run(e, ev.currentTarget as Element); }
  function run(e: ExtInfo, el: Element, focus = false) {
    if (off(e) || !tab) return;
    if (e.has_popup || e.has_click) { const r = el.getBoundingClientRect(); if (e.has_popup) openId = e.id; send({ cmd: "ext_popup", id: e.id, x: Math.round(r.right), y: Math.round(r.bottom + 2), focus }); }
    else if (e.has_options) send({ cmd: "ext_options", id: e.id });
  }
  const manage = () => openSettings("Extensions");
  function puzzle(el: Element) {
    menuAt(el, [
      ...exts.map((e) => ({ label: e.name, icon: e.pinned ? "pin" : "puzzle", hint: off(e) ? "Off" : undefined, run: () => (off(e) || !(e.has_popup || e.has_click || e.has_options) ? manage() : run(e, el)) })),
      ...(exts.length ? [{ sep: true }] : []),
      { label: "Manage extensions", icon: "puzzle", run: manage },
    ]);
  }
  function ctx(e: ExtInfo, ev: MouseEvent) {
    ev.preventDefault();
    menuAt(ev.currentTarget as Element, [
      { label: "Options", disabled: !e.has_options || off(e), run: () => send({ cmd: "ext_options", id: e.id }) },
      { label: "Unpin from toolbar", run: () => send({ cmd: "ext_pin", id: e.id, pinned: false }) },
      { label: "Manage extensions", run: manage },
    ]);
  }
</script>

<svelte:window onkeydown={(ev) => { if (openId && ev.key === "Escape") closePopup(); }} onpointerdown={(ev) => { if (openId && !(ev.target as Element).closest?.(".ext")) closePopup(); }} />
{#each pinned as e (e.id)}
  <button class="icon-btn ext" class:dim={off(e)} aria-label={e.name} title={e.name + (off(e) ? " (off)" : "")} disabled={!tab}
    onpointerenter={hover} onpointerleave={leave} onpointerdown={(ev) => press(e, ev)}
    onclick={(ev) => { if (!e.has_popup || !ev.detail) run(e, ev.currentTarget, true); }} oncontextmenu={(ev) => ctx(e, ev)}>
    {#if e.icon}<img src={e.icon} alt="" width="16" height="16" />{:else}<span class="ph">{e.name.slice(0, 1).toUpperCase()}</span>{/if}
  </button>
{/each}
<button class="icon-btn" aria-haspopup="menu" aria-label="Extensions" title="Extensions" onpointerenter={hover} onpointerleave={leave} onclick={(e) => puzzle(e.currentTarget)}><Icon name="puzzle" /></button>

<style>
  .ext img { object-fit: contain; }
  .dim { opacity: 0.45; }
  .ph { font-size: 11px; font-weight: 700; width: 16px; height: 16px; display: grid; place-items: center; border-radius: 4px; background: var(--surface-3); }
</style>
