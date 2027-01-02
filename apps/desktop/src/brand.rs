//! The mark in the colour of the user (OD-034): the icon of the window, of notifications and of the shortcuts that
//! start this copy. The files in assets/brand/ stay as they are; `recolour` in ui/src/lib/theme.ts does the same.
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;
use std::time::Duration;
use tao::window::Icon;
use windows::core::{Interface, HSTRING};
use windows::Win32::Storage::FileSystem::WIN32_FIND_DATAW;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, IPersistFile, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED, STGM_READWRITE,
};
use windows::Win32::UI::Shell::{
    IShellLinkW, SHChangeNotify, ShellLink, SHCNE_UPDATEITEM, SHCNF_PATHW,
};

const ICO: &[u8] = include_bytes!("../../../assets/brand/app-icon.ico");
/// The hue the files are drawn in (degrees).
const HUE: f32 = 21.0;
/// Raise when the drawing changes: Windows keeps a picture for as long as its file has the same name.
const DRAWING: u32 = 3;

fn hsl([r, g, b]: [f32; 3]) -> [f32; 3] {
    let (hi, lo) = (r.max(g).max(b), r.min(g).min(b));
    let (l, d) = ((hi + lo) / 2.0, hi - lo);
    if d < 1e-5 {
        return [0.0, 0.0, l];
    }
    let s = d / (1.0 - (2.0 * l - 1.0).abs());
    let h = if hi == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if hi == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    [h * 60.0, s, l]
}

fn rgb([h, s, l]: [f32; 3]) -> [f32; 3] {
    let a = s * l.min(1.0 - l);
    [0.0, 8.0, 4.0].map(|n: f32| {
        let k = (n + h / 30.0).rem_euclid(12.0);
        l - a * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)
    })
}

fn parse(hex: &str) -> Option<[f32; 3]> {
    let v = u32::from_str_radix(hex.strip_prefix('#').filter(|h| h.len() == 6)?, 16).ok()?;
    Some([v >> 16, v >> 8 & 255, v & 255].map(|c| c as f32 / 255.0))
}

/// How bright a colour looks (WCAG).
fn bright(c: [f32; 3]) -> f32 {
    let [r, g, b] = c.map(|v| match v {
        v if v <= 0.04045 => v / 12.92,
        v => ((v + 0.055) / 1.055).powf(2.4),
    });
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// A colour of the orange mark, turned to the hue and strength of the accent. Blue and violet look darker than orange does
/// with the same lightness, too dark for a dark taskbar: they get most of the brightness back. The others get a little,
/// or red would become salmon, and green is strong enough as it is.
fn turned([h, s]: [f32; 2], c: [f32; 3]) -> [f32; 3] {
    let [h0, s0, l0] = hsl(c);
    let d = h0 - HUE;
    let (to, share) = match h {
        // The light parts of a blue mark go towards the sky, not towards violet.
        h if (180.0..250.0).contains(&h) => (h - 12.0 - d, 0.75),
        h if (250.0..300.0).contains(&h) => (h + d, 0.75),
        h if (80.0..180.0).contains(&h) => (h + d, 0.0),
        // Red and pink stay clear of orange.
        h if (10.0..80.0).contains(&h) => (h + d, 0.3),
        h => (h + d * 0.5, 0.3),
    };
    let more = if (80.0..180.0).contains(&h) {
        0.95
    } else {
        1.25
    };
    let at = |l: f32| rgb([to.rem_euclid(360.0), (s0 * s * more).min(1.0), l]);
    let (mut lo, mut hi) = (l0, 1.0);
    for _ in 0..12 {
        let mid = (lo + hi) / 2.0;
        if bright(at(mid)) < bright(c) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    at(l0 + (lo - l0) * share)
}

/// Turn the orange of the mark into `to` ("#rrggbb"); its light and dark parts and white stay light, dark and white.
fn recolour(rgba: &mut [u8], to: &str) {
    let Some([h, s, _]) = parse(to).map(hsl) else {
        return;
    };
    // A drawing has few colours and many points.
    let mut seen = std::collections::HashMap::new();
    for p in rgba.as_chunks_mut::<4>().0.iter_mut().filter(|p| p[3] > 0) {
        let was = [p[0], p[1], p[2]];
        let new = *seen.entry(was).or_insert_with(|| {
            turned([h, s], was.map(|c| f32::from(c) / 255.0)).map(|n| (n * 255.0).round() as u8)
        });
        p[..3].copy_from_slice(&new);
    }
}

/// The largest picture, as the icon of the window.
pub fn window(colour: &str) -> Option<Icon> {
    let dir = ico::IconDir::read(std::io::Cursor::new(ICO)).ok()?;
    let top = dir.entries().iter().max_by_key(|e| e.width())?;
    let img = top.decode().ok()?;
    let mut px = img.rgba_data().to_vec();
    recolour(&mut px, colour);
    Icon::from_rgba(px, img.width(), img.height()).ok()
}

/// The whole icon file.
pub fn file(colour: &str) -> std::io::Result<Vec<u8>> {
    let mut new = ico::IconDir::new(ico::ResourceType::Icon);
    for e in ico::IconDir::read(std::io::Cursor::new(ICO))?.entries() {
        let img = e.decode()?;
        let mut px = img.rgba_data().to_vec();
        recolour(&mut px, colour);
        let img = ico::IconImage::from_rgba_data(img.width(), img.height(), px);
        new.add_entry(ico::IconDirEntry::encode_as_png(&img)?);
    }
    let mut out = vec![];
    new.write(&mut out)?;
    Ok(out)
}

fn name(colour: &str) -> String {
    format!(
        "flux-{}-{DRAWING}.ico",
        colour.trim_start_matches('#').to_ascii_lowercase()
    )
}

/// The icon file in `dir`, written if it is not there.
fn put(dir: &Path, colour: &str) -> std::io::Result<PathBuf> {
    let to = dir.join(name(colour));
    if !to.is_file() {
        std::fs::create_dir_all(dir)?;
        std::fs::write(&to, file(colour)?)?;
    }
    Ok(to)
}

/// Files of earlier colours.
fn sweep(dir: &Path, keep: &Path) {
    for f in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let n = f.file_name().to_string_lossy().into_owned();
        if n.starts_with("flux-") && n.ends_with(".ico") && f.path() != keep {
            let _ = std::fs::remove_file(f.path());
        }
    }
}

/// Later, on a thread of its own, so that neither the start nor choosing a colour waits. Of several calls only the
/// last one does something.
pub fn shortcuts_later(dir: PathBuf, colour: String, wait: Duration) {
    static TURN: AtomicU32 = AtomicU32::new(0);
    static JOB: Mutex<()> = Mutex::new(());
    let mine = TURN.fetch_add(1, Ordering::Relaxed) + 1;
    std::thread::spawn(move || {
        std::thread::sleep(wait);
        // One run at a time: an older one must not overlap this one.
        let _one = JOB.lock().unwrap_or_else(|e| e.into_inner());
        if TURN.load(Ordering::Relaxed) != mine {
            return;
        }
        let r = std::env::current_exe().and_then(|exe| {
            let _com = Com::start();
            let all: Vec<_> = folders().iter().flat_map(|d| links(d, &exe)).collect();
            if all.is_empty() {
                return Ok(0); // a portable copy, or one under development
            }
            let icon = put(&dir, &colour)?;
            let old: Vec<_> = all.iter().filter(|l| l.1 != icon).collect();
            let n = old.iter().filter(|l| set(&l.0, &icon).is_ok()).count();
            if n == old.len() {
                sweep(&dir, &icon);
            }
            Ok(n)
        });
        match r {
            Ok(0) => {}
            Ok(n) => tracing::info!("icon of {n} shortcut(s) follows the accent"),
            Err(e) => tracing::warn!("shortcut icon not written: {e}"),
        }
    });
}

struct Com(bool);

impl Com {
    fn start() -> Self {
        // SAFETY: no pointers; ended by `drop` on the same thread, once for each start that worked.
        Self(unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok())
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: see `start`.
            unsafe { CoUninitialize() }
        }
    }
}

/// Where shortcuts of a user are: Start menu, desktop, pinned to the taskbar.
fn folders() -> Vec<PathBuf> {
    let ms = dirs::config_dir().map(|d| d.join("Microsoft"));
    let of = |p: &str| ms.as_ref().map(|d| d.join(p));
    [
        of(r"Windows\Start Menu\Programs"),
        of(r"Internet Explorer\Quick Launch\User Pinned\TaskBar"),
        dirs::desktop_dir(),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// The shortcuts in `dir` that start `exe`, each with the file its icon comes from.
fn links(dir: &Path, exe: &Path) -> Vec<(PathBuf, PathBuf)> {
    let all = std::fs::read_dir(dir).into_iter().flatten().flatten();
    let all = all.map(|f| f.path());
    let all = all.filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk")));
    all.filter_map(|p| {
        let (to, icon) = read(&p).ok()?;
        let same = to.as_os_str().eq_ignore_ascii_case(exe.as_os_str());
        same.then_some((p, icon))
    })
    .collect()
}

fn open(lnk: &Path) -> windows::core::Result<(IShellLinkW, IPersistFile)> {
    // SAFETY: COM is started on this thread (`Com`); the path is NUL-terminated and lives for the call.
    unsafe {
        let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        let f: IPersistFile = l.cast()?;
        f.Load(&HSTRING::from(lnk), STGM_READWRITE)?;
        Ok((l, f))
    }
}

/// What a shortcut starts, and the file of its icon.
fn read(lnk: &Path) -> windows::core::Result<(PathBuf, PathBuf)> {
    let (l, _f) = open(lnk)?;
    let (mut to, mut icon, mut at) = ([0u16; 1024], [0u16; 1024], 0);
    // SAFETY: both buffers are live and passed with their length; the find data may be left out.
    unsafe {
        l.GetPath(&mut to, std::ptr::null_mut::<WIN32_FIND_DATAW>(), 0)?;
        l.GetIconLocation(&mut icon, &mut at)?;
    }
    let s = |b: &[u16]| {
        let n = b.iter().position(|c| *c == 0).unwrap_or(b.len());
        PathBuf::from(String::from_utf16_lossy(&b[..n]))
    };
    Ok((s(&to), s(&icon)))
}

/// Give a shortcut this icon; everything else in it stays. Windows shows it at once.
fn set(lnk: &Path, icon: &Path) -> windows::core::Result<()> {
    let (l, f) = open(lnk)?;
    let at = HSTRING::from(lnk);
    // SAFETY: the strings are NUL-terminated and live for the calls.
    unsafe {
        l.SetIconLocation(&HSTRING::from(icon), 0)?;
        f.Save(&at, true)?;
        SHChangeNotify(
            SHCNE_UPDATEITEM,
            SHCNF_PATHW,
            Some(at.as_ptr().cast()),
            None,
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn point(c: [u8; 3], to: &str) -> [u8; 3] {
        let mut p = [c[0], c[1], c[2], 200];
        recolour(&mut p, to);
        assert_eq!(p[3], 200);
        [p[0], p[1], p[2]]
    }

    #[test]
    fn the_mark_takes_the_colour_and_white_stays() {
        assert_eq!(point([255, 255, 255], "#4f7fe0"), [255, 255, 255]);
        let [r, g, b] = point([255, 106, 28], "#4f7fe0");
        assert!(b > g && g > r, "{r} {g} {b}");
        // As easy to see on a dark taskbar as most of the orange.
        let see = |c: [u8; 3]| bright(c.map(|v| f32::from(v) / 255.0));
        for to in [
            "#4f7fe0", "#8b5cf6", "#e5408f", "#e5303c", "#25a854", "#6b7482",
        ] {
            let (new, old) = (see(point([255, 106, 28], to)), see([255, 106, 28]));
            assert!(new > old * 0.6 && new < old * 1.6, "{to}: {new} {old}");
        }
        let [r, g, b] = point([255, 106, 28], "#808080");
        assert!(r == g && g == b);
        assert_eq!(point([255, 106, 28], "blue"), [255, 106, 28]);
        // Its own orange changes it only a little.
        let [r, g, b] = point([255, 106, 28], "#f26b21");
        assert!(
            r.abs_diff(255) < 20 && g.abs_diff(106) < 20 && b.abs_diff(28) < 30,
            "{r} {g} {b}"
        );
    }

    #[test]
    fn a_shortcut_of_this_program_gets_the_icon_and_others_do_not() {
        let dir = std::env::temp_dir().join(format!("flux-brand-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let _com = Com::start();
        let exe = std::env::current_exe().unwrap();
        let make = |name: &str, to: &Path| {
            let at = dir.join(name);
            // SAFETY: as in `open`.
            unsafe {
                let l: IShellLinkW =
                    CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
                l.SetPath(&HSTRING::from(to)).unwrap();
                l.SetArguments(&HSTRING::from("--x")).unwrap();
                let f: IPersistFile = l.cast().unwrap();
                f.Save(&HSTRING::from(at.as_path()), true).unwrap();
            }
            at
        };
        let own = make("own.lnk", &exe);
        make("other.lnk", Path::new(r"C:\Windows\notepad.exe"));
        let found = links(&dir, &exe);
        assert_eq!(found.len(), 1, "{found:?}");
        let icon = put(&dir, "#4F7FE0").unwrap();
        set(&own, &icon).unwrap();
        assert_eq!(links(&dir, &exe), [(own, icon.clone())]);
        let read = ico::IconDir::read(std::fs::File::open(&icon).unwrap()).unwrap();
        assert_eq!(read.entries().len(), 9);
        let next = put(&dir, "#111111").unwrap();
        sweep(&dir, &next);
        assert!(next.is_file() && !icon.is_file());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
