//! Before and after, and the speed report (docs/MCP.md, OD-033). Both load a page, let the engine say what it measured
//! (`page_measure.js`, `page_check.js`), and turn that into a few sentences. The first picture stays in memory.
use crate::pagectl::{self as pc, Page};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Mutex,
    time::Duration,
};

const MEASURE_JS: &str = include_str!("page_measure.js");
const CHECK_JS: &str = include_str!("app/page_check.js");
/// Side of a tile that counts as changed or not (px).
const TILE: usize = 16;
/// Pictures of a page end here.
const MAX_H: f64 = 6000.0;
const MAX_W: f64 = 2000.0;
/// First pictures that are kept, over all tabs.
const KEEP: usize = 12;
/// What they may take together: the oldest go first.
const MAX_BYTES: usize = 120 << 20;
const MAX_REGIONS: usize = 10;

#[derive(Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    /// Remember the page as it is now.
    Before,
    /// Say what is different from then.
    After,
    Forget,
}

/// A decoded picture, 3 bytes for each pixel.
#[derive(Clone, PartialEq, Debug)]
pub struct Pic {
    w: usize,
    h: usize,
    px: Vec<u8>,
}

struct Seen {
    owner: String,
    tab: String,
    at: i64,
    pic: Pic,
    /// Tiles that move by themselves.
    moving: Tiles,
    page: Value,
    errors: BTreeSet<String>,
}

static BEFORE: Mutex<Vec<Seen>> = Mutex::new(Vec::new());

fn before() -> std::sync::MutexGuard<'static, Vec<Seen>> {
    BEFORE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Forget the pictures of tabs that are gone.
pub fn retain(live: impl Fn(&str) -> bool) {
    before().retain(|s| live(&s.tab));
}

/// Agent control was switched off: the first pictures of agents go, those of `user` stay.
pub fn retain_owner(user: &str) {
    before().retain(|s| s.owner == user);
}

fn b64(s: &str) -> Result<Vec<u8>, String> {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD
        .decode(s)
        .map_err(|_| "bad picture".into())
}

impl Pic {
    fn read(bytes: &[u8]) -> Result<Pic, String> {
        let bad = |_| "the picture could not be read".to_string();
        let mut d = png::Decoder::new(std::io::Cursor::new(bytes));
        d.set_transformations(png::Transformations::normalize_to_color8());
        let mut r = d.read_info().map_err(bad)?;
        let mut buf = vec![0; r.output_buffer_size().ok_or("the picture is too large")?];
        let i = r.next_frame(&mut buf).map_err(bad)?;
        let step = i.color_type.samples();
        let (w, h) = (i.width as usize, i.height as usize);
        let mut px = Vec::with_capacity(w * h * 3);
        for p in buf[..i.buffer_size()].chunks_exact(step) {
            px.extend_from_slice(&if step >= 3 {
                [p[0], p[1], p[2]]
            } else {
                [p[0]; 3]
            });
        }
        Ok(Pic { w, h, px })
    }

    fn png(&self) -> Result<String, String> {
        use base64::Engine;
        let mut out = vec![];
        let mut e = png::Encoder::new(&mut out, self.w as u32, self.h as u32);
        e.set_color(png::ColorType::Rgb);
        e.set_compression(png::Compression::Fast);
        e.write_header()
            .and_then(|mut w| w.write_image_data(&self.px))
            .map_err(|_| "the picture could not be made")?;
        Ok(base64::engine::general_purpose::STANDARD.encode(out))
    }

    fn row(&self, y: usize) -> &[u8] {
        &self.px[y * self.w * 3..(y + 1) * self.w * 3]
    }

    /// Paint the frame of a region, `t` px wide.
    fn frame(&mut self, r: &Region, t: usize) {
        let (x1, y1) = ((r.x + r.w).min(self.w), (r.y + r.h).min(self.h));
        for y in r.y..y1 {
            for x in r.x..x1 {
                if y < r.y + t || y + t >= y1 || x < r.x + t || x + t >= x1 {
                    let i = (y * self.w + x) * 3;
                    self.px[i..i + 3].copy_from_slice(&[0xf2, 0x6b, 0x21]);
                }
            }
        }
    }

    /// Smaller by a whole number, so that it fits.
    fn fit(self, w: usize, h: usize) -> Pic {
        let k = self.w.div_ceil(w).max(self.h.div_ceil(h)).max(1);
        if k == 1 {
            return self;
        }
        let (nw, nh) = ((self.w / k).max(1), (self.h / k).max(1));
        let mut px = Vec::with_capacity(nw * nh * 3);
        for y in 0..nh {
            for x in 0..nw {
                for c in 0..3 {
                    let mut sum = 0u32;
                    let mut n = 0;
                    for dy in 0..k.min(self.h - y * k) {
                        for dx in 0..k.min(self.w - x * k) {
                            sum += self.px[((y * k + dy) * self.w + x * k + dx) * 3 + c] as u32;
                            n += 1;
                        }
                    }
                    px.push((sum / n.max(1)) as u8);
                }
            }
        }
        Pic { w: nw, h: nh, px }
    }
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Region {
    x: usize,
    y: usize,
    w: usize,
    h: usize,
}

/// Do two pixels look different? Edges of letters are drawn a little differently each time.
fn differs(a: &[u8], b: &[u8]) -> bool {
    a.iter()
        .zip(b)
        .map(|(x, y)| x.abs_diff(*y) as u32)
        .sum::<u32>()
        > 48
}

type Tiles = BTreeSet<(usize, usize)>;

/// A picture and the tiles of it that move by themselves: those never count.
type Shot<'a> = (&'a Pic, &'a Tiles);

/// Tiles of row `ya` of `a` that differ from row `yb` of `b`, with the number of pixels.
fn row_diff(a: Shot, ya: usize, b: Shot, yb: usize) -> Vec<(usize, u32)> {
    let (ra, rb) = (a.0.row(ya), b.0.row(yb));
    let w = a.0.w.min(b.0.w) * 3;
    if ra[..w] == rb[..w] {
        return vec![];
    }
    let step = TILE * 3;
    let tiles = ra[..w].chunks(step).zip(rb[..w].chunks(step)).enumerate();
    tiles
        .filter(|(x, (p, q))| {
            p != q && !a.1.contains(&(*x, ya / TILE)) && !b.1.contains(&(*x, yb / TILE))
        })
        .map(|(x, (p, q))| {
            let n = p.as_chunks::<3>().0.iter().zip(q.as_chunks::<3>().0);
            (x, n.filter(|(p, q)| differs(*p, *q)).count() as u32)
        })
        .filter(|t| t.1 > 0)
        .collect()
}

/// Tiles that differ between rows `ya..` of `a` and `yb..` of `b`, over `rows` rows. Tiles are counted in `b`.
fn tiles(a: Shot, b: Shot, ya: usize, yb: usize, rows: usize) -> Tiles {
    let mut hit: BTreeMap<(usize, usize), u32> = BTreeMap::new();
    for i in 0..rows {
        for (x, n) in row_diff(a, ya + i, b, yb + i) {
            *hit.entry((x, (yb + i) / TILE)).or_default() += n;
        }
    }
    hit.into_iter()
        .filter(|(_, n)| *n >= 3)
        .map(|(t, _)| t)
        .collect()
}

/// The surroundings of what moves: of a clock only the seconds changed while we looked.
fn around(t: &Tiles) -> Tiles {
    let near = |v: usize, n: usize| v.saturating_sub(n)..=v + n;
    t.iter()
        .flat_map(|&(x, y)| near(x, 4).flat_map(move |x| near(y, 1).map(move |y| (x, y))))
        .collect()
}

#[derive(Default)]
struct Diff {
    tiles: Tiles,
    /// (y, px): so much more (or less) page there; what follows is only further down (or up).
    moved: Vec<(usize, i64)>,
}

/// One number for each row, without the tiles that move by themselves.
fn row_marks((p, moving): Shot) -> Vec<u64> {
    let mix = |h: u64, v: u64| (h ^ v).wrapping_mul(0x100000001b3).rotate_left(23);
    (0..p.h)
        .map(|y| {
            let tiles = p.row(y).chunks(TILE * 3).enumerate();
            tiles
                .filter(|(x, _)| !moving.contains(&(*x, y / TILE)))
                .fold(0xcbf29ce484222325, |h, (_, t)| {
                    let (words, rest) = t.as_chunks::<8>();
                    let h = words.iter().fold(h, |h, w| mix(h, u64::from_le_bytes(*w)));
                    rest.iter().fold(h, |h, b| mix(h, *b as u64))
                })
        })
        .collect()
}

/// More changed rows than this are not worth lining up.
const MAX_EDITS: usize = 1600;

/// Stretches of `a` and `b` that are not the same, as (start in a, end in a, start in b, end in b), by the shortest
/// way from one to the other (Myers). `None` = too different.
fn hunks(a: &[u64], b: &[u64]) -> Option<Vec<(usize, usize, usize, usize)>> {
    let (n, m) = (a.len() as i64, b.len() as i64);
    let mid = MAX_EDITS as i64 + 1;
    let mut v = vec![0i64; 2 * mid as usize + 1];
    let mut trace: Vec<Vec<i64>> = vec![];
    let down = |v: &[i64], k: i64, d: i64| {
        let at = |k: i64| v[(k + mid) as usize];
        k == -d || (k != d && at(k - 1) < at(k + 1))
    };
    let mut found = false;
    'all: for d in 0..mid {
        trace.push(v[(mid - d) as usize..=(mid + d) as usize].to_vec());
        for k in (-d..=d).step_by(2) {
            let mut x = match down(&v, k, d) {
                true => v[(k + 1 + mid) as usize],
                false => v[(k - 1 + mid) as usize] + 1,
            };
            while x < n && x - k < m && a[x as usize] == b[(x - k) as usize] {
                x += 1;
            }
            v[(k + mid) as usize] = x;
            if x >= n && x - k >= m {
                found = true;
                break 'all;
            }
        }
    }
    if !found {
        return None;
    }
    // Back along the way, one row at a time.
    let (mut x, mut y) = (n, m);
    let mut out: Vec<(usize, usize, usize, usize)> = vec![];
    for d in (1..trace.len() as i64).rev() {
        let at = |k: i64| match (k + d) as usize {
            i if k >= -d && i < trace[d as usize].len() => trace[d as usize][i],
            _ => 0,
        };
        let k = x - y;
        let from = match k == -d || (k != d && at(k - 1) < at(k + 1)) {
            true => k + 1,
            false => k - 1,
        };
        let (px, py) = (at(from), at(from) - from);
        let (ex, ey) = if from > k { (px, py + 1) } else { (px + 1, py) };
        // Together with the one after it, if hardly anything lies between.
        match out.last_mut().filter(|h| h.0 as i64 - ex < 8) {
            Some(h) => (h.0, h.2) = (px as usize, py as usize),
            None => out.push((px as usize, ex as usize, py as usize, ey as usize)),
        }
        (x, y) = (px, py);
    }
    out.reverse();
    Some(out)
}

/// What is different. A page that got longer somewhere is not different everywhere below.
fn diff(sa: Shot, sb: Shot) -> Diff {
    let (a, b) = (sa.0, sb.0);
    let whole = |y0: usize, y1: usize| -> Tiles {
        (y0 / TILE..y1.div_ceil(TILE))
            .flat_map(|y| (0..b.w.div_ceil(TILE)).map(move |x| (x, y)))
            .collect()
    };
    let all = |tiles| Diff {
        tiles,
        moved: vec![],
    };
    if a.w != b.w {
        return all(whole(0, b.h));
    }
    let flat = (a.h == b.h).then(|| tiles(sa, sb, 0, 0, a.h));
    if flat.as_ref().is_some_and(Tiles::is_empty) {
        return Diff::default();
    }
    // Something can have moved in one of the pictures only: then it is left out of both.
    let l = hunks(&row_marks(sa), &row_marks(sb)).or_else(|| {
        let both: Tiles = sa.1.union(sb.1).copied().collect();
        hunks(&row_marks((a, &both)), &row_marks((b, &both)))
    });
    let Some(l) = l else {
        return all(flat.unwrap_or_else(|| whole(0, b.h)));
    };
    let mut d = Diff::default();
    for (a0, a1, b0, b1) in l {
        let both = (a1 - a0).min(b1 - b0);
        d.tiles.extend(tiles(sa, sb, a0, b0, both));
        if b1 - b0 > both {
            d.tiles.extend(whole(b0 + both, b1));
        }
        let more = (b1 - b0) as i64 - (a1 - a0) as i64;
        if more != 0 {
            d.moved.push((b0, more));
            if more < 0 {
                // Something is gone: show where it was.
                let y = b0.min(b.h.saturating_sub(1));
                d.tiles.extend(whole(y, y + 1));
            }
        }
    }
    match flat {
        Some(f) if f.len() <= d.tiles.len() => all(f),
        _ => d,
    }
}

/// Neighbouring tiles become one region, with room for a gap of one tile.
fn regions(tiles: &Tiles, w: usize, h: usize) -> Vec<Region> {
    let mut left = tiles.clone();
    let mut out = vec![];
    while let Some(start) = left.pop_first() {
        let (mut x0, mut y0, mut x1, mut y1) = (start.0, start.1, start.0, start.1);
        let mut todo = vec![start];
        while let Some((x, y)) = todo.pop() {
            (x0, x1, y0, y1) = (x0.min(x), x1.max(x), y0.min(y), y1.max(y));
            for ny in y.saturating_sub(2)..=y + 2 {
                for nx in x.saturating_sub(2)..=x + 2 {
                    if left.remove(&(nx, ny)) {
                        todo.push((nx, ny));
                    }
                }
            }
        }
        let (x, y) = (x0 * TILE, y0 * TILE);
        out.push(Region {
            x,
            y,
            w: ((x1 + 1) * TILE).min(w).saturating_sub(x),
            h: ((y1 + 1) * TILE).min(h).saturating_sub(y),
        });
    }
    out.sort_by_key(|r| std::cmp::Reverse(r.w * r.h));
    out
}

fn shoot(p: Page, m: &Value) -> Result<Pic, String> {
    let side = |k: &str, max: f64| m[k].as_f64().unwrap_or(1.0).clamp(1.0, max);
    let v = (p.call)(
        "",
        "Page.captureScreenshot",
        json!({"format": "png", "optimizeForSpeed": true, "captureBeyondViewport": true,
               "clip": {"x": 0, "y": 0, "width": side("width", MAX_W), "height": side("height", MAX_H),
                        "scale": m["scale"].as_f64().unwrap_or(1.0).clamp(0.1, 4.0)}}),
    )?;
    Pic::read(&b64(v["data"].as_str().unwrap_or(""))?)
}

/// Load the page again (if asked) and let it come to rest. Gives the time it began.
fn settle(p: Page, reload: bool) -> Result<i64, String> {
    let from = crate::model::now_ms();
    if reload {
        (p.call)("", RELOAD, json!({}))?;
    }
    let r = pc::wait_load(p, Some(30_000), !reload)?;
    if r.starts_with("still loading") {
        return Err("the page is still loading after 30 seconds, so it cannot be measured".into());
    }
    // The largest picture and late requests come after "loaded".
    std::thread::sleep(Duration::from_millis(if reload { 1200 } else { 200 }));
    Ok(from)
}

/// Not DevTools methods: they are answered by the browser (app/netcmd.rs) and never come from outside.
pub const RELOAD: &str = "Flux.reload";
pub const LOOK: &str = "Flux.look";
pub const ERRORS: &str = "Flux.errors";

fn look(p: Page, js: &str) -> Result<Value, String> {
    (p.call)("", LOOK, json!({ "js": js }))
}

fn measure(p: Page) -> Result<Value, String> {
    let mut m = look(p, MEASURE_JS)?;
    if !m["n"].is_object() {
        return Err("this page cannot be measured".into());
    }
    let c = look(p, CHECK_JS).unwrap_or_default();
    m["items"] = c["items"].clone();
    Ok(m)
}

fn errors(p: Page, from: i64) -> BTreeSet<String> {
    let v = (p.call)("", ERRORS, json!({ "from": from })).unwrap_or_default();
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|e| Some(e.as_str()?.lines().next()?.chars().take(300).collect()))
        .collect()
}

pub fn run(p: Page, tab: &str, owner: &str, action: Action, reload: bool) -> Result<Value, String> {
    let mine = |s: &Seen| s.tab == tab && s.owner == owner;
    if action == Action::Forget {
        before().retain(|s| !mine(s));
        return Ok(json!({"text": "forgotten"}));
    }
    if action == Action::After && !before().iter().any(mine) {
        return Err(
            "there is nothing to compare with: use action \"before\" first, then change the page"
                .into(),
        );
    }
    let from = settle(p, reload)?;
    let page = measure(p)?;
    let pic = shoot(p, &page)?;
    std::thread::sleep(Duration::from_millis(350));
    // Whatever changes by itself (a clock, a film) is not a difference.
    let again = shoot(p, &page)?;
    let none = Tiles::new();
    let moving = match (again.w, again.h) == (pic.w, pic.h) {
        true => around(&tiles((&pic, &none), (&again, &none), 0, 0, pic.h)),
        false => Default::default(),
    };
    let errors = errors(p, if reload { from } else { 0 });
    let now = Seen {
        owner: owner.into(),
        tab: tab.into(),
        at: crate::model::now_ms(),
        pic: again,
        moving,
        page,
        errors,
    };
    if action == Action::Before {
        let mut l = before();
        l.retain(|s| !mine(s));
        let all = |l: &[Seen]| l.iter().map(|s| s.pic.px.len()).sum::<usize>();
        while l.len() >= KEEP || (!l.is_empty() && all(&l) + now.pic.px.len() > MAX_BYTES) {
            l.remove(0);
        }
        let text = format!(
            "remembered {} as it is now ({} x {} px). Change it, then compare with action \"after\"",
            now.page["url"].as_str().unwrap_or("the page"),
            now.pic.w,
            now.pic.h
        );
        let v =
            json!({"text": text, "at": now.at, "url": now.page["url"], "numbers": now.page["n"]});
        l.push(now);
        return Ok(v);
    }
    // Taken out while it is compared, so that nobody waits for the lock.
    let old = {
        let mut l = before();
        let i = l.iter().position(mine).ok_or("the first picture is gone")?;
        l.remove(i)
    };
    let r = report(p, &old, now);
    before().push(old);
    r
}

fn report(p: Page, old: &Seen, now: Seen) -> Result<Value, String> {
    let d = diff((&old.pic, &old.moving), (&now.pic, &now.moving));
    let quiet = &d.tiles;
    let all = now.pic.w.div_ceil(TILE) * now.pic.h.div_ceil(TILE);
    let percent = (quiet.len() as f64 / all.max(1) as f64 * 1000.0).round() / 10.0;
    let mut found = regions(quiet, now.pic.w, now.pic.h);
    let more = found.len().saturating_sub(MAX_REGIONS);
    found.truncate(MAX_REGIONS);
    let names = look(p, &format!("({WHERE_JS})({})", json!(found))).unwrap_or_default();
    let regions: Vec<Value> = found
        .iter()
        .enumerate()
        .map(|(i, r)| {
            let mut v = json!(r);
            v["what"] = json!(names[i].as_str().unwrap_or(""));
            v
        })
        .collect();
    let (better, worse) = judge(old, &now);
    let mut text = vec![match regions.len() {
        0 => "Look: the same".to_string(),
        n => format!(
            "Look: {} of the page changed, in {} place(s)",
            if percent < 0.1 {
                "less than 0.1 %".into()
            } else {
                format!("{percent} %")
            },
            n + more
        ),
    }];
    for r in &regions {
        text.push(format!(
            "- {} at {},{} ({} x {} px)",
            r["what"]
                .as_str()
                .filter(|w| !w.is_empty())
                .unwrap_or("something"),
            r["x"],
            r["y"],
            r["w"],
            r["h"]
        ));
    }
    if more > 0 {
        text.push(format!("- and {more} smaller places"));
    }
    for (y, px) in d.moved.iter().filter(|m| m.1.abs() >= 4).take(4) {
        text.push(format!(
            "At y {y} the page is {} px {}; what follows only moved",
            px.abs(),
            if *px > 0 { "longer" } else { "shorter" }
        ));
    }
    if !old.moving.is_empty() || !now.moving.is_empty() {
        text.push("Parts that move by themselves were left out".into());
    }
    if old.page["url"] != now.page["url"] {
        text.push(format!(
            "This is another address: it was {}",
            old.page["url"].as_str().unwrap_or("")
        ));
    }
    for (name, l) in [("Better", &better), ("Worse", &worse)] {
        if !l.is_empty() {
            text.push(format!("{name}:"));
            text.extend(l.iter().map(|x| format!("- {x}")));
        }
    }
    if better.is_empty() && worse.is_empty() {
        text.push("Errors, requests and speed: no real difference".into());
    }
    let mut pic = now.pic;
    let k = pic.w.div_ceil(1200).max(pic.h.div_ceil(2400)).max(1);
    found.iter().for_each(|r| pic.frame(r, 3 * k));
    let picture = match found.is_empty() {
        true => Value::Null,
        false => json!(pic.fit(1200, 2400).png()?),
    };
    Ok(
        json!({"text": text.join("\n"), "changed": !regions.is_empty(), "percent": percent, "regions": regions,
              "better": better, "worse": worse, "picture": picture, "before_at": old.at, "at": now.at, "url": now.page["url"]}),
    )
}

/// The smallest element that holds each region, by name.
const WHERE_JS: &str = r##"(list) => list.map((r) => {
  let best = null, area = Infinity, within = null, most = 0;
  for (const e of document.querySelectorAll("body *")) {
    const b = e.getBoundingClientRect(), x = b.left + scrollX, y = b.top + scrollY, a = b.width * b.height;
    if (a < area && a > 0 && x <= r.x + 16 && y <= r.y + 16 && x + b.width >= r.x + r.w - 16 && y + b.height >= r.y + r.h - 16) { best = e; area = a; }
    if (a > most && x >= r.x - 16 && y >= r.y - 16 && x + b.width <= r.x + r.w + 16 && y + b.height <= r.y + r.h + 16) { within = e; most = a; }
  }
  // Nothing holds it all, or only the page itself does: name the largest thing in it.
  if (within && (!best || best.contains(document.querySelector("main")) || area > 3 * r.w * r.h)) best = within;
  if (!best) return "";
  const cls = typeof best.className === "string" ? best.className.trim().split(/\s+/).filter(Boolean).slice(0, 2).map((c) => "." + c).join("") : "";
  const t = (best.getAttribute("aria-label") || best.innerText || "").trim().replace(/\s+/g, " ").slice(0, 40);
  return best.tagName.toLowerCase() + (best.id ? "#" + best.id : "") + cls + (t ? ` "${t}"` : "");
})"##;

/// (key, name, unit, smallest difference that means something)
const NUMBERS: [(&str, &str, &str, f64); 8] = [
    ("ttfb", "Server answered", "ms", 100.0),
    ("fcp", "First content", "ms", 200.0),
    ("lcp", "Largest content", "ms", 200.0),
    ("blocked", "Page did not react", "ms", 50.0),
    ("cls", "Layout shift", "", 0.05),
    ("bytes", "Downloaded", "KB", 50_000.0),
    ("requests", "Requests", "", 3.0),
    ("nodes", "Elements", "", 200.0),
];

fn number(v: f64, unit: &str) -> String {
    match unit {
        "ms" if v >= 1000.0 => format!("{:.1} s", v / 1000.0),
        "ms" => format!("{v:.0} ms"),
        "KB" if v >= 1e6 => format!("{:.1} MB", v / 1e6),
        "KB" => format!("{:.0} KB", v / 1000.0),
        _ if v.fract() != 0.0 => format!("{v:.2}"),
        _ => format!("{v:.0}"),
    }
}

/// Sentences about what got better and worse. Small differences are chance and are not mentioned.
fn judge(old: &Seen, now: &Seen) -> (Vec<String>, Vec<String>) {
    let (mut better, mut worse) = (vec![], vec![]);
    for e in now.errors.difference(&old.errors).take(8) {
        worse.push(format!("New error: {e}"));
    }
    for e in old.errors.difference(&now.errors).take(8) {
        better.push(format!("This error is gone: {e}"));
    }
    let failed = |s: &Seen| -> BTreeSet<String> {
        list(&s.page["requests"])
            .filter(|r| r["status"].as_u64().is_some_and(|s| s >= 400))
            .map(|r| format!("{} ({})", r["url"].as_str().unwrap_or(""), r["status"]))
            .collect()
    };
    let (a, b) = (failed(old), failed(now));
    worse.extend(
        b.difference(&a)
            .take(8)
            .map(|r| format!("Request fails now: {r}")),
    );
    better.extend(
        a.difference(&b)
            .take(8)
            .map(|r| format!("Request no longer fails: {r}")),
    );
    let items = |s: &Seen| -> BTreeMap<String, u64> {
        list(&s.page["items"])
            .filter_map(|i| Some((i["text"].as_str()?.to_string(), i["count"].as_u64()?)))
            .collect()
    };
    let (a, b) = (items(old), items(now));
    for k in a.keys().chain(b.keys()).collect::<BTreeSet<_>>() {
        let (x, y) = (a.get(k).unwrap_or(&0), b.get(k).unwrap_or(&0));
        if y > x {
            worse.push(format!("{k}: {x} → {y}"));
        } else if y < x {
            better.push(format!("{k}: {x} → {y}"));
        }
    }
    for (k, name, unit, least) in NUMBERS {
        let (Some(x), Some(y)) = (old.page["n"][k].as_f64(), now.page["n"][k].as_f64()) else {
            continue;
        };
        if (x - y).abs() < least || (x - y).abs() < x.min(y) * 0.2 {
            continue;
        }
        let t = format!("{name}: {} → {}", number(x, unit), number(y, unit));
        if y > x { &mut worse } else { &mut better }.push(t);
    }
    (better, worse)
}

fn list(v: &Value) -> impl Iterator<Item = &Value> {
    v.as_array().into_iter().flatten()
}

pub fn speed(p: Page, reload: bool) -> Result<Value, String> {
    settle(p, reload)?;
    let m = measure(p)?;
    let found = slow(&m);
    let n = &m["n"];
    let facts: Vec<Value> = NUMBERS
        .iter()
        .filter_map(|(k, name, unit, _)| {
            let v = n[*k].as_f64()?;
            Some(json!({"label": name, "value": number(v, unit), "level": level(k, v)}))
        })
        .collect();
    let mut text = vec![facts
        .iter()
        .map(|f| {
            format!(
                "{}: {}",
                f["label"].as_str().unwrap_or(""),
                f["value"].as_str().unwrap_or("")
            )
        })
        .collect::<Vec<_>>()
        .join(" · ")];
    match found.is_empty() {
        true => text.push("Nothing slows this page down much".into()),
        false => text.push("What slows it down, worst first:".into()),
    }
    for (i, f) in found.iter().enumerate() {
        text.push(format!("{}. {} ({}). {}", i + 1, f.what, f.cost, f.fix));
        text.extend(f.at.iter().map(|a| format!("   - {a}")));
    }
    Ok(json!({"text": text.join("\n"), "url": m["url"], "facts": facts, "items": found}))
}

fn level(k: &str, v: f64) -> &'static str {
    let (good, bad) = match k {
        "ttfb" => (800.0, 1800.0),
        "fcp" => (1800.0, 3000.0),
        "lcp" => (2500.0, 4000.0),
        "blocked" => (200.0, 600.0),
        "cls" => (0.1, 0.25),
        "nodes" => (1500.0, 3000.0),
        _ => return "info",
    };
    match v {
        v if v <= good => "good",
        v if v <= bad => "warn",
        _ => "bad",
    }
}

#[derive(Serialize, Debug)]
struct Slow {
    what: String,
    /// How much, for people.
    cost: String,
    fix: String,
    /// Which files or elements.
    at: Vec<String>,
    /// For the order: about how many ms it costs.
    #[serde(skip)]
    ms: f64,
}

/// What makes a page slow, worst first.
fn slow(m: &Value) -> Vec<Slow> {
    let n = |k: &str| m["n"][k].as_f64().unwrap_or(0.0);
    let ms = |v: f64| number(v, "ms");
    let kb = |v: f64| number(v, "KB");
    let mut out: Vec<Slow> = vec![];
    let mut add = |ms: f64, what: &str, cost: String, fix: &str, at: Vec<String>| {
        out.push(Slow {
            what: what.into(),
            cost,
            fix: fix.into(),
            at: at.into_iter().take(5).collect(),
            ms,
        })
    };
    let reqs: Vec<&Value> = list(&m["requests"]).collect();
    let url = |r: &Value| r["url"].as_str().unwrap_or("").to_string();
    let num = |r: &Value, k: &str| r[k].as_f64().unwrap_or(0.0);
    if n("ttfb") > 800.0 {
        add(
            n("ttfb"),
            "The server is slow to answer",
            ms(n("ttfb")),
            "Look at the work the server does for this page: slow queries, no cache.",
            vec![],
        );
    }
    let mut stop: Vec<&&Value> = reqs
        .iter()
        .filter(|r| r["blocking"] == true && num(r, "ms") >= 50.0)
        .collect();
    stop.sort_by(|a, b| num(b, "ms").total_cmp(&num(a, "ms")));
    if let Some(worst) = stop.first() {
        let at = stop
            .iter()
            .map(|r| format!("{} ({}, {})", url(r), ms(num(r, "ms")), kb(num(r, "sent"))))
            .collect();
        add(
            num(worst, "ms"),
            "Files hold back the first picture of the page",
            format!("up to {}", ms(num(worst, "ms"))),
            "Give scripts defer or type=module, and load styles that are not needed at once later.",
            at,
        );
    }
    let scripts: Vec<&Value> = list(&m["scripts"])
        .filter(|s| num(s, "ms") >= 50.0)
        .collect();
    if !scripts.is_empty() {
        let sum: f64 = scripts.iter().map(|s| num(s, "ms")).sum();
        let at = scripts
            .iter()
            .map(|s| {
                let f = s["fn"]
                    .as_str()
                    .filter(|f| !f.is_empty())
                    .map(|f| format!(" in {f}"))
                    .unwrap_or_default();
                let l = if num(s, "layout") >= 20.0 {
                    format!(
                        ", {} of it measuring the page after changing it",
                        ms(num(s, "layout"))
                    )
                } else {
                    String::new()
                };
                format!("{}{f} ({}{l})", url(s), ms(num(s, "ms")))
            })
            .collect();
        add(
            sum,
            "Scripts keep the page from reacting",
            ms(sum),
            "Split long work, do it later, or move it to a worker.",
            at,
        );
    }
    if n("lcp") > 2500.0 {
        let l = &m["lcp"];
        let fix = if l["lazy"] == true {
            "It has loading=lazy: remove that, it is seen at once."
        } else if l["url"].as_str().is_some_and(|u| !u.is_empty()) && l["priority"] != "high" {
            "Give this picture fetchpriority=high and a smaller file."
        } else {
            "It waits for the files and scripts above it."
        };
        let at = [&l["what"], &l["url"]]
            .iter()
            .filter_map(|v| v.as_str())
            .filter(|v| !v.is_empty())
            .map(String::from)
            .collect();
        add(
            n("lcp") - 1500.0,
            "The largest part of the page comes late",
            ms(n("lcp")),
            fix,
            at,
        );
    }
    if n("cls") > 0.1 {
        let at = list(&m["moved"])
            .filter_map(|v| v.as_str().map(String::from))
            .collect();
        add(n("cls") * 2000.0, "Things jump while the page loads", format!("layout shift {:.2}", n("cls")),
            "Reserve their place: width and height on pictures, a fixed height for what comes later.", at);
    }
    let text = |r: &&&Value| {
        let u = url(r);
        matches!(
            r["type"].as_str(),
            Some("document" | "script" | "css" | "link" | "fetch" | "xmlhttprequest")
        ) && !u.ends_with(".woff2")
            && !u.ends_with(".wasm")
    };
    let raw: Vec<&&Value> = reqs
        .iter()
        .filter(text)
        .filter(|r| num(r, "size") > 30_000.0 && num(r, "packed") >= num(r, "size") * 0.98)
        .collect();
    let bytes: f64 = raw.iter().map(|r| num(r, "size")).sum();
    if !raw.is_empty() && m["local"] != true {
        let at = raw
            .iter()
            .map(|r| format!("{} ({})", url(r), kb(num(r, "size"))))
            .collect();
        add(
            bytes / 1500.0,
            "Text files are sent without compression",
            kb(bytes),
            "Switch on gzip or Brotli on the server.",
            at,
        );
    }
    let mut big: Vec<&&Value> = reqs
        .iter()
        .filter(|r| num(r, "sent").max(num(r, "packed")) > 400_000.0)
        .collect();
    big.sort_by(|a, b| num(b, "packed").total_cmp(&num(a, "packed")));
    if !big.is_empty() {
        let size = |r: &Value| num(r, "sent").max(num(r, "packed"));
        let sum: f64 = big.iter().map(|r| size(r)).sum();
        let at = big
            .iter()
            .map(|r| format!("{} ({})", url(r), kb(size(r))))
            .collect();
        add(
            sum / 2000.0,
            "Large files",
            kb(sum),
            "Send smaller pictures (WebP, AVIF), and split large scripts.",
            at,
        );
    }
    let mut late: Vec<&&Value> = reqs
        .iter()
        .filter(|r| r["type"] != "document" && num(r, "wait") > 600.0)
        .collect();
    late.sort_by(|a, b| num(b, "wait").total_cmp(&num(a, "wait")));
    if let Some(worst) = late.first() {
        let at = late
            .iter()
            .map(|r| format!("{} (waited {})", url(r), ms(num(r, "wait"))))
            .collect();
        add(num(worst, "wait") * 0.6, "Requests wait long for the server", format!("up to {}", ms(num(worst, "wait"))),
            "Make these answers faster, keep them in a cache, or do not let the page wait for them.", at);
    }
    let bad: Vec<String> = reqs
        .iter()
        .filter(|r| num(r, "status") >= 400.0)
        .map(|r| format!("{} ({})", url(r), r["status"]))
        .collect();
    if !bad.is_empty() {
        add(
            150.0,
            "Requests that fail",
            format!("{} of them", bad.len()),
            "Correct the address or remove the request.",
            bad,
        );
    }
    let mut times: BTreeMap<String, u32> = BTreeMap::new();
    for r in reqs
        .iter()
        .filter(|r| matches!(r["type"].as_str(), Some("script" | "css" | "link")))
    {
        *times.entry(url(r)).or_default() += 1;
    }
    let twice: Vec<String> = times
        .into_iter()
        .filter(|(u, c)| *c > 1 && u != "data:…")
        .map(|(u, c)| format!("{u} ({c} times)"))
        .collect();
    if !twice.is_empty() {
        add(
            100.0,
            "The same file is loaded more than once",
            format!("{} files", twice.len()),
            "Load it once.",
            twice,
        );
    }
    let host = m["host"].as_str().unwrap_or("");
    let mut others: BTreeMap<String, (u32, f64)> = BTreeMap::new();
    for r in &reqs {
        let u = url(r);
        let h = crate::net::host_of(&u);
        if !h.is_empty() && h != host.split(':').next().unwrap_or("") {
            let e = others.entry(h.to_string()).or_default();
            (e.0, e.1) = (e.0 + 1, e.1 + num(r, "sent"));
        }
    }
    if others.len() >= 8 {
        let mut l: Vec<_> = others.iter().collect();
        l.sort_by_key(|x| std::cmp::Reverse(x.1 .0));
        let at = l
            .iter()
            .map(|(h, (c, _))| format!("{h} ({c} requests)"))
            .collect();
        add(others.len() as f64 * 25.0, "Many other servers", format!("{} of them", others.len()),
            "Each one costs a new connection. Remove what is not needed, or serve the files yourself.", at);
    }
    let pics = list(&m["items"]).find(|i| i["text"] == "Pictures much larger than shown");
    if let Some(i) = pics {
        add(
            120.0,
            "Pictures much larger than shown",
            format!("{} of them", i["count"]),
            "Send a smaller file, or use srcset.",
            vec![],
        );
    }
    if n("nodes") > 3000.0 {
        add(
            n("nodes") / 20.0,
            "Very many elements",
            number(n("nodes"), ""),
            "Draw only the part of a long list that is seen.",
            vec![],
        );
    }
    out.sort_by(|a, b| b.ms.total_cmp(&a.ms));
    out.truncate(10);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pic(w: usize, h: usize) -> Pic {
        let mut px = vec![];
        for y in 0..h {
            for _ in 0..w {
                px.extend([(y % 251) as u8, (y / 251 * 40) as u8, 200]);
            }
        }
        Pic { w, h, px }
    }

    fn diff(a: &Pic, b: &Pic) -> Diff {
        super::diff((a, &Tiles::new()), (b, &Tiles::new()))
    }

    fn fill(p: &mut Pic, x: usize, y: usize, w: usize, h: usize) {
        for yy in y..y + h {
            for xx in x..x + w {
                let i = (yy * p.w + xx) * 3;
                p.px[i..i + 3].copy_from_slice(&[255, 0, 0]);
            }
        }
    }

    fn seen(pic: Pic, page: Value, errors: &[&str]) -> Seen {
        Seen {
            owner: String::new(),
            tab: "t".into(),
            at: 0,
            pic,
            moving: Default::default(),
            page,
            errors: errors.iter().map(|s| s.to_string()).collect(),
        }
    }

    #[test]
    fn pictures_of_agents_go_and_those_of_the_user_stay() {
        for (owner, tab) in [("user-kept", "o1"), ("agent", "o2")] {
            let mut s = seen(pic(8, 8), json!({}), &[]);
            (s.owner, s.tab) = (owner.into(), tab.into());
            before().push(s);
        }
        retain_owner("user-kept");
        let left: Vec<String> = before().iter().map(|s| s.tab.clone()).collect();
        assert_eq!(left, ["o1"]);
        before().clear();
    }

    #[test]
    fn a_change_is_found_where_it_is() {
        let a = pic(320, 400);
        assert!(diff(&a, &a.clone()).tiles.is_empty());
        let mut b = a.clone();
        fill(&mut b, 100, 200, 40, 20);
        fill(&mut b, 300, 10, 10, 10);
        let d = diff(&a, &b);
        let r = regions(&d.tiles, 320, 400);
        assert_eq!(r.len(), 2);
        assert_eq!(
            r[0],
            Region {
                x: 96,
                y: 192,
                w: 48,
                h: 32
            }
        );
        // Two pixels are not a change.
        let mut c = a.clone();
        fill(&mut c, 5, 5, 2, 1);
        assert!(diff(&a, &c).tiles.is_empty());
    }

    #[test]
    fn what_only_moved_down_is_not_a_change() {
        let a = pic(64, 400);
        let mut px = a.px[..100 * 64 * 3].to_vec();
        px.extend(vec![9; 48 * 64 * 3]);
        px.extend(&a.px[100 * 64 * 3..]);
        let b = Pic { w: 64, h: 448, px };
        let d = diff(&a, &b);
        assert_eq!(d.moved, [(100, 48)]);
        let r = regions(&d.tiles, 64, 448);
        assert_eq!((r.len(), r[0].y, r[0].y + r[0].h), (1, 96, 160));
        assert_eq!(diff(&b, &a).moved, [(100, -48)]);
        assert!(!diff(&b, &a).tiles.is_empty());
        // Another width: everything.
        assert_eq!(regions(&diff(&a, &pic(80, 400)).tiles, 80, 400).len(), 1);
    }

    #[test]
    fn two_insertions_leave_the_middle_alone() {
        let a = pic(64, 400);
        let row = 64 * 3;
        let mut px = a.px[..50 * row].to_vec();
        px.extend(vec![9; 32 * row]);
        px.extend(&a.px[50 * row..300 * row]);
        px.extend(vec![7; 20 * row]);
        px.extend(&a.px[300 * row..]);
        let mut b = Pic { w: 64, h: 452, px };
        // And a small change between them.
        fill(&mut b, 20, 200, 10, 10);
        let d = diff(&a, &b);
        assert_eq!(d.moved, [(50, 32), (332, 20)]);
        assert!(!d.tiles.contains(&(0, 12)) && d.tiles.contains(&(1, 12)));
        assert_eq!(regions(&d.tiles, 64, 452).len(), 3);
        assert_eq!(hunks(&[1, 2, 3], &[1, 2, 3]), Some(vec![]));
        assert_eq!(hunks(&[], &[5, 6]), Some(vec![(0, 0, 0, 2)]));
        assert_eq!(hunks(&[5, 6], &[]), Some(vec![(0, 2, 0, 0)]));
    }

    #[test]
    fn a_clock_above_the_change_does_not_matter() {
        let mut a = pic(64, 400);
        let mut px = a.px[..100 * 64 * 3].to_vec();
        px.extend(vec![9; 48 * 64 * 3]);
        px.extend(&a.px[100 * 64 * 3..]);
        let b = Pic { w: 64, h: 448, px };
        fill(&mut a, 34, 20, 10, 8);
        let clock = Tiles::from([(2, 1)]);
        let d = super::diff((&a, &clock), (&b, &Tiles::new()));
        assert_eq!(d.moved, [(100, 48)]);
        assert_eq!(regions(&d.tiles, 64, 448)[0].y, 96);
    }

    #[test]
    fn pictures_survive_the_file() {
        let a = pic(33, 21);
        let back = Pic::read(&b64(&a.png().unwrap()).unwrap()).unwrap();
        assert_eq!(a, back);
        assert!(Pic::read(b"no").is_err());
        let small = pic(100, 300).fit(50, 100);
        assert_eq!((small.w, small.h, small.px.len()), (33, 100, 9900));
    }

    #[test]
    fn verdicts_leave_chance_out() {
        let n = |lcp: u32, bytes: u32| json!({"lcp": lcp, "bytes": bytes, "ttfb": 40, "cls": 0.0});
        let old = json!({"n": n(1000, 500_000), "requests": [{"url":"http://a/x","status":404}],
                         "items": [{"text":"Fields without a label","count":3}]});
        let new = json!({"n": n(1100, 900_000), "requests": [{"url":"http://a/y","status":500}],
                         "items": [{"text":"Fields without a label","count":1}]});
        let (b, w) = judge(
            &seen(pic(1, 1), old, &["old one"]),
            &seen(pic(1, 1), new, &["new one"]),
        );
        assert_eq!(
            b,
            [
                "This error is gone: old one",
                "Request no longer fails: http://a/x (404)",
                "Fields without a label: 3 → 1"
            ]
        );
        assert_eq!(
            w,
            [
                "New error: new one",
                "Request fails now: http://a/y (500)",
                "Downloaded: 500 KB → 900 KB"
            ]
        );
    }

    #[test]
    fn the_worst_comes_first() {
        let m = json!({"host":"a.test","local":false,
            "n": {"ttfb": 900, "lcp": 4200, "cls": 0.3, "nodes": 500},
            "lcp": {"what":"img.hero","url":"https://a.test/hero.jpg","lazy":true},
            "scripts": [{"url":"https://a.test/app.js","fn":"render","ms":1800,"layout":300}],
            "requests": [
                {"url":"https://a.test/app.css","type":"link","blocking":true,"ms":700,"sent":90000,"size":90000,"packed":90000},
                {"url":"https://a.test/gone.js","type":"script","status":404}],
            "items": []});
        let s = slow(&m);
        let names: Vec<&str> = s.iter().map(|x| x.what.as_str()).collect();
        assert_eq!(names[0], "The largest part of the page comes late");
        assert_eq!(names[1], "Scripts keep the page from reacting");
        assert!(s[0].fix.contains("loading=lazy"));
        assert!(s[1].at[0].contains("render") && s[1].at[0].contains("300 ms"));
        assert!(
            names.contains(&"Requests that fail")
                && names.contains(&"Text files are sent without compression")
        );
        assert!(slow(&json!({"n":{}})).is_empty());
    }
}
