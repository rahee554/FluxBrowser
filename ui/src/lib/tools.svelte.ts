import type { AgentDid, AgentInfo, AskItem, LocalServer, Moment, Msg, PageCheck, PageCompare, PageSpeed, Picked, SavePoint, SnippetResult } from "./types";
import { toast, ui } from "./ui.svelte";

// Answers to the page tools of the developer dock (docs/IPC.md, "Page tools"). One of each: a new answer replaces the last.
export const tools = new (class {
  result = $state.raw<SnippetResult | null>(null);
  check = $state.raw<PageCheck | null>(null);
  servers = $state.raw<LocalServer[] | null>(null);
  compare = $state.raw<PageCompare | null>(null);
  speed = $state.raw<PageSpeed | null>(null);
  moment = $state.raw<Moment | null>(null);
  points = $state.raw<SavePoint[] | null>(null);
  agents = $state.raw<{ items: AgentInfo[]; log: AgentDid[] } | null>(null);
  asks = $state.raw<AskItem[] | null>(null);
  /** The tab the user is pointing in, then what they chose there. */
  picking = $state<string | null>(null);
  picked = $state.raw<Picked | null>(null);
  /** The script that is open in the editor, kept while the dock shows something else. */
  code = $state(""); name = $state(""); id = $state<string | null>(null);
})();

export function onToolMsg(m: Msg): boolean {
  if (m.type === "snippet_result") tools.result = m;
  else if (m.type === "page_check") tools.check = m;
  else if (m.type === "local_servers") tools.servers = m.items;
  else if (m.type === "page_compare") tools.compare = m;
  else if (m.type === "page_speed") tools.speed = m;
  // What was recorded can still be read after it was stopped.
  // Pictures come once: the ones that are here already stay.
  else if (m.type === "moment") { const old = tools.moment; if (m.on && old?.on && old.tab_id === m.tab_id) m.frames = [...old.frames.filter((f) => f.at > m.now - 30_000 && !m.frames.some((n) => n.at === f.at)), ...m.frames]; tools.moment = !m.on && old?.tab_id === m.tab_id && old.on ? { ...old, on: false } : !m.on && old?.tab_id === m.tab_id && old.frames.length ? old : m; }
  else if (m.type === "save_points") tools.points = m.items;
  else if (m.type === "agents") tools.agents = m;
  else if (m.type === "agent_ask") ui.agentAsk = m.ask;
  else if (m.type === "ask_picked") { tools.picking = null; tools.picked = m.picked; }
  else if (m.type === "asks") {
    for (const a of m.items) if (a.state === "done" && tools.asks?.some((o) => o.id === a.id && o.state !== "done")) toast(a.reply || a.note, "info", undefined, { title: `${a.by}: done`, icon: "agent" });
    tools.asks = m.items;
  } else return false;
  return true;
}

/** To start from. The last value is the answer. */
export const READY: { name: string; code: string }[] = [
  { name: "Outline every box", code: `// Run it again to remove the lines.
const old = document.getElementById("flux-outline");
if (old) old.remove();
else {
  const s = document.createElement("style");
  s.id = "flux-outline";
  s.textContent = "* { outline: 1px solid rgb(242 107 33 / .55) !important; outline-offset: -1px }";
  document.head.append(s);
}` },
  { name: "List all links", code: `[...document.links].map((a) => ({ text: a.innerText.trim().slice(0, 60), url: a.href }))` },
  { name: "Write in the page", code: `// Click any text and change it. Run it again to stop.
document.designMode = document.designMode === "on" ? "off" : "on"` },
  { name: "Slowest requests", code: `performance.getEntriesByType("resource")
  .sort((a, b) => b.duration - a.duration)
  .slice(0, 10)
  .map((r) => ({ ms: Math.round(r.duration), kb: Math.round(r.transferSize / 1024), url: r.name }))` },
  { name: "What this site stores", code: `({
  local: Object.fromEntries(Object.entries(localStorage)),
  session: Object.fromEntries(Object.entries(sessionStorage)),
  databases: (await indexedDB.databases()).map((d) => d.name),
  caches: await caches?.keys?.(),
  workers: (await navigator.serviceWorker?.getRegistrations?.() ?? []).map((w) => w.scope),
})` },
  { name: "Text that is too wide", code: `// Elements that make the page scroll sideways.
[...document.querySelectorAll("body *")]
  .filter((e) => e.getBoundingClientRect().right > innerWidth + 1)
  .slice(0, 20)
  .map((e) => ({ tag: e.tagName.toLowerCase(), class: e.className, by: Math.round(e.getBoundingClientRect().right - innerWidth) }))` },
];
