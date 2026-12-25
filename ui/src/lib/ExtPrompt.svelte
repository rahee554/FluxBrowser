<script lang="ts">
  import { app } from "./store.svelte";
  import { cutout, modal, send } from "./ipc.svelte";
  import { abilities } from "./extperms";
  import { dev } from "./edition";
  import Icon from "./Icon.svelte";

  const p = $derived(app.s.ext_prompt);
  const answer = (accept: boolean) => p && send({ cmd: "ext_confirm", key: p.key, accept });
  const can = $derived(p ? abilities(p.permissions, p.hosts) : []);
  const from = { store: "Chrome Web Store", unpacked: "Unpacked folder" } as Record<string, string>;
</script>

{#if p}
  <div class="scrim">
    <div class="dlg popup" use:cutout use:modal={".acts .btn"} role="dialog" aria-modal="true" aria-label="{p.update ? 'Update' : 'Add'} {p.name}" tabindex="-1" onkeydown={(e) => e.key === "Escape" && answer(false)}>
      <div class="head">
        <span class="ico">{#if p.icon}<img src={p.icon} alt="" width="32" height="32" />{:else}<Icon name="puzzle" size={22} />{/if}</span>
        <div><h2>{p.update ? "Update" : "Add"} “{p.name}”?</h2><span class="muted">{from[p.source] ?? "File on this computer"} · version {p.version}</span></div>
      </div>
      <div class="can">
        {#if can.length}
          <b>It can</b>
          <ul>{#each can as c}<li class:strong={c.strong}><i aria-hidden="true"></i>{c.text}</li>{/each}</ul>
        {:else}<b>It asks for no special access</b>{/if}
      </div>
      {#if p.reasons.length}
        <div class="note"><Icon name="info" size={14} />
          <div><b>{p.compat === "limited" ? "Much of it will not work in Flux" : "Good to know"}</b>{#each p.reasons as r}<p>{r}</p>{/each}</div>
        </div>
      {/if}
      <details>
        <summary>Details</summary>
        <dl>
          <dt>Permissions</dt><dd>{p.permissions.join(", ") || "None"}</dd>
          <dt>Sites</dt><dd>{p.hosts.slice(0, 12).join(", ") || "None"}{p.hosts.length > 12 ? ` and ${p.hosts.length - 12} more` : ""}</dd>
        </dl>
        {#if dev.on}<p>It is added to all your sessions. Each session keeps its own copy of the extension's data.</p>{/if}
      </details>
      <div class="acts">
        <button class="btn" onclick={() => answer(false)}>Cancel</button>
        <button class="btn primary" onclick={() => answer(true)}>{p.update ? "Update" : "Add extension"}</button>
      </div>
    </div>
  </div>
{/if}

<style>
  .scrim { z-index: 110; padding-top: 8vh; }
  .dlg { width: min(420px, calc(100vw - 32px)); max-height: 84vh; overflow-y: auto; padding: 20px; display: grid; gap: 14px; border-radius: var(--radius); }
  .head { display: flex; gap: 12px; align-items: center; }
  .head > div { min-width: 0; }
  .ico { flex: none; width: 48px; height: 48px; display: grid; place-items: center; border-radius: 12px; background: var(--surface-2); }
  h2 { margin: 0 0 2px; font-size: 15px; font-weight: 600; line-height: 1.3; overflow-wrap: anywhere; }
  .muted { font-size: 12px; }
  p { margin: 0; }
  .can { font-size: 13px; }
  .can b, .note b { font-weight: 600; }
  ul { list-style: none; margin: 8px 0 0; padding: 0; display: grid; gap: 7px; }
  li { display: flex; gap: 10px; line-height: 1.4; }
  li i { flex: none; width: 6px; height: 6px; margin-top: 6px; border-radius: 50%; background: var(--text-faint); }
  li.strong i { background: var(--warn); }
  .note { display: flex; gap: 10px; padding: 10px 12px; border-radius: 10px; background: var(--surface-2); font-size: 12px; line-height: 1.45; }
  .note :global(svg) { flex: none; margin-top: 1px; opacity: 0.75; }
  .note p { color: var(--text-muted); margin-top: 2px; }
  details { font-size: 12px; color: var(--text-muted); }
  summary { cursor: pointer; width: fit-content; border-radius: 4px; }
  dl { margin: 8px 0; display: grid; grid-template-columns: auto 1fr; gap: 4px 12px; } dd { margin: 0; overflow-wrap: anywhere; }
  .acts { display: flex; justify-content: flex-end; gap: 8px; }
</style>
