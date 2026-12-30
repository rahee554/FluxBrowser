<script lang="ts">
  import { app } from "./store.svelte";
  import { menuAt, ui, type MenuItem } from "./ui.svelte";
  import { cutout, modal, send } from "./ipc.svelte";
  import { goProfile, here, isLocked, mainFace, profileInfo, profiles, removeProfile, secretOf, secretProfile } from "./profiles.svelte";
  import type { Session } from "./types";
  import Avatar from "./Avatar.svelte";
  import Icon from "./Icon.svelte";

  // Every profile in one small window: go to one, change it, make a new one. A switched off secret profile is listed too.
  const now = $derived(here());
  const sec = $derived(secretProfile());
  const list = $derived([...profiles(), ...(secretOf(sec)?.disabled ? [sec!] : [])]);
  const close = () => (ui.profiles = false);
  const go = (p?: Session) => { close(); if (secretOf(p)?.disabled) ui.pin = { what: "unlock", open: true }; else goProfile(p); };
  const note = (p: Session) => (secretOf(p)?.disabled ? "Switched off" : isLocked(p) ? "Locked" : profileInfo(p));
  function more(e: MouseEvent, p: Session) {
    const s = secretOf(p), off = !!s?.disabled, open = !isLocked(p);
    const items: MenuItem[] = [
      ...(open ? [{ label: "Edit…", icon: "edit", run: () => (ui.profileEdit = { id: p.id }) }] : []),
      ...(s && open ? [{ label: "Lock now", icon: "lock", run: () => send({ cmd: "profile_lock" }) }] : []),
      ...(s && !open ? [{ label: off ? "Switch on…" : "Unlock…", icon: "unlock", run: () => (ui.pin = { what: "unlock" }) }] : []),
      ...(s && !off ? [{ label: "Change PIN…", icon: "edit", run: () => (ui.pin = { what: "change" }) }, { label: "Switch off…", icon: "ban", run: () => (ui.pin = { what: "disable" }) }] : []),
      { sep: true },
      { label: "Delete…", icon: "trash", danger: true, run: () => removeProfile(p) },
    ];
    menuAt(e.currentTarget as HTMLElement, items);
  }
</script>

{#snippet row(p: Session | undefined, name: string, sub: string)}
  <li class:cur={p?.id === now?.id}>
    <button class="go" aria-current={p?.id === now?.id ? "true" : undefined} onclick={() => go(p)}>
      {#if p}<Avatar {name} color={p.color} avatar={p.space?.avatar} size={36} lock={isLocked(p)} />{:else}<Avatar {...mainFace()} size={36} />{/if}
      <span class="tx"><span class="nm truncate">{name}</span><span class="note truncate">{sub}</span></span>
      {#if p?.id === now?.id}<span class="ck"><Icon name="check" /></span>{/if}
    </button>
    {#if p}<button class="icon-btn" aria-haspopup="menu" aria-label="Options of {name}" title="Options" onclick={(e) => more(e, p)}><Icon name="more" /></button>
    {:else}<button class="icon-btn" aria-label="Edit {name}" title="Edit" onclick={() => (ui.profileEdit = { main: true })}><Icon name="edit" /></button>{/if}
  </li>
{/snippet}

{#if ui.profiles}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="scrim" onpointerdown={(e) => e.target === e.currentTarget && close()}>
    <div class="dlg popup" use:cutout={list.length} use:modal={".go"} role="dialog" tabindex="-1" aria-modal="true" aria-label="Profiles" onkeydown={(e) => e.key === "Escape" && close()}>
      <header><h2>Profiles</h2><button class="icon-btn" aria-label="Close" title="Close" onclick={close}><Icon name="x" /></button></header>
      <ul>
        {@render row(undefined, "Main", ((n) => (n === 1 ? "1 tab" : `${n} tabs`))(app.s.tabs.filter((t) => !app.s.sessions.some((s) => s.space?.workspace_id === t.workspace_id)).length))}
        {#each list as p (p.id)}{@render row(p, p.name, note(p))}{/each}
      </ul>
      <div class="new">
        <button class="add" onclick={() => (ui.profileEdit = {})}><span class="pl"><Icon name="plus" /></span>New profile</button>
      </div>
    </div>
  </div>
{/if}

<style>
  .scrim { z-index: 90; padding-top: 12vh; }
  .dlg { width: min(380px, calc(100vw - 32px)); max-height: calc(100vh - 12vh - 24px); display: flex; flex-direction: column; padding: 8px; }
  header { display: flex; align-items: center; justify-content: space-between; padding: 4px 2px 6px 8px; } h2 { margin: 0; font-size: 14px; font-weight: 600; }
  ul { list-style: none; margin: 0; padding: 0; display: grid; gap: 2px; overflow-y: auto; min-height: 0; }
  li { display: flex; align-items: center; gap: 4px; padding-right: 8px; border-radius: var(--radius); transition: background var(--dur); }
  li:hover { background: var(--surface-2); } li.cur { background: var(--accent-soft); }
  .go { flex: 1; min-width: 0; display: flex; align-items: center; gap: 12px; height: 54px; padding: 0 8px; text-align: left; border-radius: var(--radius); }
  .tx { flex: 1; min-width: 0; display: grid; gap: 1px; } .note { font-size: 12px; color: var(--text-muted); } .ck { color: var(--accent); }
  li .icon-btn:hover { background: var(--surface-3); }
  .new { display: grid; gap: 2px; margin-top: 6px; padding-top: 6px; border-top: 1px solid var(--border); }
  .add { display: flex; align-items: center; gap: 12px; height: 42px; padding: 0 8px; border-radius: var(--radius); text-align: left; transition: background var(--dur); } .add:hover { background: var(--surface-2); }
  .pl { display: grid; place-items: center; width: 36px; height: 30px; color: var(--text-muted); }
</style>
