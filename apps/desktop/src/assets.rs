//! `flux://ui/...` custom protocol: serves the built Svelte app from ui/dist (read from disk).
//! Lookup order: $FLUX_UI_DIR, <exe dir>/ui/dist, <exe dir>/../../ui/dist, and in debug builds <CARGO_MANIFEST_DIR>/../../ui/dist.
//! ponytail: no include_dir embedding for release; ship ui/dist next to the exe. Embed when packaging.
use std::borrow::Cow;
use std::path::{Component, Path, PathBuf};
use wry::http::{header, Response, StatusCode};

const FALLBACK: &str = "<!doctype html><meta charset=utf-8><title>Flux Browser</title>\
<body style=\"font:15px system-ui;background:#16181d;color:#e6e6e6;display:grid;place-items:center;height:100vh;margin:0\">\
<div><h2>Flux UI not built</h2><p>Run <code>npm run build</code> in <code>ui/</code>, then restart.</p></div>";

/// UI build folder: `npm run build` in `ui/`.
const UI: &str = "dist";

pub fn ui_dir() -> Option<PathBuf> {
    static DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    if let Some(d) = DIR.get() {
        return Some(d.clone());
    }
    let d = find_ui_dir()?;
    Some(DIR.get_or_init(|| d).clone())
}

fn find_ui_dir() -> Option<PathBuf> {
    let mut c: Vec<PathBuf> = vec![];
    // Dev override only; release builds ignore it (it would let the environment replace the privileged UI).
    if cfg!(debug_assertions)
        && let Ok(d) = std::env::var("FLUX_UI_DIR")
    {
        c.push(d.into());
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(d) = exe.parent()
    {
        c.push(d.join("ui").join(UI));
        c.push(d.join("../../ui").join(UI));
    }
    // Never in a release: on another computer that folder could be anybody's.
    #[cfg(debug_assertions)]
    c.push(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../ui")
            .join(UI),
    );
    c.into_iter().find(|d| d.join("index.html").is_file())
}

/// Safe relative path from a request path; None if it tries to escape.
pub fn rel_path(uri_path: &str) -> Option<PathBuf> {
    let p = uri_path.trim_start_matches('/');
    let p = if p.is_empty() { "index.html" } else { p };
    if p.contains('\\') || p.contains(':') {
        return None;
    }
    let pb = PathBuf::from(p);
    pb.components()
        .all(|c| matches!(c, Component::Normal(_)))
        .then_some(pb)
}

fn mime(p: &Path) -> &'static str {
    match p
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" | "map" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "ttf" => "font/ttf",
        "txt" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

static BACKGROUND: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// Where the user's start page picture is kept.
pub fn set_background_file(p: PathBuf) {
    let _ = BACKGROUND.set(p);
}

/// Version of the picture (its file time); 0 = there is none.
pub fn background_rev() -> u64 {
    BACKGROUND
        .get()
        .and_then(|p| std::fs::metadata(p).ok()?.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_millis() as u64)
}

const BACKGROUND_MAX: u64 = 30 << 20;

/// Picture types by content, never by name. SVG is left out: it can carry script.
fn picture_type(b: &[u8]) -> Option<&'static str> {
    Some(match b {
        [0xFF, 0xD8, 0xFF, ..] => "image/jpeg",
        [0x89, b'P', b'N', b'G', ..] => "image/png",
        [b'G', b'I', b'F', b'8', ..] => "image/gif",
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => "image/webp",
        [_, _, _, _, b'f', b't', b'y', b'p', b'a', b'v', b'i', b'f', ..] => "image/avif",
        _ => return None,
    })
}

/// Copy a picture the user chose, so moving the original does not matter.
pub fn save_background(from: &Path) -> Result<(), String> {
    let to = BACKGROUND.get().ok_or("No data folder")?;
    let size = std::fs::metadata(from).map_err(|e| e.to_string())?.len();
    if size > BACKGROUND_MAX {
        return Err("The picture is larger than 30 MB".into());
    }
    let bytes = std::fs::read(from).map_err(|e| e.to_string())?;
    picture_type(&bytes).ok_or("Choose a JPEG, PNG, WebP, AVIF or GIF picture")?;
    let tmp = to.with_extension("new");
    std::fs::write(&tmp, bytes).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, to).map_err(|e| e.to_string())
}

/// Picture of the page behind an open menu or message, and its number. Memory only, gone when nothing is open.
static BEHIND: std::sync::Mutex<(u64, Vec<u8>)> = std::sync::Mutex::new((0, vec![]));

/// The same picture keeps its number, so a page that stands still is not drawn again.
pub fn set_behind(jpeg: Vec<u8>) -> u64 {
    let mut b = BEHIND.lock().unwrap_or_else(|e| e.into_inner());
    if b.1 != jpeg {
        *b = (b.0 + 1, jpeg);
    }
    b.0
}

/// Picture of one tab on its way to the UI, which makes a small one of it. Handed out once.
static SHOT: std::sync::Mutex<(u64, Vec<u8>)> = std::sync::Mutex::new((0, vec![]));

pub fn set_shot(jpeg: Vec<u8>) -> u64 {
    let mut s = SHOT.lock().unwrap_or_else(|e| e.into_inner());
    *s = (s.0 + 1, jpeg);
    s.0
}

fn take_shot(uri_path: &str) -> Vec<u8> {
    let mut s = SHOT.lock().unwrap_or_else(|e| e.into_inner());
    if uri_path.strip_prefix("/shot/") == Some(s.0.to_string().as_str()) {
        std::mem::take(&mut s.1)
    } else {
        vec![]
    }
}

pub fn serve(uri_path: &str) -> Response<Cow<'static, [u8]>> {
    if uri_path.starts_with("/behind/") || uri_path.starts_with("/shot/") {
        let jpeg = if uri_path.starts_with("/shot/") {
            take_shot(uri_path)
        } else {
            let b = BEHIND.lock().unwrap_or_else(|e| e.into_inner());
            b.1.clone()
        };
        let status = if jpeg.is_empty() {
            StatusCode::NOT_FOUND
        } else {
            StatusCode::OK
        };
        return Response::builder()
            .status(status)
            .header(header::CONTENT_TYPE, "image/jpeg")
            .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
            .header(header::CACHE_CONTROL, "no-store")
            .body(Cow::Owned(jpeg))
            .unwrap();
    }
    if uri_path.starts_with("/background/") {
        // Read on demand: a picture nobody looks at takes no memory here.
        let found = BACKGROUND
            .get()
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|b| Some((picture_type(&b)?, b)));
        let (status, kind, body) = match found {
            Some((k, b)) => (StatusCode::OK, k, b),
            None => (StatusCode::NOT_FOUND, "text/plain", vec![]),
        };
        return Response::builder()
            .status(status)
            .header(header::CONTENT_TYPE, kind)
            .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
            .header(header::CACHE_CONTROL, "max-age=31536000, immutable")
            .body(Cow::Owned(body))
            .unwrap();
    }
    // Vite emits content-hashed names under assets/: safe to cache forever. Everything else revalidates.
    let cache = if uri_path.starts_with("/assets/") {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    let build = |status: StatusCode, mime: &str, body: Vec<u8>| {
        Response::builder()
            .status(status)
            .header(header::CONTENT_TYPE, mime)
            .header(header::CACHE_CONTROL, cache)
            .body(Cow::Owned(body))
            .unwrap()
    };
    let Some(root) = ui_dir() else {
        return build(
            StatusCode::OK,
            "text/html; charset=utf-8",
            FALLBACK.as_bytes().to_vec(),
        );
    };
    let Some(rel) = rel_path(uri_path) else {
        return build(StatusCode::BAD_REQUEST, "text/plain", b"bad path".to_vec());
    };
    let mut file = root.join(&rel);
    if !file.is_file() && rel.extension().is_none() {
        file = root.join("index.html"); // SPA fallback
    }
    match std::fs::read(&file) {
        Ok(bytes) => build(StatusCode::OK, mime(&file), bytes),
        Err(_) => build(StatusCode::NOT_FOUND, "text/plain", b"not found".to_vec()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_are_known_by_content() {
        assert_eq!(picture_type(b"\x89PNG\r\n"), Some("image/png"));
        assert_eq!(picture_type(b"RIFF\0\0\0\0WEBPVP8 "), Some("image/webp"));
        for bad in [&b"<svg onload=x>"[..], b"<html>", b"", b"RIFF"] {
            assert_eq!(picture_type(bad), None);
        }
    }

    #[test]
    fn path_safety() {
        assert_eq!(rel_path("/"), Some(PathBuf::from("index.html")));
        assert_eq!(rel_path("/assets/a.js"), Some(PathBuf::from("assets/a.js")));
        assert!(rel_path("/../secret").is_none());
        assert!(rel_path("/a/../../b").is_none());
        assert!(rel_path("/a\\b").is_none());
        assert!(rel_path("/c:/windows").is_none());
    }
}
