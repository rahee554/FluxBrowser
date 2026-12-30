<script lang="ts">
  import { closeMenu, ui, type MenuItem } from "./ui.svelte";
  import { cutout } from "./ipc.svelte";
  import Avatar from "./Avatar.svelte";
  import Icon from "./Icon.svelte";
  import MenuList from "./MenuList.svelte";

  let { items, sub = false, top = 0, pos = null, onback }: { items: MenuItem[]; sub?: boolean; top?: number; pos?: unknown; onback?: () => void } = $props();
  let open = $state(-1);
  let byKey = $state(false);
  let flip = $state(false), dy = $state(0);
  let el: HTMLElement | undefined = $state();
  const cutKey = $derived([pos, flip, dy, top]);
  let at = $state(0); // where the open submenu starts

  // A submenu turns to the left, or moves up, when it would leave the window.
  $effect(() => {
    if (!sub || !el) return;
    const r = el.getBoundingClientRect();
    flip = r.right > window.innerWidth - 4;
    dy = Math.min(0, window.innerHeight - 4 - r.bottom);
    if (byKeyParent()) el.querySelector<HTMLElement>("button:not([disabled])")?.focus();
  });
  const byKeyParent = () => !!document.activeElement?.closest('[aria-expanded="true"][data-key]');

  function pick(it: MenuItem, i: number, key = false) {
    if (it.disabled) return;
    if (it.sub && key && open === i) { el?.nextElementSibling?.querySelector<HTMLElement>("button:not([disabled])")?.focus(); return; } // the pointer opened it
    if (it.sub) { byKey = key; place(i); open = i; return; } // the pointer has opened it already: a click must not close it
    // Chosen with the keyboard: it returns to the button that opened the menu, unless the command moves it.
    const back = key || lastKey ? ui.menu?.opener : null;
    closeMenu();
    if (back && back !== document.body && back.isConnected) back.focus();
    it.run?.();
  }
  const place = (i: number) => { const r = el?.querySelector<HTMLElement>(`:scope > [data-i="${i}"]`); if (r && el) at = r.offsetTop - el.scrollTop; };
  let lastKey = false;
  const row = (b: Element | null) => b?.closest<HTMLElement>("[data-i]");
  function key(e: KeyboardEvent) {
    const own = [...(el?.querySelectorAll<HTMLButtonElement>(":scope > .row > button:not([disabled])") ?? [])];
    const i = own.indexOf(document.activeElement as HTMLButtonElement);
    const to = (n: number) => { own[(n + own.length) % own.length]?.focus(); open = -1; };
    const cur = Number(row(document.activeElement)?.dataset.i ?? -1);
    if (e.key === "ArrowDown") to(i + 1);
    else if (e.key === "ArrowUp") to(i < 0 ? -1 : i - 1);
    else if (e.key === "Home") to(0);
    else if (e.key === "End") to(-1);
    else if (e.key === "ArrowRight" && items[cur]?.sub) pick(items[cur], cur, true);
    else if (e.key === "ArrowLeft" && sub) onback?.();
    else if ((e.key === "Enter" || e.key === " ") && items[cur]?.sub) pick(items[cur], cur, true);
    else if (e.key.length === 1 && !e.ctrlKey && !e.altKey) {
      // Type a letter: go to the next item that starts with it.
      const k = e.key.toLowerCase(), hit = [...own.slice(i + 1), ...own.slice(0, i + 1)].find((b) => b.querySelector(".label")?.textContent?.trim().toLowerCase().startsWith(k));
      if (!hit) return;
      hit.focus();
    } else return;
    e.preventDefault();
    e.stopPropagation();
  }
  function back(i: number) {
    open = -1;
    el?.querySelector<HTMLElement>(`:scope > [data-i="${i}"] > button`)?.focus();
  }
</script>

<!-- A submenu is drawn beside the list, not in it: the list may scroll. -->
<div class="box" class:sub class:flip style:top={sub ? `${top - 5 + dy}px` : undefined}>
<!-- svelte-ignore a11y_interactive_supports_focus -->
<div class="list popup" role="menu" bind:this={el} use:cutout={cutKey} onkeydown={key} onscroll={() => (open = -1)}>
  {#each items as it, i}
    {#if it.sep}
      <div class="sep" role="separator"></div>
    {:else}
      <div class="row" role="none" data-i={i} onmouseenter={() => { byKey = false; place(i); open = it.sub && !it.disabled ? i : -1; }}>
        <button role={it.checked === undefined ? "menuitem" : "menuitemcheckbox"} aria-checked={it.checked} aria-haspopup={it.sub ? "menu" : undefined}
          aria-expanded={it.sub ? open === i : undefined} data-key={byKey && open === i ? "" : undefined} tabindex="-1"
          class:danger={it.danger} disabled={it.disabled} onclick={(e) => { lastKey = !e.detail; pick(it, i); }}>
          <span class="lead">
            {#if it.face}<Avatar {...it.face} size={20} />{:else if it.checked}<Icon name="check" size={14} />{:else if it.swatch}<i style:background={it.swatch}></i>{:else if it.icon}<Icon name={it.icon} size={16} />{/if}
          </span>
          <span class="label truncate">{it.label}</span>
          {#if it.face && it.checked}<Icon name="check" size={14} />{/if}
          {#if it.hint}<span class="hint">{it.hint}</span>{/if}
          {#if it.sub}<Icon name="right" size={14} />{/if}
        </button>
      </div>
    {/if}
  {/each}
</div>
{#if items[open]?.sub}{#key open}<MenuList items={items[open].sub ?? []} sub top={at} {pos} onback={() => back(open)} />{/key}{/if}
</div>

<style>
  .list { min-width: 220px; max-width: 320px; padding: 4px; }
  .list { max-height: calc(100vh - 8px); overflow-y: auto; }
  .box { position: relative; }
  .box.sub { position: absolute; left: calc(100% + 1px); }
  .box.sub.flip { left: auto; right: calc(100% + 1px); }
  .row { position: relative; }
  button { display: flex; align-items: center; gap: 10px; width: 100%; height: 30px; padding: 0 10px 0 8px; border-radius: var(--radius-sm); text-align: left; }
  button:hover:not(:disabled), button:focus, button[aria-expanded="true"] { background: var(--surface-2); box-shadow: none; }
  button:focus-visible { box-shadow: inset 0 0 0 1px var(--border-strong); }
  button:disabled { color: var(--text-faint); opacity: 0.65; }
  button.danger { color: var(--danger); }
  .lead { width: 16px; height: 16px; flex: none; display: grid; place-items: center; color: var(--text-muted); }
  button.danger .lead { color: inherit; }
  .lead i { width: 10px; height: 10px; border-radius: 50%; }
  .label { flex: 1; }
  .hint { color: var(--text-faint); font-size: 11.5px; padding-left: 12px; }
  .sep { height: 1px; margin: 4px 0; background: var(--border); }
</style>
