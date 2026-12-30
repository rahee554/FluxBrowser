<script lang="ts">
  import { fade } from "svelte/transition";
  import { hostOf, openSettings } from "./store.svelte";
  import { cutout, send } from "./ipc.svelte";
  import { offerHere } from "./logins.svelte";
  import { calm } from "./edition";
  import SiteLetter from "./SiteLetter.svelte";
  import Icon from "./Icon.svelte";

  // Under the field of the page that has the keyboard: the names that are saved for this site.
  const o = $derived(offerHere());
  const ROW = 44, W = 300;
  const tall = $derived(o ? Math.min(o.items.length, 5) * ROW + (o.insecure ? 34 : 0) + 45 : 0);
  const left = $derived(o ? Math.max(8, Math.min(o.rect.x, innerWidth - W - 8)) : 0);
  const up = $derived(!!o && o.rect.y + o.rect.h + tall + 12 > innerHeight && o.rect.y > tall + 60);
  const top = $derived(o ? (up ? o.rect.y - tall - 6 : o.rect.y + o.rect.h + 6) : 0);
</script>

{#if o}
  <div class="offer popup" class:up use:cutout={[left, top, tall]} style:left="{left}px" style:top="{top}px" style:width="{W}px" role="menu" aria-label="Saved passwords for this site" in:fade={{ duration: calm() ? 0 : 110 }}>
    {#if o.insecure}<p><Icon name="warn" size={13} />This page is not encrypted. Others could read what you send.</p>{/if}
    <div class="rows">
      {#each o.items as x (x.id)}
        <button role="menuitem" onclick={() => send({ cmd: "login_fill", tab_id: o.tab_id, scope: x.scope, login_id: x.id })}>
          <SiteLetter name={x.origin} /><span class="tx"><span class="truncate">{x.username || "No username"}</span><span class="note truncate">{x.exact ? "••••••••" : `Saved for ${hostOf(x.origin)}`}</span></span>
        </button>
      {/each}
    </div>
    <button class="all" role="menuitem" onclick={() => openSettings("Passwords")}><Icon name="key" size={14} />Manage passwords</button>
  </div>
{/if}

<style>
  .offer { position: fixed; z-index: 58; padding: 4px; }
  .rows { max-height: 220px; overflow-y: auto; }
  button { display: flex; align-items: center; gap: 10px; width: 100%; height: 44px; padding: 0 8px; border-radius: calc(var(--radius) - 3px); text-align: left; } button:hover, button:focus-visible { background: var(--surface-2); }
  .tx { flex: 1; min-width: 0; display: grid; } .note { font-size: 11.5px; color: var(--text-muted); }
  .all { height: 32px; margin-top: 5px; color: var(--text-muted); font-size: 12px; box-shadow: 0 -3px 0 -2px var(--border); }
  p { display: flex; align-items: center; gap: 6px; margin: 0; height: 34px; padding: 0 8px; font-size: 11.5px; color: var(--warn); }
</style>
