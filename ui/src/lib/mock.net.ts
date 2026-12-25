// Mock for the developer-dock commands (docs/NETWORK.md): fake traffic, rules, cookies, conditions, console.
import type { Cmd, ConsoleEntry, Cookie, NetEntry, NetRule, State, Tab } from "./types";

interface Ctx { st: State; find: (id: string) => Tab | undefined; push: () => void; say: (t: string) => void; hostOf: (u: string) => string }

export const MOCK_RULES: NetRule[] = [
  { id: "r1", scope: { kind: "global" }, enabled: true, pattern: "*://*.google-analytics.com/*", action: { kind: "block" } },
  { id: "r2", scope: { kind: "session", id: "s1" }, enabled: true, pattern: "https://app.example.com/api/session", action: { kind: "mock", status: 200, headers: [["content-type", "application/json"]], body: '{"id":7,"name":"Mocked"}' } },
  { id: "r3", scope: { kind: "global" }, enabled: false, pattern: "*/api/slow*", action: { kind: "delay", ms: 2000 } },
];

const rx = (g: string) => new RegExp("^" + g.replace(/[.+^${}()|[\]\\]/g, "\\$&").replace(/\*/g, ".*") + "$");
const SITE = "https://app.example.com";
// method, path, rtype, status, mime, size
const FAKE: [string, string, string, number, string, number][] = [
  ["GET", "/", "document", 200, "text/html", 18200], ["GET", "/assets/app.4f2a1c.css", "stylesheet", 200, "text/css", 42100],
  ["GET", "/assets/vendor.9be31d.js", "script", 200, "text/javascript", 318000], ["GET", "/assets/app.77c0e2.js", "script", 200, "text/javascript", 96400],
  ["GET", "/fonts/inter-var.woff2", "font", 200, "font/woff2", 112000], ["GET", "/img/hero.png", "image", 200, "image/png", 204000],
  ["GET", "/api/session", "fetch", 200, "application/json", 640], ["GET", "/api/orders?page=1&limit=50", "xhr", 200, "application/json", 14800],
  ["POST", "/api/track", "fetch", 204, "", 0], ["GET", "/api/slow-report", "xhr", 200, "application/json", 5200],
  ["GET", "/api/missing", "fetch", 404, "application/json", 120], ["POST", "/api/checkout", "fetch", 500, "application/json", 310],
  ["GET", "/old-path", "document", 301, "text/html", 0], ["GET", "/img/logo.svg", "image", 200, "image/svg+xml", 2100],
  ["GET", "/video/intro.mp4", "media", 206, "video/mp4", 880000], ["GET", "/ws/live", "websocket", 101, "", 0],
];
const LOGS: [ConsoleEntry["level"], string][] = [
  ["log", "[app] boot complete in 412ms"], ["info", "Service worker registered"],
  ["warn", "Deprecated API: use fetch keepalive instead of sendBeacon"],
  ["error", "Uncaught TypeError: Cannot read properties of undefined (reading 'map')\n    at renderOrders (app.77c0e2.js:1:20443)"],
  ["log", "{user: 'demo', plan: 'pro'}"], ["warn", "Failed to load resource: 404 /api/missing"],
];
const caps = new Map<string, NetEntry[]>();
const timers = new Map<string, number>();
const details = new Map<string, { url: string; body: string; mime: string }>();
let seq = 0;
const send = (m: Parameters<NonNullable<Window["__flux"]>["receive"]>[0]) => window.__flux?.receive(m);

function mkEntry(c: Ctx, t0: number): NetEntry {
  const [method, path, rtype, status, mime, size] = FAKE[seq % FAKE.length];
  const host = seq % 5 === 4 ? "https://cdn.example.net" : seq % 11 === 10 ? "https://www.google-analytics.com" : SITE;
  const rid = `q${++seq}`, url = host + path + (seq > FAKE.length ? (path.includes("?") ? "&" : "?") + "n=" + seq : "");
  const hit = (c.st.net_rules ?? []).find((r) => r.enabled && rx(r.pattern).test(url));
  const ttfb = 20 + Math.round(Math.random() * 180);
  const total = ttfb + Math.round(Math.random() * (size > 100000 ? 500 : 120)) + (path.includes("slow") ? 1400 : 0);
  const e: NetEntry = { req_id: rid, method, url, rtype, status, mime: mime || null, size, start_ms: Math.round(performance.now() - t0), ttfb_ms: ttfb, total_ms: total,
    from_cache: seq % 7 === 3 && method === "GET", failed: null, blocked_by_rule: null, mocked_by_rule: null };
  if (hit?.action.kind === "block") { e.blocked_by_rule = hit.id; e.status = null; e.failed = "net::ERR_BLOCKED_BY_CLIENT"; e.size = null; }
  if (hit?.action.kind === "mock") { e.mocked_by_rule = hit.id; e.status = hit.action.status; }
  const body = hit?.action.kind === "mock" ? hit.action.body
    : mime === "image/svg+xml" ? '<svg xmlns="http://www.w3.org/2000/svg" width="80" height="80"><circle cx="40" cy="40" r="30" fill="#5b8def"/></svg>'
    : mime.includes("json") ? JSON.stringify({ ok: status < 400, path, items: [{ id: 1, name: "alpha", tags: ["a", "b"] }, { id: 2, name: "beta", tags: [] }], page: 1 })
    : mime.startsWith("text/") ? `/* ${path} */\nbody{margin:0}` : "";
  details.set(rid, { url, body, mime: hit?.action.kind === "mock" ? "application/json" : mime });
  return e;
}
function emit(c: Ctx, tabId: string, n: number, t0: number) {
  const list = Array.from({ length: n }, () => mkEntry(c, t0));
  caps.set(tabId, [...(caps.get(tabId) ?? []), ...list]);
  send({ type: "net_batch", tab_id: tabId, entries: list });
}
function setCapture(c: Ctx, tabId: string, on: boolean) {
  const tb = c.find(tabId); if (tb) tb.net_capture = on;
  clearInterval(timers.get(tabId)); timers.delete(tabId);
  if (!on) return;
  const t0 = performance.now() - 1500;
  if (!caps.get(tabId)?.length) {
    emit(c, tabId, 60, t0);
    send({ type: "console", tab_id: tabId, entries: LOGS.map(([level, text], i) => ({ ts: Date.now() - (6 - i) * 800, level, text, source: i === 3 ? "app.77c0e2.js:1" : undefined })) });
  }
  timers.set(tabId, window.setInterval(() => {
    emit(c, tabId, 1 + Math.floor(Math.random() * 3), t0);
    if (Math.random() < 0.3) { const [level, text] = LOGS[Math.floor(Math.random() * LOGS.length)]; send({ type: "console", tab_id: tabId, entries: [{ ts: Date.now(), level, text }] }); }
  }, 1100));
}

const jar = new Map<string, Cookie[]>();
const day = 86400, nowS = () => Math.floor(Date.now() / 1000);
const cookiesOf = (sid: string) => {
  if (!jar.has(sid)) jar.set(sid, [
    { name: "session_id", value: "9f8c2b7e41d34a6c", domain: ".example.com", path: "/", expires: null, http_only: true, secure: true, same_site: "Lax" },
    { name: "csrftoken", value: "Zk3pQ1vB7nLm0Xw2", domain: "app.example.com", path: "/", expires: nowS() + day * 90, http_only: false, secure: true, same_site: "Strict" },
    { name: "theme", value: "dark", domain: "app.example.com", path: "/", expires: nowS() + day * 365, http_only: false, secure: false, same_site: null },
    { name: "_ga", value: "GA1.2.1048231.1700000000", domain: ".example.com", path: "/", expires: nowS() + day * 400, http_only: false, secure: false, same_site: "None" },
  ]);
  return jar.get(sid)!;
};
const ck = (c: Pick<Cookie, "name" | "domain" | "path">) => `${c.name}|${c.domain}|${c.path}`;

/** Returns true when `cmd` was a dock command (and was handled). */
export function mockNet(cmd: Cmd, c: Ctx): boolean {
  switch (cmd.cmd) {
    case "net_capture": setCapture(c, cmd.id, cmd.on); c.push(); break;
    case "net_clear": caps.set(cmd.id, []); break;
    case "net_get": {
      const e = caps.get(cmd.id)?.find((x) => x.req_id === cmd.req_id), d = details.get(cmd.req_id);
      if (!e || !d) break;
      send({ type: "net_detail", tab_id: cmd.id, entry: e,
        req_headers: [[":authority", c.hostOf(d.url)], ["accept", "*/*"], ["accept-language", "en-US,en;q=0.9"], ["cookie", "session_id=9f8c2b7e41d34a6c"], ["user-agent", "Mozilla/5.0 Flux/0.1"]],
        res_headers: [["content-type", d.mime || "application/octet-stream"], ["cache-control", "max-age=3600"], ["server", "nginx"], ["set-cookie", "theme=dark; Path=/"]],
        body: cmd.body && d.body ? { ...(d.mime === "image/svg+xml" ? { base64: btoa(d.body) } : { text: d.body }), truncated: e.size != null && e.size > 100000 } : undefined });
      break;
    }
    case "net_export_har": c.say(`HAR saved to exports/tab.har${cmd.include_secrets ? " (with secrets)" : " (redacted)"}`); break;
    case "net_replay": emit(c, cmd.id, 1, performance.now() - 1500); c.say("Replayed (mock)"); break;
    case "net_conditions": { const t = c.find(cmd.id); if (t) t.net_conditions_active = cmd.preset !== "none" || !!cmd.disable_cache || !!cmd.user_agent; c.push(); break; }
    case "net_rule_upsert": {
      const rs = (c.st.net_rules ??= []), i = rs.findIndex((r) => r.id === cmd.rule.id);
      if (i >= 0) rs[i] = cmd.rule; else rs.push(cmd.rule);
      c.push(); break;
    }
    case "net_rule_delete": c.st.net_rules = (c.st.net_rules ?? []).filter((r) => r.id !== cmd.rule_id); c.push(); break;
    case "cookies_list": send({ type: "cookies", session_id: cmd.session_id, cookies: structuredClone(cookiesOf(cmd.session_id)) }); break;
    case "cookie_set": { const j = cookiesOf(cmd.session_id), i = j.findIndex((x) => ck(x) === ck(cmd.cookie)); if (i >= 0) j[i] = cmd.cookie; else j.push(cmd.cookie); break; }
    case "cookie_delete": jar.set(cmd.session_id, cookiesOf(cmd.session_id).filter((x) => ck(x) !== ck(cmd))); break;
    default: return false;
  }
  return true;
}
