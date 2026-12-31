<script lang="ts">
  import { onMount } from "svelte";
  import { ui } from "./ui.svelte";
  import { send } from "./ipc.svelte";
  import { app, hostOf } from "./store.svelte";
  import { PERMISSIONS, QUIET, permission } from "./permissions";
  import type { PermissionKind, SitePermission } from "./types";
  import Icon from "./Icon.svelte";

  // What sites may ask for at all, and what the user answered for single sites. WebView2 keeps those answers.
  let { all = true }: { all?: boolean } = $props();
  const never = $derived(app.s.settings.never_ask ?? []);
  const items = $derived(ui.permissions);
  const flip = (k: PermissionKind) => send({ cmd: "set_settings", settings: { never_ask: never.includes(k) ? never.filter((x) => x !== k) : [...never, k] } });
  const change = (p: SitePermission, state: string) => { send({ cmd: "permission_set", origin: p.origin, kind: p.kind, state: state as "allow" | "block" | "ask" }); };
  onMount(() => send({ cmd: "permissions_list" }));
</script>

{#snippet kinds(list: typeof PERMISSIONS)}
  <div class="kinds">{#each list as [k, icon, name] (k)}{@const on = !never.includes(k)}
    <button role="switch" aria-checked={on} aria-label={name} onclick={() => flip(k)}><Icon name={icon} size={16} /><span class="truncate">{name}</span><span class="swt" aria-checked={on}><i></i></span></button>
  {/each}</div>
{/snippet}

<section><h2>Site permissions</h2>
  <div class="set block" data-k="notifications camera microphone location clipboard downloads files fonts midi screens allow block ask">
    <span class="tx"><span>Sites may ask for</span><span class="note">Flux asks you each time. What you turn off here is refused without a question, except on sites you allowed below.</span></span>{@render kinds(PERMISSIONS)}</div>
  <div class="set block" data-k="autoplay sound video motion sensors">
    <span class="tx"><span>Sites have without asking</span></span>{@render kinds(QUIET)}</div>
</section>

{#if all}
  <section><h2>Your answers for single sites</h2>
    {#each items ?? [] as p (p.origin + p.kind)}
      <div class="set"><Icon name={permission(p.kind)[1]} size={16} /><span class="tx"><span class="truncate" title={p.origin}>{hostOf(p.origin)}</span><span class="note">{permission(p.kind)[2]}</span></span>
        <select class="field w" aria-label="{permission(p.kind)[2]} for {hostOf(p.origin)}" value={p.state} onchange={(e) => change(p, e.currentTarget.value)}><option value="allow">Allowed</option><option value="block">Blocked</option><option value="ask">Ask again</option></select></div>
    {:else}<div class="set"><span class="tx"><span>No saved answers</span><span class="note">When you choose “Always” or “Never” for a site, it is listed here.</span></span></div>{/each}
  </section>
{/if}

<style>
  section { margin-bottom: 24px; } h2 { margin: 0 0 8px; font-size: 13px; font-weight: 600; }
  .set { display: flex; align-items: center; gap: 16px; min-height: 52px; padding: 10px 16px; background: var(--surface); border: 1px solid var(--border); border-bottom-width: 0; }
  h2 + .set { border-radius: var(--radius) var(--radius) 0 0; }
  .set:last-child { border-bottom-width: 1px; border-bottom-left-radius: var(--radius); border-bottom-right-radius: var(--radius); }
  .set.block { display: grid; gap: 8px; }
  .set > :global(svg) { flex: none; color: var(--text-muted); }
  .tx { flex: 1; min-width: 0; display: grid; gap: 2px; } .note { font-size: 12px; line-height: 1.4; color: var(--text-muted); }
  .w { width: 140px; flex: none; }
  .kinds { display: grid; grid-template-columns: repeat(auto-fill, minmax(240px, 1fr)); gap: 2px 16px; margin: 0 -8px; }
  .kinds button { display: flex; align-items: center; gap: 12px; height: 36px; padding: 0 8px; border-radius: var(--r-sm, 6px); text-align: left; }
  .kinds button:hover { background: var(--surface-2); }
  .kinds button > :global(svg) { flex: none; color: var(--text-muted); } .kinds .truncate { flex: 1; min-width: 0; }
</style>
