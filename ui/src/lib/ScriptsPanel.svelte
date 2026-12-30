<script lang="ts">
  import { untrack } from "svelte";
  import type { Snippet, Tab } from "./types";
  import { app } from "./store.svelte";
  import { copyText, send } from "./ipc.svelte";
  import { confirmDialog, menuAt, toast } from "./ui.svelte";
  import { READY, tools } from "./tools.svelte";
  import Icon from "./Icon.svelte";

  // Scripts the user keeps, run in the page in front, as in the console of the DevTools.
  let { tab }: { tab: Tab } = $props();
  const mine = $derived(app.s.settings.snippets ?? []);
  const open = $derived(mine.find((s) => s.id === tools.id));
  const changed = $derived(!!tools.code.trim() && (!open || open.code !== tools.code || open.name !== tools.name.trim()));
  const r = $derived(tools.result?.tab_id === tab.id ? tools.result : null);
  let busy = $state(false);
  $effect(() => { if (tools.result) busy = false; });
  // A promise that never settles gives no answer. The script may go on in the page; the panel does not wait for it.
  $effect(() => { if (!busy) return; const id = untrack(() => tab.id), t = setTimeout(() => (tools.result = { type: "snippet_result", tab_id: id, ok: false, value: "No answer after 30 seconds. The script may still be waiting for something in the page.", logs: [], ms: 30000 }), 30000); return () => clearTimeout(t); });
  const newId = () => Array.from(crypto.getRandomValues(new Uint8Array(8)), (b) => b.toString(16).padStart(2, "0")).join("");
  const store = (snippets: Snippet[]) => send({ cmd: "set_settings", settings: { snippets } });
  const load = (s: { id?: string; name: string; code: string }) => { tools.id = s.id ?? null; tools.name = s.name; tools.code = s.code; tools.result = null; };
  /** An open script with changes is not thrown away without a word. */
  const leave = (then: () => void) => (changed && (open || !READY.some((x) => x.code === tools.code)) ? confirmDialog({ title: "Leave without saving?", message: "Your changes to this script are lost.", confirm: "Leave", danger: true, onOk: then }) : then());
  function run() { if (!tools.code.trim() || busy) return; busy = true; tools.result = null; send({ cmd: "snippet_run", id: tab.id, code: tools.code }); }
  function save() {
    if (!tools.code.trim()) return;
    const s = { id: open?.id ?? newId(), name: tools.name.trim() || "Untitled", code: tools.code };
    if (!open && mine.length >= 100) return void toast("There is room for 100 scripts. Delete one first.", "error");
    store(open ? mine.map((x) => (x.id === s.id ? s : x)) : [...mine, s]);
    tools.id = s.id; tools.name = s.name;
  }
  const drop = (s: Snippet) => confirmDialog({ title: `Delete “${s.name}”?`, confirm: "Delete", danger: true, onOk: () => { store(mine.filter((x) => x.id !== s.id)); if (tools.id === s.id) load({ name: "", code: "" }); } });
  function key(e: KeyboardEvent & { currentTarget: HTMLTextAreaElement }) {
    if (e.ctrlKey && e.key === "Enter") { e.preventDefault(); run(); }
    else if (e.ctrlKey && e.key.toLowerCase() === "s") { e.preventDefault(); save(); }
    else if (e.key === "Tab" && !e.shiftKey && !e.ctrlKey) { e.preventDefault(); e.currentTarget.setRangeText("  ", e.currentTarget.selectionStart, e.currentTarget.selectionEnd, "end"); tools.code = e.currentTarget.value; }
  }
</script>

<div class="wrap">
  <aside>
    <div class="head"><button class="btn" onclick={() => leave(() => load({ name: "", code: "" }))}><Icon name="plus" size={13} />New</button>
      <button class="btn quiet" aria-haspopup="menu" onclick={(e) => menuAt(e.currentTarget, READY.map((x) => ({ label: x.name, run: () => leave(() => load(x)) })))}>Ready-made <Icon name="down" size={12} /></button></div>
    <ul>
      {#each mine as s (s.id)}<li class:on={s.id === tools.id}><button class="go truncate" onclick={() => leave(() => load(s))}>{s.name}</button><button class="icon-btn" aria-label="Delete {s.name}" title="Delete" onclick={() => drop(s)}><Icon name="trash" size={13} /></button></li>
      {:else}<li class="none">Scripts you save appear here.</li>{/each}
    </ul>
  </aside>
  <div class="work">
    <div class="head"><input class="field nm" bind:value={tools.name} placeholder="Name" aria-label="Name of the script" maxlength="60" spellcheck="false" />
      <button class="btn" disabled={!changed} title="Save (Ctrl+S)" onclick={save}>Save</button><button class="btn primary" disabled={!tools.code.trim() || busy} title="Run in this page (Ctrl+Enter)" onclick={run}>{busy ? "Running…" : "Run"}</button></div>
    <textarea class="mono" bind:value={tools.code} onkeydown={key} spellcheck="false" aria-label="JavaScript" placeholder={"// JavaScript for the page in front. `await` works. The last value is the answer.\ndocument.title"}></textarea>
    {#if r}<div class="out" role="log" aria-label="Answer">
      <div class="sum" class:bad={!r.ok}><Icon name={r.ok ? "check" : "warn"} size={13} />{r.ok ? "Done" : "Failed"} in {r.ms < 10 ? r.ms.toFixed(1) : Math.round(r.ms)} ms<button class="btn quiet" onclick={() => copyText(r.value) && toast("Copied", "info", undefined, { icon: "copy" })}>Copy</button></div>
      {#each r.logs as l}<pre class={l.level}>{l.text}</pre>{/each}
      <pre class="val" class:error={!r.ok}>{r.value}</pre></div>{/if}
  </div>
</div>

<style>
  .wrap { flex: 1; min-height: 0; display: flex; } aside { width: 210px; flex: none; display: flex; flex-direction: column; border-right: 1px solid var(--border); } .work { flex: 1; min-width: 0; display: flex; flex-direction: column; }
  :global(.dock.right) .wrap { flex-direction: column; } :global(.dock.right) aside { width: auto; max-height: 34%; border-right: 0; border-bottom: 1px solid var(--border); }
  .head { display: flex; align-items: center; gap: 6px; padding: 6px 8px; flex: none; } .head .btn { display: flex; align-items: center; gap: 5px; } .nm { flex: 1; min-width: 0; }
  ul { list-style: none; margin: 0; padding: 0 6px 6px; overflow-y: auto; min-height: 0; } li { display: flex; align-items: center; border-radius: var(--radius-sm); font-size: 12px; } li:hover, li.on { background: var(--surface-2); } li.none { padding: 8px 6px; color: var(--text-faint); background: none; }
  .go { flex: 1; min-width: 0; height: 28px; padding: 0 8px; text-align: left; } li .icon-btn { width: 24px; height: 24px; opacity: 0; } li:hover .icon-btn, li .icon-btn:focus-visible { opacity: 1; }
  textarea { font-family: ui-monospace, "Cascadia Mono", Consolas, monospace; flex: 1; min-height: 70px; margin: 0 8px 8px; padding: 10px 12px; resize: none; border: 1px solid var(--border); border-radius: var(--radius); background: var(--surface); color: var(--text); font-size: 12.5px; line-height: 1.55; tab-size: 2; } textarea:focus-visible { border-color: var(--accent); box-shadow: none; outline: none; }
  .out { flex: 0 1 auto; max-height: 55%; overflow: auto; border-top: 1px solid var(--border); padding: 0 12px 10px; user-select: text; }
  .sum { position: sticky; top: 0; display: flex; align-items: center; gap: 6px; height: 32px; font-size: 12px; color: var(--text-muted); background: var(--bar); } .sum.bad { color: var(--danger); } .sum .btn { margin-left: auto; }
  pre { font-family: ui-monospace, "Cascadia Mono", Consolas, monospace; margin: 0; padding: 2px 0; font-size: 12px; line-height: 1.5; white-space: pre-wrap; overflow-wrap: anywhere; color: var(--text-muted); } pre.warn { color: var(--warn); } pre.error { color: var(--danger); } .val { color: var(--text); padding-top: 6px; } .val.error { color: var(--danger); }
</style>
