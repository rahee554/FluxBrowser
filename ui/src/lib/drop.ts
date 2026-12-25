/** Internal tab drags carry this MIME so they never look like external URL drops. */
export const TAB_MIME = "application/x-flux-tab";

/** Accept http(s)/about URLs or plain search text; reject javascript:/data:/file:/etc. Returns null if unusable. */
export function safeDrop(raw: string): string | null {
  const s = raw.trim().split(/\r?\n/).find((l) => l.trim() && !l.startsWith("#"))?.trim() ?? "";
  if (!s || s.length > 2048) return null;
  // "host:8080" is address text, not a scheme.
  if (/^[a-z][a-z0-9+.-]*:/i.test(s) && !/^[a-z0-9.-]+:\d+(\/|$)/i.test(s)) return /^(https?|about):/i.test(s) ? s : null;
  return s;
}

/** True if the drag may carry a URL/text from outside (not an internal tab drag). */
export const isUrlDrag = (e: DragEvent) => {
  const t = e.dataTransfer?.types ?? [];
  return !t.includes(TAB_MIME) && (t.includes("text/uri-list") || t.includes("text/plain") || t.includes("text/x-moz-url"));
};

export function dropUrl(e: DragEvent): string | null {
  const d = e.dataTransfer;
  return d ? safeDrop(d.getData("text/uri-list") || d.getData("text/plain")) : null;
}

/** Fill a drag with the URL as uri-list + plain text. */
export function urlDrag(e: DragEvent, url: string) {
  if (!url || !e.dataTransfer) return;
  e.dataTransfer.setData("text/uri-list", url);
  e.dataTransfer.setData("text/plain", url);
  e.dataTransfer.effectAllowed = "copyLink";
}
