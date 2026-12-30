import { app, activeTab } from "./store.svelte";
import { confirmDialog, toast } from "./ui.svelte";
import { send } from "./ipc.svelte";
import { isLocked } from "./profiles.svelte";
import type { Cmd, Login, LoginAsk, LoginOffer, Msg } from "./types";

// Saved passwords (OD-031, docs/IPC.md). Rust keeps them; here are only addresses and names, and a password for the moment it is shown.
export const logins = $state({
  /** null = not asked for yet. */
  items: null as Login[] | null, error: "",
  offer: null as LoginOffer | null,
  ask: null as LoginAsk | null,
  /** The one password that is shown, and in which entry. */
  shown: null as null | { id: string; password: string },
  /** The dialog for a new or an old entry. */
  edit: null as null | { login?: Login },
  /** Waits for the PIN of the secret profile. */
  pin: null as null | { cmd: Proof; error: string },
});
type Proof = Extract<Cmd, { cmd: "login_reveal" | "login_copy" | "logins_export" }>;
const SHOWN_MS = 30_000;

let asked: Proof | null = null, hide: ReturnType<typeof setTimeout> | undefined;
/** Ask for something that needs a look at who is asking: Windows Hello, or the PIN. */
export function prove(cmd: Proof): void { asked = cmd; send(cmd); }
export function hidePassword(): void { clearTimeout(hide); logins.shown = null; }

let done: ((error: string | null) => void) | null = null;
/** Save an entry. Resolves to what went wrong, or null. */
export function putLogin(cmd: Extract<Cmd, { cmd: "login_put" }>): Promise<string | null> {
  return new Promise((r) => { done = r; send(cmd); });
}

export function onLogin(m: Msg): boolean {
  switch (m.type) {
    case "logins": logins.items = m.items; logins.error = m.error ?? ""; if (logins.shown && !m.items.some((x) => x.id === logins.shown!.id)) hidePassword(); return true;
    case "login_offer": logins.offer = m.items.length ? m : null; return true;
    case "login_ask": logins.ask = m.ask === null ? null : m; return true;
    case "login_revealed":
      logins.pin = null; hidePassword();
      logins.shown = { id: m.login_id, password: m.password };
      hide = setTimeout(hidePassword, SHOWN_MS);
      return true;
    case "login_result": result(m); return true;
    default: return false;
  }
}
function result(m: Extract<Msg, { type: "login_result" }>): void {
  const c = asked;
  if (m.need && c) {
    if (m.need === "pin") logins.pin = { cmd: c, error: m.error ?? "" };
    else confirmDialog({ title: c.cmd === "logins_export" ? "Export the passwords?" : c.cmd === "login_copy" ? "Copy the password?" : "Show the password?", confirm: c.cmd === "logins_export" ? "Export" : c.cmd === "login_copy" ? "Copy" : "Show",
      message: "Windows Hello is not set up on this computer, so Flux cannot check that it is you. Make sure nobody is watching.", onOk: () => prove({ ...c, sure: true }) });
    return;
  }
  if (m.op === "login_put") { done?.(m.ok ? null : m.error || "That did not work."); done = null; return; }
  if (c?.cmd === m.op && m.ok) logins.pin = null;
  if (!m.ok) { if (m.error) toast(m.error, "error"); return; }
  if (m.op === "login_copy") toast("Password copied. The clipboard is emptied in 30 seconds.", "info", undefined, { icon: "copy" });
  if (m.op === "logins_import") toast([[m.added, "added"], [m.updated, "changed"], [m.skipped, "skipped"]].filter(([k]) => k).map(([k, w]) => `${k} ${w}`).join(", ") || "Nothing new in that file", "info", undefined, { title: "Passwords imported", icon: "key" });
  if (m.op === "logins_export") toast("Everyone who opens the file can read the passwords in it. Delete it when you no longer need it.", "info", undefined, { title: "Passwords exported", icon: "key", ms: 9000 });
}

/** The profiles whose passwords can be seen now: "" = the main tabs. */
export const scopes = () => [{ id: "", name: "Main" }, ...app.s.sessions.filter((s) => s.space && !s.space.secret?.disabled && !isLocked(s)).map((s) => ({ id: s.id, name: s.name }))];
export const offerHere = () => (logins.offer && logins.offer.tab_id === activeTab(app.s)?.id ? logins.offer : null);
export const askHere = () => (logins.ask && logins.ask.tab_id === activeTab(app.s)?.id ? logins.ask : null);

/** 20 characters, no two that look the same, at least one of every kind. */
export function makePassword(): string {
  const kinds = ["ABCDEFGHJKLMNPQRSTUVWXYZ", "abcdefghijkmnpqrstuvwxyz", "23456789", "-_.!?+*#"], all = kinds.join("");
  const pick = (from: string) => { const max = 256 - (256 % from.length), b = new Uint8Array(1); do crypto.getRandomValues(b); while (b[0] >= max); return from[b[0] % from.length]; };
  for (;;) {
    const p = Array.from({ length: 20 }, () => pick(all)).join("");
    if (kinds.every((k) => [...p].some((c) => k.includes(c)))) return p;
  }
}
