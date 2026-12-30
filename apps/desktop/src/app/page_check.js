// Runs in a world of its own in the page (toolcmd.rs). Reads the page and changes nothing. The last value is the answer.
var found = []; // `var`: the same world is used again for the next check
function show(i) {
  const e = found[i];
  if (!e?.isConnected) return;
  e.scrollIntoView({ block: "center", inline: "nearest", behavior: "smooth" });
  const line = { outline: "3px solid #f26b21", outlineOffset: "3px" };
  e.animate([line, { ...line, offset: 0.8 }, { outline: "3px solid transparent", outlineOffset: "3px" }], { duration: 2000 });
}
(async () => {
  const items = [], all = (q) => [...document.querySelectorAll(q)];
  const seen = (e) => { const r = e.getBoundingClientRect(), s = getComputedStyle(e); return r.width > 0 && r.height > 0 && s.visibility !== "hidden" && !e.closest("[aria-hidden=true],[inert]"); };
  const add = (group, level, text, help, list = null) => {
    if (list && !list.length) return;
    const at = (list ?? []).slice(0, 20).map((e) => found.push(e) - 1);
    items.push({ group, level, text, help, at, count: list ? list.length : 1 });
  };
  const byId = (e) => (e.getAttribute("aria-labelledby") ?? "").split(/\s+/).map((i) => i && document.getElementById(i)?.textContent).join("").trim();
  const name = (e) => (e.getAttribute("aria-label") || byId(e) || e.title || e.innerText || e.textContent || "").trim()
    || [...e.querySelectorAll("img[alt],[aria-label],svg title")].map((x) => x.getAttribute("alt") || x.getAttribute("aria-label") || x.textContent).join("").trim();

  add("access", "bad", "Pictures without a description", 'Add alt text, or alt="" when the picture is only decoration.', all("img:not([alt]):not([role=presentation]):not([role=none]):not([aria-label])").filter(seen));
  add("access", "bad", "Fields without a label", "Connect a <label> to the field, or give it an aria-label.", all("input:not([type=hidden]):not([type=submit]):not([type=button]):not([type=reset]):not([type=image]),select,textarea").filter((e) => seen(e) && !e.labels?.length && !e.getAttribute("aria-label") && !byId(e) && !e.title));
  add("access", "bad", "Buttons and links without a name", "A screen reader only says “button”. Give it text or an aria-label.", all("button,a[href],[role=button]").filter((e) => seen(e) && !name(e)));
  if (!document.documentElement.lang) add("access", "bad", "The language of the page is not set", '<html lang="en">: screen readers and translation need it.');
  const heads = all("h1,h2,h3,h4,h5,h6").filter(seen);
  add("access", "warn", "Headings that skip a level", "After an h2 comes an h3, not an h4.", heads.filter((h, i) => i && +h.tagName[1] > +heads[i - 1].tagName[1] + 1));
  add("access", "warn", "Order of the keyboard changed by tabindex", "Values above 0 jump ahead of everything else. Use the order of the page.", all("[tabindex]").filter((e) => e.tabIndex > 0 && seen(e)));

  // Text that is hard to read: only where the background is one plain colour.
  const probe = document.createElement("canvas").getContext("2d", { willReadFrequently: true });
  const rgba = (c) => { probe.clearRect(0, 0, 1, 1); probe.fillStyle = c; probe.fillRect(0, 0, 1, 1); return [...probe.getImageData(0, 0, 1, 1).data]; };
  const lum = (c) => c.slice(0, 3).map((v) => { v /= 255; return v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; }).reduce((n, v, i) => n + v * [0.2126, 0.7152, 0.0722][i], 0);
  const back = (e) => { for (; e; e = e.parentElement) { const s = getComputedStyle(e); if (s.backgroundImage !== "none" || +s.opacity < 1) return null; const c = rgba(s.backgroundColor); if (c[3] === 255) return c; if (c[3]) return null; } return [255, 255, 255, 255]; };
  const pale = [], texts = document.createTreeWalker(document.body ?? document, NodeFilter.SHOW_TEXT), done = new Set();
  for (let n, k = 0; (n = texts.nextNode()) && k < 1500; ) {
    const e = n.parentElement;
    if (!n.data.trim() || !e || done.has(e) || !seen(e)) continue;
    done.add(e); k++;
    const s = getComputedStyle(e), bg = back(e), fg = rgba(s.color);
    if (!bg || fg[3] !== 255) continue;
    const [a, b] = [lum(fg), lum(bg)].sort((x, y) => y - x), px = parseFloat(s.fontSize), big = px >= 24 || (px >= 18.66 && +s.fontWeight >= 700);
    if ((a + 0.05) / (b + 0.05) < (big ? 3 : 4.5)) pale.push(e);
  }
  add("access", "bad", "Text with too little contrast", "Small text needs 4.5 to 1 against its background, large text 3 to 1.", pale);

  if (!document.title.trim()) add("page", "bad", "The page has no title", "It is the name of the tab and of the bookmark.");
  if (document.compatMode === "BackCompat") add("page", "bad", "Old layout mode", "Start the file with <!doctype html>.");
  if (!document.querySelector("meta[name=viewport]")) add("page", "warn", "Not made for phones", 'Add <meta name="viewport" content="width=device-width, initial-scale=1">.');
  if (!document.querySelector("meta[name=description][content]")) add("page", "warn", "No description for search engines", 'Add <meta name="description" content="…">.');
  if (!all("h1").length) add("page", "warn", "No main heading", "One <h1> says what the page is about.");
  const ids = new Map(); for (const e of all("[id]")) if (e.id) ids.set(e.id, [...(ids.get(e.id) ?? []), e]);
  add("page", "warn", "The same id more than once", "Labels, links and scripts find only the first one.", [...ids.values()].filter((l) => l.length > 1).flatMap((l) => l.slice(1)));
  if (location.protocol === "https:") add("page", "bad", "Loaded without encryption", "An https page should load everything over https.", all("img[src^='http:'],script[src^='http:'],iframe[src^='http:'],link[href^='http:'][rel~=stylesheet]"));
  add("page", "warn", "Wider than the window", "These make the page scroll sideways.", document.documentElement.scrollWidth > innerWidth + 1 ? all("body *").filter((e) => { const r = e.getBoundingClientRect(); return r.width > 0 && r.right + scrollX > document.documentElement.clientWidth + 1 && getComputedStyle(e).position !== "fixed"; }).slice(0, 200) : []);

  const imgs = all("img").filter((e) => e.complete && e.naturalWidth && seen(e));
  add("speed", "bad", "Pictures that did not load", "The address is wrong, or the server refused it.", all("img[src]").filter((e) => e.complete && !e.naturalWidth && e.currentSrc));
  add("speed", "warn", "Pictures much larger than shown", "Send a smaller file, or use srcset.", imgs.filter((e) => { const r = e.getBoundingClientRect(), d = devicePixelRatio || 1; return e.naturalWidth > r.width * d * 2 && e.naturalWidth * e.naturalHeight > 250000; }));
  add("speed", "warn", "Pictures without a size", "Set width and height, so that the page does not jump while it loads.", imgs.filter((e) => !(e.getAttribute("width") && e.getAttribute("height")) && getComputedStyle(e).aspectRatio === "auto" && e.naturalHeight > 60 && !e.closest("picture")).slice(0, 200));
  add("speed", "warn", "Scripts that stop the page while it loads", "Add defer, or type=module.", all("head script[src]:not([async]):not([defer]):not([type=module])"));

  const entries = (type) => new Promise((ok) => { try { const o = new PerformanceObserver((l) => { o.disconnect(); ok(l.getEntries()); }); o.observe({ type, buffered: true }); setTimeout(() => { o.disconnect(); ok([]); }, 60); } catch { ok([]); } });
  const [lcp, shift] = await Promise.all([entries("largest-contentful-paint"), entries("layout-shift")]);
  const fcp = performance.getEntriesByName("first-contentful-paint")[0]?.startTime, big = lcp.at(-1)?.startTime;
  // The worst run of shifts: at most 5 s long, with pauses under 1 s.
  let cls = 0, run = 0, first = 0, last = -1e9;
  for (const s of shift) { if (s.hadRecentInput) continue; if (s.startTime - last > 1000 || s.startTime - first > 5000) { run = 0; first = s.startTime; } run += s.value; last = s.startTime; cls = Math.max(cls, run); }
  const res = performance.getEntriesByType("resource"), nav = performance.getEntriesByType("navigation")[0];
  const bytes = [...res, ...(nav ? [nav] : [])].reduce((n, r) => n + (r.transferSize || 0), 0), nodes = document.getElementsByTagName("*").length;
  const rate = (v, ok, bad) => (v <= ok ? "good" : v <= bad ? "warn" : "bad"), sec = (v) => (v < 1000 ? `${Math.round(v)} ms` : `${(v / 1000).toFixed(1)} s`);
  const facts = [];
  if (nav) facts.push({ label: "Server answered", value: sec(nav.responseStart), level: rate(nav.responseStart, 800, 1800) });
  if (fcp) facts.push({ label: "First content", value: sec(fcp), level: rate(fcp, 1800, 3000) });
  if (big) facts.push({ label: "Largest content", value: sec(big), level: rate(big, 2500, 4000) });
  facts.push({ label: "Layout shift", value: cls.toFixed(2), level: rate(cls, 0.1, 0.25) });
  facts.push({ label: "Loaded", value: `${bytes >= 1e6 ? (bytes / 1e6).toFixed(1) + " MB" : Math.round(bytes / 1000) + " KB"}, ${res.length + 1} requests`, level: "info" });
  facts.push({ label: "Elements", value: nodes.toLocaleString("en"), level: rate(nodes, 1500, 3000) });
  return { facts, items };
})();
