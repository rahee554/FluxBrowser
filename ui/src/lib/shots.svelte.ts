import { send } from "./ipc.svelte";
import { activeTab, app, isChromePage, sessionOf } from "./store.svelte";
import { look } from "./edition";
import type { Tab, TabPicture } from "./types";

// What the hover card of a tab shows. Small pictures of pages the user has looked at, in memory only.
const W = 448, H = 252;
/** Width of a blurred one: too few points to read anything (also `BLUR_W` in app/perfcmd.rs). */
const SOFT_W = 24;
export const shots = $state<Record<string, { url: string; src: string; as: TabPicture }>>({});
export const mem = $state<Record<string, { mb: number; tabs: number }>>({});
/** What the picture of this tab may show: its own choice, else hidden or blurred in private tabs (as `picture_of` in browser.rs). */
export function pictureOf(t: Tab): TabPicture {
  const x = sessionOf(app.s, t.session_id);
  return t.picture ?? (!x || x.temporary || x.space?.secret ? look().private_picture : "show");
}
export function shotOf(t: Tab) {
  const as = pictureOf(t), s = shots[t.id];
  return t.locked || as === "hide" ? undefined : s?.url === t.url && s.as === as ? s.src : t.thumb;
}

let at = 0, of = "";
/** Neither the hover card nor Ctrl+Tab shows pictures: none are made or kept. */
const unused = () => !look().tab_preview && look().tab_switch === "off";
/** Take a new picture of the page in front, but not of the same one over and over. */
export function askShot() {
  if (unused()) { for (const k in shots) delete shots[k]; return; }
  const t = activeTab(app.s);
  if (!t || pictureOf(t) === "hide" || isChromePage(t.url) || t.state !== "active" || t.error || document.hidden || (of === t.id + t.url + pictureOf(t) && Date.now() - at < 1500)) return;
  at = Date.now(); of = t.id + t.url + pictureOf(t);
  send({ cmd: "tab_shot" });
}
export async function onShot(id: string, rev: number) {
  const tab = app.s.tabs.find((t) => t.id === id);
  if (!tab || pictureOf(tab) === "hide") return;
  const url = tab.url, as = pictureOf(tab);
  try {
    const pic = await createImageBitmap(await (await fetch(`/shot/${rev}`)).blob());
    const c = document.createElement("canvas"), w = as === "blur" ? SOFT_W : W, h = Math.round((w * H) / W), k = Math.max(w / pic.width, h / pic.height);
    c.width = w; c.height = h;
    const g = c.getContext("2d")!;
    g.imageSmoothingQuality = "high";
    g.drawImage(pic, (w - pic.width * k) / 2, 0, pic.width * k, pic.height * k); // the top of the page
    pic.close();
    if (app.s.tabs.some((t) => t.id === id && t.url === url && pictureOf(t) === as)) shots[id] = { url, as, src: c.toDataURL("image/jpeg", 0.75) };
  } catch { /* the card shows no picture then */ }
}
/** Closed tabs leave nothing behind, nor do pictures that show more than they may now. */
export function dropShots(ids: Set<string>) {
  for (const t of app.s.tabs) if (shots[t.id] && shots[t.id].as !== pictureOf(t)) delete shots[t.id];
  for (const k in shots) if (!ids.has(k)) delete shots[k];
  for (const k in mem) if (!ids.has(k)) delete mem[k];
}
