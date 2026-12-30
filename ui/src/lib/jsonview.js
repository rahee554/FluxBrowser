// A JSON text as a tree to read (fold, search, copy) and, beside it, its lists as a table to copy from and edit. The API panel imports it, and `json_page` (app/toolcmd.rs) puts
// the same file into a page that is nothing but JSON. It is plain JavaScript without imports for that reason, draws
// text only (never HTML), and knows no way to call Flux.

const PART = 200; // rows of one list drawn at a time
const CSS_TEXT = `
:host { display: block; color-scheme: var(--jv-scheme, light dark); color: var(--jv-text, light-dark(#1f2328, #e6e8ec)); background: var(--jv-bg, light-dark(#fff, #101114)); font: 12.5px/1.6 var(--jv-mono, ui-monospace, "Cascadia Mono", Consolas, monospace); }
.bar { position: sticky; top: 0; z-index: 1; display: flex; align-items: center; flex-wrap: wrap; gap: 6px; padding: 6px 10px; background: inherit; border-bottom: 1px solid var(--jv-line, light-dark(#e3e5e8, #2c3036)); font-family: var(--jv-font, "Segoe UI Variable Text", "Segoe UI", system-ui, sans-serif); font-size: 12px; }
button { font: inherit; color: inherit; background: none; border: 0; border-radius: 6px; padding: 3px 9px; cursor: pointer; }
button:hover { background: var(--jv-hover, light-dark(#eef0f3, #262a30)); }
button[aria-pressed="true"] { background: var(--jv-hover, light-dark(#e6e9ee, #2c3138)); font-weight: 600; }
button:focus-visible, input:focus-visible { outline: 2px solid var(--jv-accent, light-dark(#2f62cc, #86a9ff)); outline-offset: -1px; }
input { font: inherit; color: inherit; width: 170px; min-width: 80px; flex: 0 1 170px; background: var(--jv-hover, light-dark(#f2f4f6, #22262b)); border: 0; border-radius: 6px; padding: 4px 9px; }
.dim { color: var(--jv-dim, light-dark(#656d76, #9aa3ae)); }
.push { margin-left: auto; }
.tree { padding: 8px 12px 24px; overflow-wrap: anywhere; }
.row { position: relative; padding-left: 18px; border-radius: 4px; }
.row:hover { background: var(--jv-hover, light-dark(#f4f6f8, #1f2328)); }
.kids { margin-left: 7px; padding-left: 11px; border-left: 1px solid var(--jv-line, light-dark(#e3e5e8, #2c3036)); }
.fold { position: absolute; left: 0; top: 2px; width: 16px; height: 16px; padding: 0; display: grid; place-items: center; }
.fold::before { content: ""; width: 5px; height: 5px; border: solid currentColor; border-width: 0 1.5px 1.5px 0; transform: rotate(-45deg); opacity: .7; transition: transform .12s ease-out; }
.fold[aria-expanded="true"]::before { transform: translateY(-1px) rotate(45deg); }
.k { color: var(--jv-key, light-dark(#0550ae, #8ab4ff)); }
.s { color: var(--jv-str, light-dark(#116329, #8fd19e)); white-space: pre-wrap; }
.d { color: var(--jv-num, light-dark(#953800, #f0b37e)); }
.b { color: var(--jv-bool, light-dark(#8250df, #c9a6ff)); }
a { color: inherit; }
.hit { background: var(--jv-hit, light-dark(#fff1b8, #4a3f12)); }
.more { margin-left: 18px; color: var(--jv-accent, light-dark(#2f62cc, #86a9ff)); }
.acts { display: inline-flex; margin-left: 8px; vertical-align: top; font-family: var(--jv-font, system-ui, sans-serif); font-size: 11px; }
.acts button { padding: 0 6px; }
[hidden] { display: none !important; }
.main { display: flex; align-items: flex-start; container-type: inline-size; }
.tree { flex: 1 1 50%; min-width: 0; }
.side { flex: 1 1 50%; min-width: 0; position: sticky; top: var(--jv-top, 41px); max-height: calc(100vh - var(--jv-top, 41px)); overflow: auto; border-left: 1px solid var(--jv-line, light-dark(#e3e5e8, #2c3036)); }
@container (max-width: 859px) { .both > .tree { display: none; } .side { flex-basis: 100%; border: 0; } }
.tools { position: sticky; top: 0; left: 0; z-index: 2; display: flex; flex-wrap: wrap; align-items: center; gap: 6px; padding: 6px 10px; background: var(--jv-bg, light-dark(#fff, #101114)); font-family: var(--jv-font, "Segoe UI Variable Text", "Segoe UI", system-ui, sans-serif); font-size: 12px; }
select { font: inherit; color: inherit; max-width: 220px; background: var(--jv-hover, light-dark(#f2f4f6, #22262b)); border: 0; border-radius: 6px; padding: 4px 6px; }
select option { background: var(--jv-bg, light-dark(#fff, #101114)); }
table { border-collapse: collapse; font-weight: 400; font-size: 12px; line-height: 1.4; }
th, td { max-width: 340px; padding: 4px 10px; text-align: left; vertical-align: top; border: 1px solid var(--jv-line, light-dark(#e3e5e8, #2c3036)); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
th { position: sticky; top: 36px; z-index: 1; font-weight: 600; background: var(--jv-hover, light-dark(#f2f4f6, #22262b)); cursor: copy; }
td { cursor: copy; } td.n { color: var(--jv-dim, light-dark(#656d76, #9aa3ae)); cursor: default; user-select: none; }
td:not(.n):hover { background: var(--jv-hover, light-dark(#f4f6f8, #1f2328)); }
td:focus-visible, th:focus-visible { outline: 2px solid var(--jv-accent, light-dark(#2f62cc, #86a9ff)); outline-offset: -2px; }
td.none { color: var(--jv-dim, light-dark(#656d76, #9aa3ae)); }
td.new { box-shadow: inset 3px 0 0 var(--jv-num, light-dark(#953800, #f0b37e)); }
td.ok, th.ok { background: var(--jv-ok, light-dark(#d9f2de, #1f3d28)) !important; }
td[contenteditable] { cursor: text; white-space: pre-wrap; text-overflow: clip; outline: 2px solid var(--jv-accent, light-dark(#2f62cc, #86a9ff)); outline-offset: -2px; user-select: text; }
.raw { padding: 8px 12px; }
.raw pre { margin: 0; white-space: pre-wrap; overflow-wrap: anywhere; font: inherit; }
@media (prefers-reduced-motion: reduce) { .fold::before { transition: none; } }`;

/** Draws `text` into `host` (its own shadow root). Returns an error in words when it is not JSON. */
export function jsonView(host, text, { slot = false } = {}) {
  const make = (tag, cls, txt) => { const e = document.createElement(tag); if (cls) e.className = cls; if (txt !== undefined) e.textContent = txt; return e; };
  const button = (label, run, cls) => { const b = make("button", cls, label); b.type = "button"; b.onclick = run; return b; };

  // A number JavaScript cannot hold (long ids) or writes in another way is shown as it was sent.
  class Num { constructor(s) { this.s = s; } toJSON() { return JSON.rawJSON?.(this.s) ?? Number(this.s); } }
  const keep = (_, v, c) => (typeof v === "number" && c?.source !== undefined && String(v) !== c.source ? new Num(c.source) : v);
  let data;
  try { data = JSON.parse(text, text.length < 2e6 || /\d{16}/.test(text) ? keep : undefined); } catch (e) { return String(e.message ?? e); }

  const isBox = (v) => v !== null && typeof v === "object" && !(v instanceof Num);
  const keys = (v) => (Array.isArray(v) ? v.length : Object.keys(v).length);
  const pretty = (v) => JSON.stringify(v, null, 2);
  const pathOf = (p) => p.reduce((s, k) => s + (typeof k === "number" ? `[${k}]` : /^[A-Za-z_$][\w$]*$/.test(k) ? (s ? "." : "") + k : `[${JSON.stringify(k)}]`), "") || "$";
  const put = async (s) => {
    try { await navigator.clipboard.writeText(s); } catch {
      const t = make("textarea"); t.value = s; t.style.cssText = "position:fixed;opacity:0"; root.append(t); t.select(); document.execCommand("copy"); t.remove();
    }
  };
  const copy = async (s, b) => {
    await put(s);
    const was = b.textContent; b.textContent = "Copied"; setTimeout(() => (b.textContent = was), 1200);
  };

  const value = (v) => {
    if (v instanceof Num) return make("span", "d", v.s);
    if (typeof v === "string") {
      const s = make("span", "s");
      if (/^https?:\/\/[^\s"]+$/.test(v)) { const a = make("a", "", v); a.href = v; a.target = "_blank"; a.rel = "noreferrer noopener"; s.append('"', a, '"'); } else s.textContent = JSON.stringify(v);
      return s;
    }
    return make("span", typeof v === "number" ? "d" : "b", String(v));
  };

  // One line, and the lines inside it once it is opened.
  const node = (key, v, path) => {
    const el = make("div"), row = make("div", "row");
    const n = { el, row, v, path, kids: new Map(), open: false, set: () => {}, reach: () => {} };
    row.node = n;
    if (key !== undefined) row.append(typeof key === "number" ? make("span", "dim", String(key)) : make("span", "k", JSON.stringify(key)), make("span", "dim", ": "));
    el.append(row);
    if (!isBox(v)) { row.append(value(v)); return n; }
    const list = Array.isArray(v), all = list ? null : Object.keys(v), size = keys(v);
    const [a, z] = list ? "[]" : "{}";
    const note = make("span", "dim", size ? `${a} ${size.toLocaleString()} ${list ? (size === 1 ? "item" : "items") : size === 1 ? "key" : "keys"} ${z}` : a + z);
    row.append(note);
    if (!size) return n;
    const box = make("div", "kids"); box.hidden = true; el.append(box);
    let drawn = 0;
    const more = button("", () => grow(drawn + PART), "more");
    const grow = (to) => {
      const part = document.createDocumentFragment();
      for (; drawn < Math.min(to, size); drawn++) { const k = list ? drawn : all[drawn]; const c = node(k, v[k], [...path, k]); n.kids.set(k, c); part.append(c.el); }
      box.append(part);
      if (drawn < size) { more.textContent = `Show ${Math.min(PART, size - drawn)} more of ${(size - drawn).toLocaleString()}`; box.append(more); } else more.remove();
    };
    const fold = button("", () => n.set(!n.open), "fold");
    fold.setAttribute("aria-label", key === undefined ? "Fold" : `Fold ${key}`); fold.setAttribute("aria-expanded", "false");
    row.prepend(fold);
    row.ondblclick = (e) => { if (e.target.tagName !== "BUTTON") n.set(!n.open); };
    n.set = (on) => { if (on && !drawn) grow(PART); n.open = on; box.hidden = !on; fold.setAttribute("aria-expanded", String(on)); };
    n.reach = (k) => { n.set(true); const at = list ? k : all.indexOf(k); if (at >= drawn) grow(at + 1); return n.kids.get(k); };
    return n;
  };

  // Everything at once only while it is not much: a page of a million lines would stand still.
  let left;
  /** Not deeper than the engine can draw, nor than this function can call itself. */
  const openAll = (n, deep = 0) => { if (!isBox(n.v) || left <= 0 || deep > 100) return; left -= Math.min(keys(n.v), PART); n.set(true); for (const c of n.kids.values()) openAll(c, deep + 1); };
  const closeAll = (n) => { for (const c of n.kids.values()) closeAll(c); if (n !== top) n.set(false); };

  // ---- the table ----
  const rowsOf = (v) => (Array.isArray(v) ? v.map((_, i) => i) : Object.keys(v));
  /** The lists in the data worth a table, the longest first. */
  const lists = [];
  { const stack = [[data, [], 0]]; let seen = 0;
    while (stack.length && seen++ < 20000) {
      const [v, p, d] = stack.shift();
      if (!isBox(v)) continue;
      if (Array.isArray(v) && v.length && v.slice(0, 20).every((x) => isBox(x) && !Array.isArray(x))) lists.push(p);
      if (d < 6) for (const k of rowsOf(v).slice(0, 50)) if (isBox(v[k])) stack.push([v[k], [...p, k], d + 1]);
    }
    lists.sort((a, b) => keys(get(b)) - keys(get(a))); lists.splice(30); }
  function get(p) { return p.reduce((v, k) => v?.[k], data); }
  const plain = (v) => (v === undefined || v === null ? "" : v instanceof Num ? v.s : typeof v === "object" ? JSON.stringify(v) : String(v));
  let tp = lists[0] ?? [], cols = [], edits = 0;
  const side = make("div", "side"), pickList = make("select"), note = make("span", "dim"), grid = make("table");
  pickList.setAttribute("aria-label", "List shown as a table"); note.setAttribute("role", "status");
  const said = () => { note.textContent = edits ? `${edits} ${edits === 1 ? "change" : "changes"}` : "Click a cell to copy it, double-click to change it"; undo.hidden = !edits; };
  const flash = (el, s) => { put(s); el.classList.add("ok"); setTimeout(() => el.classList.remove("ok"), 500); };

  /** The rows as they are now, for a spreadsheet: tabs between cells, nothing that would run as a formula. */
  const sheetText = (sep) => {
    const v = get(tp), cell = (x) => { let s = plain(x); if (typeof x === "string" && /^\s*[=+\-@]/.test(s) && Number.isNaN(Number(s))) s = "'" + s; if (sep === "\t") return s.replace(/[\t\r\n]+/g, " "); return /[",\r\n]/.test(s) ? `"${s.replaceAll('"', '""')}"` : s; };
    const head = cols.map(cell).join(sep), of = (r) => cols.map((c) => cell(cellAt(v, r, c))).join(sep);
    return [head, ...rowsOf(v).map(of)].join("\r\n");
  };
  // A list of objects has a column for each key; anything else has names and values.
  const flat = () => { const v = get(tp); return !(Array.isArray(v) && v.length && v.some((x) => isBox(x) && !Array.isArray(x))); };
  const cellAt = (v, r, c) => (cols.pairs ? (c === "key" ? r : v[r]) : isBox(v[r]) ? (Object.hasOwn(v[r], c) ? v[r][c] : undefined) : c === cols[0] ? v[r] : undefined);

  function change(td, r, c) {
    const v = get(tp), old = cellAt(v, r, c), was = plain(old);
    td.contentEditable = "plaintext-only"; td.textContent = was; td.focus();
    const sel = getSelection(); sel.selectAllChildren(td);
    const done = (save) => {
      td.onblur = null; td.removeAttribute("contenteditable");
      const s = td.textContent;
      if (save && s !== was) {
        // Text stays text; a number, a list or a word like true may become another value of that kind.
        let x = s;
        if (typeof old !== "string") { try { x = JSON.parse(s, keep); } catch { /* it is text now */ } }
        if (cols.pairs) v[r] = x; else if (isBox(v[r])) v[r][c] = x; else v[r] = x;
        edits++; td.classList.add("new"); said();
        redraw(cols.pairs || !isBox(v[r]) ? [...tp, r] : [...tp, r, c]);
      }
      show1(td, cellAt(v, r, c));
    };
    td.onblur = () => done(true);
    td.onkeydown = (e) => { e.stopPropagation(); if (e.key === "Enter" && !e.shiftKey) { e.preventDefault(); done(true); td.focus(); } else if (e.key === "Escape") { e.preventDefault(); done(false); td.focus(); } if (!td.isContentEditable) td.onkeydown = null; };
  }
  const show1 = (td, x) => { td.textContent = x === undefined ? "" : x === null ? "null" : plain(x).slice(0, 400); td.classList.toggle("none", x === null || x === undefined); td.title = plain(x).slice(0, 2000); };
  function table() {
    const v = get(tp); cols = [];
    if (flat()) cols = Object.assign(["key", "value"], { pairs: true });
    else { const s = new Set(); for (const x of v.slice(0, 1000)) if (isBox(x)) for (const k of Object.keys(x)) if (s.size < 80) s.add(k); cols = [...s]; }
    grid.textContent = "";
    const head = make("thead"), tr = make("tr"), body = make("tbody"), rows = rowsOf(v);
    if (!cols.pairs) tr.append(make("th", "", "#"));
    for (const c of cols) { const h = make("th", "", c); h.title = "Copy this column"; h.tabIndex = 0; h.onclick = () => flash(h, rowsOf(get(tp)).map((r) => plain(cellAt(get(tp), r, c))).join("\n")); h.onkeydown = (e) => { if (e.key === "Enter") h.click(); }; tr.append(h); }
    head.append(tr); grid.append(head, body);
    let n = 0;
    const more = button("", () => draw(), "more");
    const draw = () => {
      for (const end = Math.min(rows.length, n + PART); n < end; n++) {
        const r = rows[n], line = make("tr");
        if (!cols.pairs) line.append(make("td", "n", String(r)));
        for (const c of cols) {
          const td = make("td"); td.tabIndex = -1; show1(td, cellAt(v, r, c));
          td.r = r; td.c = c; line.append(td);
        }
        body.append(line);
      }
      more.remove();
      if (n < rows.length) { more.textContent = `Show ${Math.min(PART, rows.length - n)} more of ${(rows.length - n).toLocaleString()}`; grid.after(more); }
    };
    side.querySelector(".more")?.remove(); draw();
    const first = body.querySelector("td:not(.n)"); if (first) first.tabIndex = 0;
  }
  const cellOf = (e) => { const td = e.target.closest?.("td"); return td && td.c !== undefined && !td.isContentEditable ? td : null; };
  const fixed = (td) => cols.pairs && td.c === "key";
  grid.onclick = (e) => { const td = cellOf(e); if (td && e.detail < 2) flash(td, plain(cellAt(get(tp), td.r, td.c))); };
  grid.ondblclick = (e) => { const td = cellOf(e); if (td && !fixed(td)) change(td, td.r, td.c); };
  grid.onkeydown = (e) => {
    const td = cellOf(e); if (!td) return;
    const row = td.parentElement, i = [...row.children].indexOf(td);
    const to = { ArrowRight: td.nextElementSibling, ArrowLeft: td.previousElementSibling, ArrowDown: row.nextElementSibling?.children[i], ArrowUp: row.previousElementSibling?.children[i] }[e.key];
    if (to && to.c !== undefined) { e.preventDefault(); td.tabIndex = -1; to.tabIndex = 0; to.focus(); }
    else if (e.key === "Enter" || e.key === "F2") { e.preventDefault(); if (!fixed(td)) change(td, td.r, td.c); }
    else if (e.ctrlKey && e.key.toLowerCase() === "c" && getSelection().isCollapsed) { e.preventDefault(); flash(td, plain(cellAt(get(tp), td.r, td.c))); }
  };
  const lead = () => {
    pickList.textContent = "";
    const all = lists.some((p) => p.join("\0") === tp.join("\0")) ? lists : [tp, ...lists];
    for (const p of all) { const o = make("option", "", `${pathOf(p)} (${keys(get(p)).toLocaleString()})`); o.path = p; o.selected = p === tp || p.join("\0") === tp.join("\0"); pickList.append(o); }
  };
  /** Another part of the data, chosen in the tree or in the list. */
  const turn = (p) => { if (!isBox(get(p))) return; tp = p; lead(); table(); };
  pickList.onchange = () => turn(pickList.selectedOptions[0].path);
  const undo = button("Undo all", () => { data = JSON.parse(text, keep); edits = 0; said(); if (!isBox(get(tp))) tp = lists[0] ?? []; top = fresh(); table(); });
  const asSheet = button("Copy table", () => copy(sheetText("\t"), asSheet)); asSheet.title = "To paste into Excel or Google Sheets";
  const asCsv = button("CSV", () => copy(sheetText(","), asCsv)), asJson = button("JSON", () => copy(pretty(get(tp)), asJson));
  asCsv.title = "Copy the table as CSV"; asJson.title = "Copy this part as JSON, with your changes";
  const tools = make("div", "tools"); tools.append(pickList, asSheet, asCsv, asJson, undo, note); side.append(tools, grid);

  const root = host.shadowRoot ?? host.attachShadow({ mode: "open" });
  const sheet = new CSSStyleSheet(); sheet.replaceSync(CSS_TEXT); root.adoptedStyleSheets = [sheet];
  root.textContent = "";
  const bar = make("div", "bar"), tree = make("div", "tree"), raw = make("div", "raw");
  /** The tree from the start; `top` is its first line. */
  const fresh = () => { const n = node(undefined, data, []); tree.textContent = ""; tree.append(n.el); n.set(true); left = 300; openAll(n); return n; };
  /** One value has changed: only its line is drawn again, if it is there. */
  function redraw(p) {
    let n = top; const k = p.at(-1);
    for (const x of p.slice(0, -1)) { n = n?.kids.get(x); }
    const old = n?.kids.get(k), box = get(p.slice(0, -1));
    if (!n || !old) { if (n?.open) { top = fresh(); } return; }
    const now = node(k, box[k], p); old.el.replaceWith(now.el); n.kids.set(k, now); acts.remove();
  }
  let top;
  const main = make("div", "main");
  main.append(tree, side); raw.hidden = true;
  if (slot) raw.append(make("slot")); else raw.append(make("pre", "", text));

  let withTable = false;
  const show = (isRaw) => { raw.hidden = !isRaw; main.hidden = isRaw; asTree.setAttribute("aria-pressed", String(!isRaw)); asRaw.setAttribute("aria-pressed", String(isRaw)); };
  const asTree = button("Pretty", () => show(false)), asRaw = button("Raw", () => show(true));
  const asTable = button("Table", () => wide(!withTable || !raw.hidden));
  const wide = (on) => { withTable = on; side.hidden = !on; main.classList.toggle("both", on); asTable.setAttribute("aria-pressed", String(on)); if (on && !grid.firstChild) { lead(); table(); said(); } show(false); };
  const find = make("input"); find.type = "search"; find.placeholder = "Find key or value"; find.setAttribute("aria-label", "Find key or value"); find.spellcheck = false;
  const found = make("span", "dim"); found.setAttribute("role", "status");
  let hits = [], at = -1, lit;
  const search = () => {
    hits = []; at = -1; lit?.classList.remove("hit"); found.textContent = "";
    const q = find.value.trim().toLowerCase();
    if (!q) return;
    const stack = [[data, []]];
    while (stack.length && hits.length < 1000) {
      const [v, p] = stack.pop(), k = p.at(-1);
      const said = v instanceof Num ? v.s : isBox(v) ? "" : String(v);
      if ((typeof k === "string" && k.toLowerCase().includes(q)) || said.toLowerCase().includes(q)) hits.push(p);
      if (isBox(v)) { const ks = Array.isArray(v) ? [...v.keys()] : Object.keys(v); for (let i = ks.length; i--; ) stack.push([v[ks[i]], [...p, ks[i]]]); }
    }
    go(1);
  };
  const go = (by) => {
    lit?.classList.remove("hit");
    if (!hits.length) { found.textContent = "Nothing found"; return; }
    at = (at + by + hits.length) % hits.length;
    let n = top; for (const k of hits[at]) n = n.reach(k);
    show(false);
    lit = n.row; lit.classList.add("hit"); lit.scrollIntoView({ block: "center" });
    found.textContent = `${at + 1} of ${hits.length}${hits.length === 1000 ? "+" : ""}`;
  };
  let soon; find.oninput = () => { clearTimeout(soon); soon = setTimeout(search, 160); };
  find.onkeydown = (e) => { if (e.key === "Enter") { e.preventDefault(); if (hits.length) go(e.shiftKey ? -1 : 1); else search(); } };
  const copyAll = button("Copy", () => copy(raw.hidden ? pretty(data) : text, copyAll));
  bar.append(asTree, asRaw); if (isBox(data)) bar.append(asTable); bar.append(find, found);
  if (isBox(data)) bar.append(Object.assign(button("Expand all", () => { left = 5000; openAll(top); }), { className: "push" }), button("Collapse all", () => closeAll(top)));
  bar.append(copyAll);

  // The same two buttons go to the line under the pointer or with the keyboard on it.
  const acts = make("span", "acts");
  let on;
  const copyPath = button("Copy path", () => copy(pathOf(on.path), copyPath));
  const copyValue = button("Copy value", () => copy(on.v instanceof Num ? on.v.s : typeof on.v === "string" ? on.v : pretty(on.v), copyValue));
  const toTable = button("Show in table", () => { const p = on.path; wide(true); turn(p); });
  acts.append(copyPath, copyValue);
  tree.onpointerover = tree.onfocusin = (e) => { const r = e.target.closest?.(".row"); if (r?.node && on !== r.node) { on = r.node; if (isBox(on.v) && keys(on.v)) acts.append(toTable); else toTable.remove(); r.append(acts); } };

  root.append(bar, main, raw);
  top = fresh();
  // Beside the tree at once when there is a list and room for it.
  wide(lists.length > 0 && host.getBoundingClientRect().width >= 860);
}

/** For a page that is only a JSON file: the browser shows it as one <pre>, which stays where it is under "Raw". */
export function jsonPage() {
  const pre = document.body?.firstElementChild;
  if (!pre || pre.tagName !== "PRE" || document.body.shadowRoot || pre.textContent.length > 10e6) return;
  const wrong = jsonView(document.body, pre.textContent, { slot: true });
  if (!wrong) document.body.style.margin = "0";
}
