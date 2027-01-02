import { send } from "./ipc.svelte";
import { dismissToast, dl, toast, ui } from "./ui.svelte";
import { activeTab, app } from "./store.svelte";
import type { Download } from "./types";

export const downloadAct = (d: Download, action: "open" | "show" | "pause" | "resume" | "cancel" | "remove") => send({ cmd: "download_action", id: d.id, action });
/** 0..1, or null when a size is not known. */
export function progress(items: Download[]): number | null {
  if (!items.length || items.some((d) => !d.total)) return null;
  return Math.min(1, items.reduce((n, d) => n + d.received, 0) / items.reduce((n, d) => n + (d.total ?? 0), 0));
}

const cards = new Map<number, number>(); // download id -> message id
function drop(id: number) { const t = cards.get(id); if (t !== undefined) { cards.delete(id); dismissToast(t); } }

/** The panel opened: messages about files would only cover it. */
export function dropCards() { cards.clear(); for (const t of ui.toasts.filter((x) => x.file)) dismissToast(t.id); }

/** A new list from Rust: a message says that a download started (with its progress) and that it is done. */
export function onDownloads(items: Download[]) {
  const before = new Map(dl.items.map((d) => [d.id, d.state]));
  dl.items = items;
  for (const id of [...cards.keys()]) if (!items.some((d) => d.id === id)) drop(id);
  if (ui.downloads || activeTab(app.s)?.url === "about:downloads") return; // the panel or the page already shows it (App.svelte takes the messages away when it opens)
  for (const d of items) {
    const was = before.get(d.id);
    if (d.state === "in_progress" && was === undefined) {
      cards.set(d.id, toast(d.name, "info", undefined, { dl: d.id, file: true, icon: d.kind === "extension" ? "puzzle" : "download", ms: d.kind === "extension" ? 60000 : 5000, open: () => (ui.downloads = true) }));
    } else if (d.state !== was && d.state !== "in_progress") {
      drop(d.id);
      if (was === undefined && Date.now() - d.at > 15000) continue; // finished before this window knew about it
      if (d.state === "completed") toast(d.name, "info", { label: "Open", run: () => downloadAct(d, "open") },
        { file: true, title: "Download complete", icon: "check", ms: 9000, open: () => (ui.downloads = true), also: { label: "Show in folder", run: () => downloadAct(d, "show") } });
    }
  }
}
