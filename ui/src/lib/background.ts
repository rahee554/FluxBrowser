// Backgrounds of the new tab page (Settings.page_background, docs/IPC.md). Wallpapers are drawn here as small SVGs,
// so they cost no download and stay sharp at any size.
export interface Background { css: string; tone?: "light" | "dark" } // tone = colour scheme of the text on it; absent = follows the theme

export const GRADIENTS: [string, string][] = [["slate", "Slate"], ["ocean", "Ocean"], ["forest", "Forest"], ["aurora", "Aurora"], ["violet", "Violet"], ["sunset", "Sunset"]];
const GRAD: Record<string, string> = {
  sunset: "linear-gradient(160deg, light-dark(#fff1e6, #2a1a1c), light-dark(#ffd2c9, #4a2435))",
  ocean: "linear-gradient(160deg, light-dark(#e6f3fb, #10202c), light-dark(#bfdef5, #163a5a))",
  forest: "linear-gradient(160deg, light-dark(#eaf5ea, #142018), light-dark(#c4e2ca, #1d3f2a))",
  slate: "linear-gradient(160deg, light-dark(#eef0f4, #181b21), light-dark(#d2d8e3, #2b323f))",
  aurora: "linear-gradient(150deg, light-dark(#dcf6ee, #0f2a26), light-dark(#dfe0fb, #242a52) 60%, light-dark(#f0dcf4, #3c2450))",
  violet: "linear-gradient(160deg, light-dark(#f3edfb, #1d1729), light-dark(#d9c9f5, #382857))",
};
export const COLOURS = ["#1f2430", "#26364d", "#1f3d38", "#4a2b3a", "#e8ecf4", "#e3efe6", "#f6eadf", "#f1e6f4"];
export const WALLPAPERS: [string, string][] = [["dunes", "Dunes"], ["peaks", "Peaks"], ["waves", "Waves"], ["night", "Night"], ["mesh", "Glow"], ["paper", "Contours"]];

/** Moving wallpapers (live.ts). The picture here stands in for them in the lists and until the first frame. */
export const LIVE: [string, string][] = [["liquid", "Liquid glass"], ["aurora", "Aurora"], ["silk", "Silk"], ["stars", "Starfield"], ["tide", "Tide"], ["bokeh", "Lights"]];
const STILL: Record<string, string> = {
  liquid: "radial-gradient(60% 80% at 20% 20%, #5b3ddb, transparent), radial-gradient(70% 70% at 85% 30%, #2e80ff, transparent), radial-gradient(60% 60% at 60% 95%, #1accfa, transparent), #1a144d",
  aurora: "linear-gradient(175deg, #040814 20%, #4a37a0 42%, #17a878 62%, #04121c 78%)",
  silk: "linear-gradient(130deg, #2a0d38, #c8407f 45%, #f58d66 60%, #5c1a4d)",
  stars: "radial-gradient(1px 1px at 20% 30%, #fff, transparent), radial-gradient(1px 1px at 70% 20%, #fff, transparent), radial-gradient(1.5px 1.5px at 45% 65%, #fff, transparent), radial-gradient(1px 1px at 85% 75%, #fff, transparent), linear-gradient(150deg, #05050f, #11142e)",
  tide: "linear-gradient(180deg, #0a2036, #14505f 35%, #1f8094 55%, #0a3c50 75%, #031a2c)",
  bokeh: "radial-gradient(22% 34% at 25% 35%, #fa8c5966 90%, transparent), radial-gradient(18% 28% at 65% 60%, #8c59ff66 90%, transparent), radial-gradient(14% 22% at 85% 25%, #33b3ff66 90%, transparent), #1a0f33",
};

/** A soft ridge line across a 1600x900 picture, closed at the bottom. Same numbers in, same picture out. */
function ridge(y: number, amp: number, len: number, phase: number, rough = 0): string {
  let d = "", px = 0, py = 0;
  for (let x = 0; x <= 1600; x += 40) {
    const v = y + Math.sin(x / len + phase) * amp + Math.sin((x / len) * 2.3 + phase * 1.7) * amp * 0.4 + (rough ? Math.sin(x * 0.37 + phase * 9) * rough : 0);
    if (!x) d = `M0 900V${v.toFixed(1)}`;
    else d += rough ? `L${x} ${v.toFixed(1)}` : `Q${px} ${py.toFixed(1)} ${(px + x) / 2} ${((py + v) / 2).toFixed(1)}`;
    px = x; py = v;
  }
  return `${d}L1600 ${py.toFixed(1)}V900z`;
}
const layers = (fills: string[], y0: number, dy: number, amp: number, len: number, rough = 0) =>
  fills.map((f, i) => `<path fill="${f}" d="${ridge(y0 + i * dy, amp, len * (1 + i * 0.22), i * 2.1 + 0.6, rough * (1 - i / (fills.length + 1)))}"/>`).join("");
const sky = (stops: [number, string][]) => `<defs><linearGradient id="s" x2="0" y2="1">${stops.map(([o, c]) => `<stop offset="${o}" stop-color="${c}"/>`).join("")}</linearGradient></defs><path fill="url(#s)" d="M0 0h1600v900H0z"/>`;

const DRAW: Record<string, () => string> = {
  dunes: () => sky([[0, "#f7c9a0"], [0.55, "#f3a683"], [1, "#d9775f"]]) + `<circle cx="1130" cy="330" r="92" fill="#fff1d6" opacity=".9"/>` + layers(["#e58f69", "#cf7254", "#a95347", "#7c3c3d", "#512a32"], 470, 92, 46, 250),
  peaks: () => sky([[0, "#a9c6e4"], [0.6, "#dfe9f2"]]) + layers(["#b7cbdf", "#8facc9", "#6488ad", "#3f658c", "#264566", "#152b44"], 380, 84, 62, 120, 26),
  waves: () => sky([[0, "#0c2f3f"], [1, "#0a5364"]]) + layers(["#0f5a69", "#137080", "#1b8a95", "#36a5a6", "#6cc3b8"], 360, 112, 58, 190),
  night: () => {
    let stars = "";
    for (let i = 0, a = 7; i < 130; i++) { a = (a * 16807) % 2147483647; const x = a % 1600; a = (a * 16807) % 2147483647; const y = a % 620; stars += `<circle cx="${x}" cy="${y}" r="${(0.6 + (a % 13) / 11).toFixed(1)}" opacity="${(0.25 + (a % 7) / 10).toFixed(2)}"/>`; }
    return sky([[0, "#0a0f24"], [0.7, "#1d2a55"], [1, "#3b3f78"]]) + `<g fill="#fff">${stars}</g><circle cx="1240" cy="190" r="46" fill="#f3efdf"/><circle cx="1222" cy="178" r="42" fill="#101833"/>` + layers(["#161f45", "#0f1735", "#090e23"], 640, 82, 40, 150, 14);
  },
  paper: () => {
    let rings = "";
    for (const [cx, cy, n, k] of [[360, 300, 11, 0], [1220, 620, 13, 2], [1050, 120, 6, 4]]) {
      for (let r = 1; r <= n; r++) {
        let d = "";
        for (let i = 0; i <= 48; i++) { const a = (i / 48) * Math.PI * 2, q = r * 34 * (1 + 0.16 * Math.sin(a * 3 + k + r * 0.18) + 0.08 * Math.sin(a * 5 + k)); d += `${i ? "L" : "M"}${(cx + Math.cos(a) * q * 1.35).toFixed(1)} ${(cy + Math.sin(a) * q).toFixed(1)}`; }
        rings += `<path d="${d}z"/>`;
      }
    }
    return `<path fill="#f4f1ea" d="M0 0h1600v900H0z"/><g fill="none" stroke="#c9bfa9" stroke-width="1.6" stroke-linejoin="round">${rings}</g>`;
  },
};
const TONE: Record<string, "light" | "dark"> = { dunes: "dark", peaks: "light", waves: "dark", night: "dark", mesh: "dark", paper: "light" };
const drawn = new Map<string, string>();
function wallpaper(name: string): string | undefined {
  if (name === "mesh") return "radial-gradient(60% 70% at 15% 15%, #5a4bd1, transparent), radial-gradient(55% 65% at 85% 20%, #c2478f, transparent), radial-gradient(70% 70% at 70% 90%, #e2795a, transparent), radial-gradient(60% 60% at 20% 90%, #1f7fa8, transparent), #2a2352";
  if (!DRAW[name]) return undefined;
  let css = drawn.get(name);
  if (!css) {
    css = `center / cover no-repeat url("data:image/svg+xml,${encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1600 900" preserveAspectRatio="xMidYMax slice">${DRAW[name]()}</svg>`)}")`;
    drawn.set(name, css);
  }
  return css;
}
const luma = (hex: string) => { const n = parseInt(hex.slice(1), 16); return (0.299 * (n >> 16) + 0.587 * ((n >> 8) & 255) + 0.114 * (n & 255)) / 255; };
const mix = (a: string, b: string) => "#" + [1, 3, 5].map((i) => Math.round((parseInt(a.slice(i, i + 2), 16) + parseInt(b.slice(i, i + 2), 16)) / 2).toString(16).padStart(2, "0")).join("");
const toneOf = (hex: string) => (luma(hex) > 0.45 ? "light" : "dark") as "light" | "dark";

/** Undefined = the plain theme background. */
export function background(v = "theme", rev = 0): Background | undefined {
  if (v === "image") return { css: `center / cover no-repeat url("/background/${rev}")`, tone: "dark" };
  if (v.startsWith("#")) return { css: v, tone: toneOf(v) };
  if (v.startsWith("live:")) { const css = STILL[v.slice(5)]; return css ? { css, tone: "dark" } : undefined; }
  if (v.startsWith("wall:")) { const css = wallpaper(v.slice(5)); return css ? { css, tone: TONE[v.slice(5)] } : undefined; }
  if (v.startsWith("grad:#")) { const [a, b] = v.slice(5).split(","); return b ? { css: `linear-gradient(150deg, ${a}, ${b})`, tone: toneOf(mix(a, b)) } : undefined; }
  if (v.startsWith("grad:")) { const css = GRAD[v.slice(5)]; return css ? { css } : undefined; }
}
