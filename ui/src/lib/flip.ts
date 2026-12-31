import { activeTab, app } from "./store.svelte";
import { stripTabs } from "./split.svelte";
import { send } from "./ipc.svelte";
import { ui } from "./ui.svelte";
import { look } from "./edition";
import { askShot } from "./shots.svelte";

// Ctrl+Tab. Rust sends "flip_next" or "flip_prev" for each press and "flip_done" once Ctrl is up (platform.rs).
// A quick press switches without showing anything; the pictures (TabFlip.svelte) come when the key is held.
const WAIT = 130;
let timer: ReturnType<typeof setTimeout> | undefined;

export function flip(dir: 1 | -1) {
  const f = ui.flip;
  if (f) { f.at = (f.at + dir + f.ids.length) % f.ids.length; f.shown = true; return; }
  const tabs = stripTabs(app.s), now = activeTab(app.s);
  if (tabs.length < 2) return;
  const order = look().tab_switch === "order" ? tabs : [...tabs].sort((a, b) => Number(b === now) - Number(a === now) || b.last_active_at - a.last_active_at);
  const from = now ? order.indexOf(now) : -1;
  ui.flip = { ids: order.map((t) => t.id), at: (Math.max(from, 0) + dir + order.length) % order.length, shown: false };
  askShot();
  timer = setTimeout(() => { if (ui.flip) ui.flip.shown = true; }, WAIT);
}
export function flipTo(i: number) { if (ui.flip) ui.flip.at = i; }
export function flipOff() { clearTimeout(timer); ui.flip = null; send({ cmd: "focus_page" }); }
export function flipDone() {
  const id = ui.flip?.ids[ui.flip.at];
  if (!ui.flip) return;
  clearTimeout(timer);
  ui.flip = null;
  if (id && id !== app.s.active_tab_id && app.s.tabs.some((t) => t.id === id)) send({ cmd: "activate_tab", id });
  send({ cmd: "focus_page" });
}
