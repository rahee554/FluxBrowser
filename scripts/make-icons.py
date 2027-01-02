"""Makes the icons in assets/brand from app-icon.svg: app-icon.ico and app-icon-256.png, and file-pdf.ico and
file-svg.ico, which are a page with its kind and the mark in the corner.
Needs Pillow. Run from the repository: python scripts/make-icons.py"""
import re
from pathlib import Path
from PIL import Image, ImageChops, ImageColor, ImageDraw, ImageFont

BRAND = Path(__file__).resolve().parent.parent / "assets" / "brand"
SIZES = [256, 128, 64, 48, 40, 32, 24, 20, 16]
K = 4  # drawn larger, then made smaller


def mark(size):
    """app-icon.svg, or favicon.svg without the arrow where that would blur. They are made of outlines of straight lines,
    in one colour or a gradient from left to right."""
    svg = (BRAND / ("favicon.svg" if size < 26 else "app-icon.svg")).read_text("utf-8")
    fills = {}
    for g in re.findall(r"<linearGradient.*?</linearGradient>", svg):
        ends = [float(re.search(rf'x{i}="([^"]+)"', g)[1]) for i in (1, 2)]
        fills[f"url(#{re.search(r'id="(.)"', g)[1]})"] = (ends, re.findall(r'stop-color="([^"]+)"', g))
    top = float(re.search(r'viewBox="0 (\S+) 256 256"', svg)[1])
    k = 16 if size <= 32 else 1024 // size
    n = size * k
    im = Image.new("RGBA", (n, n))
    for p in re.findall(r"<path[^>]*>", svg):
        cover = Image.new("L", (n, n))
        for ring in re.search(r' d="([^"]+)"', p)[1].split("Z")[:-1]:
            one = Image.new("L", (n, n))
            at = [float(v) for v in re.findall(r"[\d.]+", ring)]
            at = [((x * n / 256), (y - top) * n / 256) for x, y in zip(at[::2], at[1::2])]
            ImageDraw.Draw(one).polygon(at, fill=255)
            cover = ImageChops.difference(cover, one)  # even-odd
        fill = re.search(r' fill="([^"]+)"', p)[1]
        paint = Image.new("RGBA", (n, n), fill if fill[0] == "#" else None)
        if fill in fills:
            (x1, x2), (a, b) = fills[fill][0], [ImageColor.getrgb(c) for c in fills[fill][1]]
            for x in range(n):
                t = min(1, max(0, (x * 256 / n - x1) / (x2 - x1)))
                paint.paste(tuple(round(u + (v - u) * t) for u, v in zip(a, b)) + (255,), (x, 0, x + 1, n))
        clear = re.search(r'fill-opacity="([^"]+)"', p)
        paint.putalpha(cover.point(lambda v: round(v * float(clear[1]))) if clear else cover)
        im.alpha_composite(paint)
    return im.resize((size, size), Image.LANCZOS)


def save(name, all_):
    all_[0].save(BRAND / name, sizes=[(s, s) for s in SIZES], append_images=all_[1:])


def page(size, label, colour):
    n = size * K
    im = Image.new("RGBA", (n, n))
    d = ImageDraw.Draw(im)
    small = size <= 24
    x0, y0, x1, y1 = (round(n * v) for v in (0.14, 0.03, 0.86, 0.97))
    fold, r, line = round(n * 0.2), round(n * 0.05), max(K, round(n * 0.012))
    d.rounded_rectangle((x0, y0, x1, y1), r, fill="#ffffff", outline="#9aa3b2", width=line)
    d.polygon([(x1 - fold, y0 - 1), (x1 + 1, y0 - 1), (x1 + 1, y0 + fold)], fill=(0, 0, 0, 0))
    d.polygon([(x1 - fold, y0), (x1, y0 + fold), (x1 - fold, y0 + fold)], fill="#d5dae3", outline="#9aa3b2", width=line)
    band = (round(n * 0.02), round(n * (0.28 if small else 0.33)), round(n * 0.74), round(n * (0.62 if small else 0.58)))
    d.rounded_rectangle(band, round(n * 0.04), fill=colour)
    if not small:
        f = ImageFont.truetype("seguibl.ttf", round(n * 0.21))
        d.text(((band[0] + band[2]) / 2, (band[1] + band[3]) / 2), label, fill="#ffffff", font=f, anchor="mm")
    m = round(n * (0.56 if small else 0.42))
    im.alpha_composite(mark(m), (n - m, n - m))
    return im.resize((size, size), Image.LANCZOS)


save("app-icon.ico", [mark(s) for s in SIZES])
mark(256).save(BRAND / "app-icon-256.png", optimize=True)
for name, label, colour in [("file-pdf.ico", "PDF", "#d93a34"), ("file-svg.ico", "SVG", "#e08a1e")]:
    save(name, [page(s, label, colour) for s in SIZES])
