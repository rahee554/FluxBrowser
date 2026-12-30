<script lang="ts">
  import { app, sessionOf } from "./store.svelte";
  import { send } from "./ipc.svelte";
  import { visitor } from "./profiles.svelte";
  import type { Tab } from "./types";
  import Avatar from "./Avatar.svelte";
  import UnlockForm from "./UnlockForm.svelte";

  // Drawn instead of a page of the secret profile while it is locked. The page itself is not here: Rust does not say what it is.
  let { tab }: { tab: Tab } = $props();
  const p = $derived(sessionOf(app.s, tab.session_id));
</script>

<div class="lock" style:--c={p?.color ?? "var(--accent)"}>
  <span class="seal"><Avatar name={p?.name ?? ""} color={p?.color} avatar={p?.space?.avatar} size={84} lock /></span>
  <h1>This tab is locked</h1>
  <p class="muted">It belongs to {p?.name ?? "the secret profile"}. Enter the PIN to see it.</p>
  <UnlockForm />
  <div class="more">
    {#if visitor(tab)}<button class="btn quiet" onclick={() => send({ cmd: "tabs_to_main", ids: [tab.id], main: false })}>Send it back to {p?.name}</button>{/if}
    <button class="btn quiet" onclick={() => send({ cmd: "close_tabs", ids: [tab.id] })}>Close tab</button>
  </div>
</div>

<style>
  .lock { position: absolute; inset: 0; display: grid; justify-items: center; align-content: center; gap: 12px; padding: 24px; text-align: center; background: radial-gradient(60% 55% at 50% 40%, color-mix(in srgb, var(--c) 14%, transparent), transparent); }
  .seal { animation: pop 260ms var(--ease-out); }
  h1 { margin: 6px 0 0; font-size: 18px; font-weight: 600; } p { margin: 0 0 8px; }
  .more { display: flex; gap: 4px; }
</style>
