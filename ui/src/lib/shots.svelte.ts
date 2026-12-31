import { send } from "./ipc.svelte";
import { activeTab, app, isChromePage } from "./store.svelte";
import { look } from "./edition";
import type { Tab } from "./types";

// What the hover card of a tab shows. Small pictures of pages the user has looked at, in memory only.
const W = 448, H = 252;
export const shots = $state<Record<string, { url: string; src: string }>>({});
export const mem = $state<Record<string, { mb: number; tabs: number }>>({});
export const shotOf = (t: Tab) => (t.locked ? undefined : shots[t.id]?.url === t.url ? shots[t.id].src : t.thumb);

let at = 0, of = "";
/** Neither the hover card nor Ctrl+Tab shows pictures: none are made or kept. */
const unused = () => !look().tab_preview && look().tab_switch === "off";
/** Take a new picture of the page in front, but not of the same one over and over. */
export function askShot() {
  if (unused()) { for (const k in shots) delete shots[k]; return; }
  const t = activeTab(app.s);
  if (!t || isChromePage(t.url) || t.state !== "active" || t.error || document.hidden || (of === t.id + t.url && Date.now() - at < 1500)) return;
  at = Date.now(); of = t.id + t.url;
  send({ cmd: "tab_shot" });
}
export async function onShot(id: string, rev: number) {
  const url = app.s.tabs.find((t) => t.id === id)?.url;
  if (!url) return;
  try {
    const pic = await createImageBitmap(await (await fetch(`/shot/${rev}`)).blob());
    const c = document.createElement("canvas"), k = Math.max(W / pic.width, H / pic.height);
    c.width = W; c.height = H;
    const g = c.getContext("2d")!;
    g.imageSmoothingQuality = "high";
    g.drawImage(pic, (W - pic.width * k) / 2, 0, pic.width * k, pic.height * k); // the top of the page
    pic.close();
    if (app.s.tabs.some((t) => t.id === id && t.url === url)) shots[id] = { url, src: c.toDataURL("image/jpeg", 0.75) };
  } catch { /* the card shows no picture then */ }
}
/** Closed tabs leave nothing behind. */
export function dropShots(ids: Set<string>) {
  for (const k in shots) if (!ids.has(k)) delete shots[k];
  for (const k in mem) if (!ids.has(k)) delete mem[k];
}
