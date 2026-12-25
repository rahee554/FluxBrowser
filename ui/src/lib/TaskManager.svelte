<script lang="ts">
  import { app, tabTitle, sessionOf, groupOf } from "./store.svelte";
  import { ui, procs, confirmDialog, toast } from "./ui.svelte";
  import { cutout, modal, send } from "./ipc.svelte";
  import { dev } from "./edition";
  import type { ProcRow, Tab } from "./types";
  import Dot from "./Dot.svelte";
  import Icon from "./Icon.svelte";

  let key = $state<"name" | "state" | "mem" | "cpu" | "pid">("mem"), asc = $state(false);

  // 2 s sampling only while open
  $effect(() => { send({ cmd: "task_manager", on: true }); return () => send({ cmd: "task_manager", on: false }); });
  const KIND: Record<string, string> = { browser: "Flux", gpu: "Graphics", utility: "Background service", extension: "Extension" };
  interface Row { r: ProcRow; tabs: Tab[]; name: string; sub: string; state: string; color: string | null }
  const rows = $derived.by(() => {
    const out: Row[] = (procs.p?.rows ?? []).map((r) => {
      const tabs = (r.tab_ids ?? []).map((i) => app.s.tabs.find((t) => t.id === i)).filter((t): t is Tab => !!t);
      const t = tabs[0];
      const name = r.kind !== "tab" ? KIND[r.kind] ?? r.kind : tabs.length > 1 ? `${tabTitle(t)} + ${tabs.length - 1} more` : t ? tabTitle(t) : r.title ?? "Tab";
      const sub = tabs.length > 1 ? `shared by ${tabs.length} tabs` : t && dev.on ? sessionOf(app.s, t.session_id)?.name ?? "" : "";
      return { r, tabs, name, sub, state: r.kind === "tab" ? t?.state ?? r.state ?? "" : "", color: t ? groupOf(app.s, t.group_id)?.color ?? sessionOf(app.s, t.session_id)?.color ?? null : null };
    });
    const v = (x: Row) => key === "name" ? x.name.toLowerCase() : key === "state" ? x.state : key === "mem" ? x.r.mem_mb : key === "cpu" ? x.r.cpu : x.r.pid;
    return out.sort((a, b) => (v(a) < v(b) ? -1 : v(a) > v(b) ? 1 : 0) * (asc ? 1 : -1));
  });
  const asleepTabs = $derived(app.s.tabs.filter((t) => t.state === "idle"));
  const sys = $derived(procs.p?.system);
  const total = $derived((procs.p?.rows ?? []).reduce((n, r) => n + r.mem_mb, 0));
  const used = $derived(sys ? sys.total_mb - sys.avail_mb : 0);
  const mb = (n: number) => (n >= 1024 ? `${(n / 1024).toFixed(1)} GB` : `${Math.round(n)} MB`);
  const sort = (k: typeof key) => { if (key === k) asc = !asc; else { key = k; asc = k === "name" || k === "state"; } };
  const ariaSort = (k: typeof key) => (key === k ? (asc ? "ascending" : "descending") : "none");

  const life = (ids: string[], action: "freeze" | "idle" | "wake") => send({ cmd: "tab_lifecycle", ids, action });
  function endProc(x: Row) {
    confirmDialog({
      title: "End process?",
      message: x.r.kind === "tab" ? (x.tabs.length > 1 ? `${x.tabs.length} tabs share this process; all of them stop working until you reload them.` : 'The tab stops working until you reload it.') : "Browser features that rely on this process may stop until it restarts.",
      confirm: "End process", danger: true, onOk: () => send({ cmd: "end_process", pid: x.r.pid }),
    });
  }
  function nav(e: KeyboardEvent) {
    const tr = (e.target as HTMLElement).closest("tr");
    const d = e.key === "ArrowDown" ? 1 : e.key === "ArrowUp" ? -1 : 0;
    if (!d || !tr) return;
    e.preventDefault();
    ((d > 0 ? tr.nextElementSibling : tr.previousElementSibling) as HTMLElement | null)?.focus();
  }
  const trap = (e: KeyboardEvent) => { if (e.key === "Escape" && !ui.dialog) ui.tasks = false; };
</script>

{#snippet th(k: typeof key, label: string, cls = "")}
  <th class={cls} aria-sort={ariaSort(k)}><button onclick={() => sort(k)}>{label}{key === k ? (asc ? " ▲" : " ▼") : ""}</button></th>
{/snippet}

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="scrim" onpointerdown={(e) => e.target === e.currentTarget && (ui.tasks = false)}>
  <div class="dlg popup" use:cutout use:modal={"tbody tr"} role="dialog" tabindex="-1" aria-modal="true" aria-label="Task manager" onkeydown={trap}>
    <div class="head">
      <h2>Task manager</h2>
      <button class="icon-btn x" aria-label="Close task manager" onclick={() => (ui.tasks = false)}><Icon name="x" /></button>
    </div>
    {#if procs.p && sys}
      <div class="sum">
        <div><span class="muted">App memory</span><b>{mb(total)}</b></div>
        <div class="ram"><span class="muted">System RAM {mb(used)} / {mb(sys.total_mb)}</span>
          <div class="bar" role="meter" aria-label="System RAM used" aria-valuemin="0" aria-valuemax={sys.total_mb} aria-valuenow={used}><i style:width="{Math.min(100, (used / sys.total_mb) * 100)}%" class:hot={used / sys.total_mb > 0.85}></i></div></div>
        <div><span class="muted">Saved by sleeping tabs</span><b>~{mb(procs.p.saved_mb_est)} <small class="muted">(estimate)</small></b></div>
      </div>
    {/if}
    <div class="tw">
      <table>
        <thead><tr>{@render th("name", "Name")}{@render th("state", "State")}{@render th("mem", "Memory", "n")}{@render th("cpu", "CPU", "n")}{#if dev.on}{@render th("pid", "PID", "n")}{/if}<th>Actions</th></tr></thead>
        <!-- svelte-ignore a11y_no_noninteractive_element_interactions --><tbody onkeydown={nav}>
          {#each rows as x (x.r.pid)}
            {@const ids = x.tabs.map((t) => t.id)}
            {@const shared = x.tabs.length > 1}
            {@const asleep = x.tabs.some((t) => ["frozen", "idle", "suspended", "unloaded"].includes(t.state))}
            <tr tabindex="0" aria-label="{x.name}, {mb(x.r.mem_mb)}">
              <td><div class="nm">
                {#if x.r.kind === "tab" && x.tabs[0]}<Dot state={x.tabs[0].state} color={x.color} thumb={x.tabs[0].thumb} />{:else}<span class="pd"></span>{/if}
                <span class="tx"><span class="truncate">{x.name}</span>{#if x.sub}<span class="muted sub truncate">{x.sub}</span>{/if}</span>
              </div></td>
              <td class="st">{x.state ? (({ idle: "Asleep", suspended: "Asleep", unloaded: "Not loaded", frozen: "Paused", trimmed: "Background", background: "Background" } as Record<string, string>)[x.state] ?? x.state) : "—"}</td>
              <td class="n">{mb(x.r.mem_mb)}</td>
              <td class="n">{x.r.cpu.toFixed(1)}%</td>
              {#if dev.on}<td class="n muted">{x.r.pid}</td>{/if}
              <td class="acts">
                {#if ids.length}
                  {#if asleep}<button class="btn" onclick={() => life(ids, "wake")}>Wake up</button>
                  {:else}<button class="btn" onclick={() => life(ids, "freeze")}>Pause</button><button class="btn" onclick={() => life(ids, "idle")}>Sleep</button>{/if}
                  <button class="btn" onclick={() => send({ cmd: "reload_tabs", ids })}>Reload</button>
                  {#if !shared}<button class="btn" onclick={() => send({ cmd: "close_tabs", ids })}>Close</button>{/if}
                {/if}
                {#if x.r.kind !== "browser"}<button class="btn danger-t" onclick={() => endProc(x)}>End process</button>{/if}
              </td>
            </tr>
          {:else}<tr><td colspan={dev.on ? 6 : 5} class="muted empty">Waiting for the first sample…</td></tr>{/each}
        </tbody>
      </table>
      {#if asleepTabs.length}
        <div class="zz"><div class="muted zh">Tabs asleep ({asleepTabs.length}). They use no memory.</div>
          {#each asleepTabs as t (t.id)}
            <div class="zr"><Dot state={t.state} color={groupOf(app.s, t.group_id)?.color ?? sessionOf(app.s, t.session_id)?.color ?? null} thumb={t.thumb} />
              <span class="truncate">{tabTitle(t)}</span><button class="btn" onclick={() => life([t.id], "wake")}>Wake up</button></div>
          {/each}
        </div>
      {/if}
    </div>
    <div class="foot">
      <button class="btn" onclick={() => { send({ cmd: "free_memory_now" }); }}>Free memory now</button>
      <button class="btn" onclick={() => { send({ cmd: "clear_cache_keep_logins" }); toast("Cache cleared. You stay signed in."); }}>Clear cache</button>
      <span class="muted hint">Updates every 2 seconds</span>
    </div>
  </div>
</div>

<style>
  .scrim { z-index: 95; padding-top: 8vh; }
  .dlg { width: min(860px, calc(100vw - 32px)); max-height: 80vh; padding: 14px 16px; display: grid; grid-template-rows: auto auto 1fr auto; gap: 10px; }
  .head { display: flex; justify-content: space-between; align-items: center; }
  h2 { margin: 0; font-size: 14px; font-weight: 600; }
  .sum { display: grid; grid-template-columns: auto 1fr auto; gap: 24px; align-items: end; font-size: 12px; padding: 8px 10px; background: var(--surface); border: 1px solid var(--border); border-radius: var(--radius-sm); }
  .sum b { display: block; font-size: 16px; font-weight: 600; }
  .sum small { font-size: 11px; font-weight: 400; }
  .ram { min-width: 160px; }
  .bar { height: 6px; margin-top: 6px; border-radius: 3px; background: var(--surface-3); overflow: hidden; }
  .bar i { display: block; height: 100%; background: var(--accent); transition: width var(--dur); }
  .bar i.hot { background: var(--danger); }
  .tw { overflow: auto; min-height: 0; border: 1px solid var(--border); border-radius: var(--radius-sm); }
  table { width: 100%; border-collapse: collapse; font-size: 12.5px; }
  th { position: sticky; top: 0; background: var(--surface-2); text-align: left; font-weight: 600; font-size: 11.5px; border-bottom: 1px solid var(--border); }
  th button { width: 100%; text-align: inherit; padding: 6px 10px; font: inherit; color: var(--text-muted); }
  th button:hover { color: var(--text); }
  th:last-child { padding: 6px 10px; color: var(--text-muted); }
  .n { text-align: right; font-variant-numeric: tabular-nums; }
  td { padding: 5px 10px; border-bottom: 1px solid var(--border); vertical-align: middle; }
  tr[tabindex]:focus-visible { box-shadow: none; outline: 2px solid var(--accent); outline-offset: -2px; }
  tbody tr:hover { background: var(--surface); }
  .nm { display: flex; align-items: center; gap: 10px; max-width: 280px; min-width: 180px; }
  .pd { width: 8px; flex: none; }
  .tx { display: grid; min-width: 0; }
  .sub { font-size: 11px; }
  .st { color: var(--text-muted); text-transform: capitalize; }
  .acts { white-space: nowrap; text-align: right; }
  .acts .btn { height: 24px; padding: 0 8px; font-size: 11.5px; margin-left: 4px; }
  .danger-t { color: var(--danger); }
  .zz { padding: 8px 10px; border-top: 1px solid var(--border); font-size: 12.5px; }
  .zh { font-size: 11.5px; margin-bottom: 4px; }
  .zr { display: flex; align-items: center; gap: 10px; padding: 3px 0; }
  .zr .truncate { flex: 1; min-width: 0; }
  .zr .btn { height: 24px; padding: 0 7px; font-size: 11.5px; }
  .empty { text-align: center; padding: 20px; }
  .foot { display: flex; gap: 8px; align-items: center; }
  .hint { margin-left: auto; font-size: 11.5px; }
</style>
