// Runs an agent's script in the hidden helper (docs/decisions/OD-032). It has no way to call Flux: Flux calls __turn,
// takes the steps that are waiting, does them as ordinary agent commands and brings the answers with the next __turn.
(() => {
  const Script = (async () => {}).constructor;
  const waiting = new Map(), logs = [], steps = [];
  let queue = [], wake = null, last = 0, end = null, logged = 0;
  const show = (v) => {
    if (typeof v === "string") return v;
    if (v instanceof Error) return v.message;
    try { return JSON.stringify(v) ?? String(v); } catch { return String(v); }
  };
  const log = (...a) => {
    const t = a.map(show).join(" ").slice(0, 4000);
    if ((logged += t.length) < 40000) logs.push(t);
    else if (logs.at(-1) !== "…") logs.push("…");
  };
  const poke = () => { wake?.(); wake = null; };
  // A task of its own: every promise that can go on has gone on by then.
  const settle = () => new Promise((r) => { const c = new MessageChannel(); c.port1.onmessage = () => { c.port1.close(); r(); }; c.port2.postMessage(0); });
  /** Line of the script a stack goes through. The engine puts two lines before the text. */
  const line = (stack) => { const m = /script\.js:(\d+)/.exec(stack ?? ""); return m ? m[1] - 2 : undefined; };

  const op = (cmd, args = {}) => new Promise((ok, no) => {
    const id = ++last;
    waiting.set(id, { ok, no, cmd, tab: args.id, at: new Error().stack });
    queue.push({ id, cmd, args });
    poke();
  });

  const ms = (o) => (typeof o === "number" ? { timeout_ms: o } : { timeout_ms: o?.timeout_ms ?? o?.timeout });
  // args is only there when some were given.
  const source = (f, args) => (typeof f === "function" ? `(${f})(${args == null ? "" : "args"})` : String(f));
  const fail = (m) => { throw new Error(m); };
  const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);

  class Tab {
    constructor(id) { this.id = id; }
    async #go(cmd, args, o) {
      await op(cmd, { id: this.id, ...args });
      if (o?.wait !== false) await op("wait_load", { id: this.id, ...ms(o) });
      return this;
    }
    goto(url, o) { return this.#go("navigate", { url: String(url) }, o); }
    reload(o) { return this.#go("reload", {}, o); }
    back(o) { return this.#go("back", {}, o); }
    forward(o) { return this.#go("forward", {}, o); }
    click(ref, { timeout, ...o } = {}) { return op("click", { id: this.id, ref, options: { ...o, ...ms({ timeout, ...o }) } }); }
    type(ref, text, o = {}) { return op("type", { id: this.id, ref, text: String(text), slowly: !!o.slowly, submit: !!o.submit }); }
    fill(fields, o = {}) {
      const list = Array.isArray(fields) ? fields : Object.entries(fields).map(([ref, v]) => (typeof v === "boolean" ? { ref, checked: v } : { ref, text: String(v) }));
      return op("fill_form", { id: this.id, fields: list, submit: !!o.submit });
    }
    press(key, ref) { return op("press_key", { id: this.id, key, ref }); }
    hover(ref) { return op("hover", { id: this.id, ref }); }
    scroll(dy, dx = 0, ref) { return op("scroll", { id: this.id, dx, dy, ref }); }
    drag(from, to) { return op("drag", { id: this.id, from, to }); }
    select(ref, values) { return op("select_option", { id: this.id, ref, values: [values].flat().map(String) }); }
    mouse(action, x, y) { return op("mouse", { id: this.id, action, x, y }); }
    waitFor(what, o) { return op("wait_for", { id: this.id, ...(typeof what === "string" ? { text: what } : what), ...ms(o ?? what) }); }
    waitLoad(o) { return op("wait_load", { id: this.id, ...ms(o) }); }
    waitRequest(url_pattern, o) { return op("net_wait_for", { id: this.id, url_pattern, ...ms(o) }); }
    expect(ref, state, value, o) { return op("expect", { id: this.id, ref: ref ?? undefined, state, value: value == null ? undefined : String(value), ...ms(o) }); }
    eval(f, args, o) { return op("eval", { id: this.id, script: source(f, args), args, ...ms(o) }); }
    evalOn(ref, f, args, o) { return op("eval_on", { id: this.id, ref, script: String(f), args, ...ms(o) }); }
    text(ref) { return ref ? this.evalOn(ref, "(el) => el.innerText ?? el.textContent") : this.eval("document.body?.innerText ?? ''"); }
    value(ref) { return this.evalOn(ref, "(el) => el.value"); }
    url() { return this.eval("location.href"); }
    title() { return this.eval("document.title"); }
    snapshot(o = {}) { return op("snapshot", { id: this.id, ref: o.ref, interactive: !!o.interactive, find: o.find }); }
    screenshot(o = {}) { return op("capture", { id: this.id, ref: o.ref, full_page: !!o.full_page, jpeg: o.quality ?? 70 }); }
    console(o = {}) { return op("console_logs", { id: this.id, ...o }); }
    capture(on = true) { return op("net_capture", { id: this.id, on }); }
    requests(o = {}) { return op("net_list", { id: this.id, ...o }); }
    request(req_id, o = {}) { return op("net_get", { id: this.id, req_id, body: !!o.body }); }
    dialog(action = "accept", text) { return op("handle_dialog", { id: this.id, action, text }); }
    emulate(options) { return op("emulate", { id: this.id, options }); }
    close() { return op("close_tabs", { ids: [this.id] }); }
  }

  const flux = {
    async open(url = "about:blank", o = {}) {
      const session = o.session ?? "isolated";
      const mode = ["isolated", "shared", "temporary"].includes(session) ? { mode: session } : { mode: "existing", session_id: session };
      const tab = new Tab((await op("new_tab", { url: String(url), ...mode, background: !!o.background })).tab_id);
      if (o.wait !== false) await op("wait_load", { id: tab.id, ...ms(o) });
      return tab;
    },
    tab: (id) => new Tab(id),
    tabs: () => op("get_state"),
    // Not setTimeout: the timers of a page nobody sees run once a second.
    sleep: (ms) => op("sleep", { ms: Math.max(0, +ms || 0) }),
    log,
    /** Try until it neither throws nor gives something falsy. */
    async retry(f, o = {}) {
      const until = performance.now() + (o.timeout_ms ?? 5000);
      for (;;) {
        let why;
        try { const v = await f(); if (v) return v; why = new Error("still " + show(v)); } catch (e) { why = e; }
        if (performance.now() > until) throw why;
        await flux.sleep(o.every_ms ?? 50);
      }
    },
    assert: (v, m) => v || fail(m ?? "assert failed: " + show(v)),
    equal: (a, b, m) => same(a, b) || fail(`${m ? m + ": " : ""}got ${show(a)}, expected ${show(b)}`),
    /** A named part of the test; its time and outcome are in the answer. */
    async step(name, f) {
      const s = { name: String(name), ok: false, ms: 0 }, from = performance.now();
      if (steps.length < 200) steps.push(s);
      try { const v = await f(); s.ok = true; return v; } finally { s.ms = Math.round(performance.now() - from); }
    },
  };

  globalThis.__start = (text, args, tab) => {
    let f;
    try { f = new Script("flux", "args", "tab", text + "\n//# sourceURL=script.js"); } catch (e) { end = { ok: false, error: "the script cannot be read: " + e }; return; }
    f(flux, args, tab ? new Tab(tab) : null).then(
      (v) => { let t; try { t = JSON.stringify(v); } catch (e) { end = { ok: false, error: "the result is not JSON: " + e }; return; } end = { ok: true, result: t === undefined ? null : v }; },
      (e) => { end = { ok: false, error: show(e), op: e?.op, tab_id: e?.tab, line: line(e?.at ?? e?.stack) }; },
    ).finally(poke);
  };

  /** Answers in, waiting steps out. `busy`: steps are still under way, so do not wait for new ones. */
  globalThis.__turn = async (answers, busy) => {
    for (const a of answers) {
      const w = waiting.get(a.id);
      waiting.delete(a.id);
      if (!w) continue;
      if (a.error === undefined) w.ok(a.value);
      else w.no(Object.assign(new Error(a.error), { op: w.cmd, tab: w.tab, at: w.at }));
    }
    await settle();
    if (!queue.length && !end && !busy) {
      await Promise.race([new Promise((r) => { wake = r; }), new Promise((r) => setTimeout(r, 1000))]);
      await settle();
    }
    const ops = queue;
    queue = [];
    if (end && ops.length) logs.push(`not done, because nothing waited for them: ${ops.map((o) => o.cmd).join(", ").slice(0, 200)} (is an await missing?)`);
    return JSON.stringify({ ops, end, ...(end ? { logs, steps } : {}) });
  };
})();
