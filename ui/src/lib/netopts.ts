import type { Session } from "./types";

// Mirrors Rust proxy validation: http|https|socks5 scheme, host:port, no credentials/path. Empty = none.
export function proxyError(v: string): string | null {
  v = v.trim();
  if (!v) return null;
  const m = /^([a-z0-9]+):\/\/(.*)$/i.exec(v);
  if (!m) return "Use http://host:port, https://host:port or socks5://host:port";
  if (!["http", "https", "socks5"].includes(m[1].toLowerCase())) return "Scheme must be http, https or socks5";
  const rest = m[2];
  if (rest.includes("@")) return "Credentials are not supported";
  if (/[/?#]/.test(rest)) return "No path allowed, only host:port";
  const h = /^(\[[0-9a-f:.]+\]|[^:]+):(\d+)$/i.exec(rest);
  if (!h) return "Expected host:port";
  if (+h[2] < 1 || +h[2] > 65535) return "Port must be 1-65535";
  const host = h[1];
  const ok = host.startsWith("[")
    ? /^\[[0-9a-f:.]+\]$/i.test(host) && host.includes(":")
    : /^[0-9.]+$/.test(host)
      ? /^(\d{1,3}\.){3}\d{1,3}$/.test(host) && host.split(".").every((o) => +o <= 255)
      : host.length <= 253 && host.split(".").every((l) => /^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$/i.test(l));
  return ok ? null : "Invalid host name";
}
export const proxyHost = (p: string) => p.replace(/^[a-z0-9]+:\/\//i, "");

export const UA_PRESETS: { id: string; label: string; ua: string }[] = [
  { id: "default", label: "Default", ua: "" },
  { id: "chrome", label: "Desktop Chrome", ua: "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0.0.0 Safari/537.36" },
  { id: "iphone", label: "iPhone Safari", ua: "Mozilla/5.0 (iPhone; CPU iPhone OS 17_4 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.4 Mobile/15E148 Safari/604.1" },
  { id: "android", label: "Android Chrome", ua: "Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0.0.0 Mobile Safari/537.36" },
  { id: "googlebot", label: "Googlebot", ua: "Mozilla/5.0 (compatible; Googlebot/2.1; +http://www.google.com/bot.html)" },
  { id: "custom", label: "Custom", ua: "" },
];
export const uaPresetOf = (ua: string) => (!ua ? "default" : UA_PRESETS.find((p) => p.ua === ua)?.id ?? "custom");

export const netTip = (x: Session) =>
  [x.user_agent && "Custom User-Agent", x.proxy && `Proxy ${proxyHost(x.proxy)}`].filter(Boolean).join(" · ");
