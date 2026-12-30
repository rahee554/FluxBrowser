// Liquid glass for something that floats: a lens that bends what lies under it along the rim, and leaves the middle clear.
// An SVG displacement map, made for the size of the element. Red moves sideways, blue up and down; grey stays where it is.
const RIM = 9, BEND = 46;
let made = 0;

function map(w: number, h: number, r: number): string {
  const box = `x="0" y="0" width="${w}" height="${h}" rx="${r}"`;
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${w} ${h}"><defs><linearGradient id="x" x1="1" y1="0" x2="0" y2="0"><stop offset="0" stop-color="#000"/><stop offset="1" stop-color="red"/></linearGradient><linearGradient id="y" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#000"/><stop offset="1" stop-color="blue"/></linearGradient></defs><rect width="${w}" height="${h}"/><rect ${box} fill="url(#x)"/><rect ${box} fill="url(#y)" style="mix-blend-mode:difference"/><rect x="${RIM}" y="${RIM}" width="${Math.max(0, w - 2 * RIM)}" height="${Math.max(0, h - 2 * RIM)}" rx="${r}" fill="#808080" fill-opacity=".94" style="filter:blur(7px)"/></svg>`;
  return "data:image/svg+xml," + encodeURIComponent(svg);
}

/** Svelte action: sets `--lens` on the element. The style decides whether it is used (only with Settings.glass). */
export function lens(el: HTMLElement) {
  const id = `lens${++made}`, ns = "http://www.w3.org/2000/svg";
  const svg = document.createElementNS(ns, "svg");
  svg.setAttribute("aria-hidden", "true");
  svg.style.cssText = "position:absolute;width:0;height:0";
  let was = "";
  const fit = () => {
    const w = el.offsetWidth, h = el.offsetHeight, key = `${w}x${h}`;
    if (!w || !h || key === was || !document.documentElement.hasAttribute("data-glass")) return;
    was = key;
    svg.innerHTML = `<filter id="${id}" color-interpolation-filters="sRGB" x="0" y="0" width="100%" height="100%"><feImage href="${map(w, h, parseFloat(getComputedStyle(el).borderTopLeftRadius) || 0)}" x="0" y="0" width="${w}" height="${h}" preserveAspectRatio="none" result="m"/><feDisplacementMap in="SourceGraphic" in2="m" scale="${-BEND}" xChannelSelector="R" yChannelSelector="B"/></filter>`;
    el.style.setProperty("--lens", `url(#${id})`);
  };
  document.body.append(svg);
  const size = new ResizeObserver(fit);
  size.observe(el);
  fit();
  return { destroy() { size.disconnect(); svg.remove(); } };
}
