<script lang="ts">
  import { untrack } from "svelte";
  import type { NetRule, NetRuleAction, Tab } from "./types";
  import { draft } from "./dock.net.svelte";
  import { menuAt, type MenuItem } from "./ui.svelte";
  import { app, sessionOf } from "./store.svelte";
  import { send } from "./ipc.svelte";
  import Icon from "./Icon.svelte";

  let { tab }: { tab: Tab } = $props();
  const rules = $derived(app.s.net_rules ?? []);

  // crypto.randomUUID does not exist here: the page of Flux is not a "secure context".
  const newId = () => Array.from(crypto.getRandomValues(new Uint8Array(16)), (b) => b.toString(16).padStart(2, "0")).join("");
  type Kind = NetRuleAction["kind"];
  let edit = $state<null | { id: string; scope: "global" | "session" | "tab"; enabled: boolean; pattern: string; kind: Kind;
    status: number; headers: string; body: string; set: string; remove: string; url: string; ms: number }>(null);

  const lines = (h: [string, string][]) => h.map(([k, v]) => `${k}: ${v}`).join("\n");
  const parse = (t: string): [string, string][] => t.split("\n").map((l) => l.trim()).filter(Boolean).map((l) => { const i = l.indexOf(":"); return i < 0 ? [l, ""] : [l.slice(0, i).trim(), l.slice(i + 1).trim()]; });

  function open(r?: Pick<NetRule, "pattern" | "action"> & Partial<NetRule>) {
    const a = r?.action;
    edit = {
      id: r?.id ?? newId(), scope: r?.scope?.kind ?? "tab", enabled: r?.enabled ?? true, pattern: r?.pattern ?? "", kind: a?.kind ?? "block",
      status: a?.kind === "mock" ? a.status : 200, headers: a?.kind === "mock" ? lines(a.headers) : "content-type: application/json", body: a?.kind === "mock" ? a.body : "",
      set: a && "set" in a ? lines(a.set) : "", remove: a && "set" in a ? a.remove.join(", ") : "",
      url: a?.kind === "redirect" ? a.url : "", ms: a?.kind === "delay" ? a.ms : 1000,
    };
  }

  // A rule made from a request in the interceptor.
  $effect(() => { const r = draft.rule; if (r) untrack(() => { draft.rule = null; open(r); }); });
  /** Ready-made ones for what one does most; the pattern is this site's. */
  const site = $derived.by(() => { try { const u = new URL(tab.url); if (u.protocol.startsWith("http")) return `${u.origin}/*`; } catch { /* no page */ } return "https://example.com/*"; });
  const ready = (label: string, action: NetRuleAction, pattern = site): MenuItem => ({ label, run: () => open({ pattern, action }) });
  const starts = (e: MouseEvent & { currentTarget: Element }) => menuAt(e.currentTarget, [
    ready("Let every site read the answers (CORS, without cookies)", { kind: "modify_response", set: [["access-control-allow-origin", "*"], ["access-control-allow-headers", "*"], ["access-control-allow-methods", "*"]], remove: [] }),
    ready("Remove the content security policy", { kind: "modify_response", set: [], remove: ["content-security-policy", "content-security-policy-report-only"] }),
    ready("Never keep a copy (no caching)", { kind: "modify_response", set: [["cache-control", "no-store"]], remove: ["expires", "etag", "last-modified"] }),
    { sep: true },
    ready("Take an address from my own server", { kind: "redirect", url: "http://localhost:3000/*" }),
    ready("Answer with an error 500", { kind: "mock", status: 500, headers: [["content-type", "application/json"]], body: '{"error": "test"}' }),
    ready("Answer slowly", { kind: "delay", ms: 3000 }),
  ]);

  function save() {
    const e = edit; if (!e || !e.pattern.trim()) return;
    const action: NetRuleAction = e.kind === "block" ? { kind: "block" }
      : e.kind === "mock" ? { kind: "mock", status: e.status || 200, headers: parse(e.headers), body: e.body }
      : e.kind === "modify_headers" || e.kind === "modify_response" ? { kind: e.kind, set: parse(e.set), remove: e.remove.split(",").map((s) => s.trim()).filter(Boolean) }
      : e.kind === "redirect" ? { kind: "redirect", url: e.url } : { kind: "delay", ms: e.ms || 0 };
    const scope = e.scope === "global" ? { kind: "global" as const } : e.scope === "session" ? { kind: "session" as const, id: tab.session_id } : { kind: "tab" as const, id: tab.id };
    send({ cmd: "net_rule_upsert", rule: { id: e.id, scope, enabled: e.enabled, pattern: e.pattern.trim(), action } });
    edit = null;
  }
  const toggle = (r: NetRule) => send({ cmd: "net_rule_upsert", rule: { ...r, enabled: !r.enabled } });
  // Contract has no reorder command: rules keep insertion order, so move = re-append from the earlier index.
  function move(i: number, d: -1 | 1) {
    const j = i + d; if (j < 0 || j >= rules.length) return;
    const order = [...rules]; [order[i], order[j]] = [order[j], order[i]];
    for (const r of order.slice(Math.min(i, j))) { send({ cmd: "net_rule_delete", rule_id: r.id }); send({ cmd: "net_rule_upsert", rule: r }); }
  }
  const summary = (a: NetRuleAction) => a.kind === "block" ? "Block" : a.kind === "mock" ? `Mock ${a.status}${a.body ? ` · ${a.body.length} chars` : ""}` : a.kind === "redirect" ? `Redirect → ${a.url}`
    : a.kind === "delay" ? `Delay ${a.ms} ms` : `${a.set.length} set, ${a.remove.length} removed`;
  const scopeLabel = (r: NetRule) => r.scope.kind === "global" ? "Global" : r.scope.kind === "session" ? (sessionOf(app.s, r.scope.id)?.name ?? "Session") : (r.scope.id === tab.id ? "This tab" : "Other tab");
</script>

{#if edit}
  <form class="ed" onsubmit={(ev) => { ev.preventDefault(); save(); }}>
    <div class="grid">
      <label class="full">URL pattern (glob)
        <input class="field mono" bind:value={edit.pattern} placeholder="https://api.example.com/*" required />
        <small>Examples: <code>https://api.example.com/v1/*</code> <code>*://*/*.png</code> <code>*analytics*</code></small>
      </label>
      <label>Scope
        <select class="field" bind:value={edit.scope}>
          <option value="tab">This tab</option><option value="session">This session ({sessionOf(app.s, tab.session_id)?.name})</option><option value="global">Global</option>
        </select>
      </label>
      <label>Action
        <select class="field" bind:value={edit.kind}>
          <option value="block">Block</option><option value="mock">Mock response</option><option value="modify_headers">Change request headers</option><option value="modify_response">Change answer headers</option>
          <option value="redirect">Redirect</option><option value="delay">Delay</option>
        </select>
      </label>
      {#if edit.kind === "mock"}
        <label>Status<input class="field" type="number" min="100" max="599" bind:value={edit.status} /></label>
        <label>Headers (one per line)<textarea class="field mono" rows="2" bind:value={edit.headers}></textarea></label>
        <label class="full">Body<textarea class="field mono" rows="3" bind:value={edit.body} placeholder={'{"ok": true}'}></textarea></label>
      {:else if edit.kind === "modify_headers" || edit.kind === "modify_response"}
        <label>Set (Name: value per line)<textarea class="field mono" rows="3" bind:value={edit.set}></textarea></label>
        <label>Remove (comma separated)<input class="field mono" bind:value={edit.remove} placeholder={edit.kind === "modify_response" ? "content-security-policy" : "x-debug, cookie"} /></label>
      {:else if edit.kind === "redirect"}
        <label class="full">Redirect to URL<input class="field mono" bind:value={edit.url} placeholder="https://staging.example.com/*" required />
          <small>With <code>*</code> at the end of both addresses, the rest of the address is kept.</small></label>
      {:else if edit.kind === "delay"}
        <label>Delay (ms)<input class="field" type="number" min="0" step="100" bind:value={edit.ms} /></label>
      {/if}
    </div>
    <div class="foot">
      <label class="chk"><input type="checkbox" bind:checked={edit.enabled} />Enabled</label>
      <span class="sp"></span>
      <button type="button" class="btn" onclick={() => (edit = null)}>Cancel</button>
      <button type="submit" class="btn primary">Save rule</button>
    </div>
  </form>
{:else}
  <div class="bar">
    <button class="btn primary" onclick={() => open()}><Icon name="plus" size={13} /> Add rule</button>
    <button class="btn" aria-haspopup="menu" onclick={starts}>Ready-made <Icon name="down" size={12} /></button>
    <span class="hint">Rules run in order. The first one that matches a request is used.</span>
  </div>
  <div class="list" role="list">
    {#each rules as r, i (r.id)}
      <div class="rule" role="listitem" class:off={!r.enabled}>
        <input type="checkbox" checked={r.enabled} aria-label="Enabled" onchange={() => toggle(r)} />
        <span class="kind k-{r.action.kind}">{{ modify_headers: "headers", modify_response: "answer", block: "block", mock: "mock", redirect: "redirect", delay: "delay" }[r.action.kind]}</span>
        <code class="pat" title={r.pattern}>{r.pattern}</code>
        <span class="sum">{summary(r.action)}</span>
        <span class="scope" title={r.by_agent ? "An agent made this rule or changed it last" : undefined}>{scopeLabel(r)}{r.by_agent ? " · by an agent" : ""}</span>
        <span class="ra">
          <button class="icon-btn" aria-label="Move up" disabled={i === 0} onclick={() => move(i, -1)}><Icon name="up" size={14} /></button>
          <button class="icon-btn" aria-label="Move down" disabled={i === rules.length - 1} onclick={() => move(i, 1)}><Icon name="down" size={14} /></button>
          <button class="icon-btn" aria-label="Edit rule" onclick={() => open(r)}><Icon name="edit" size={14} /></button>
          <button class="icon-btn" aria-label="Delete rule" onclick={() => send({ cmd: "net_rule_delete", rule_id: r.id })}><Icon name="trash" size={14} /></button>
        </span>
      </div>
    {:else}
      <p class="empty">No rules yet. Block, answer, redirect, change or delay requests by their address.</p>
    {/each}
  </div>
{/if}

<style>
  .bar { display: flex; align-items: center; gap: 10px; padding: 6px 10px; border-bottom: 1px solid var(--border); flex: none; }
  .hint { color: var(--text-faint); font-size: 12px; }
  .list { flex: 1; overflow: auto; }
  .rule { display: grid; grid-template-columns: 18px 64px minmax(120px, 1.4fr) minmax(100px, 1fr) 90px auto; align-items: center; gap: 10px; padding: 0 10px; height: 32px; border-bottom: 1px solid var(--border); font-size: 12px; }
  .rule:hover { background: var(--surface-2); }
  .rule.off .pat, .rule.off .sum { opacity: 0.45; }
  .kind { font-size: 10px; text-transform: uppercase; letter-spacing: 0.05em; text-align: center; padding: 1px 0; border-radius: 3px; background: var(--surface-3); color: var(--text-muted); }
  .k-block { color: var(--danger); background: color-mix(in srgb, var(--danger) 15%, transparent); }
  .k-mock { color: var(--warn); background: color-mix(in srgb, var(--warn) 18%, transparent); }
  .k-redirect, .k-delay { color: var(--accent); background: var(--accent-soft); }
  .pat { font: 11.5px var(--mono); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .sum, .scope { color: var(--text-muted); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .ra { display: flex; } .ra .icon-btn { width: 24px; height: 24px; }
  .empty { margin: 28px auto; text-align: center; color: var(--text-faint); }
  .ed { flex: 1; overflow: auto; padding: 10px 12px; display: flex; flex-direction: column; gap: 10px; }
  .grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(220px, 1fr)); gap: 10px 14px; }
  label { display: flex; flex-direction: column; gap: 4px; font-size: 11px; color: var(--text-muted); }
  .full { grid-column: 1 / -1; }
  small { color: var(--text-faint); font-size: 11px; } code { font-family: var(--mono); }
  .mono { font-family: var(--mono); font-size: 12px; }
  textarea.field { height: auto; padding: 6px 9px; resize: vertical; }
  .foot { display: flex; align-items: center; gap: 8px; position: sticky; bottom: -10px; margin-top: auto; padding: 8px 0; background: var(--raised); }
  small code { margin-right: 10px; padding: 0 4px; border-radius: 3px; background: var(--surface-2); }
  .sp { flex: 1; }
  .chk { flex-direction: row; align-items: center; gap: 6px; font-size: 12px; }
</style>
