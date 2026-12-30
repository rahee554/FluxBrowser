<script lang="ts">
  import { menuAt } from "./ui.svelte";
  import { here, profileMenu } from "./profiles.svelte";
  import Avatar from "./Avatar.svelte";

  // Whose tabs are in front: only its picture, the name when pointed at. In the main tabs there is nothing to say;
  // the profiles are in the menu of the toolbar then.
  const p = $derived(here());
</script>

{#if p}<button id="profile-menu" class="icon-btn who" style:--c={p.color ?? "var(--dot-neutral)"} aria-haspopup="menu" aria-label="Profile: {p.name}" title={p.name} onclick={(e) => menuAt(e.currentTarget, profileMenu())}>
  <Avatar name={p.name} color={p.color} avatar={p.space?.avatar} size={22} /></button>{/if}

<style>
  .who { border-radius: 50%; animation: pop 220ms var(--ease-out); }
  .who:hover:not(:disabled) { background: none; box-shadow: 0 0 0 2px color-mix(in srgb, var(--c) 45%, transparent); }
</style>
