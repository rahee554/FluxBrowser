<script lang="ts">
  import { onMount } from "svelte";
  import { ui } from "./ui.svelte";
  import { send } from "./ipc.svelte";
  import { hostOf } from "./store.svelte";
  import type { PermissionKind, SitePermission } from "./types";

  // What the user allowed or blocked per site. WebView2 keeps these choices; this only lists and changes them.
  const KIND: Record<PermissionKind, string> = { notifications: "Notifications", camera: "Camera", microphone: "Microphone", location: "Location", clipboard: "Clipboard", other: "Other" };
  const items = $derived(ui.permissions);
  const change = (p: SitePermission, state: string) => { send({ cmd: "permission_set", origin: p.origin, kind: p.kind, state: state as "allow" | "block" | "ask" }); };
  onMount(() => send({ cmd: "permissions_list" }));
</script>

<section><h2>Site permissions</h2>
  {#each items ?? [] as p (p.origin + p.kind)}
    <div class="set"><span class="tx"><span class="truncate" title={p.origin}>{hostOf(p.origin)}</span><span class="note">{KIND[p.kind] ?? "Other"}</span></span>
      <select class="field w" aria-label="{KIND[p.kind]} for {hostOf(p.origin)}" value={p.state} onchange={(e) => change(p, e.currentTarget.value)}><option value="allow">Allowed</option><option value="block">Blocked</option><option value="ask">Ask again</option></select></div>
  {:else}<div class="set"><span class="tx"><span>No saved choices</span><span class="note">When a site asks to send notifications or to use your camera, microphone or location, your answer is listed here.</span></span></div>{/each}
</section>

<style>
  section { margin-bottom: 24px; } h2 { margin: 0 0 8px; font-size: 13px; font-weight: 600; }
  .set { display: flex; align-items: center; gap: 16px; min-height: 52px; padding: 10px 16px; background: var(--surface); border: 1px solid var(--border); border-bottom-width: 0; }
  h2 + .set { border-radius: var(--radius) var(--radius) 0 0; }
  .set:last-child { border-bottom-width: 1px; border-bottom-left-radius: var(--radius); border-bottom-right-radius: var(--radius); }
  .tx { flex: 1; min-width: 0; display: grid; gap: 2px; } .note { font-size: 12px; line-height: 1.4; color: var(--text-muted); }
  .w { width: 140px; flex: none; }
</style>
