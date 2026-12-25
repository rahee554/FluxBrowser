//! Smart cache cleaning end-to-end (docs/EDITIONS.md): a forced trim shrinks the HTTP cache but never touches
//! cookies, localStorage, IndexedDB or the login. Needs a desktop session + WebView2.
//! Run: cargo test -p flux --test e2e_cache -- --ignored --nocapture
use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader, Write},
    net::TcpStream,
    path::{Path, PathBuf},
    process::{Child, Command},
    thread::sleep,
    time::{Duration, Instant},
};

const FIX: &str = "http://127.0.0.1:8788";

struct Guard(Vec<Child>);
impl Drop for Guard {
    fn drop(&mut self) {
        for c in &mut self.0 {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

struct Api {
    r: BufReader<TcpStream>,
    w: TcpStream,
    token: String,
}

impl Api {
    fn connect(dir: &Path) -> Api {
        let end = Instant::now() + Duration::from_secs(60);
        loop {
            if let Ok(j) = std::fs::read_to_string(dir.join("automation.json")) {
                if let Ok(v) = serde_json::from_str::<Value>(&j) {
                    if let Ok(s) = TcpStream::connect(format!("127.0.0.1:{}", v["port"])) {
                        s.set_read_timeout(Some(Duration::from_secs(45))).unwrap();
                        return Api {
                            r: BufReader::new(s.try_clone().unwrap()),
                            w: s,
                            token: v["token"].as_str().unwrap().into(),
                        };
                    }
                }
            }
            assert!(Instant::now() < end, "automation.json never appeared");
            sleep(Duration::from_millis(200));
        }
    }
    fn call(&mut self, mut req: Value) -> Value {
        req["token"] = json!(self.token);
        writeln!(self.w, "{req}").unwrap();
        let mut l = String::new();
        self.r.read_line(&mut l).unwrap();
        let v: Value = serde_json::from_str(&l).unwrap();
        assert_eq!(v["ok"], true, "request {} failed: {v}", req["cmd"]);
        v
    }
    fn eval(&mut self, id: &str, js: &str) -> Value {
        self.call(json!({"cmd":"eval","id":id,"script":js}))["result"].clone()
    }
}

/// Bytes in folders named like Chromium cache folders under `<dir>/WebView2`.
fn cache_bytes(dir: &Path) -> u64 {
    fn size(p: &Path) -> u64 {
        std::fs::read_dir(p)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| match e.metadata() {
                Ok(m) if m.is_dir() => size(&e.path()),
                Ok(m) => m.len(),
                Err(_) => 0,
            })
            .sum()
    }
    fn walk(p: &Path) -> u64 {
        std::fs::read_dir(p)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.metadata().is_ok_and(|m| m.is_dir()))
            .map(|e| {
                if e.file_name().to_string_lossy() == "Cache" {
                    size(&e.path())
                } else {
                    walk(&e.path())
                }
            })
            .sum()
    }
    walk(&dir.join("WebView2"))
}

fn wait_for(what: &str, secs: u64, mut ok: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(secs);
    while !ok() {
        assert!(Instant::now() < end, "timed out: {what}");
        sleep(Duration::from_millis(500));
    }
}

#[test]
#[ignore = "needs a desktop session + WebView2; run with --ignored"]
fn trim_frees_cache_but_keeps_logins() {
    let dir: PathBuf = std::env::temp_dir().join(format!("flux-e2e-cache-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut g = Guard(vec![]);
    g.0.push(
        Command::new(env!("CARGO_BIN_EXE_fixture-server"))
            .arg("8788")
            .spawn()
            .expect("spawn fixture-server"),
    );
    wait_for("fixture server", 10, || {
        TcpStream::connect("127.0.0.1:8788").is_ok()
    });
    g.0.push(
        Command::new(env!("CARGO_BIN_EXE_flux"))
            .env("FLUX_AUTOMATION", "1")
            .env("FLUX_DATA_DIR", &dir)
            .spawn()
            .expect("spawn flux"),
    );
    let mut api = Api::connect(&dir);
    let id = api.call(json!({"cmd":"new_tab","url":format!("{FIX}/cache.html"),"mode":"isolated"}))
        ["active_tab_id"]
        .as_str()
        .unwrap()
        .to_string();
    wait_for("fixture page done", 60, || {
        api.eval(&id, "window.done===true") == json!(true)
    });
    // Chromium writes cache entries lazily.
    wait_for("cache to reach 8 MB", 60, || cache_bytes(&dir) > 8 << 20);
    let before = cache_bytes(&dir);
    println!("cache before trim: {:.1} MB", before as f64 / 1048576.0);

    let r = api.call(json!({"cmd":"cache_trim_now","keep_minutes":0}));
    assert!(r["profiles"].as_u64().unwrap() >= 1, "{r}");
    wait_for("cache to shrink below half", 60, || {
        cache_bytes(&dir) < before / 2
    });
    let after = cache_bytes(&dir);
    println!("cache after trim: {:.1} MB", after as f64 / 1048576.0);

    // Logins and site data are untouched.
    let probe = "(async()=>{const idb=await new Promise((res,rej)=>{const r=indexedDB.open('probe-db',1);\
        r.onsuccess=()=>{const q=r.result.transaction('kv').objectStore('kv').get('probe');q.onsuccess=()=>res(q.result)};r.onerror=()=>rej(r.error)});\
        const who=await (await fetch('/whoami')).text();\
        return document.cookie+'|'+localStorage.getItem('probe')+'|'+idb+'|'+who})()";
    let out = api.eval(&id, probe);
    let out = out.as_str().unwrap();
    assert!(out.contains("user=alice"), "cookie lost: {out}");
    assert!(out.contains("|L|I|"), "localStorage/IndexedDB lost: {out}");
    assert!(out.contains("alice"), "login lost server side: {out}");

    // Metrics: the UI-facing numbers exist.
    let st = api.call(json!({"cmd":"get_state"}));
    assert!(st["state"]["metrics"]["cache_mb"].is_number(), "{st}");
    println!("metrics: {}", st["state"]["metrics"]);
}
