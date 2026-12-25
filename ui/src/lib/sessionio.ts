import { send } from "./ipc.svelte";
import { ui, type MenuItem } from "./ui.svelte";
import { dev, feat } from "./edition";
import type { CookieFormat, Msg, Session } from "./types";

type Filters = { name: string; extensions: string[] }[];
let pending: { purpose: "export" | "import"; cb: (path: string) => void } | null = null;

/** Ask Rust for a native save/open dialog; `cb` runs with the chosen path (never on cancel). */
export function pickFile(purpose: "export" | "import", filters: Filters, cb: (path: string) => void) {
  pending = { purpose, cb };
  send({ cmd: "pick_file", purpose, filters });
}
export function onFilePicked(m: Extract<Msg, { type: "file_picked" }>) {
  const p = pending;
  pending = null;
  if (p && p.purpose === m.purpose && m.path) p.cb(m.path);
}

export const SESSION_FILTER: Filters = [{ name: "Flux session", extensions: ["flux-session", "dotlane-session"] }];
export const importSession = () => pickFile("import", SESSION_FILTER, (path) => (ui.sessionIO = { mode: "import", path }));

const cookieFilters = (f: CookieFormat): Filters => [f === "json" ? { name: "Cookies (JSON)", extensions: ["json"] } : { name: "cookies.txt", extensions: ["txt"] }];
export const exportCookies = (session_id: string, format: CookieFormat) =>
  pickFile("export", cookieFilters(format), (path) => send({ cmd: "cookies_export", session_id, format, path }));
export const importCookies = (session_id: string) =>
  pickFile("import", [{ name: "Cookies", extensions: ["txt", "json"] }], (path) =>
    send({ cmd: "cookies_import", session_id, format: /\.json$/i.test(path) ? "json" : "netscape", path }));

/** The per-session "more" menu in the sidebar. */
export const sessionMenu = (x: Session): MenuItem[] => [
  { label: "Session settings…", icon: "sliders", run: () => (ui.sessionEdit = x.id) },
  { sep: true },
  { label: dev.on ? "Export session…" : "Back up account (encrypted)…", icon: "download", run: () => (ui.sessionIO = { mode: "export", id: x.id }) },
  ...(feat("cookie_tools") ? [
    { label: "Export cookies (cookies.txt)…", run: () => exportCookies(x.id, "netscape") },
    { label: "Export cookies (JSON)…", run: () => exportCookies(x.id, "json") },
    { label: "Import cookies…", icon: "upload", run: () => importCookies(x.id) },
  ] : []),
];
