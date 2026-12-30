// Point and ask (askcmd.rs): runs in a world of its own and answers one call: the element the user clicks, or null.
// A sheet over the page takes the pointer, so the page itself gets no click.
(() => {
  const g = globalThis;
  g.__fluxPick?.(null);
  return new Promise((done) => {
    const host = document.createElement('div');
    host.style.cssText = 'all:initial;position:fixed;inset:0;width:100vw;height:100vh;margin:0;padding:0;border:0;background:transparent;z-index:2147483647;cursor:crosshair';
    const root = host.attachShadow({ mode: 'closed' });
    root.innerHTML = `<style>
      i{position:fixed;border:2px solid #f26b21;background:#f26b2122;border-radius:3px;pointer-events:none;display:none;box-sizing:border-box}
      b{position:fixed;font:500 12px/1 "Segoe UI",sans-serif;color:#fff;background:#1c1917;padding:5px 7px;border-radius:5px;pointer-events:none;display:none;white-space:nowrap;max-width:60vw;overflow:hidden;text-overflow:ellipsis}
    </style><i></i><b></b>`;
    const box = root.querySelector('i'), tag = root.querySelector('b');
    const off = new AbortController(), at = { capture: true, signal: off.signal };
    let el = null, inner = [];

    const cls = (e) => (typeof e.className === 'string' ? e.className.trim().split(/\s+/).filter(Boolean).slice(0, 3).map((c) => '.' + c).join('') : '');
    const text = (e, n) => (e.getAttribute('aria-label') || e.getAttribute('alt') || e.innerText || '').trim().replace(/\s+/g, ' ').slice(0, n);
    const what = (e) => { const t = text(e, 40); return e.tagName.toLowerCase() + (e.id ? '#' + e.id : '') + cls(e) + (t ? ` "${t}"` : ''); };
    const under = (x, y) => {
      host.style.pointerEvents = 'none';
      let e = document.elementFromPoint(x, y);
      while (e?.shadowRoot?.elementFromPoint(x, y) && e.shadowRoot.elementFromPoint(x, y) !== e) e = e.shadowRoot.elementFromPoint(x, y);
      host.style.pointerEvents = 'auto';
      return e === host ? null : e;
    };
    const show = (e) => {
      if (!e) return;
      el = e;
      const r = e.getBoundingClientRect();
      Object.assign(box.style, { display: 'block', left: r.x + 'px', top: r.y + 'px', width: r.width + 'px', height: r.height + 'px' });
      tag.textContent = `${what(e)}  ${Math.round(r.width)} × ${Math.round(r.height)}`;
      Object.assign(tag.style, { display: 'block', left: Math.max(4, Math.min(r.x, innerWidth - 200)) + 'px', top: (r.y > 28 ? r.y - 26 : Math.min(r.bottom + 4, innerHeight - 26)) + 'px' });
    };
    // A selector that finds this element and no other, as short as it gets.
    const selector = (e) => {
      const scope = e.getRootNode(), only = (s) => { try { return scope.querySelectorAll(s).length === 1; } catch { return false; } };
      const parts = [];
      for (let n = e; n instanceof Element; n = n.parentElement) {
        const id = n.id && !/\d{4,}|:/.test(n.id) && '#' + CSS.escape(n.id);
        const test = ['data-testid', 'data-test', 'name'].map((a) => n.getAttribute(a) && `[${a}="${CSS.escape(n.getAttribute(a))}"]`).find(Boolean);
        let s = id || (test && n.tagName.toLowerCase() + test);
        if (!s) {
          s = n.tagName.toLowerCase();
          const same = n.parentElement ? [...n.parentElement.children].filter((c) => c.tagName === n.tagName) : [];
          if (same.length > 1) s += `:nth-of-type(${same.indexOf(n) + 1})`;
        }
        parts.unshift(s);
        if (only(parts.join(' > '))) break;
      }
      return parts.join(' > ');
    };
    const shell = (e) => { const c = e.cloneNode(false); c.removeAttribute?.('value'); return (c.outerHTML ?? '').slice(0, 600); };
    const styles = (e) => {
      const s = getComputedStyle(e), out = {};
      for (const k of ['display', 'position', 'width', 'height', 'margin', 'padding', 'gap', 'color', 'background-color', 'background-image', 'font-family', 'font-size', 'font-weight', 'line-height', 'text-align', 'border', 'border-radius', 'box-shadow', 'opacity', 'overflow', 'z-index', 'justify-content', 'align-items', 'flex-direction', 'grid-template-columns'])
        { const v = s.getPropertyValue(k); if (v && !['none', 'normal', 'auto', '0px', 'static', 'visible', 'rgba(0, 0, 0, 0)', '1', 'start', 'row'].includes(v) && !/^0px none/.test(v)) out[k] = v.slice(0, 160); }
      return out;
    };
    const end = (e) => {
      off.abort();
      host.remove();
      delete g.__fluxPick;
      g.__fluxPicked = e;
      if (!e) return done(null);
      const r = e.getBoundingClientRect();
      // One frame later, so that the sheet is gone from the picture.
      const say = () => done({
        what: what(e), selector: selector(e), html: shell(e), text: text(e, 300), styles: styles(e), url: location.href, title: document.title,
        rect: { x: r.x + scrollX, y: r.y + scrollY, w: r.width, h: r.height }, view: { w: innerWidth, h: innerHeight, scale: devicePixelRatio },
      });
      requestAnimationFrame(() => requestAnimationFrame(say));
    };
    g.__fluxPick = end;
    const stop = (e) => { e.preventDefault(); e.stopImmediatePropagation(); };
    addEventListener('pointermove', (e) => { if (e.isTrusted) { inner = []; show(under(e.clientX, e.clientY)); } }, at);
    for (const t of ['pointerdown', 'pointerup', 'mousedown', 'mouseup', 'contextmenu', 'dblclick', 'auxclick']) addEventListener(t, (e) => e.isTrusted && stop(e), at);
    addEventListener('click', (e) => { if (!e.isTrusted) return; stop(e); const t = el?.isConnected ? el : under(e.clientX, e.clientY); if (t) end(t); }, at);
    addEventListener('scroll', () => el?.isConnected && show(el), { ...at, passive: true });
    // Up and down choose what is around the element, and back.
    addEventListener('keydown', (e) => {
      if (!e.isTrusted) return;
      if (e.key === 'Escape') { stop(e); end(null); }
      else if (e.key === 'ArrowUp' && el?.parentElement) { stop(e); inner.push(el); show(el.parentElement); }
      else if (e.key === 'ArrowDown' && inner.length) { stop(e); show(inner.pop()); }
      else if (e.key === 'Enter' && el?.isConnected) { stop(e); end(el); }
    }, at);
    document.documentElement.append(host);
    // Above dialogs too.
    try { host.popover = 'manual'; host.showPopover(); } catch {}
  });
})()
