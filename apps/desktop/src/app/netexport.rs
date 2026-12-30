//! Recorded requests as a file in the Downloads folder (dock, Interceptor; docs/NETWORK.md). Only the user starts it;
//! agents have `net_export_har`. Cookies and other sign-in headers are left out unless the user asks for them.
use super::App;
use crate::net::{self, Rec};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::VecDeque;

#[derive(Deserialize, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Format {
    Har,
    Json,
    Curl,
    Csv,
}

/// The answers of one file together (as text).
const MAX_BODIES: usize = 50 << 20;

/// (text or base64, is base64, cut)
type Body = (String, bool, bool);

struct Export {
    tab: String,
    format: Format,
    secrets: bool,
    recs: Vec<Rec>,
    /// Those whose answer is still to be fetched.
    left: VecDeque<usize>,
    bodies: Vec<Option<Body>>,
    size: usize,
}

impl App {
    pub(super) fn net_export(
        &mut self,
        tab: &str,
        ids: &[String],
        format: Format,
        bodies: bool,
        secrets: bool,
    ) {
        if self.is_private_tab(tab) || self.is_secret(tab) {
            let e = "Requests of private windows and the Secret profile cannot be saved";
            return self.toast("error", e);
        }
        let all = self.net.tabs.get(tab).map(net::TabNet::all);
        let recs: Vec<Rec> = all
            .into_iter()
            .flatten()
            .filter(|r| ids.is_empty() || ids.contains(&r.e.req_id))
            .cloned()
            .collect();
        if recs.is_empty() {
            return self.toast("info", "There are no requests to save yet");
        }
        let with = bodies && matches!(format, Format::Har | Format::Json);
        let has = |i: &usize| recs[*i].e.failed.is_none() && recs[*i].e.status.is_some();
        let left = (0..recs.len()).filter(|i| with && has(i)).collect();
        self.net_export_next(Export {
            tab: tab.into(),
            format,
            secrets,
            left,
            bodies: vec![None; recs.len()],
            recs,
            size: 0,
        });
    }

    fn net_export_next(&mut self, mut e: Export) {
        let next = e.left.pop_front().filter(|_| e.size < MAX_BODIES);
        // Without its page there is nobody to ask for the rest.
        let Some(i) = next.filter(|_| self.views.get(&e.tab).is_some()) else {
            return self.net_export_write(&e);
        };
        let p = json!({"requestId": e.recs[i].e.req_id});
        let tab = e.tab.clone();
        self.cdp(&tab, "Network.getResponseBody", p, move |app, r| {
            // The browser keeps only the latest ones: an answer that is gone is left out.
            if let Ok(b) = r {
                let b64 = b["base64Encoded"].as_bool().unwrap_or(false);
                let (s, cut) = net::cap_body(b["body"].as_str().unwrap_or(""), b64);
                e.size += s.len();
                e.bodies[i] = Some((s, b64, cut));
            }
            app.net_export_next(e);
        });
    }

    fn net_export_write(&self, e: &Export) {
        let (text, ext) = match e.format {
            Format::Har => (har(e), "har"),
            Format::Json => (list(e), "json"),
            Format::Curl => (curl(e), "sh"),
            Format::Csv => (csv(&e.recs), "csv"),
        };
        let host = self
            .b
            .tab(&e.tab)
            .and_then(|t| url::Url::parse(&t.url).ok());
        let host = host.and_then(|u| u.host_str().map(String::from));
        let when: String = net::iso8601(super::now_ms() as f64)
            .chars()
            .filter(char::is_ascii_digit)
            .take(14)
            .collect();
        let name = format!("requests-{}-{when}", host.unwrap_or_else(|| "tab".into()));
        let name: String = name
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || "-.".contains(c) {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let dir =
            dirs::download_dir().unwrap_or_else(|| self.views.data_dir.with_file_name("exports"));
        let r = std::fs::create_dir_all(&dir).and_then(|()| write_new(&dir, &name, ext, &text));
        match r {
            Ok(p) => {
                let n = e.recs.len();
                let s = if n == 1 { "" } else { "s" };
                self.toast("info", &format!("{n} request{s} saved: {}", p.display()));
            }
            Err(e) => self.toast("error", &format!("The requests could not be saved: {e}")),
        }
    }
}

/// Never over a file that is there.
fn write_new(
    dir: &std::path::Path,
    name: &str,
    ext: &str,
    text: &str,
) -> std::io::Result<std::path::PathBuf> {
    use std::io::Write;
    for n in 1.. {
        let more = if n == 1 {
            String::new()
        } else {
            format!(" ({n})")
        };
        let p = dir.join(format!("{name}{more}.{ext}"));
        match std::fs::File::create_new(&p) {
            Ok(mut f) => return f.write_all(text.as_bytes()).map(|()| p),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && n < 100 => {}
            Err(e) => return Err(e),
        }
    }
    unreachable!()
}

fn shown(h: &net::Headers, secrets: bool) -> net::Headers {
    if secrets {
        h.clone()
    } else {
        net::redact_saved(h)
    }
}

fn har(e: &Export) -> String {
    let recs: Vec<Rec> = e
        .recs
        .iter()
        .map(|r| {
            let mut r = r.clone();
            r.req_headers = shown(&r.req_headers, e.secrets);
            r.res_headers = shown(&r.res_headers, e.secrets);
            r
        })
        .collect();
    let all: Vec<&Rec> = recs.iter().collect();
    let mut v = net::har(&all, e.secrets, env!("CARGO_PKG_VERSION"));
    for (i, b) in e.bodies.iter().enumerate() {
        if let Some((text, b64, cut)) = b {
            let c = &mut v["log"]["entries"][i]["response"]["content"];
            c["text"] = json!(text);
            if *b64 {
                c["encoding"] = json!("base64");
            }
            if *cut {
                c["comment"] = json!("cut at 5 MB");
            }
        }
    }
    serde_json::to_string_pretty(&v).unwrap_or_default()
}

/// Easier to read, for a person or an AI agent, than HAR.
fn list(e: &Export) -> String {
    let one = |(r, b): (&Rec, &Option<Body>)| {
        let of = |h: &net::Headers| -> Value {
            shown(h, e.secrets)
                .into_iter()
                .map(|(k, v)| json!([k, v]))
                .collect()
        };
        let mut v = json!({
            "method": r.e.method, "url": r.e.url, "type": r.e.rtype, "status": r.e.status,
            "started": net::iso8601(r.e.start_ms), "ms": r.e.total_ms, "size": r.e.size,
            "failed": r.e.failed, "request_headers": of(&r.req_headers), "request_body": r.post,
            "response_headers": of(&r.res_headers),
        });
        if let Some((text, b64, cut)) = b {
            // JSON inside JSON is shown as what it is.
            let parsed = (!b64 && !cut).then(|| serde_json::from_str::<Value>(text).ok());
            v["response_body"] = parsed.flatten().unwrap_or_else(|| json!(text));
            v["response_body_base64"] = json!(b64);
            v["response_body_cut"] = json!(cut);
        }
        v
    };
    let all: Vec<Value> = e.recs.iter().zip(&e.bodies).map(one).collect();
    serde_json::to_string_pretty(&all).unwrap_or_default()
}

fn curl(e: &Export) -> String {
    let one = |r: &Rec| {
        let mut r = r.clone();
        if !e.secrets {
            r.req_headers.retain(|(k, _)| !net::is_secret_saved(k));
        }
        net::curl(&r) + "\n"
    };
    e.recs.iter().map(one).collect()
}

fn csv(recs: &[Rec]) -> String {
    // What begins like this would run as a formula in a spreadsheet.
    let cell = |s: String| {
        let safe = if s.starts_with(['=', '+', '-', '@', '\t', '\r']) {
            "'"
        } else {
            ""
        };
        format!("\"{safe}{}\"", s.replace('"', "\"\""))
    };
    let num = |v: Option<f64>| v.map_or(String::new(), |v| format!("{v:.0}"));
    let mut out = "method,url,type,status,mime,size,started,ms,failed\r\n".to_string();
    for r in recs {
        let e = &r.e;
        let row = [
            e.method.clone(),
            e.url.clone(),
            e.rtype.clone(),
            e.status.map_or(String::new(), |s| s.to_string()),
            e.mime.clone().unwrap_or_default(),
            num(e.size.map(|s| s as f64)),
            net::iso8601(e.start_ms),
            num(e.total_ms),
            e.failed.clone().unwrap_or_default(),
        ];
        out += &row.map(cell).join(",");
        out += "\r\n";
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn some() -> Export {
        let mut r = Rec::default();
        r.e.method = "POST".into();
        r.e.url = "https://a.test/x?q=\"1\"".into();
        r.e.status = Some(200);
        r.e.mime = Some("=cmd".into());
        r.req_headers = vec![
            ("Cookie".into(), "sid=KEY".into()),
            ("Accept".into(), "*/*".into()),
            ("X-Api-Key".into(), "KEY".into()),
            ("X-CSRF".into(), "KEY".into()),
            ("x-Auth-Token".into(), "KEY".into()),
            ("Client-Secret".into(), "KEY".into()),
            ("X-Session-Id".into(), "KEY".into()),
        ];
        r.res_headers = vec![("Set-Cookie".into(), "sid=KEY".into())];
        r.post = Some("a=1".into());
        Export {
            tab: "t".into(),
            format: Format::Har,
            secrets: false,
            recs: vec![r],
            left: VecDeque::new(),
            bodies: vec![Some(("{\"n\": 5}".into(), false, false))],
            size: 0,
        }
    }

    #[test]
    fn sign_in_headers_are_saved_only_when_asked_for() {
        let mut e = some();
        for f in [har, list, curl] {
            assert!(!f(&e).contains("KEY"), "{}", f(&e));
        }
        assert!(!curl(&e).to_lowercase().contains("cookie") && curl(&e).contains("Accept"));
        e.secrets = true;
        for f in [har, list, curl] {
            assert!(f(&e).contains("KEY"));
        }
    }

    #[test]
    fn answers_are_in_the_file() {
        let e = some();
        let h: Value = serde_json::from_str(&har(&e)).unwrap();
        assert_eq!(
            h["log"]["entries"][0]["response"]["content"]["text"],
            "{\"n\": 5}"
        );
        let l: Value = serde_json::from_str(&list(&e)).unwrap();
        assert_eq!(l[0]["response_body"]["n"], 5);
        assert_eq!(l[0]["request_body"], "a=1");
    }

    #[test]
    fn a_table_holds_no_formula_and_no_file_is_replaced() {
        let t = csv(&some().recs);
        assert!(t.contains("\"'=cmd\"") && t.contains("q=\"\"1\"\""), "{t}");
        let dir = std::env::temp_dir().join(format!("flux-export-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let a = write_new(&dir, "x", "csv", "1").unwrap();
        let b = write_new(&dir, "x", "csv", "2").unwrap();
        assert!(a != b && std::fs::read_to_string(&a).unwrap() == "1");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
