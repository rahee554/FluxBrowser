<script lang="ts">
  import { app } from "./store.svelte";
  import { ui, menuAt } from "./ui.svelte";
  import { send } from "./ipc.svelte";
  import { feat } from "./edition";
  import { closeWithUndo, groupItems, bulkNavigate, uaDialog } from "./actions";
  import Icon from "./Icon.svelte";

  const ids = $derived(ui.selection.filter((i) => app.s.tabs.some((t) => t.id === i)));
  const run = (cmd: "reload_tabs" | "wake_tabs" | "duplicate_tabs") => { send({ cmd, ids }); ui.selection = []; };
  const life = (action: "freeze" | "idle") => { send({ cmd: "tab_lifecycle", ids, action }); ui.selection = []; };
</script>

{#if ids.length > 1}
  <div class="bulk" role="toolbar" aria-label="Actions for {ids.length} selected tabs">
    <span class="n">{ids.length} selected</span>
    <button class="b" onclick={() => run("reload_tabs")}><Icon name="reload" size={14} />Reload</button>
    <button class="b" onclick={(e) => menuAt(e.currentTarget, groupItems(ids, true))}><Icon name="layers" size={14} />Group</button>
    <button class="b" onclick={() => life("freeze")}><Icon name="pause" size={14} />Pause</button>
    <button class="b" onclick={() => life("idle")}><Icon name="moon" size={14} />Put to sleep</button>
    <button class="b" onclick={() => run("wake_tabs")}><Icon name="play" size={14} />Wake up</button>
    <button class="b" onclick={() => { send({ cmd: "pin_tabs", ids, pinned: true }); ui.selection = []; }}><Icon name="pin" size={14} />Pin</button>
    <button class="b" onclick={() => run("duplicate_tabs")}><Icon name="copy" size={14} />Duplicate</button>
    <button class="b" onclick={() => bulkNavigate(ids)}><Icon name="globe" size={14} />Open address…</button>
    {#if feat("per_tab_ua")}<button class="b" onclick={() => uaDialog(ids)}><Icon name="user" size={14} />User agent…</button>{/if}
    {#if feat("responsive_toolbar")}<button class="b" onclick={() => { ui.deviceIds = [...ids]; ui.device = true; }}><Icon name="device" size={14} />Emulate device…</button>{/if}
    <button class="b danger" onclick={() => closeWithUndo(ids)}><Icon name="x" size={14} />Close</button>
    <button class="icon-btn clear" aria-label="Clear selection" onclick={() => (ui.selection = [])}><Icon name="x" size={14} /></button>
  </div>
{/if}

<style>
  .bulk { display: flex; align-items: center; flex-wrap: wrap; gap: 2px; min-height: 36px; padding: 4px 8px 4px 14px; background: linear-gradient(var(--surface-2), var(--surface-2)), var(--bar); flex: none; border-bottom: 1px solid var(--border); }
  .n { font-weight: 600; margin-right: 8px; white-space: nowrap; }
  .b { display: flex; align-items: center; gap: 5px; height: 24px; padding: 0 8px; border-radius: var(--radius-sm); white-space: nowrap; transition: background var(--dur); }
  .b:hover { background: var(--surface-3); }
  .b.danger { color: var(--danger); }
  .clear { margin-left: auto; width: 24px; height: 24px; }
</style>
