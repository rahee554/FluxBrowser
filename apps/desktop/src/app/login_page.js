// Runs in an isolated world of its own ("flux-login"): the page can neither see nor call it, and it has no way to
// Rust. It only answers the one call that is waiting (OD-031, docs/PRIVACY.md).
((op, arg) => {
  const g = globalThis;
  const st = g.__fluxLogin || (g.__fluxLogin = install());
  return st[op](arg);

  function install() {
    let queue = [], waiting = null, field = null, shown = false, filled = [];
    const off = new AbortController();
    const NOTHING = { origin: location.origin, events: [] };

    const push = (e) => {
      queue.push(e);
      if (queue.length > 20) queue.shift();
      flush();
    };
    // Resolved in the same task as the event: a navigation that follows must not get there first.
    const flush = () => {
      if (!waiting || !queue.length) return;
      const [done, out] = [waiting, queue];
      waiting = null;
      queue = [];
      done({ origin: location.origin, events: out });
    };
    const on = (type, fn) => addEventListener(type, fn, { capture: true, passive: true, signal: off.signal });

    const visible = (el) => {
      if (!el.isConnected) return false;
      const r = el.getBoundingClientRect();
      return r.width > 1 && r.height > 1 && el.checkVisibility({ opacityProperty: true, visibilityProperty: true });
    };
    const auto = (el) => (el.getAttribute('autocomplete') || '').toLowerCase().split(/\s+/);
    const usable = (el) =>
      el instanceof HTMLInputElement && !el.disabled && !el.readOnly && !auto(el).includes('one-time-code') && visible(el);
    const textual = (el) => ['text', 'email', 'tel'].includes(el.type);

    // The inputs of the form of `el`, or of its document or shadow root, open shadow roots included.
    const inputs = (el) => {
      const out = [];
      const walk = (root) => {
        for (const n of root.querySelectorAll('*')) {
          if (n instanceof HTMLInputElement) out.push(n);
          if (n.shadowRoot) walk(n.shadowRoot);
        }
      };
      walk((el && el.form) || (el && el.getRootNode()) || document);
      return out;
    };

    const passwords = (all) => all.filter((i) => i.type === 'password' && usable(i));
    const nameOf = (list, before) => {
      const t = list.filter((i) => textual(i) && usable(i));
      const named = t.find((i) => auto(i).includes('username'));
      if (named) return named;
      const earlier = before ? t.filter((i) => before.compareDocumentPosition(i) & Node.DOCUMENT_POSITION_PRECEDING) : t;
      return earlier[earlier.length - 1];
    };
    // A field of a login that asks for the name first.
    const nameFirst = (el) =>
      textual(el) && (auto(el).includes('username') || /user|login|identifier/i.test(el.name + ' ' + el.id));

    // What `el` is, or null.
    const kindOf = (el) => {
      if (!usable(el)) return null;
      if (el.type === 'password') return 'pass';
      if (!textual(el)) return null;
      const all = inputs(el);
      const pw = passwords(all)[0];
      if (pw) return nameOf(all, pw) === el ? 'user' : null;
      return nameFirst(el) ? 'user' : null;
    };
    // The one password to fill or to remember: in a change form the new one.
    const newOf = (pws) => {
      const named = pws.find((i) => auto(i).includes('new-password') && i.value);
      if (named) return named;
      if (pws.length >= 3) return pws[1];
      if (pws.length === 2) return pws[1];
      return pws[0];
    };

    const focus = (el) => {
      const kind = kindOf(el);
      if (!kind) return;
      field = el;
      shown = true;
      const r = el.getBoundingClientRect();
      const v = visualViewport;
      const s = v ? v.scale : 1;
      const isNew = auto(el).includes('new-password');
      push({ t: 'focus', kind, new: isNew, x: (r.x - (v ? v.offsetLeft : 0)) * s, y: (r.y - (v ? v.offsetTop : 0)) * s, w: r.width * s, h: r.height * s });
    };

    const submitted = (el) => {
      const all = inputs(el);
      const pws = passwords(all).filter((i) => i.value);
      if (!pws.length) {
        const n = all.find((i) => usable(i) && nameFirst(i) && i.value);
        if (n && !passwords(all).length) push({ t: 'user', username: n.value });
        return;
      }
      const first = passwords(all)[0];
      const name = nameOf(all, first);
      push({ t: 'submit', username: name ? name.value : '', password: newOf(pws).value });
    };

    const target = (e) => e.composedPath()[0];
    // Choosing a name gives the keyboard back to the field: that is no reason to offer it again.
    on('focusin', (e) => e.isTrusted && !filled.includes(target(e)) && focus(target(e)));
    on('input', (e) => e.isTrusted && (filled = []));
    on('focusout', (e) => {
      if (e.isTrusted && shown && target(e) === field) {
        shown = false;
        push({ t: 'blur' });
      }
    });
    on('submit', (e) => {
      // A script can send a form too, but only the user can want a password saved.
      if (!e.isTrusted || !navigator.userActivation.isActive) return;
      const form = target(e);
      const some = form.querySelector('input');
      if (some) submitted(some);
    });
    on('keydown', (e) => {
      const el = target(e);
      if (e.isTrusted && e.key === 'Enter' && el instanceof HTMLInputElement) submitted(el);
    });
    on('click', (e) => {
      if (!e.isTrusted) return;
      const el = target(e);
      if (el instanceof HTMLInputElement && (el === field || filled.includes(el))) return focus(el); // closed by scrolling or filling
      const b = el instanceof Element && el.closest('button,input[type=submit],input[type=image],[role=button]');
      if (!b) return;
      const native = b.form && (b.type === 'submit' || b.type === 'image');
      // Logins that are sent by script often use a plain button.
      const sends = native || /log ?in|sign ?in|sign ?up|register|continue|next|submit/i.test(b.textContent || b.value || '');
      if (sends) submitted(b.form ? b.form.querySelector('input') || b : field && field.isConnected ? field : b);
    });
    const moved = () => {
      if (!shown) return;
      shown = false;
      push({ t: 'moved' });
    };
    on('scroll', moved);
    on('resize', moved);

    // A field that had the focus before this script was there.
    let active = document.activeElement;
    while (active && active.shadowRoot && active.shadowRoot.activeElement) active = active.shadowRoot.activeElement;
    if (active instanceof HTMLInputElement) focus(active);

    return {
      next: () => {
        if (waiting) waiting(NOTHING);
        return new Promise((done) => {
          waiting = done;
          flush();
        });
      },
      stop: () => {
        off.abort();
        if (waiting) waiting(NOTHING);
        waiting = null;
        delete g.__fluxLogin;
        return true;
      },
      // Only into the field that was last in focus, and only while the page is still the one the offer was made for.
      fill: ({ origin, username, password }) => {
        if (location.origin !== origin || !field || !usable(field)) return false;
        const set = (el, value) => {
          Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(el, value);
          el.dispatchEvent(new Event('input', { bubbles: true, composed: true }));
          el.dispatchEvent(new Event('change', { bubbles: true }));
        };
        const all = inputs(field);
        const pws = passwords(all);
        const pw = field.type === 'password' ? field : pws.find((i) => !auto(i).includes('new-password'));
        const name = field.type === 'password' ? nameOf(all, pws[0] || field) : field;
        if (name && username) set(name, username);
        if (pw) set(pw, password);
        filled = [name, pw, field];
        shown = false;
        push({ t: 'moved' }); // closes an offer that a focus just before this has opened
        return !!(pw || name);
      },
    };
  }
})
