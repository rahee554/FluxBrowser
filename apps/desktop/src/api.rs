//! Requests the user sends to an API (developer dock, API; OD-034). They go out from Flux itself, not from the page:
//! no CORS, any header, any method. Cookies of the tab are added only when the user asks for them, and like every
//! header that may hold a key they never follow a redirect to another site. Nothing of a request is logged or stored here.
use base64::Engine;
use serde::Deserialize;
use serde_json::{json, Value};
use std::io::Read;
use std::time::{Duration, Instant};
use ureq::config::IpFamily;
use ureq::http::{header, HeaderName, HeaderValue, Method, Request};
use url::Url;

const MAX_ANSWER: usize = 5 << 20;
const MAX_PICTURE: usize = 2 << 20;
const MAX_HOPS: usize = 10;
/// The headers that may follow a redirect to another site.
const HARMLESS: [HeaderName; 5] = [
    header::ACCEPT,
    header::ACCEPT_LANGUAGE,
    header::CONTENT_TYPE,
    header::CONTENT_LENGTH,
    header::USER_AGENT,
];

#[derive(Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub struct Send {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<String>,
    pub timeout_s: u32,
    /// Follow redirects.
    pub follow: bool,
    /// Accept a certificate nobody signed, for servers under development.
    pub any_cert: bool,
    /// With the cookies this tab has for the address.
    pub cookies: bool,
}

const NO_DNS: &str = "A request from this panel cannot use your DNS server, and Flux never asks another one instead. Turn the DNS server off (then restart Flux), or use a proxy. Addresses of this computer (localhost) and IP addresses work.";

/// Check everything that can be checked before anything is sent.
pub fn check(r: &Send) -> Result<Url, String> {
    let u = Url::parse(r.url.trim()).map_err(|_| "This is not a full address".to_string())?;
    if !matches!(u.scheme(), "http" | "https") || u.host_str().is_none() {
        return Err("The address must start with http:// or https://".into());
    }
    if r.any_cert && r.cookies && !loopback(&u) {
        return Err("Cookies are not sent to a server whose certificate is not checked, unless it runs on this computer".into());
    }
    method(&r.method)?;
    headers(&r.headers)?;
    Ok(u)
}

/// A proxy also carries what goes to this computer, and could answer with a certificate of its own.
pub fn check_proxied(r: &Send) -> Result<(), String> {
    match r.any_cert && r.cookies {
        true => {
            Err("Cookies are not sent through a proxy while the certificate is not checked".into())
        }
        false => Ok(()),
    }
}

fn loopback(u: &Url) -> bool {
    match u.host() {
        // Not `*.localhost`: a DNS server may be asked for that name.
        Some(url::Host::Domain(d)) => d == "localhost",
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    }
}

/// `localhost` is two addresses, and a server often has only one of them. Windows takes two seconds to say that nobody is
/// at the other, so ask first, in the order of the engine. (A proxy resolves names itself.)
fn family(u: &Url) -> IpFamily {
    let here = u.host_str() == Some("localhost");
    let Some(port) = u.port_or_known_default().filter(|_| here) else {
        return IpFamily::Any;
    };
    let at = |ip: std::net::IpAddr| {
        std::net::TcpStream::connect_timeout(&(ip, port).into(), Duration::from_millis(50)).is_ok()
    };
    match at(std::net::Ipv6Addr::LOCALHOST.into()) {
        true => IpFamily::Ipv6Only,
        false => IpFamily::Ipv4Only,
    }
}

/// Whether a DNS server is asked for this address: not for an IP address or this computer.
pub fn needs_dns(u: &Url) -> bool {
    matches!(u.host(), Some(url::Host::Domain(d)) if d != "localhost")
}

fn method(m: &str) -> Result<Method, String> {
    Method::from_bytes(m.as_bytes())
        .ok()
        .filter(|m| *m != Method::CONNECT)
        .ok_or_else(|| "Unknown method".into())
}

fn headers(list: &[(String, String)]) -> Result<Vec<(HeaderName, HeaderValue)>, String> {
    let one = |(k, v): &(String, String)| {
        let name = HeaderName::from_bytes(k.trim().as_bytes()).ok()?;
        Some((name, HeaderValue::from_str(v.trim()).ok()?))
    };
    list.iter()
        .map(|h| one(h).ok_or_else(|| format!("The header \u{201c}{}\u{201d} is not valid", h.0)))
        .collect()
}

fn same_site(a: &Url, b: &Url) -> bool {
    a.origin() == b.origin()
}

/// Send it and wait. `proxy`: the one of the tab's session. `no_dns`: no server may be looked up by name, also not
/// after a redirect. Runs on a thread of its own.
pub fn run(r: Send, cookies: Option<String>, proxy: Option<String>, no_dns: bool) -> Value {
    let t0 = Instant::now();
    match go(r, cookies, proxy, no_dns, t0) {
        Ok(mut v) => {
            v["ms"] = json!(t0.elapsed().as_secs_f64() * 1e3);
            v
        }
        Err(e) => json!({"error": e, "ms": t0.elapsed().as_secs_f64() * 1e3}),
    }
}

fn go(
    r: Send,
    cookies: Option<String>,
    proxy: Option<String>,
    no_dns: bool,
    t0: Instant,
) -> Result<Value, String> {
    let mut url = check(&r)?;
    if no_dns && needs_dns(&url) {
        return Err(NO_DNS.into());
    }
    let mut method = method(&r.method)?;
    let mut sent = headers(&r.headers)?;
    if let Some(c) = cookies.filter(|c| !c.is_empty()) {
        let c = HeaderValue::from_str(&c).map_err(|_| "The cookies cannot be sent")?;
        sent.push((header::COOKIE, c));
    }
    let mut body = r.body.unwrap_or_default();
    let limit = Duration::from_secs(r.timeout_s.clamp(1, 300) as u64);
    let mut hops: Vec<Value> = vec![];
    loop {
        let mut q = Request::builder().method(method.clone()).uri(url.as_str());
        for (k, v) in &sent {
            q = q.header(k, v);
        }
        if !sent.iter().any(|h| h.0 == header::USER_AGENT) {
            q = q.header(header::USER_AGENT, "FluxBrowser");
        }
        // The time limit is for the whole request, redirects included.
        let left = limit
            .checked_sub(t0.elapsed())
            .filter(|d| !d.is_zero())
            .ok_or("The server did not answer in time")?;
        let agent = crate::fetch::api_agent(left, proxy.as_deref(), r.any_cert, family(&url))?;
        // Whatever the method: some search services take a GET with a body.
        let a = if body.is_empty() && !matches!(method, Method::POST | Method::PUT | Method::PATCH)
        {
            agent.run(q.body(()).map_err(|e| e.to_string())?)
        } else {
            agent.run(q.body(body.clone()).map_err(|e| e.to_string())?)
        };
        let a = a.map_err(|e| said(&e))?;
        let first = t0.elapsed().as_secs_f64() * 1e3;
        let status = a.status();
        let to = a
            .headers()
            .get(header::LOCATION)
            .and_then(|l| l.to_str().ok())
            .filter(|_| r.follow && matches!(status.as_u16(), 301 | 302 | 303 | 307 | 308))
            .and_then(|l| url.join(l).ok());
        let post = method == Method::POST;
        let as_get = status.as_u16() == 303 && method != Method::HEAD
            || matches!(status.as_u16(), 301 | 302) && post;
        // A body is not sent on to another site: the redirect is the answer then.
        let to = to.filter(|to| as_get || body.is_empty() || same_site(&url, to));
        if let Some(to) = to {
            if hops.len() >= MAX_HOPS {
                return Err("Too many redirects".into());
            }
            if !matches!(to.scheme(), "http" | "https") {
                return Err("The server redirects to an address that is not a web page".into());
            }
            if no_dns && needs_dns(&to) {
                return Err(NO_DNS.into());
            }
            hops.push(json!({"status": status.as_u16(), "url": url.as_str()}));
            if !same_site(&url, &to) {
                // A key may be in a header of any name, so only what is known to be harmless goes along.
                sent.retain(|(k, _)| HARMLESS.contains(k));
            }
            if as_get {
                method = Method::GET;
                body.clear();
                sent.retain(|(k, _)| *k != header::CONTENT_TYPE && *k != header::CONTENT_LENGTH);
            }
            url = to;
            continue;
        }
        let list: Vec<(String, String)> = a
            .headers()
            .iter()
            .map(|(k, v)| (k.to_string(), String::from_utf8_lossy(v.as_bytes()).into()))
            .collect();
        let kind = list.iter().find(|h| h.0 == "content-type");
        let kind = kind.map(|h| h.1.clone()).unwrap_or_default();
        let mut bytes = vec![];
        let mut from = a.into_body().into_reader().take(MAX_ANSWER as u64 + 1);
        // A stream of events may never end: what came until the time was up is shown.
        let broke = from.read_to_end(&mut bytes).err().map(|e| e.to_string());
        let cut = bytes.len() > MAX_ANSWER;
        bytes.truncate(MAX_ANSWER);
        let size = bytes.len();
        let picture = kind.starts_with("image/") && size <= MAX_PICTURE && !cut;
        let picture = picture.then(|| base64::prelude::BASE64_STANDARD.encode(&bytes));
        let binary = bytes.iter().take(4096).any(|b| *b == 0);
        let text = if binary {
            String::new()
        } else {
            String::from_utf8_lossy(&bytes).into()
        };
        return Ok(json!({
            "status": status.as_u16(), "reason": status.canonical_reason().unwrap_or(""),
            "url": url.as_str(), "headers": list, "kind": kind, "body": text, "size": size,
            "cut": cut, "broke": broke, "binary": binary, "picture": picture, "hops": hops, "first_ms": first,
        }));
    }
}

/// In words for the user. The error itself may name the address, so it goes only to the panel.
fn said(e: &ureq::Error) -> String {
    match e {
        ureq::Error::HostNotFound => "There is no server with this name".into(),
        ureq::Error::ConnectionFailed => "The server cannot be reached".into(),
        ureq::Error::Timeout(_) => "The server did not answer in time".into(),
        ureq::Error::Io(e) if e.kind() == std::io::ErrorKind::ConnectionRefused => {
            "Nothing answers at this address: the server is not running, or the port is another one"
                .into()
        }
        e => {
            let e = e.to_string();
            if e.contains("certificate") || e.contains("Certificate") {
                format!("The certificate of the server is not trusted ({e})")
            } else {
                e
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;

    fn ask(url: &str) -> Send {
        Send {
            method: "GET".into(),
            url: url.into(),
            headers: vec![],
            body: None,
            timeout_s: 5,
            follow: true,
            any_cert: false,
            cookies: false,
        }
    }

    /// Answers every request with `reply(first line)` and returns the head and body of each.
    fn server(
        n: usize,
        reply: impl Fn(&str) -> String + std::marker::Send + 'static,
    ) -> (u16, std::thread::JoinHandle<Vec<String>>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let t = std::thread::spawn(move || {
            let mut seen = vec![];
            for _ in 0..n {
                let (s, _) = l.accept().unwrap();
                let mut r = BufReader::new(s.try_clone().unwrap());
                let (mut all, mut len) = (String::new(), 0);
                loop {
                    let mut line = String::new();
                    r.read_line(&mut line).unwrap();
                    let low = line.to_ascii_lowercase();
                    if let Some(v) = low.strip_prefix("content-length:") {
                        len = v.trim().parse().unwrap();
                    }
                    all.push_str(&line);
                    if line.trim().is_empty() {
                        break;
                    }
                }
                let mut b = vec![0; len];
                r.read_exact(&mut b).unwrap();
                all.push_str(&String::from_utf8(b).unwrap());
                let a = reply(all.lines().next().unwrap());
                (&s).write_all(a.as_bytes()).unwrap();
                seen.push(all);
            }
            seen
        });
        (port, t)
    }

    #[test]
    fn an_error_answer_is_an_answer() {
        let (port, t) = server(1, |_| {
            "HTTP/1.1 422 X\r\ncontent-type: application/json\r\ncontent-length: 8\r\nconnection: close\r\n\r\n{\"a\": 1}".into()
        });
        let mut r = ask(&format!("http://127.0.0.1:{port}/x"));
        r.method = "POST".into();
        r.headers = vec![("Content-Type".into(), "application/json".into())];
        r.body = Some("{\"b\":2}".into());
        let v = run(r, None, None, false);
        assert_eq!(
            (v["status"].as_u64(), v["body"].as_str()),
            (Some(422), Some("{\"a\": 1}")),
            "{v}"
        );
        let seen = t.join().unwrap();
        assert!(
            seen[0].starts_with("POST /x ") && seen[0].ends_with("{\"b\":2}"),
            "{seen:?}"
        );
    }

    #[test]
    fn with_a_dns_server_of_the_user_no_name_is_looked_up() {
        let (port, t) = server(2, |l| {
            let r = if l.contains("/away") {
                "302 X\r\nlocation: http://name.invalid/"
            } else {
                "200 OK"
            };
            format!("HTTP/1.1 {r}\r\ncontent-length: 0\r\nconnection: close\r\n\r\n")
        });
        let at = |p: &str| {
            run(
                ask(&format!("http://127.0.0.1:{port}{p}")),
                None,
                None,
                true,
            )
        };
        assert_eq!(at("/")["status"], 200);
        assert_eq!(at("/away")["error"], NO_DNS);
        t.join().unwrap();
        assert_eq!(
            run(ask("http://name.invalid/"), None, None, true)["error"],
            NO_DNS
        );
        assert!(!needs_dns(&Url::parse("http://localhost:3000/").unwrap()));
    }

    #[test]
    fn localhost_does_not_wait_for_the_address_without_a_server() {
        let (port, t) = server(1, |_| {
            "HTTP/1.1 200 OK\r\ncontent-length: 0\r\nconnection: close\r\n\r\n".into()
        });
        let v = run(ask(&format!("http://localhost:{port}/")), None, None, true);
        assert_eq!(v["status"], 200, "{v}");
        assert!(v["ms"].as_f64().unwrap() < 1000.0, "{v}");
        t.join().unwrap();
    }

    #[test]
    fn a_get_may_have_a_body() {
        let (port, t) = server(1, |_| {
            "HTTP/1.1 200 OK\r\ncontent-length: 0\r\nconnection: close\r\n\r\n".into()
        });
        let mut r = ask(&format!("http://127.0.0.1:{port}/"));
        r.body = Some("{}".into());
        let v = run(r, None, None, false);
        assert_eq!(v["status"], 200, "{v}");
        assert!(t.join().unwrap()[0].ends_with("{}"));
    }

    #[test]
    fn keys_do_not_follow_to_another_site() {
        let (other, t2) = server(1, |_| {
            "HTTP/1.1 200 OK\r\ncontent-length: 2\r\nconnection: close\r\n\r\nok".into()
        });
        let (port, t) = server(2, move |l| {
            let to = if l.contains("/one") {
                "/two".to_string()
            } else {
                format!("http://127.0.0.1:{other}/three")
            };
            format!("HTTP/1.1 302 X\r\nlocation: {to}\r\ncontent-length: 0\r\nconnection: close\r\n\r\n")
        });
        let mut r = ask(&format!("http://127.0.0.1:{port}/one"));
        r.headers = vec![
            ("Authorization".into(), "Bearer KEY".into()),
            ("X-Api-Key".into(), "KEY2".into()),
            ("Accept".into(), "text/plain".into()),
        ];
        let v = run(r, Some("sid=COOKIE".into()), None, false);
        assert_eq!(
            (v["body"].as_str(), v["hops"].as_array().map(Vec::len)),
            (Some("ok"), Some(2)),
            "{v}"
        );
        for own in t.join().unwrap() {
            assert!(
                own.contains("KEY") && own.contains("KEY2") && own.contains("COOKIE"),
                "{own}"
            );
        }
        let far = &t2.join().unwrap()[0];
        assert!(
            !far.contains("KEY") && !far.contains("COOKIE") && far.contains("text/plain"),
            "{far}"
        );
    }

    #[test]
    fn a_body_stays_on_its_site() {
        let (port, t) = server(1, |_| {
            "HTTP/1.1 307 X\r\nlocation: http://127.0.0.1:1/x\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"
                .into()
        });
        let mut r = ask(&format!("http://127.0.0.1:{port}/"));
        r.method = "POST".into();
        r.body = Some("password=1".into());
        let v = run(r, None, None, false);
        assert_eq!(
            (v["status"].as_u64(), v["hops"].as_array().map(Vec::len)),
            (Some(307), Some(0)),
            "{v}"
        );
        t.join().unwrap();
    }

    #[test]
    fn cookies_need_a_checked_certificate_away_from_this_computer() {
        let mut r = ask("https://example.com/");
        (r.any_cert, r.cookies) = (true, true);
        assert!(check(&r).is_err());
        r.url = "https://app.localhost/".into();
        assert!(check(&r).is_err());
        for ok in [
            "https://localhost:1/",
            "https://127.0.0.2/",
            "https://[::1]/",
        ] {
            r.url = ok.into();
            assert!(check(&r).is_ok(), "{ok}");
        }
        assert!(check_proxied(&r).is_err());
        r.cookies = false;
        assert!(check_proxied(&r).is_ok());
    }

    #[test]
    fn nothing_odd_is_sent() {
        for bad in ["", "example.com", "file:///c:/x", "flux://ui/", "ftp://a/b"] {
            assert!(check(&ask(bad)).is_err(), "{bad}");
        }
        let mut r = ask("http://a.test/");
        r.headers = vec![("a\r\nb".into(), "1".into())];
        assert!(check(&r).is_err());
        r.headers = vec![("a".into(), "1\r\nb: 2".into())];
        assert!(check(&r).is_err());
        r.headers = vec![];
        r.method = "CONNECT".into();
        assert!(check(&r).is_err());
        // A proxy that cannot be used is no reason to go without one.
        r.method = "GET".into();
        assert!(run(r, None, Some("socks5://127.0.0.1:1".into()), false)["error"].is_string());
    }
}
