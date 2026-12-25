<script lang="ts">
  import { ui } from "./ui.svelte";
  import { cutout, modal, send } from "./ipc.svelte";
  import { dev } from "./edition";
  import type { Range } from "./types";

  let range = $state<Range>("last_hour");
  let what = $state({ history: true, downloads: true, cookies: false, cache: true });
  const any = $derived(Object.values(what).some(Boolean));
  const close = () => (ui.clearData = false);
  function ok() {
    if (!any) return;
    send({ cmd: "clear_browsing_data", range, ...what });
    close();
  }
  const ROWS: [keyof typeof what, string, string][] = [
    ["history", "Browsing history", "Pages you visited and address bar suggestions."],
    ["downloads", "Download list", "The files stay on your computer."],
    ["cache", "Cached images and files", "Sites may load slower the next time."],
    ["cookies", "Cookies and site data", dev.on ? "Signs you out of most sites, in every session." : "Signs you out of most sites."],
  ];
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="scrim" onpointerdown={(e) => e.target === e.currentTarget && close()}>
  <div class="dlg popup" use:cutout use:modal={"select"} role="dialog" tabindex="-1" aria-modal="true" aria-label="Clear browsing data" onkeydown={(e) => e.key === "Escape" && close()}>
    <h2>Clear browsing data</h2>
    <label class="r">Time range
      <select class="field" bind:value={range}><option value="last_hour">Last hour</option><option value="last_day">Last 24 hours</option><option value="all">All time</option></select></label>
    <div class="list">
      {#each ROWS as [k, l, note]}
        <label class="chk"><input type="checkbox" bind:checked={what[k]} /><span>{l}<small class="muted">{note}</small></span></label>
      {/each}
    </div>
    <div class="acts">
      <button class="btn" onclick={close}>Cancel</button>
      <button class="btn danger" disabled={!any} onclick={ok}>Clear data</button>
    </div>
  </div>
</div>

<style>
  .scrim { z-index: 112; padding-top: 14vh; }
  .dlg { width: min(420px, calc(100vw - 32px)); padding: 18px; display: grid; gap: 14px; }
  h2 { margin: 0; font-size: 15px; font-weight: 600; }
  .r { display: flex; align-items: center; justify-content: space-between; gap: 16px; }
  .r .field { width: 180px; }
  .list { display: grid; gap: 10px; }
  .chk { display: flex; gap: 10px; align-items: flex-start; }
  .chk input { margin: 2px 0 0; width: 16px; height: 16px; }
  small { display: block; font-size: 12px; }
  .acts { display: flex; justify-content: flex-end; gap: 8px; }
</style>
