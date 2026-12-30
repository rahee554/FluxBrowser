// What the API panel holds of a private or secret tab goes with that tab. Apart from api.svelte.ts, so that the start
// of Flux does not load the panel.
type Keep = { from: string | null; drop: () => void };
export const keep: Keep = { from: null, drop: () => {} };
/** `open`: the tabs that are there and not locked. */
export function dropApi(open: Set<string>) {
  if (keep.from && !open.has(keep.from)) { keep.from = null; keep.drop(); }
}
