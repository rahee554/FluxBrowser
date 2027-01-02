// In-memory stand-in for the Rust backend, used only when window.ipc is missing (vite dev in a browser).
import type { Cmd, Download, EmuReq, Emulation, Session, State, Tab } from "./types";
import { EMU_PRESETS } from "./emu";
import { mockNet, MOCK_RULES } from "./mock.net";

/** `?dev` in the address starts the mock in Developer Mode. */
const DEV = new URLSearchParams(location.search).has("dev");
const now = Date.now();
let LOGINS: import("./types").Login[] = [["https://github.com", "mira@example.com"], ["https://www.example-shop.com", "mira.k"], ["https://mail.example.com", "mira@example.com"], ["https://forum.rust.example", "crab_fan"], ["https://bank.example.org", "88012345"], ["https://news.example.net", "mira"], ["https://travel.example.com", "mira@example.com"]].map(([origin, username], i) => ({ id: `l${i}`, scope: "", origin, username, created: Date.now(), changed: Date.now(), used: 0, never: false }));
LOGINS.push({ id: "ln", scope: "", origin: "https://kiosk.example.com", username: "", created: 0, changed: 0, used: 0, never: true });
let n = 0;
const id = (p: string) => `${p}-${++n}`;

const sess = (i: string, name: string, color: string | null, temporary = false) => ({
  id: i, name, profile: i, color, temporary, created_at: now, last_used_at: now,
});
const icon = (t: string) => `data:image/svg+xml,${encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><rect width="16" height="16" rx="4" fill="hsl(${(t.charCodeAt(0) * 47) % 360} 62% 48%)"/><text x="8" y="12" font-size="11" font-family="Segoe UI" font-weight="700" text-anchor="middle" fill="#fff">${t[0]}</text></svg>`)}`;
const tab = (p: Partial<Tab> & { url: string; title: string; session_id: string }): Tab => ({
  id: id("t"), workspace_id: "w1", group_id: null, custom_title: null, favicon: p.url.length % 4 ? icon(p.title) : null, state: "background",
  pinned: false, can_go_back: false, can_go_forward: false, last_active_at: now, ...p,
});

const st: State = {
  workspaces: [{ id: "w1", name: "Main" }, { id: "w2", name: "Research" }],
  active_workspace_id: "w1",
  groups: [
    { id: "g1", workspace_id: "w1", name: "Work", color: "#5b8def", collapsed: false },
    { id: "g2", workspace_id: "w1", name: "Testing", color: "#e8a23a", collapsed: false },
  ],
  sessions: [sess("s1", "Main", null), { ...sess("s2", "github.com", "#8b6cf0"), site: "github.com" }, { ...sess("s3", "github.com 2", "#e0699a"), site: "github.com" }, sess("s4", "Temp", null, true)],
  tabs: [
    tab({ url: "https://mail.example.com/inbox", title: "Inbox", session_id: "s1", pinned: true }),
    tab({ url: "https://calendar.example.com", title: "Calendar", session_id: "s1", pinned: true }),
    tab({ url: "https://github.com/flux/browser", title: "flux/browser: Developer browser", session_id: "s1", group_id: "g1", state: "active" }),
    tab({ url: "https://docs.example.com/spec", title: "Product spec", session_id: "s2", group_id: "g1" }),
    tab({ url: "https://app.client-a.dev/dashboard", title: "Client A dashboard", session_id: "s2", group_id: "g1", state: "loading" }),
    tab({ url: "https://staging.example.com/login", title: "Staging login (admin)", session_id: "s3", group_id: "g2" }),
    tab({ url: "https://staging.example.com/orders", title: "Orders - staging", session_id: "s3", group_id: "g2", state: "suspended" }),
    tab({ url: "https://news.example.org/article/42", title: "A long article title that should truncate nicely", session_id: "s1" }),
    tab({ url: "https://broken.example.net", title: "Crashed page", session_id: "s4", state: "crashed" }),
    tab({ url: "https://wiki.example.org/Rust", title: "Rust (programming language)", session_id: "s1", state: "unloaded" }),
    tab({ url: "https://research.example.org/paper", title: "Paper in research workspace", session_id: "s1", workspace_id: "w2" }),
  ],
  active_tab_id: null,
  recently_closed: [
    { url: "https://old.example.com/page", title: "Old page", session_id: "s1" },
    { url: "https://blog.example.dev/post", title: "Blog post", session_id: "s2" },
  ],
  settings: {
    theme: "system", tab_mode: "normal", default_session_mode: "shared", developer_mode: DEV, startup: "restore", page_background: "theme", accent: "default", glass: true, new_tab: { search: true, clock: false, bookmarks: true, visited: true, recent: false, dim: 30 }, perf_mode: "balanced", https_upgrade: true,
    max_live_webviews: 8, suspend_after_min: 15, dot_size: 8, group_line_px: 2,
    search_url: "https://duckduckgo.com/?q={q}",
    developer: { responsive_toolbar: true, devtools_shortcut: true, dock: true, network_console_panels: true, isolated_accounts: true, cookie_tools: true, load_unpacked_extensions: true, per_tab_ua: true, per_tab_dns: true, page_tools: true, request_rules: true, interceptor: true, api_client: true, json_view: true, agent_control: false, debug_port: false, debug_port_keep: false },
    cache: { smart_clean: false, keep_minutes: 30, max_mb: 1024, trim_cachestorage: false },
    memory_saver: { mode: "balanced", trim_s: 30, freeze_s: 300, idle_s: 1800, unload_min: 60, keep_page: true, ram_cap_mb: null, never_freeze: ["mail.example.com"], messengers: true, share_process: false, share_auto: true, habits: true, step_aside: true },
    shields: {
      enabled: true, cosmetic: true,
      lists: [
        { id: "easylist", enabled: true, name: "EasyList", rules: 72410, last_updated: now - 3 * 3600e3 },
        { id: "easyprivacy", enabled: true, name: "EasyPrivacy", rules: 31220, last_updated: now - 3 * 3600e3 },
        { id: "ublock-filters", enabled: true, name: "uBlock filters", rules: 29870, last_updated: now - 3 * 3600e3 },
        { id: "ublock-privacy", enabled: true, name: "uBlock privacy", rules: 8420, last_updated: now - 3 * 3600e3, error: "Download failed: timed out (using cached copy)" },
        { id: "peter-lowe", enabled: true, name: "Peter Lowe's list", rules: 3510, last_updated: now - 26 * 3600e3 },
        { id: "easylist-cookie", enabled: false, name: "EasyList Cookie", rules: 0, last_updated: null },
      ],
    },
    privacy: { block_3p_cookies: false, tracking_strict: true, https_upgrade: true, strip_params: true, webrtc_protect: false, gpc: true, password_save: true, password_manager: true },
  },
  shield_stats: { total_blocked: 1284, per_tab: {} },
  shield_sites_disabled: [],
  bookmarks: ["GitHub", "Inbox", "Wikipedia"].map((title, i) => ({ id: `bm${i}`, title, url: ["https://github.com/", "https://mail.example.com/", "https://wikipedia.org/"][i], created_at: now })),
  history: Array.from({ length: 40 }, (_, i) => ({ id: `h${i}`, url: `https://${["news.example.org", "docs.example.com", "wikipedia.org", "shop.example.net"][i % 4]}/page/${i}`, title: `Visited page ${i}`, at: now - i * 45 * 6e4 })),
  extensions: [
    { id: "a".repeat(32), name: "Dark Reader", version: "4.9.99", description: "Dark theme for every website.", mv: 3, source: "store", icon: null, has_popup: true, has_options: true, enabled: true, pinned: true, off_sessions: [], copied: [], isolated: "needed", wakes: "everywhere", waiting: [], sites: [], shortcuts: [{ name: "toggle", title: "Toggle the current website", key: "Alt+Shift+A" }, { name: "addSite", title: "Toggle dark theme for this page", key: "" }], compat: "full", reasons: [], native_messaging: false },
    { id: "b".repeat(32), name: "Tab Helper", version: "1.2", description: "Moves tabs around.", mv: 3, source: "file", icon: null, has_popup: true, has_options: false, enabled: true, pinned: false, off_sessions: [], copied: [], isolated: "needed", wakes: "everywhere", waiting: [], sites: [], shortcuts: [], compat: "partial", reasons: ["It uses chrome.tabs, which works only in part."], native_messaging: false },
  ],
  metrics: { app_mem_mb: 212, browser_mem_mb: 640, total_mem_mb: 420, live_webviews: 4, cache_mb: 318, cache_freed_mb: 1240 },
  net_rules: DEV ? structuredClone(MOCK_RULES) : [],
};
st.active_tab_id = st.tabs[2].id;
st.tabs.forEach((t, i) => { t.shield_blocked = [0, 2, 14, 7, 31, 3, 0, 9, 0, 0, 1][i] ?? 0; });
st.shield_stats!.per_tab = Object.fromEntries(st.tabs.map((t) => [t.id, t.shield_blocked!]));
const emulate = (t: Tab, r: EmuReq | null) => {
  if (!r) { t.emulation = null; return; }
  const p = !DEV ? undefined : EMU_PRESETS.find((x) => x.id === r.preset), b = t.emulation;
  const e: Emulation = p
    ? { name: p.id, width: p.width, height: p.height, device_scale_factor: p.dpr, mobile: p.mobile, user_agent: null, landscape: false }
    : { name: b?.name ?? "custom", width: r.width ?? b?.width ?? 390, height: r.height ?? b?.height ?? 844, device_scale_factor: r.device_scale_factor ?? b?.device_scale_factor ?? 2, mobile: r.mobile ?? b?.mobile ?? true, user_agent: null, landscape: b?.landscape ?? false };
  if (!p && (r.width || r.height)) e.name = "custom";
  if (r.rotate) { [e.width, e.height] = [e.height, e.width]; e.landscape = !e.landscape; }
  t.emulation = e;
};

let files: Download[] = [
  { id: 2, kind: "file", name: "holiday-video.mp4", host: "example.com", received: 48e6, total: 120e6, state: "in_progress", at: now },
  { id: 1, kind: "file", name: "invoice-2026.pdf", host: "mail.example.com", received: 212e3, total: 212e3, state: "completed", at: now - 6e5 },
];
const pushFiles = () => window.__flux?.receive({ type: "downloads", items: structuredClone(files) });
const push = () => queueMicrotask(() => window.__flux?.receive({ type: "state", state: masked() }));
let aiPaused = false, rec = false, asks: import("./types").AskItem[] = [], points: import("./types").SavePoint[] = [];
const tell = (m: import("./types").Msg) => void setTimeout(() => window.__flux?.receive(structuredClone(m)), 60);
const say = (text: string, level: "info" | "error" = "info") => window.__flux?.receive({ type: "toast", level, text });
const find = (i: string) => st.tabs.find((t) => t.id === i);
const hostOf = (u: string) => { try { return new URL(u).host; } catch { return u; } };
const norm = (raw: string) => (/^([a-z]+:\/\/|about:)/i.test(raw) ? raw : /^[\w-]+(\.[\w-]+)+(\/|$)/.test(raw) ? "https://" + raw : st.settings.search_url.replace("{q}", encodeURIComponent(raw)));

function activate(i: string) {
  const t = find(i);
  if (!t) return;
  for (const o of st.tabs) if (o.state === "active") o.state = "background";
  t.state = t.state === "suspended" || t.state === "unloaded" || t.state === "idle" ? "loading" : "active";
  t.thumb = undefined;
  if (t.state === "loading") setTimeout(() => { if (t.state === "loading") { t.state = "active"; push(); } }, 1500);
  t.last_active_at = Date.now();
  st.active_tab_id = i;
  st.active_workspace_id = t.workspace_id;
}
function open(url: string, session_id: string, group_id: string | null = null) {
  const t = tab({ url, title: hostOf(url) || "New tab", session_id, group_id, workspace_id: st.active_workspace_id });
  st.tabs.push(t);
  activate(t.id);
}
function close(ids: string[]) {
  for (const i of ids) {
    const t = find(i);
    if (!t) continue;
    st.recently_closed.unshift({ url: t.url, title: t.title, session_id: t.session_id });
    st.tabs = st.tabs.filter((x) => x !== t);
  }
  st.recently_closed = st.recently_closed.slice(0, 15);
  if (!find(st.active_tab_id ?? "")) {
    const next = st.tabs.find((t) => t.workspace_id === st.active_workspace_id);
    if (next) activate(next.id); else st.active_tab_id = null;
  }
}

// ---- MOCK ONLY: every number below is fabricated for UI work; the real sampler lives in Rust.
let saved = 180, tmTimer: ReturnType<typeof setInterval> | undefined;
const seed = (t: Tab) => (Number(t.id.split("-")[1]) * 37) % 100;
const memOf = (t: Tab) => (t.state === "idle" ? 0 : t.state === "frozen" ? 60 + seed(t) : t.state === "trimmed" ? 90 + seed(t) : 140 + seed(t) * 2);
const thumb = (t: Tab) => "data:image/svg+xml," + encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" width="320" height="200"><defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#5b8def"/><stop offset="1" stop-color="#8b6cf0"/></linearGradient></defs><rect width="320" height="200" fill="url(#g)"/><rect x="20" y="24" width="180" height="14" rx="4" fill="#fff" opacity=".7"/><rect x="20" y="52" width="280" height="8" rx="4" fill="#fff" opacity=".4"/><rect x="20" y="70" width="240" height="8" rx="4" fill="#fff" opacity=".4"/><text x="20" y="170" fill="#fff" font-size="16" font-family="sans-serif">${hostOf(t.url)}</text></svg>`);
function sample() {
  const live = st.tabs.filter((t) => t.state !== "idle" && t.state !== "crashed" && t.state !== "suspended" && t.state !== "unloaded");
  const j = () => Math.random() * 6 - 3;
  const rows = [
    { kind: "browser" as const, pid: 900, mem_mb: 212 + j(), cpu: 1.2 + Math.random() },
    { kind: "gpu" as const, pid: 901, mem_mb: 148 + j(), cpu: 0.8 + Math.random() },
    { kind: "utility" as const, pid: 902, mem_mb: 46 + j(), cpu: 0.1 },
    ...live.filter((t) => t.session_id !== "s2").map((t) => ({ kind: "tab" as const, pid: 1000 + Number(t.id.split("-")[1]), mem_mb: memOf(t) + j(), cpu: t.state === "frozen" ? 0 : t.id === st.active_tab_id ? 4 + Math.random() * 6 : Math.random() * 1.5, tab_ids: [t.id] })),
  ];
  const s2 = live.filter((t) => t.session_id === "s2"); // same-site tabs share one renderer
  if (s2.length) rows.push({ kind: "tab", pid: 1500, mem_mb: 260 + j(), cpu: 1.1, tab_ids: s2.map((t) => t.id) });
  const total = rows.reduce((n, r) => n + r.mem_mb, 0);
  st.metrics.total_mem_mb = Math.round(total);
  window.__flux?.receive({ type: "processes", sampled_at: Date.now(), system: { total_mb: 16384, avail_mb: 6200 }, rows, saved_mb_est: Math.round(saved) });
  push();
}

// ---- profiles: the lock is in Rust; here it only hides the tabs the same way.
let pin = "1234";
const secret = () => st.sessions.find((s) => s.space?.secret);
const answer = (error?: string) => setTimeout(() => { window.__flux?.receive({ type: "profile_result", ok: !error, error }); push(); }, 250);
const isSecret = (t: Tab) => { const s = secret(); return !!s && (t.session_id === s.id || t.workspace_id === s.space!.workspace_id); };
function masked(): State {
  const c = structuredClone(st), s = secret();
  if (s?.space?.secret?.locked) c.tabs = c.tabs.map((t) => (isSecret(t) ? { ...t, url: "", title: "Locked tab", custom_title: null, favicon: null, state: "unloaded", thumb: undefined, locked: true } : t));
  return c;
}
function goto(ws: string) {
  st.active_workspace_id = ws;
  const t = st.tabs.filter((x) => x.workspace_id === ws).sort((a, b) => b.last_active_at - a.last_active_at)[0];
  if (t) activate(t.id); else open("about:blank", st.sessions.find((s) => s.space?.workspace_id === ws)?.id ?? "s1");
}
function lock() { const s = secret(); if (!s) return; s.space!.secret!.locked = true; if (st.active_workspace_id === s.space!.workspace_id) goto("w1"); }
function addProfile(name: string, color: string | null, user_agent: string | null, ua_fixed: boolean, notify: boolean, sec: { notify_locked: boolean; lock_after_min: number } | null, avatar: string | null = null): Session {
  const w = id("w"), s: Session = { ...sess(id("s"), name, color), user_agent, space: { workspace_id: w, ua_fixed, notify, avatar, secret: sec && { ...sec, disabled: false, locked: false } } };
  st.workspaces.push({ id: w, name }); st.sessions.push(s);
  return s;
}

export function mockHandle(c: Cmd): void {
  if (DEV && mockNet(c, { st, find, push, say, hostOf })) return;
  const sid = () => st.tabs.find((t) => t.id === st.active_tab_id)?.session_id ?? st.sessions[0].id;
  switch (c.cmd) {
    case "profile_create": {
      if (st.sessions.some((s) => s.space && s.name.toLowerCase() === c.name.toLowerCase())) return void answer("There is a profile with this name already");
      if (c.secret) pin = c.secret.password;
      goto(addProfile(c.name, c.color, c.user_agent, c.ua_fixed, c.notify, c.secret, c.avatar).space!.workspace_id);
      return void answer();
    }
    case "profile_update": {
      const s = st.sessions.find((x) => x.id === c.id), p = s?.space; if (!s || !p) return void answer("Unknown profile");
      Object.assign(s, { ...(c.name && { name: c.name }), ...(c.color && { color: c.color }), ...(c.user_agent !== undefined && { user_agent: c.user_agent }) });
      Object.assign(p, { ...(c.notify !== undefined && { notify: c.notify }), ...(c.avatar !== undefined && { avatar: c.avatar || null }), ua_fixed: p.ua_fixed || !!c.ua_fixed });
      if (p.secret) Object.assign(p.secret, { ...(c.notify_locked !== undefined && { notify_locked: c.notify_locked }), ...(c.lock_after_min !== undefined && { lock_after_min: c.lock_after_min }) });
      return void answer();
    }
    case "profile_icon": { const p = st.sessions.find((x) => x.id === c.id)?.space; if (p) p.icon = c.show; else st.settings.interface!.main_icon = c.show; break; }
    case "profile_switch": goto(st.sessions.find((s) => s.id === c.id)?.space?.workspace_id ?? "w1"); break;
    case "tabs_to_main": {
      for (const i of c.ids) { const t = find(i); if (t) { t.workspace_id = c.main ? "w1" : st.sessions.find((s) => s.id === t.session_id)?.space?.workspace_id ?? "w1"; t.group_id = null; } }
      if (c.main) activate(c.ids[c.ids.length - 1]); else goto(st.active_workspace_id);
      break;
    }
    case "profile_lock": lock(); break;
    case "api_send": { const { id, request: r } = c; return void setTimeout(() => tell({ type: "api_answer", id, tab_id: c.tab, answer: { status: 200, reason: "OK", url: r.url, ms: 184, first_ms: 150, kind: "application/json", size: 96, headers: [["content-type", "application/json"]], hops: [], body: JSON.stringify({ method: r.method, headers: Object.fromEntries(r.headers), items: [{ id: 1, name: "One" }] }) } }), 400); }
    case "local_servers": return void tell({ type: "local_servers", items: [{ port: 3000, process: "node.exe", pid: 4120, open: false }, { port: 5173, process: "node.exe", pid: 9932, open: false }, { port: 8000, process: "php.exe", pid: 7010, open: true }, { port: 5432, process: "postgres.exe", pid: 3300, open: false }, { port: 49670, process: "lsass.exe", pid: 900, open: true }] });
    case "agents_list": return void tell({ type: "agents", items: [
      { id: "a", name: "Claude Code", since: Date.now() - 6e5, last: Date.now() - 900, doing: "click", count: 214, paused: aiPaused, active: !aiPaused, tabs: st.tabs.slice(0, 2).map((t, i) => ({ id: t.id, title: t.title, url: t.url, favicon: null, hidden: i === 1, state: null })) },
      { id: "b", name: "Codex", since: Date.now() - 9e5, last: Date.now() - 95e3, doing: "snapshot", count: 31, paused: false, active: false, tabs: [] }],
      log: [{ at: Date.now() - 900, agent: "Claude Code", cmd: "click", tab_id: st.tabs[0]?.id, error: null, title: "Shop" }, { at: Date.now() - 4e3, agent: "Claude Code", cmd: "navigate", tab_id: null, error: "bank.example is not a site agents may use here. Only the user can add it: Flux, Settings > Developer > Agent rules", title: null }, { at: Date.now() - 95e3, agent: "Codex", cmd: "snapshot", tab_id: null, error: null, title: "Docs" }] });
    case "agent_stop": aiPaused = c.paused; return;
    case "agent_answer": case "agent_show": case "ask_pick_end": return;
    case "ask_pick": return void setTimeout(() => tell({ type: "ask_picked", tab_id: c.id, picked: { what: 'button.primary "Add to basket"', source: "src/lib/Basket.svelte:42", selector: "main > button", picture: null } }), 600);
    case "ask_send": asks.unshift({ id: asks.length + 1, tab_id: st.active_tab_id ?? "", url: "https://shop.example/", title: "Shop", note: c.note, what: 'button.primary "Add to basket"', source: "src/lib/Basket.svelte:42", state: "waiting", by: "", reply: "", at: Date.now() }); return void tell({ type: "asks", items: asks });
    case "ask_delete": asks = asks.filter((x) => x.id !== c.ask); return void tell({ type: "asks", items: asks });
    case "asks_list": return void tell({ type: "asks", items: asks });
    case "moment_rec": rec = c.on; // falls through
    case "moment_get": { const n = Date.now(); return void tell({ type: "moment", tab_id: c.id, on: rec, now: n, frames: [], events: rec ? [{ at: n - 9200, kind: "click", text: 'button#save "Save"' }, { at: n - 9150, kind: "failed", text: "POST https://shop.example/api/save → 500, 84 ms" }, { at: n - 9060, kind: "error", text: "TypeError: Cannot read properties of undefined (reading 'id')" }, { at: n - 3100, kind: "typed", text: 'input[text] "Name"' }] : [] }); }
    case "page_speed": return void tell({ type: "page_speed", tab_id: c.id, error: null, result: { url: "https://shop.example/", facts: [{ label: "Server answered", value: "920 ms", level: "warn" }, { label: "Largest content", value: "4.2 s", level: "bad" }, { label: "Layout shift", value: "0.02", level: "good" }], items: [{ what: "Scripts keep the page from reacting", cost: "1.8 s", fix: "Split long work, do it later, or move it to a worker.", at: ["https://shop.example/app.js in render (1.8 s)"] }, { what: "Large files", cost: "2.1 MB", fix: "Send smaller pictures (WebP, AVIF), and split large scripts.", at: ["https://shop.example/hero.jpg (2.1 MB)"] }] } });
    case "page_compare": return void tell({ type: "page_compare", tab_id: c.id, error: null, result: c.action === "before" ? { text: "" } : { text: "", changed: true, percent: 3.4, regions: [{ x: 0, y: 40, w: 1200, h: 64, what: 'div#banner "New banner"' }], better: ["Fields without a label: 3 → 1"], worse: ["New error: broken by the change"], picture: null, before_at: Date.now() - 6e4 } });
    case "point_save": points.unshift({ id: points.length + 1, name: c.name ?? "shop.example", url: "https://shop.example/basket", at: Date.now(), cookies: 4, stored: 7 }); return void tell({ type: "save_points", items: points });
    case "point_delete": points = points.filter((x) => x.id !== c.point); return void tell({ type: "save_points", items: points });
    case "points_list": return void tell({ type: "save_points", items: points });
    case "point_restore": say("The site is back as it was"); return;
    case "snippet_run": return void tell({ type: "snippet_result", tab_id: c.id, ok: !c.code.includes("throw"), value: c.code.includes("throw") ? "Error: test\n    at <anonymous>:1:7" : '{\n  "links": 42,\n  "images": 7\n}', logs: [{ level: "log", text: "looking at 42 links" }, { level: "warn", text: "3 of them have no text" }], ms: 12.4 });
    case "page_check": return void tell({ type: "page_check", tab_id: c.id, url: find(c.id)?.url ?? "", facts: [{ label: "First content", value: "0.6 s", level: "good" }, { label: "Largest content", value: "2.9 s", level: "warn" }, { label: "Layout shift", value: "0.02", level: "good" }, { label: "Loaded", value: "1.8 MB, 64 requests", level: "info" }, { label: "Elements", value: "2,140", level: "warn" }],
      items: [{ group: "access", level: "bad", text: "Pictures without a description", help: "Add alt text, or alt=\"\" when the picture is only decoration.", at: [0, 1, 2], count: 3 }, { group: "access", level: "bad", text: "Fields without a label", help: "Connect a <label> to the field, or give it an aria-label.", at: [3], count: 1 }, { group: "page", level: "warn", text: "No description for search engines", help: "Add <meta name=\"description\">.", at: [], count: 1 }, { group: "speed", level: "warn", text: "Pictures much larger than shown", help: "Send a smaller file, or use srcset.", at: [4, 5], count: 2 }] });
    case "page_check_show": return;
    case "site_reset": say("The site starts afresh. You are signed out of it."); return;
    case "logins_list": return void tell({ type: "logins", items: LOGINS });
    case "login_reveal": return void tell(c.sure ? { type: "login_revealed", login_id: c.login_id, password: "correct-horse-7" } : { type: "login_result", op: c.cmd, ok: false, need: "sure" });
    case "login_copy": case "logins_export": return void tell({ type: "login_result", op: c.cmd, ok: true });
    case "logins_import": return void tell({ type: "login_result", op: c.cmd, ok: true, added: 12, updated: 2, skipped: 1 });
    case "login_delete": LOGINS = LOGINS.filter((x) => x.id !== c.login_id); return void tell({ type: "logins", items: LOGINS });
    case "login_put": {
      const at = LOGINS.find((x) => x.id === c.login_id);
      if (at) at.username = c.username; else LOGINS = [...LOGINS, { id: id("l"), scope: c.scope, origin: new URL(c.url).origin, username: c.username, created: now, changed: now, used: 0, never: false }];
      tell({ type: "logins", items: LOGINS }); return void tell({ type: "login_result", op: c.cmd, ok: true });
    }
    case "login_save": return void tell({ type: "login_ask", ask: null, tab_id: "", origin: "", username: "", update: false });
    case "login_fill": return void tell({ type: "login_offer", tab_id: c.tab_id, rect: { x: 0, y: 0, w: 0, h: 0 }, insecure: false, items: [] });
    case "profile_unlock": {
      const s = secret(); if (!s || c.password !== pin) return void answer("Wrong PIN or password");
      Object.assign(s.space!.secret!, { locked: false, disabled: false });
      if (c.open) goto(s.space!.workspace_id); else if (st.active_tab_id) activate(st.active_tab_id);
      return void answer();
    }
    case "profile_disable": {
      if (c.password !== pin) return void answer("Wrong PIN or password");
      lock(); const s = secret(); if (s) { s.space!.secret!.disabled = true; for (const t of st.tabs) if (t.session_id === s.id) t.workspace_id = s.space!.workspace_id; }
      if (!st.tabs.some((t) => t.id === st.active_tab_id && t.workspace_id === st.active_workspace_id)) goto("w1");
      return void answer();
    }
    case "profile_password": if (c.old !== pin) return void answer("Wrong PIN or password"); pin = c.new; return void answer();
    case "ready": pushFiles(); break;
    case "window": if (c.action === "toggle_maximize") st.window = { maximized: !st.window?.maximized, focused: true }; else break; push(); return;
    case "layout": case "cutout": case "focus_page": case "find_stop": console.debug("[mock ipc]", c); return;
    case "new_tab": {
      let s = c.session_id;
      if (c.mode === "isolated") {
        const site = c.url ? hostOf(norm(c.url)).replace(/^www\./, "") : null;
        const base = site ?? "Isolated tab", same = st.sessions.filter((x) => x.name === base || x.name.startsWith(`${base} `)).length;
        s = id("s"); st.sessions.push({ ...sess(s, same ? `${base} ${same + 1}` : base, ["#5b8def", "#2fa8a0", "#e5654f"][n % 3]), site });
      } else if (st.sessions.some((x) => x.space?.workspace_id === st.active_workspace_id)) s = st.sessions.find((x) => x.space?.workspace_id === st.active_workspace_id)!.id;
      else if (c.mode === "temporary") { s = id("s"); st.sessions.push(sess(s, "Temporary", null, true)); }
      else if (!s) s = sid();
      open(c.url ? norm(c.url) : "about:blank", s!, c.group_id ?? null);
      break;
    }
    case "close_tabs": close(c.ids); break;
    case "reopen_closed": { const r = st.recently_closed.shift(); if (r) open(r.url, r.session_id); break; }
    case "activate_tab": activate(c.id); break;
    case "navigate": {
      const t = find(c.id); if (!t) break;
      t.url = norm(c.url); t.title = hostOf(t.url); t.state = "loading"; t.can_go_back = true;
      setTimeout(() => { if (t.state === "loading") { t.state = st.active_tab_id === t.id ? "active" : "background"; push(); } }, 1500);
      break;
    }
    case "reload": { const t = find(c.id); if (t) { t.state = "loading"; setTimeout(() => { if (t.state === "loading") { t.state = "active"; push(); } }, 1500); } break; }
    case "stop": { const t = find(c.id); if (t) t.state = "active"; break; }
    case "back": case "forward": break;
    case "move_tab": {
      const t = find(c.id); if (!t) break;
      st.tabs = st.tabs.filter((x) => x !== t);
      st.tabs.splice(Math.min(c.index, st.tabs.length), 0, t);
      if (c.group_id !== undefined) t.group_id = c.group_id;
      break;
    }
    case "duplicate_tabs": for (const i of c.ids) { const t = find(i); if (t) st.tabs.push({ ...t, id: id("t"), state: "background" }); } break;
    case "suspend_tabs": for (const i of c.ids) { const t = find(i); if (t && t.id !== st.active_tab_id) t.state = "suspended"; } break;
    case "wake_tabs": for (const i of c.ids) { const t = find(i); if (t && ["suspended", "frozen", "trimmed"].includes(t.state)) t.state = "background"; } break;
    case "reload_tabs": break;
    case "icon_tabs": for (const i of c.ids) { const t = find(i); if (t) t.icon_only = c.icon_only; } break;
    case "pin_tabs": for (const i of c.ids) { const t = find(i); if (t) t.pinned = c.pinned; } break;
    case "tab_icon_background": for (const i of c.ids) { const t = find(i); if (t) t.icon_background = c.color; } break;
    case "tab_convert": for (const i of c.ids) {
      const t = find(i); if (!t) continue;
      if (c.mode === "main") t.session_id = st.sessions[0].id;
      else if (c.mode === "existing") t.session_id = c.session_id!;
      else { const s: Session = { ...st.sessions[0], id: id("s"), name: c.mode === "temporary" ? "Private" : "Isolated", temporary: c.mode === "temporary" }; st.sessions.push(s); t.session_id = s.id; }
    } break;
    case "tab_picture": for (const i of c.ids) { const t = find(i); if (t) t.picture = c.show; } break;
    case "rename_tab": { const t = find(c.id); if (t) t.custom_title = c.title; break; }
    case "assign_group": for (const i of c.ids) { const t = find(i); if (t) t.group_id = c.group_id; } break;
    case "create_group": {
      const g = id("g"); st.groups.push({ id: g, workspace_id: st.active_workspace_id, name: c.name, color: c.color, collapsed: false });
      for (const i of c.tab_ids ?? []) { const t = find(i); if (t) t.group_id = g; }
      break;
    }
    case "update_group": { const g = st.groups.find((x) => x.id === c.id); if (g) Object.assign(g, { ...(c.name !== undefined && { name: c.name }), ...(c.color && { color: c.color }), ...(c.collapsed !== undefined && { collapsed: c.collapsed }) }); break; }
    case "delete_group":
      if (c.close_tabs) close(st.tabs.filter((t) => t.group_id === c.id).map((t) => t.id));
      for (const t of st.tabs) if (t.group_id === c.id) t.group_id = null;
      st.groups = st.groups.filter((g) => g.id !== c.id);
      break;
    case "create_session": st.sessions.push(sess(id("s"), c.name, c.color ?? null, !!c.temporary)); break;
    case "update_session": { const s = st.sessions.find((x) => x.id === c.id); if (s) Object.assign(s, { ...(c.name && { name: c.name }), ...(c.color && { color: c.color }), ...(c.user_agent !== undefined && { user_agent: c.user_agent || null }), ...(c.proxy !== undefined && { proxy: c.proxy || null }) }); break; }
    case "delete_session": close(st.tabs.filter((t) => t.session_id === c.id).map((t) => t.id)); st.sessions = st.sessions.filter((s) => s.id !== c.id); st.recently_closed = st.recently_closed.filter((r) => r.session_id !== c.id); break;
    case "clear_session_data": say("Session data cleared"); break;
    case "create_workspace": { const w = id("w"); st.workspaces.push({ id: w, name: c.name }); st.active_workspace_id = w; break; }
    case "update_workspace": { const w = st.workspaces.find((x) => x.id === c.id); if (w) w.name = c.name; break; }
    case "delete_workspace":
      if (st.workspaces.length > 1) {
        st.tabs = st.tabs.filter((t) => t.workspace_id !== c.id); st.groups = st.groups.filter((g) => g.workspace_id !== c.id);
        st.workspaces = st.workspaces.filter((w) => w.id !== c.id);
        if (st.active_workspace_id === c.id) st.active_workspace_id = st.workspaces[0].id;
      }
      break;
    case "switch_workspace": {
      st.active_workspace_id = c.id;
      const t = st.tabs.find((x) => x.workspace_id === c.id); st.active_tab_id = t?.id ?? null; if (t) activate(t.id);
      break;
    }
    case "set_settings": {
      const { shields, privacy, cache, memory_saver, new_tab, developer, ...rest } = c.settings;
      Object.assign(st.settings, rest);
      if (shields) {
        const { lists, ...sr } = shields;
        Object.assign(st.settings.shields!, sr);
        for (const l of lists ?? []) Object.assign(st.settings.shields!.lists.find((x) => x.id === l.id) ?? {}, l);
      }
      if (developer) Object.assign(st.settings.developer!, developer);
      st.agent = st.settings.developer_mode && st.settings.developer!.agent_control ? { exe: "C:\\Program Files\\Flux Browser\\flux.exe", active: false, tabs: {} } : null;
      if (privacy) Object.assign(st.settings.privacy!, privacy);
      if (new_tab) Object.assign(st.settings.new_tab!, new_tab);
      if (cache) Object.assign(st.settings.cache!, cache);
      if (memory_saver) Object.assign(st.settings.memory_saver!, memory_saver);
      break;
    }
    case "tab_lifecycle":
      for (const i of c.ids) {
        const t = find(i); if (!t || t.id === st.active_tab_id || t.pinned && c.action === "idle") continue;
        if (c.action === "idle") { saved += memOf(t); t.state = "idle"; t.thumb = thumb(t); }
        else t.state = ({ trim: "trimmed", freeze: "frozen", wake: "background" } as const)[c.action];
        if (c.action === "wake") { t.thumb = undefined; }
      }
      break;
    case "keep_awake": { const t = find(c.id); if (t) t.keep_awake = c.on; break; }
    case "free_memory_now":
      for (const t of st.tabs) if (t.state === "background" && !t.pinned && !t.keep_awake) { saved += memOf(t); t.state = "idle"; t.thumb = thumb(t); }
      say("Freed memory (mock)"); break;
    case "end_process": { const t = st.tabs.find((x) => 1000 + Number(x.id.split("-")[1]) === c.pid); if (t) t.state = "crashed"; break; }
    case "clear_cache_keep_logins": st.metrics.cache_mb = 0; break;
    case "task_manager":
      clearInterval(tmTimer);
      if (c.on) { tmTimer = setInterval(sample, 2000); sample(); }
      return;
    case "shield_site": {
      const d = st.shield_sites_disabled!.filter((h) => h !== c.host);
      st.shield_sites_disabled = c.enabled ? d : [...d, c.host];
      break;
    }
    case "shield_session": { const s = st.sessions.find((x) => x.id === c.session_id); if (s) s.shields = c.enabled; break; }
    case "shield_update_lists":
      for (const l of st.settings.shields!.lists) if (l.enabled) { l.last_updated = Date.now(); l.error = null; }
      say("Filter lists updated"); break;
    case "set_emulation": for (const i of c.ids) { const t = find(i); if (t) emulate(t, c.emulation); } break;
    case "agent_pause": if (st.agent) { const { [c.id]: _, ...rest } = st.agent.tabs ?? {}; st.agent.tabs = c.paused ? { ...rest, [c.id]: "paused" } : rest; } break;
    case "set_user_agent":
      if (c.scope === "all") st.settings.user_agent = c.user_agent || null;
      else if (c.scope === "session") { const s = st.sessions.find((x) => x.id === c.session_id); if (s) s.user_agent = c.user_agent || null; }
      else say(`User-Agent ${c.user_agent ? "set" : "cleared"} for ${c.ids?.length ?? 0} tab(s)`);
      break;
    case "pick_file": {
      const path = c.purpose === "import" ? "C:\Users\you\Documents\work.flux-session" : "C:\Users\you\Documents\export.flux-session";
      setTimeout(() => window.__flux?.receive({ type: "file_picked", purpose: c.purpose, path }), 150);
      return;
    }
    case "session_export": say(`Exported session (encrypted: ${!c.plaintext}) to ${c.path}`); return;
    case "session_import": { const s = id("s"); st.sessions.push(sess(s, "Imported session (imported)", "#2fa8a0")); say("Imported 12 cookies and 3 tabs into a new session"); break; }
    case "cookies_export": say(`Exported 12 cookies to ${c.path}`); return;
    case "cookies_import": say("Imported 12 cookies (0 failed)"); return;
    case "devtools": case "devtools_close": st.devtools = c.cmd === "devtools" && !st.devtools?.includes(c.id) ? [c.id] : []; break;
    case "tab_mem": { const t = find(c.id); if (t) window.__flux?.receive({ type: "tab_mem", id: c.id, mb: Math.round(memOf(t)), tabs: t.session_id === "s2" ? 3 : 1 }); return; }
    case "permission_answer": case "sign_in_with": case "devtools_area": case "ext_panel_area": case "tab_shot": console.debug("[mock ipc]", c); return;
    case "tab_sleep": for (const i of c.ids) { const t = find(i); if (t) { t.keep_awake = c.minutes === 0; t.sleep_after = c.minutes || null; } } break;
    case "screenshot": say("Screenshot saved (mock)"); break;
    case "find": window.__flux?.receive({ type: "find_result", id: c.id, index: c.text ? 1 : 0, count: c.text ? 7 : 0 }); return;
    case "mute_tabs": for (const i of c.ids) { const t = find(i); if (t) t.muted = c.muted; } break;
    case "toggle_fullscreen": st.window = { maximized: false, focused: true, fullscreen: !st.window?.fullscreen }; break;
    case "clear_browsing_data": if (c.history) st.history = []; say("Browsing data cleared"); break;
    case "download_action": if (c.action === "remove") files = files.filter((d) => d.id !== c.id); pushFiles(); return;
    case "downloads_clear": files = files.filter((d) => d.state === "in_progress"); pushFiles(); return;
    case "toggle_bookmark": { const t = find(c.id); if (!t) break; const b = st.bookmarks!, i = b.findIndex((x) => x.url === t.url); if (i >= 0) b.splice(i, 1); else b.push({ id: id("b"), url: t.url, title: t.title, created_at: Date.now() }); break; }
    case "remove_bookmark": st.bookmarks = st.bookmarks!.filter((b) => b.id !== c.id); break;
    case "ext_set_enabled": { const e = st.extensions!.find((x) => x.id === c.id); if (e) e.enabled = c.enabled; break; }
    case "ext_set_sites": { const e = st.extensions!.find((x) => x.id === c.id); if (e) e.sites = c.sites; break; }
    case "ext_set_key": { const k = st.extensions!.find((x) => x.id === c.id)?.shortcuts.find((x) => x.name === c.name); if (k) k.key = c.key; break; }
    case "ext_ask_key": case "ext_reload": console.debug("[mock ipc]", c); return;
    case "ext_copy_data": case "ext_revoke_data": { const e = st.extensions!.find((x) => x.id === c.id); if (e) e.copied = [...e.copied.filter((x) => x !== c.session_id), ...(c.cmd === "ext_copy_data" ? [c.session_id] : [])]; break; }
    case "ext_pin": { const e = st.extensions!.find((x) => x.id === c.id); if (e) e.pinned = c.pinned; break; }
    case "ext_remove": st.extensions = st.extensions!.filter((e) => e.id !== c.id); break;
  }
  st.metrics.live_webviews = st.tabs.filter((t) => ["active", "background", "loading"].includes(t.state)).length;
  push();
}
