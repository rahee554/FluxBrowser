// What just happened (momentcmd.rs): runs in a world of its own and answers one waiting call with what the user or an
// agent did in the page. Never what was typed, only where.
((op) => {
  const g = globalThis;
  const st = g.__fluxMoment || (g.__fluxMoment = install());
  return st[op]();

  function install() {
    let queue = [], waiting = null, typed = null;
    const off = new AbortController();
    const flush = () => {
      if (!waiting || !queue.length) return;
      const [done, out] = [waiting, queue];
      waiting = null;
      queue = [];
      done(out);
    };
    // In the same task: a click that leaves the page must be told before the page is gone.
    const push = (kind, text) => {
      queue.push({ kind, text, at: Date.now() });
      if (queue.length > 50) queue.shift();
      flush();
    };
    const on = (type, fn) => addEventListener(type, (e) => e.isTrusted && fn(e.composedPath()[0], e), { capture: true, passive: true, signal: off.signal });
    const clean = (t) => (t || '').trim().replace(/\s+/g, ' ').slice(0, 60);
    const field = (e) => e instanceof HTMLInputElement || e instanceof HTMLTextAreaElement || e instanceof HTMLSelectElement || e?.isContentEditable;
    const what = (e) => {
      if (!(e instanceof Element)) return 'the page';
      const b = (!field(e) && e.closest('button,a,[role=button],[role=link],[role=tab],[role=menuitem],label,summary')) || e;
      // The label of a field, never its value.
      const t = field(b) ? b.getAttribute('aria-label') || b.labels?.[0]?.innerText || b.placeholder || b.name : b.getAttribute('aria-label') || b.getAttribute('alt') || b.innerText;
      const type = b instanceof HTMLInputElement ? `[${b.type}]` : '';
      return b.tagName.toLowerCase() + type + (b.id ? '#' + b.id : '') + (clean(t) ? ` "${clean(t)}"` : '');
    };
    on('click', (e) => { typed = null; push('click', what(e)); });
    on('input', (e) => { if (e !== typed && field(e)) { typed = e; push('typed', what(e)); } });
    on('submit', (e) => { typed = null; push('sent', what(e)); });
    on('keydown', (e, k) => { if (['Enter', 'Escape'].includes(k.key)) push('key', `${k.key} in ${what(e)}`); });
    return {
      next: () => { waiting?.([]); return new Promise((done) => { waiting = done; flush(); }); },
      stop: () => { off.abort(); waiting?.([]); waiting = null; delete g.__fluxMoment; return true; },
    };
  }
})
