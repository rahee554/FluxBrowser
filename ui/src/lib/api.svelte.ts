// The request in the API panel (dock, API client) and what came back. Kept here so that it survives a look at another tab of the dock.
// History and answers live in memory only; what the user saves goes to the settings, which are encrypted on disk.
import { app } from "./store.svelte";
import { send } from "./ipc.svelte";
import type { ApiAnswer, ApiRequest, NetDetail } from "./types";
import { openDock } from "./dock.svelte";
import { sessionOf } from "./store.svelte";
import { secretOf } from "./profiles.svelte";
import { keep } from "./api.keep.svelte";

/** name, value, on */
export type Row = [string, string, boolean];
export interface Check { what: "status" | "text" | "path" | "time" | "header"; key: string; value: string }
export interface ApiSaved {
  method: string; url: string; headers: Row[];
  auth: { kind: "none" | "bearer" | "basic"; token: string; user: string; pass: string };
  body: { kind: "none" | "json" | "text" | "form"; text: string; form: Row[] };
  checks: Check[]; follow: boolean; any_cert: boolean; cookies: boolean; timeout_s: number;
}
export const METHODS = ["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS"];
export const blank = (): ApiSaved => ({ method: "GET", url: "", headers: [], auth: { kind: "none", token: "", user: "", pass: "" }, body: { kind: "none", text: "", form: [] }, checks: [], follow: true, any_cert: false, cookies: false, timeout_s: 30 });

export interface Past { at: number; name: string; req: ApiSaved; status: number | null; ms: number }
export const api = new (class {
  req = $state<ApiSaved>(blank());
  /** The saved request that is open. */
  id = $state<string | null>(null); name = $state("");
  answer = $state.raw<ApiAnswer | null>(null);
  /** The number of the request that is on its way. */
  waits = $state(0);
  past = $state.raw<Past[]>([]);
})();

/** Old or damaged saves open with what they have. */
export function read(code: string): ApiSaved | null {
  try { const x = JSON.parse(code), b = blank(); return x && typeof x === "object" ? { ...b, ...x, auth: { ...b.auth, ...x.auth }, body: { ...b.body, ...x.body } } : null; } catch { return null; }
}
export function load(req: ApiSaved, id: string | null = null, name = "") { api.req = structuredClone(req); api.id = id; api.name = name; api.answer = null; api.waits = 0; }

export const vars = (): Record<string, string> => Object.fromEntries((app.s.settings.api_vars ?? "").split("\n").map((l) => l.trim()).filter((l) => l && !l.startsWith("#") && l.includes("=")).map((l) => [l.slice(0, l.indexOf("=")).trim(), l.slice(l.indexOf("=") + 1).trim()]));

const b64 = (s: string) => btoa(String.fromCharCode(...new TextEncoder().encode(s)));
/** As it is sent. Throws, in words, when something is missing. */
export function ready(r: ApiSaved): ApiRequest {
  const v = vars();
  const f = (s: string) => s.replace(/\{\{\s*([^{}]+?)\s*\}\}/g, (_, k: string) => { if (!(k in v)) throw `The variable {{${k}}} has no value yet. Add it under Variables.`; return v[k]; });
  let url = f(r.url).trim();
  if (!url) throw "Enter an address first.";
  if (!/^[a-z][a-z0-9+.-]*:\/\//i.test(url)) url = (/^(localhost|127\.|10\.|192\.168\.|\[::1\])/i.test(url) ? "http://" : "https://") + url;
  const headers: [string, string][] = r.headers.filter((h) => h[2] && h[0].trim()).map((h) => [f(h[0]).trim(), f(h[1])]);
  const has = (n: string) => headers.some((h) => h[0].toLowerCase() === n);
  if (r.auth.kind === "bearer" && r.auth.token.trim() && !has("authorization")) headers.push(["Authorization", `Bearer ${f(r.auth.token).trim()}`]);
  if (r.auth.kind === "basic" && !has("authorization")) headers.push(["Authorization", `Basic ${b64(`${f(r.auth.user)}:${f(r.auth.pass)}`)}`]);
  let body: string | null = null;
  if (r.body.kind === "json" || r.body.kind === "text") { body = f(r.body.text); if (!has("content-type")) headers.push(["Content-Type", r.body.kind === "json" ? "application/json" : "text/plain; charset=utf-8"]); }
  if (r.body.kind === "form") { body = new URLSearchParams(r.body.form.filter((x) => x[2] && x[0]).map((x) => [f(x[0]), f(x[1])])).toString(); if (!has("content-type")) headers.push(["Content-Type", "application/x-www-form-urlencoded"]); }
  return { method: r.method.trim().toUpperCase() || "GET", url, headers, body, timeout_s: r.timeout_s, follow: r.follow, any_cert: r.any_cert, cookies: r.cookies };
}

let n = 0;
/** A tab whose traces must not outlive it: nothing of its requests goes to the history. */
function hush(id: string | null): boolean {
  const t = app.s.tabs.find((x) => x.id === id), s = t && sessionOf(app.s, t.session_id);
  return !!s && (s.temporary || !!secretOf(s) || app.s.sessions.some((x) => !!secretOf(x) && (x.id === s.home || x.space?.workspace_id === t.workspace_id)));
}
keep.drop = () => { load(blank()); };
export function go(tab: string | null) {
  let request: ApiRequest;
  try { request = ready(api.req); } catch (e) { api.answer = { error: String(e), ms: 0 }; return; }
  api.waits = ++n; api.answer = null;
  keep.from = hush(tab) ? tab : null;
  send({ cmd: "api_send", id: n, tab, request });
}
export function onAnswer(id: number, tab: string | null, a: ApiAnswer) {
  if (id !== api.waits) return; // given up, or another request was opened meanwhile
  api.waits = 0; api.answer = a;
  if (tab && keep.from === tab) return;
  const req = $state.snapshot(api.req) as ApiSaved;
  api.past = [{ at: Date.now(), name: `${req.method} ${req.url}`, req, status: a.status ?? null, ms: a.ms }, ...api.past].slice(0, 50);
}

/** The value at `data.items[0].id`; undefined = there is none. */
export function at(v: unknown, path: string): unknown {
  for (const k of path.replace(/^\$\.?/, "").replace(/\[["']?(.+?)["']?\]/g, ".$1").split(".").filter(Boolean)) {
    if (v === null || typeof v !== "object" || !Object.hasOwn(v, k)) return undefined;
    v = (v as Record<string, unknown>)[k];
  }
  return v;
}
export const CHECKS: [Check["what"], string][] = [["status", "Status is"], ["time", "Faster than (ms)"], ["text", "Answer contains"], ["path", "Value in the JSON"], ["header", "Header"]];
/** null = passed, else what was found instead. */
export function judge(c: Check, a: ApiAnswer): string | null {
  if (a.error) return a.error;
  const want = c.value.trim();
  switch (c.what) {
    case "status": return String(a.status) === want || (/^[1-5]xx$/i.test(want) && String(a.status)[0] === want[0]) ? null : `it is ${a.status}`;
    case "time": return a.ms < Number(want) ? null : `it took ${Math.round(a.ms)} ms`;
    case "text": return (a.body ?? "").includes(c.value) ? null : "it does not";
    case "header": { const h = a.headers?.find((x) => x[0].toLowerCase() === c.key.trim().toLowerCase()); return !h ? "there is none" : !want || h[1].includes(want) ? null : `it is ${h[1]}`; }
    case "path": {
      let j: unknown; try { j = JSON.parse(a.body ?? ""); } catch { return "the answer is not JSON"; }
      const x = at(j, c.key.trim()), s = typeof x === "string" ? x : JSON.stringify(x);
      return x === undefined ? "there is none" : !want || s === want ? null : `it is ${s.slice(0, 120)}`;
    }
  }
}

// ---- cURL ----
const q = (s: string) => `'${s.replaceAll("'", `'\\''`)}'`;
export function toCurl(r: ApiRequest): string {
  return [`curl ${q(r.url)}`, ...(r.method !== "GET" || r.body !== null ? [`-X ${r.method}`] : []), ...r.headers.map(([k, v]) => `-H ${q(`${k}: ${v}`)}`), ...(r.body !== null ? [`--data-raw ${q(r.body)}`] : []), ...(r.follow ? ["-L"] : []), ...(r.any_cert ? ["-k"] : [])].join(" \\\n  ");
}
export function toFetch(r: ApiRequest): string {
  return `const r = await fetch(${JSON.stringify(r.url)}, ${JSON.stringify({ method: r.method, headers: Object.fromEntries(r.headers), ...(r.body !== null ? { body: r.body } : {}) }, null, 2)});\nconsole.log(r.status, await r.text());`;
}
/** Split a command line as a shell does (bash, and cmd as browsers copy it). */
function words(s: string): string[] {
  if (/\^\r?\n|\^"/.test(s)) s = s.replace(/\^\r?\n/g, " ").replace(/\^(.)/g, "$1");
  const out: string[] = []; let cur = "", inside = false, i = 0;
  for (; i < s.length; i++) {
    const c = s[i];
    if (c === "'" || (c === "$" && s[i + 1] === "'")) {
      const ansi = c === "$"; if (ansi) i++;
      inside = true;
      for (i++; i < s.length && s[i] !== "'"; i++) {
        if (ansi && s[i] === "\\") { const e = s[++i]; if (e === "u") { cur += String.fromCharCode(parseInt(s.slice(i + 1, i + 5), 16)); i += 4; } else cur += ({ n: "\n", r: "\r", t: "\t" } as Record<string, string>)[e] ?? e; } else cur += s[i];
      }
    } else if (c === '"') {
      inside = true;
      for (i++; i < s.length && s[i] !== '"'; i++) cur += s[i] === "\\" && /["\\$`]/.test(s[i + 1] ?? "") ? s[++i] : s[i];
    } else if (c === "\\") { if (s[i + 1] === "\r") i++; if (s[++i] !== "\n") { cur += s[i] ?? ""; inside = true; } }
    else if (/\s/.test(c)) { if (inside || cur) out.push(cur); cur = ""; inside = false; }
    else cur += c;
  }
  if (inside || cur) out.push(cur);
  return out;
}
/** null = not a cURL command. */
export function fromCurl(text: string): ApiSaved | null {
  if (!/^\s*curl(\.exe)?\s/i.test(text)) return null;
  const r = blank(), w = words(text.trim()).slice(1), data: string[] = []; let method = "", get = false;
  r.follow = false;
  const head = (h: string) => { const i = h.indexOf(":"); if (i > 0) r.headers.push([h.slice(0, i).trim(), h.slice(i + 1).trim(), true]); };
  for (let i = 0; i < w.length; i++) {
    let a = w[i], own: string | undefined;
    if (/^--[^=]+=/.test(a)) { own = a.slice(a.indexOf("=") + 1); a = a.slice(0, a.indexOf("=")); } else if (/^-[XHdubAe]./.test(a)) { own = a.slice(2); a = a.slice(0, 2); }
    const val = () => own ?? w[++i] ?? "";
    if (a === "-X" || a === "--request") method = val().toUpperCase();
    else if (a === "-H" || a === "--header") head(val());
    else if (["-d", "--data", "--data-raw", "--data-ascii", "--data-binary"].includes(a)) data.push(val());
    else if (a === "--data-urlencode") { const x = val(), k = x.indexOf("="); data.push(k < 0 ? encodeURIComponent(x) : `${x.slice(0, k + 1)}${encodeURIComponent(x.slice(k + 1))}`); }
    else if (a === "--json") { data.push(val()); head("Content-Type: application/json"); head("Accept: application/json"); }
    else if (a === "-u" || a === "--user") { const [user, ...p] = val().split(":"); r.auth = { kind: "basic", token: "", user, pass: p.join(":") }; }
    else if (a === "-b" || a === "--cookie") head(`Cookie: ${val()}`);
    else if (a === "-A" || a === "--user-agent") head(`User-Agent: ${val()}`);
    else if (a === "-e" || a === "--referer") head(`Referer: ${val()}`);
    else if (a === "-k" || a === "--insecure") r.any_cert = true;
    else if (a === "-L" || a === "--location") r.follow = true;
    else if (a === "-G" || a === "--get") get = true;
    else if (a === "-I" || a === "--head") method = "HEAD";
    else if (a === "--url") r.url = val();
    else if (["-o", "--output", "-m", "--max-time", "--connect-timeout", "-x", "--proxy", "-F", "--form", "--resolve", "-w", "--write-out", "--retry"].includes(a)) val();
    else if (!a.startsWith("-") && !r.url) r.url = a;
  }
  const body = data.join("&"), type = r.headers.find((h) => h[0].toLowerCase() === "content-type")?.[1] ?? "";
  if (get && body) r.url += (r.url.includes("?") ? "&" : "?") + body;
  else if (data.length) {
    if (!type) head("Content-Type: application/x-www-form-urlencoded");
    r.body = { kind: /json/i.test(type) ? "json" : "text", text: body, form: [] };
  }
  r.method = method || (data.length && !get ? "POST" : "GET");
  return r.url ? r : null;
}

/** Open a request the interceptor saw. */
export function fromSeen(d: NetDetail) {
  const skip = /^(:|host$|content-length$|connection$|accept-encoding$|cookie$|sec-)/i, r = blank();
  r.method = d.entry.method; r.url = d.entry.url; r.headers = d.req_headers.filter(([k]) => !skip.test(k)).map(([k, v]) => [k, v, true]);
  r.cookies = d.req_headers.some(([k]) => k.toLowerCase() === "cookie");
  if (d.req_body) r.body = { kind: /json/i.test(d.req_headers.find(([k]) => k.toLowerCase() === "content-type")?.[1] ?? "") ? "json" : "text", text: d.req_body.text, form: [] };
  load(r); openDock("api");
}
