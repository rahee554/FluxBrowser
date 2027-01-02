// Accent colour (Settings.accent). Any colour the user picks is made darker for the light theme and lighter for the
// dark one until text and icons in it are readable, and the window's own surfaces take a light tint of it.
export const ACCENTS: [string, string][] = [["default", "Colour of the profile"], ["#4f7fe0", "Blue"], ["#8b5cf6", "Violet"], ["#e5408f", "Pink"], ["#e5303c", "Red"], ["#25a854", "Green"], ["#6b7482", "Grey"]];

const rgb = (h: string) => [1, 3, 5].map((i) => parseInt(h.slice(i, i + 2), 16));
const hex = (c: number[]) => "#" + c.map((v) => Math.round(v).toString(16).padStart(2, "0")).join("");
const lum = (c: number[]) => { const [r, g, b] = c.map((v) => { const x = v / 255; return x <= 0.03928 ? x / 12.92 : ((x + 0.055) / 1.055) ** 2.4; }); return 0.2126 * r + 0.7152 * g + 0.0722 * b; };
const contrast = (a: number[], b: number[]) => { const [x, y] = [lum(a), lum(b)].sort((p, q) => q - p); return (x + 0.05) / (y + 0.05); };
/** Black or white, whichever is easier to read on this colour. */
export const onColour = (h: string) => (/^#[0-9a-f]{6}$/i.test(h) && contrast(rgb(h), [255, 255, 255]) < 3.6 ? "#16171b" : "#fff");
/** Move `c` towards `to` until it reaches 4.8:1 on `on`. */
function readable(c: number[], on: number[], to: number): number[] {
  for (let i = 0; i < 40 && contrast(c, on) < 4.8; i++) c = c.map((v) => v + (to - v) * 0.06);
  return c;
}
const TINT: [string, string, number][] = [["bg", "#e9e9ed", 7], ["surface", "#ffffff", 3], ["surface-2", "#ececef", 8], ["surface-3", "#e1e1e6", 10], ["raised", "#ffffff", 3], ["border", "#dcdce1", 10], ["border-strong", "#c6c6cd", 12]];
/** How much of that tint the dark surfaces take. Black stays black. */
const DARK_TINT: Record<string, number> = { grey: 0.6, dark: 0.35, black: 0 };

export function applyAccent(accent = "default", shade = "dark", root = document.documentElement) {
  const st = root.style, own = /^#[0-9a-f]{6}$/i.test(accent);
  if (!own) { for (const p of ["--accent", "--accent-soft", ...TINT.map(([n]) => `--${n}`)]) st.removeProperty(p); return; }
  const c = rgb(accent), light = hex(readable(c, rgb("#e4e4ea"), 0)), dark = hex(readable(c, rgb("#383a41"), 255));
  st.setProperty("--accent", `light-dark(${light}, ${dark})`);
  st.setProperty("--accent-soft", `light-dark(${light}1f, ${dark}2b)`);
  for (const [n, l, k] of TINT) st.setProperty(`--${n}`, `light-dark(color-mix(in srgb, ${accent} ${k}%, ${l}), color-mix(in srgb, ${dark} ${(k * (DARK_TINT[shade] ?? 0)).toFixed(1)}%, var(--d-${n})))`);
}

// ---- the mark in the colour of the user (`recolour` in apps/desktop/src/brand.rs does the same for the icon files) ----
function hsl(c: number[]): number[] {
  const [r, g, b] = c.map((v) => v / 255), hi = Math.max(r, g, b), lo = Math.min(r, g, b), d = hi - lo, l = (hi + lo) / 2;
  if (d < 1e-5) return [0, 0, l];
  const h = hi === r ? ((g - b) / d + 6) % 6 : hi === g ? (b - r) / d + 2 : (r - g) / d + 4;
  return [h * 60, d / (1 - Math.abs(2 * l - 1)), l];
}
function fromHsl([h, s, l]: number[]): number[] {
  const a = s * Math.min(l, 1 - l);
  return [0, 8, 4].map((n) => { const k = (n + h / 30) % 12; return 255 * (l - a * Math.max(-1, Math.min(k - 3, 9 - k, 1))); });
}
/** A colour of the orange mark, turned to `to` ("#rrggbb"). */
export function recolour(from: string, to: string): string {
  if (!/^#[0-9a-f]{6}$/i.test(to)) return from;
  const [h, s] = hsl(rgb(to)), c = rgb(from), [h0, s0, l0] = hsl(c), d = h0 - 21;
  // The light parts of a blue mark go towards the sky; blue and violet get most of the brightness of the orange, the others a
  // little. Green is strong enough as it is. Red and pink stay clear of orange.
  const [hue, share] = h >= 180 && h < 250 ? [h - 12 - d, 0.75] : h >= 250 && h < 300 ? [h + d, 0.75] : h >= 80 && h < 180 ? [h + d, 0] : h >= 10 && h < 80 ? [h + d, 0.3] : [h + d * 0.5, 0.3];
  const more = h >= 80 && h < 180 ? 0.95 : 1.25, at = (l: number) => fromHsl([(hue + 360) % 360, Math.min(1, s0 * s * more), l]);
  let lo = l0, hi = 1;
  for (let i = 0; i < 12; i++) { const m = (lo + hi) / 2; if (lum(at(m)) < lum(c)) lo = m; else hi = m; }
  return hex(at(l0 + (lo - l0) * share));
}
