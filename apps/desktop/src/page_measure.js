// Runs in a world of its own in the page (compare.rs). Reads what the engine measured and changes nothing.
(async () => {
  const entries = (type) => new Promise((ok) => {
    try { const o = new PerformanceObserver((l) => { o.disconnect(); ok(l.getEntries()); }); o.observe({ type, buffered: true, durationThreshold: 16 }); setTimeout(() => { o.disconnect(); ok([]); }, 80); } catch { ok([]); }
  });
  const label = (e) => {
    if (!(e instanceof Element)) return "";
    const id = e.id ? `#${e.id}` : "", cls = typeof e.className === "string" ? e.className.trim().split(/\s+/).filter(Boolean).slice(0, 2).map((c) => `.${c}`).join("") : "";
    const text = (e.getAttribute("aria-label") || e.getAttribute("alt") || e.innerText || "").trim().replace(/\s+/g, " ").slice(0, 40);
    return `${e.tagName.toLowerCase()}${id}${cls}${text ? ` "${text}"` : ""}`;
  };
  // Addresses without what follows "?": it can hold a token.
  const bare = (u) => { try { const x = new URL(u, location.href); return x.protocol === "data:" ? "data:…" : x.origin + x.pathname; } catch { return String(u).split(/[?#]/)[0].slice(0, 200); } };
  const [paint, shift, tasks, frames] = await Promise.all([entries("largest-contentful-paint"), entries("layout-shift"), entries("longtask"), entries("long-animation-frame")]);
  const nav = performance.getEntriesByType("navigation")[0], res = performance.getEntriesByType("resource");
  let cls = 0, run = 0, first = 0, last = -1e9; const moved = new Map();
  for (const s of shift) {
    if (s.hadRecentInput) continue;
    if (s.startTime - last > 1000 || s.startTime - first > 5000) { run = 0; first = s.startTime; }
    run += s.value; last = s.startTime; cls = Math.max(cls, run);
    for (const n of s.sources ?? []) { const l = label(n.node); if (l) moved.set(l, (moved.get(l) ?? 0) + s.value); }
  }
  const scripts = new Map();
  for (const f of frames) for (const s of f.scripts ?? []) {
    const k = `${bare(s.sourceURL || location.href)}|${s.sourceFunctionName || s.invoker || ""}`, o = scripts.get(k) ?? { url: bare(s.sourceURL || location.href), fn: s.sourceFunctionName || s.invoker || "", ms: 0, layout: 0 };
    o.ms += s.duration; o.layout += s.forcedStyleAndLayoutDuration || 0; scripts.set(k, o);
  }
  const big = paint.at(-1), el = big?.element;
  const all = [...(nav ? [nav] : []), ...res].map((r) => ({
    url: bare(r.name), type: r.entryType === "navigation" ? "document" : r.initiatorType, start: Math.round(r.startTime), ms: Math.round(r.duration), wait: Math.round(Math.max(0, r.responseStart - r.requestStart)),
    sent: r.transferSize || 0, packed: r.encodedBodySize || 0, size: r.decodedBodySize || 0, status: r.responseStatus || 0, blocking: r.renderBlockingStatus === "blocking", http: r.nextHopProtocol || "",
  }));
  return {
    url: bare(location.href), host: location.host, local: /^(localhost|127\.|\[::1\])/.test(location.hostname),
    n: {
      ttfb: nav ? Math.round(nav.responseStart) : null, fcp: Math.round(performance.getEntriesByName("first-contentful-paint")[0]?.startTime ?? 0) || null, lcp: big ? Math.round(big.startTime) : null,
      cls: Math.round(cls * 1000) / 1000, blocked: Math.round(tasks.reduce((n, t) => n + Math.max(0, t.duration - 50), 0)), bytes: all.reduce((n, r) => n + r.sent, 0), requests: all.length,
      nodes: document.getElementsByTagName("*").length, load: nav ? Math.round(nav.loadEventEnd) || null : null,
    },
    lcp: big ? { what: label(el), url: big.url ? bare(big.url) : "", lazy: el?.loading === "lazy", priority: el?.fetchPriority || "" } : null,
    scripts: [...scripts.values()].sort((a, b) => b.ms - a.ms).slice(0, 8).map((s) => ({ ...s, ms: Math.round(s.ms), layout: Math.round(s.layout) })),
    moved: [...moved].sort((a, b) => b[1] - a[1]).slice(0, 5).map((m) => m[0]),
    requests: all.slice(0, 400),
    scale: 1 / (devicePixelRatio || 1), width: document.documentElement.scrollWidth, height: Math.max(document.documentElement.scrollHeight, document.body?.scrollHeight ?? 0),
  };
})();
