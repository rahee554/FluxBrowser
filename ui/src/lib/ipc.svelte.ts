import type { Cmd, Hole, Msg } from "./types";
import { mockHandle } from "./mock";

/** Send a command to Rust (or the in-memory mock when running in a plain browser). */
export function send(cmd: Cmd): void {
  if (window.ipc) window.ipc.postMessage(JSON.stringify(cmd));
  else mockHandle(cmd);
}

export function listen(onMsg: (m: Msg) => void): void {
  window.__flux = { receive: onMsg };
}

// Page cutouts (docs/IPC.md). Pages are native windows above the chrome. Everything drawn over the page area carries
// `use:cutout`; its rectangle is cut out of the page window, so the page stays visible and live around it.
const cuts = new Set<HTMLElement>();
let sent = "[]";
// Windows cuts holes without smoothing. A picture of the page lies under what is drawn there, and the hole is a little
// larger, so that the soft edge of the element blends into the page. Glass blurs the same picture.
const EDGE = 2, REFRESH = 1000;
export const under = $state<{ src: string }>({ src: "" });
let asked = false, turn = 0, timer: ReturnType<typeof setTimeout> | undefined;
function look(): void {
  if (asked || !cuts.size) return;
  asked = true;
  send({ cmd: "behind" });
  // A view that goes away while its picture is taken may never answer.
  clearTimeout(timer);
  timer = setTimeout(dropUnder, 3000);
}
/** Another page is shown now: the picture of the last one must not stay. */
export function dropUnder(): void {
  turn++;
  under.src = "";
  asked = false;
  clearTimeout(timer);
  recut();
  look();
}
export async function onBehind(rev: number): Promise<void> {
  const src = rev ? `/behind/${rev}` : "";
  const was = ++turn;
  if (src) { const i = new Image(); i.src = src; await i.decode().catch(() => {}); }
  if (was !== turn) return;
  asked = false;
  clearTimeout(timer);
  under.src = cuts.size ? src : "";
  requestAnimationFrame(recut);
  // The page goes on underneath: keep up with it while the user can see it.
  if (cuts.size) timer = setTimeout(function again() { if (document.hidden) timer = setTimeout(again, REFRESH); else look(); }, REFRESH);
}

let queued = false;

function flush(): void {
  queued = false;
  const rects: Hole[] = [];
  for (const el of cuts) {
    const r = el.getBoundingClientRect();
    if (r.width < 1 || r.height < 1) continue;
    const e = under.src ? EDGE : 0;
    const x = Math.floor(r.left) - e, y = Math.floor(r.top) - e;
    rects.push({ x, y, w: Math.ceil(r.right) + e - x, h: Math.ceil(r.bottom) + e - y, r: (parseFloat(getComputedStyle(el).borderTopLeftRadius) || 0) + e });
  }
  const key = JSON.stringify(rects);
  if (key === sent) return;
  sent = key;
  send({ cmd: "cutout", rects });
}
/** Measure again after a layout change that no observer reports (a moved panel). */
export function recut(): void {
  if (queued) return;
  queued = true;
  queueMicrotask(flush);
}
const sizes = new ResizeObserver(recut);
window.addEventListener("resize", recut);

/** Svelte action for any element drawn over the page. Pass a value that changes when the element moves. */
export function cutout(el: HTMLElement, _moved?: unknown) {
  el.classList.add("cut");
  cuts.add(el);
  sizes.observe(el);
  recut();
  queueMicrotask(look); // after the cut is on its way
  return {
    update: recut,
    destroy() {
      cuts.delete(el);
      if (!cuts.size) { clearTimeout(timer); under.src = ""; }
      sizes.unobserve(el);
      recut();
      // The keyboard goes back to the page unless something in the chrome took it.
      setTimeout(() => {
        const a = document.activeElement;
        if (!cuts.size && document.hasFocus() && (!a || a === document.body)) send({ cmd: "focus_page" });
      }, 0);
    },
  };
}

/** Copy text. The chrome page is not a "secure context" in WebView2, so it has no clipboard API: use the copy command. */
export function copyText(text: string): boolean {
  const box = document.createElement("textarea"), back = document.activeElement as HTMLElement | null;
  box.value = text;
  box.style.cssText = "position:fixed;left:-999px";
  document.body.append(box);
  box.select();
  const ok = document.execCommand("copy");
  box.remove();
  back?.focus({ preventScroll: true });
  return ok;
}

/** Radio groups: one Tab stop, and the arrow keys move the choice. */
export function radios(el: HTMLElement) {
  const all = () => [...el.querySelectorAll<HTMLElement>('[role="radio"]')];
  const stops = () => { const r = all(), on = r.find((x) => x.ariaChecked === "true") ?? r[0]; for (const x of r) x.tabIndex = x === on ? 0 : -1; };
  const key = (e: KeyboardEvent) => {
    const d = e.key === "ArrowRight" || e.key === "ArrowDown" ? 1 : e.key === "ArrowLeft" || e.key === "ArrowUp" ? -1 : 0;
    const r = all(), i = r.indexOf(e.target as HTMLElement);
    if (!d || i < 0) return;
    const n = r[(i + d + r.length) % r.length];
    n.focus();
    n.click();
    e.preventDefault();
  };
  const seen = new MutationObserver(stops);
  seen.observe(el, { subtree: true, childList: true, attributeFilter: ["aria-checked"] });
  el.addEventListener("keydown", key);
  stops();
  return { destroy() { seen.disconnect(); el.removeEventListener("keydown", key); } };
}
/** Before a list row disappears: the keyboard moves to the last button of the next row, or to `other`. */
export function leaveRow(b: HTMLElement, other?: HTMLElement | null) {
  const li = b.closest("li");
  const near = [li?.nextElementSibling, li?.previousElementSibling].map((x) => x?.querySelectorAll<HTMLElement>("button")).find((x) => x?.length);
  (near ? near[near.length - 1] : other)?.focus();
}

/** Modal panels: focus moves in, Tab stays inside, focus returns to the opener on close. */
export function modal(el: HTMLElement, first?: string) {
  const opener = document.activeElement as HTMLElement | null;
  const bg = document.querySelector(".app");
  bg?.setAttribute("inert", "");
  const items = () => [...el.querySelectorAll<HTMLElement>("button, input, select, textarea, a[href], [tabindex='0']")].filter((x) => !(x as HTMLButtonElement).disabled && x.offsetParent !== null);
  const trap = (e: KeyboardEvent) => {
    if (e.key !== "Tab") return;
    const f = items();
    if (!f.length) return;
    const a = document.activeElement;
    if (e.shiftKey && (a === f[0] || a === el)) { f[f.length - 1].focus(); e.preventDefault(); }
    else if (!e.shiftKey && a === f[f.length - 1]) { f[0].focus(); e.preventDefault(); }
  };
  el.addEventListener("keydown", trap);
  queueMicrotask(() => ((first && el.querySelector<HTMLElement>(first)) || items()[0] || el).focus());
  return {
    destroy() {
      el.removeEventListener("keydown", trap);
      // Another modal may still be open (a confirm above the task manager).
      if (!document.querySelector('[aria-modal="true"]')) bg?.removeAttribute("inert");
      if (opener && opener !== document.body && opener.isConnected) opener.focus();
    },
  };
}
