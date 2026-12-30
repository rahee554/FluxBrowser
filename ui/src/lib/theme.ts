// Accent colour (Settings.accent). Any colour the user picks is made darker for the light theme and lighter for the
// dark one until text and icons in it are readable, and the window's own surfaces take a light tint of it.
export const ACCENTS: [string, string][] = [["default", "Colour of the profile"], ["#4f7fe0", "Blue"], ["#7c5cdb", "Violet"], ["#c2478f", "Pink"], ["#c9503c", "Red"], ["#b06f12", "Amber"], ["#3c8a4c", "Green"], ["#1f8580", "Teal"], ["#6b7482", "Grey"]];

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
const TINT: [string, string, string, number][] = [["--bg", "#e9e9ed", "#121316", 7], ["--surface", "#ffffff", "#1f2025", 3], ["--surface-2", "#ececef", "#2a2b30", 8], ["--surface-3", "#e1e1e6", "#34363c", 10], ["--raised", "#ffffff", "#25262b", 3], ["--border", "#dcdce1", "#303238", 10], ["--border-strong", "#c6c6cd", "#44464e", 12]];

export function applyAccent(accent = "default", root = document.documentElement) {
  const st = root.style, own = /^#[0-9a-f]{6}$/i.test(accent);
  if (!own) { for (const p of ["--accent", "--accent-soft", ...TINT.map(([n]) => n)]) st.removeProperty(p); return; }
  const c = rgb(accent), light = hex(readable(c, rgb("#e4e4ea"), 0)), dark = hex(readable(c, rgb("#34363c"), 255));
  st.setProperty("--accent", `light-dark(${light}, ${dark})`);
  st.setProperty("--accent-soft", `light-dark(${light}1f, ${dark}2b)`);
  for (const [n, l, d, k] of TINT) st.setProperty(n, `light-dark(color-mix(in srgb, ${accent} ${k}%, ${l}), color-mix(in srgb, ${dark} ${Math.round(k * 0.7)}%, ${d}))`);
}
