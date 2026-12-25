//! Tiny static server for tests/fixtures/isolation (std::net only).
//! Usage: cargo run -p flux --bin fixture-server [port] [dir]   (default 127.0.0.1:8787)
//! Proxy mode: fixture-server --proxy [port]   (default 8789) - minimal HTTP forward proxy (absolute-form GET only)
//! that adds `X-Via-Flux-Proxy: 1` to every response, for per-session proxy checks.
//! Routes: static files; /api/echo + /api/echo-headers (request method/headers/body as JSON); /api/redirect-target;
//! /api/slow-sized?kb=N (N KB of text); POST|GET /login (user=NAME -> Set-Cookie user=NAME); /logout; /whoami; /download; /api/json; /api/slow (1.5s).
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    path::{Component, Path, PathBuf},
};

fn main() {
    if std::env::args().nth(1).as_deref() == Some("--proxy") {
        return proxy_main(std::env::args().nth(2).unwrap_or_else(|| "8789".into()));
    }
    let port = std::env::args().nth(1).unwrap_or_else(|| "8787".into());
    let dir = std::env::args()
        .nth(2)
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/isolation")
        });
    let l = TcpListener::bind(format!("127.0.0.1:{port}")).expect("bind");
    println!(
        "serving {} on http://localhost:{port}/  (also http://127.0.0.1:{port}/)",
        dir.display()
    );
    for s in l.incoming().flatten() {
        let dir = dir.clone();
        std::thread::spawn(move || {
            let _ = handle(s, &dir);
        });
    }
}

fn respond(
    s: &mut TcpStream,
    status: &str,
    headers: &[(&str, String)],
    body: &[u8],
) -> std::io::Result<()> {
    let mut h = format!(
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n",
        body.len()
    );
    for (k, v) in headers {
        h.push_str(&format!("{k}: {v}\r\n"));
    }
    h.push_str("\r\n");
    s.write_all(h.as_bytes())?;
    s.write_all(body)
}

fn handle(mut s: TcpStream, dir: &Path) -> std::io::Result<()> {
    s.set_read_timeout(Some(std::time::Duration::from_secs(10)))?;
    let mut r = BufReader::new(s.try_clone()?);
    let mut line = String::new();
    r.read_line(&mut line)?;
    let mut it = line.split_whitespace();
    let (method, target) = (
        it.next().unwrap_or("").to_string(),
        it.next().unwrap_or("/").to_string(),
    );
    let (mut cookie, mut len) = (String::new(), 0usize);
    let mut all: Vec<(String, String)> = vec![];
    loop {
        let mut h = String::new();
        r.read_line(&mut h)?;
        let h = h.trim();
        if h.is_empty() {
            break;
        }
        if let Some((k, v)) = h.split_once(':') {
            all.push((k.to_ascii_lowercase(), v.trim().to_string()));
            match k.to_ascii_lowercase().as_str() {
                "cookie" => cookie = v.trim().to_string(),
                "content-length" => len = v.trim().parse().unwrap_or(0),
                _ => {}
            }
        }
    }
    let mut body = vec![0u8; len.min(8192)];
    r.read_exact(&mut body)?;
    let (path, query) = target.split_once('?').unwrap_or((&target, ""));
    let form = if method == "POST" {
        String::from_utf8_lossy(&body).to_string()
    } else {
        query.to_string()
    };
    match path {
        "/login" => {
            let user: String = form
                .split('&')
                .find_map(|kv| kv.strip_prefix("user="))
                .unwrap_or("anonymous")
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
                .take(32)
                .collect();
            respond(
                &mut s,
                "303 See Other",
                &[
                    ("Set-Cookie", format!("user={user}; Path=/; SameSite=Lax")),
                    ("Location", "/login.html".into()),
                ],
                b"",
            )
        }
        "/logout" => respond(
            &mut s,
            "303 See Other",
            &[
                ("Set-Cookie", "user=; Path=/; Max-Age=0".into()),
                ("Location", "/login.html".into()),
            ],
            b"",
        ),
        "/whoami" => respond(
            &mut s,
            "200 OK",
            &[
                ("Content-Type", "text/plain; charset=utf-8".into()),
                ("Cache-Control", "no-store".into()),
            ],
            format!("Cookie header seen by server: {cookie}\n").as_bytes(),
        ),
        "/api/json" => respond(
            &mut s,
            "200 OK",
            &[
                ("Content-Type", "application/json".into()),
                ("Set-Cookie", "fxs=server; Path=/".into()),
                ("Cache-Control", "no-store".into()),
            ],
            br#"{"hello":"world"}"#,
        ),
        "/api/echo" | "/api/echo-headers" => {
            let headers: std::collections::BTreeMap<_, _> = all.iter().cloned().collect();
            let j = format!(
                "{{\"method\":{},\"query\":{},\"headers\":{},\"body\":{}}}",
                js(&method),
                js(query),
                headers_json(&headers),
                js(&String::from_utf8_lossy(&body))
            );
            respond(
                &mut s,
                "200 OK",
                &[
                    ("Content-Type", "application/json".into()),
                    ("Cache-Control", "no-store".into()),
                ],
                j.as_bytes(),
            )
        }
        "/api/redirect-target" => respond(
            &mut s,
            "200 OK",
            &[
                ("Content-Type", "application/json".into()),
                ("Cache-Control", "no-store".into()),
            ],
            br#"{"redirect_target":true}"#,
        ),
        "/api/slow-sized" => {
            let kb: usize = query
                .split('&')
                .find_map(|kv| kv.strip_prefix("kb="))
                .and_then(|v| v.parse().ok())
                .unwrap_or(100);
            respond(
                &mut s,
                "200 OK",
                &[
                    ("Content-Type", "text/plain".into()),
                    ("Cache-Control", "no-store".into()),
                ],
                "x".repeat(kb.min(2048) * 1024).as_bytes(),
            )
        }
        // Large, aggressively cacheable response (smart-cache e2e): ?id=N&kb=K, incompressible bytes.
        "/api/cacheable" => {
            let kb: usize = query
                .split('&')
                .find_map(|kv| kv.strip_prefix("kb="))
                .and_then(|v| v.parse().ok())
                .unwrap_or(256);
            let mut x = 0x9E37_79B9u32
                ^ query
                    .bytes()
                    .fold(7u32, |a, b| a.wrapping_mul(31) ^ b as u32);
            let body: Vec<u8> = (0..kb.min(4096) * 1024)
                .map(|_| {
                    x ^= x << 13;
                    x ^= x >> 17;
                    x ^= x << 5;
                    x as u8
                })
                .collect();
            respond(
                &mut s,
                "200 OK",
                &[
                    ("Content-Type", "application/octet-stream".into()),
                    ("Cache-Control", "public, max-age=31536000".into()),
                ],
                &body,
            )
        }
        "/api/slow" => {
            std::thread::sleep(std::time::Duration::from_millis(1500));
            respond(
                &mut s,
                "200 OK",
                &[
                    ("Content-Type", "text/plain".into()),
                    ("Cache-Control", "no-store".into()),
                ],
                b"slow",
            )
        }
        "/download" => respond(
            &mut s,
            "200 OK",
            &[
                ("Content-Type", "application/octet-stream".into()),
                (
                    "Content-Disposition",
                    "attachment; filename=\"flux-fixture.txt\"".into(),
                ),
            ],
            b"Flux download fixture\n",
        ),
        _ => {
            let rel = PathBuf::from(if path == "/" {
                "index.html"
            } else {
                path.trim_start_matches('/')
            });
            if !rel.components().all(|c| matches!(c, Component::Normal(_))) {
                return respond(&mut s, "400 Bad Request", &[], b"bad path");
            }
            match std::fs::read(dir.join(&rel)) {
                Ok(b) => {
                    let ct = match rel.extension().and_then(|e| e.to_str()) {
                        Some("html") => "text/html; charset=utf-8",
                        Some("js") => "text/javascript; charset=utf-8",
                        Some("css") => "text/css",
                        Some("gif") => "image/gif",
                        _ => "application/octet-stream",
                    };
                    respond(
                        &mut s,
                        "200 OK",
                        &[
                            ("Content-Type", ct.into()),
                            ("Cache-Control", "no-store".into()),
                        ],
                        &b,
                    )
                }
                Err(_) => respond(&mut s, "404 Not Found", &[], b"not found"),
            }
        }
    }
}

/// JSON string literal.
fn js(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_default()
}

fn headers_json(h: &std::collections::BTreeMap<String, String>) -> String {
    serde_json::to_string(h).unwrap_or_default()
}

// ---------------- forward proxy ----------------

fn proxy_main(port: String) {
    let l = TcpListener::bind(format!("127.0.0.1:{port}")).expect("bind proxy");
    println!("forward proxy on 127.0.0.1:{port}");
    for s in l.incoming().flatten() {
        std::thread::spawn(move || {
            let _ = proxy_handle(s);
        });
    }
}

/// One absolute-form GET: forward it, return the response with `X-Via-Flux-Proxy: 1` added.
fn proxy_handle(mut s: TcpStream) -> std::io::Result<()> {
    let mut r = BufReader::new(s.try_clone()?);
    let mut line = String::new();
    r.read_line(&mut line)?;
    let mut it = line.split_whitespace();
    let (method, target) = (it.next().unwrap_or(""), it.next().unwrap_or(""));
    let mut headers = vec![];
    loop {
        let mut h = String::new();
        r.read_line(&mut h)?;
        let h = h.trim_end().to_string();
        if h.is_empty() {
            break;
        }
        let name = h.split(':').next().unwrap_or("").to_ascii_lowercase();
        if !["proxy-connection", "connection", "proxy-authorization"].contains(&name.as_str()) {
            headers.push(h);
        }
    }
    let Some(rest) = target.strip_prefix("http://").filter(|_| method == "GET") else {
        return respond(
            &mut s,
            "501 Not Implemented",
            &[],
            b"proxy: absolute-form GET only",
        );
    };
    let (host, path) = rest
        .split_once('/')
        .map_or((rest, "/".to_string()), |(h, p)| (h, format!("/{p}")));
    // Loopback targets only: this test proxy must not become an open relay.
    let loopback = host
        .rsplit_once(':')
        .map(|(h, _)| h.trim_matches(['[', ']']))
        .is_some_and(|h| {
            h == "localhost" || h.parse::<std::net::IpAddr>().is_ok_and(|a| a.is_loopback())
        });
    if !loopback {
        return respond(
            &mut s,
            "403 Forbidden",
            &[],
            b"proxy: loopback targets only",
        );
    }
    let addr = std::net::ToSocketAddrs::to_socket_addrs(host)?
        .find(|a| a.ip().is_loopback())
        .ok_or_else(|| std::io::Error::other("no loopback address"))?;
    let t = Some(std::time::Duration::from_secs(10));
    let mut up = TcpStream::connect_timeout(&addr, std::time::Duration::from_secs(5))?;
    up.set_read_timeout(t)?;
    up.set_write_timeout(t)?;
    s.set_write_timeout(t)?;
    let mut req = format!("GET {path} HTTP/1.1\r\nConnection: close\r\n");
    for h in headers {
        req.push_str(&h);
        req.push_str("\r\n");
    }
    req.push_str("\r\n");
    up.write_all(req.as_bytes())?;
    let mut resp = vec![];
    const MAX: u64 = 8 * 1024 * 1024; // response size cap
    (&up).take(MAX).read_to_end(&mut resp)?;
    let at = resp
        .windows(2)
        .position(|w| w == b"\r\n")
        .map_or(0, |i| i + 2);
    s.write_all(&resp[..at])?;
    s.write_all(b"X-Via-Flux-Proxy: 1\r\n")?;
    s.write_all(&resp[at..])
}
