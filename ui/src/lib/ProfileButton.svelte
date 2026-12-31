<script lang="ts">
  import { cutout } from "./ipc.svelte";
  import { menuAt } from "./ui.svelte";
  import { calm } from "./edition";
  import { carry, goProfile, here, iconMenu, profileMenu, shownFaces, takesTabs, type Face } from "./profiles.svelte";
  import Avatar from "./Avatar.svelte";

  // The main tabs and every profile, side by side: a click goes there, and a dot says that something new waits. The one in
  // front opens the menu. Which of them are shown is chosen for each one (Settings, Profiles, or a right click). Tabs of a
  // profile can be dropped on them (TabStrip.svelte).
  const list = $derived(shownFaces());
  const says = (f: Face) => [f.name, f.lock && "locked", f.news && "new messages"].filter(Boolean).join(", ");
  function use(e: MouseEvent, f: Face) {
    if (f.p === here()) menuAt(e.currentTarget as HTMLElement, profileMenu());
    else goProfile(f.p);
  }
</script>

{#if list.length}<div class="faces" role="group" aria-label="Profiles" class:still={calm()}>
  {#each list as f (f.key)}{@const now = f.p === here()}{@const takes = carry.ids.length > 0 && takesTabs(f.p, carry.ids)}
    <button id={now ? "profile-menu" : undefined} class="icon-btn who" class:now class:takes class:over={takes && carry.over === f.key} data-face={f.key} style:--c={f.color ?? "var(--dot-neutral)"}
      aria-haspopup={now ? "menu" : undefined} aria-current={now ? "true" : undefined} aria-label="{now ? 'Profile' : 'Go to'}: {says(f)}" title={carry.ids.length ? undefined : says(f)}
      onclick={(e) => use(e, f)} oncontextmenu={(e) => { e.preventDefault(); e.stopPropagation(); menuAt(e.currentTarget, iconMenu(f)); }}>
      <Avatar name={f.name} color={f.color} avatar={f.avatar} size={22} lock={f.lock} />
      {#if f.news}<i class="news" aria-hidden="true"></i>{/if}
      {#if takes && carry.over === f.key}<span class="tip" use:cutout>Move {carry.ids.length > 1 ? `${carry.ids.length} tabs` : "it"} to {f.name}</span>{/if}</button>{/each}
</div>{/if}

<style>
  .faces { display: flex; gap: 2px; flex: none; }
  .who { position: relative; border-radius: 50%; animation: pop 220ms var(--ease-out); transition: transform 160ms var(--ease-out), box-shadow 160ms var(--ease-out); }
  .who :global(.av) { transition: opacity 160ms var(--ease-out); }
  .who:not(.now, .takes) :global(.av) { opacity: 0.72; }
  .who:hover:not(:disabled) { background: none; box-shadow: inset 0 0 0 2px color-mix(in srgb, var(--c) 45%, transparent); }
  .who:hover :global(.av), .who:focus-visible :global(.av) { opacity: 1; }
  .now, .now:hover:not(:disabled) { box-shadow: inset 0 0 0 2px var(--c); }
  .news { position: absolute; top: 1px; right: 1px; width: 10px; height: 10px; border-radius: 50%; border: 2px solid var(--bar); background: var(--danger); animation: pop 220ms var(--ease-out); }
  .takes { box-shadow: inset 0 0 0 2px color-mix(in srgb, var(--accent) 60%, transparent); }
  .over { z-index: 80; transform: scale(1.18); box-shadow: inset 0 0 0 2px var(--accent), 0 0 0 4px var(--accent-soft); }
  .tip { position: absolute; top: 100%; right: 0; margin-top: 6px; padding: 5px 10px; border: 1px solid var(--border-strong); border-radius: var(--radius); background: light-dark(#ffffff, #26272b); color: var(--text); font-size: 12px; white-space: nowrap; box-shadow: 0 2px 8px #0003; pointer-events: none; }
  .still .who { animation: none; transition: none; }
  @media (max-width: 640px) { .who:not(.now) { display: none; } }
</style>
