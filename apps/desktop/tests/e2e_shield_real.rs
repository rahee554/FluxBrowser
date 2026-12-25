//! Real filter lists + real sites (network). Run: cargo test -p flux --test e2e_shield_real -- --ignored --nocapture
use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader, Write},
    net::TcpStream,
    path::{Path, PathBuf},
    process::{Child, Command},
    thread::sleep,
    time::{Duration, Instant},
};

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
    fn raw(&mut self, mut req: Value) -> Value {
        req["token"] = json!(self.token);
        writeln!(self.w, "{req}").unwrap();
        let mut l = String::new();
        self.r.read_line(&mut l).unwrap();
        serde_json::from_str(&l).unwrap()
    }
    fn call(&mut self, req: Value) -> Value {
        let v = self.raw(req.clone());
        assert_eq!(v["ok"], true, "request {} failed: {v}", req["cmd"]);
        v
    }
    fn eval(&mut self, id: &str, js: &str) -> Value {
        self.call(json!({"cmd":"eval","id":id,"script":js}))["result"].clone()
    }
    fn list(&mut self, id: &str, extra: Value) -> Vec<Value> {
        let mut req = json!({"cmd":"net_list","id":id});
        req.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        self.call(req)["entries"].as_array().unwrap().clone()
    }
}

fn quit(c: &mut Child) {
    let _ = Command::new("taskkill")
        .args(["/PID", &c.id().to_string()])
        .output();
    let end = Instant::now() + Duration::from_secs(20);
    while Instant::now() < end {
        if c.try_wait().unwrap().is_some() {
            return;
        }
        sleep(Duration::from_millis(200));
    }
    let _ = c.kill();
    let _ = c.wait();
}

fn tabinfo(api: &mut Api, tab: &str) -> Value {
    api.call(json!({"cmd":"get_state"}))["state"]["tabs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == tab)
        .unwrap()
        .clone()
}

fn visit(api: &mut Api, tab: &str, url: &str, label: &str, shot: &str) {
    api.call(json!({"cmd":"net_clear","id":tab}));
    api.call(json!({"cmd":"navigate","id":tab,"url":url}));
    sleep(Duration::from_secs(5));
    // 30s of scrolling to trigger lazy ads; the capture log is a ring, so collect blocked entries as we go.
    api.eval(
        tab,
        "window.__sc=setInterval(()=>window.scrollBy(0,400),500),0",
    );
    let mut seen: std::collections::BTreeMap<String, Value> = Default::default();
    let mut total = 0;
    for _ in 0..10 {
        sleep(Duration::from_secs(3));
        let es = api.list(tab, json!({"limit":500}));
        total = total.max(es.len());
        for e in es.into_iter().filter(|e| e["blocked_by_shield"] == true) {
            seen.insert(e["req_id"].to_string(), e);
        }
    }
    api.eval(tab, "clearInterval(window.__sc),0");
    let t = tabinfo(api, tab);
    let bl: Vec<&Value> = seen.values().collect();
    let es = vec![0; total];
    let mut hosts: std::collections::BTreeMap<String, u32> = Default::default();
    for e in &bl {
        let u = e["url"].as_str().unwrap_or("");
        let h = u
            .split("://")
            .nth(1)
            .unwrap_or(u)
            .split('/')
            .next()
            .unwrap_or("")
            .to_string();
        *hosts.entry(h).or_default() += 1;
    }
    let mut hv: Vec<_> = hosts.into_iter().collect();
    hv.sort_by_key(|h| std::cmp::Reverse(h.1));
    for e in &bl {
        println!("BLOCKED {label} {}", e["url"]);
    }
    println!(
        "RESULT {label} url={url} title={:?} total={} blocked={} tab.shield_blocked={} hosts={:?}",
        t["title"],
        es.len(),
        bl.len(),
        t["shield_blocked"],
        &hv[..hv.len().min(12)]
    );
    let ch = api.eval(tab, "document.body? document.body.innerText.length : -1");
    println!("RESULT {label} bodytext_len={ch}");
    let r = api.call(json!({"cmd":"screenshot","id":tab}));
    println!("RESULT {label} screenshot={}", r["path"]);
    if !shot.is_empty() {
        let _ = std::fs::copy(r["path"].as_str().unwrap(), shot);
    }
}

#[test]
#[ignore = "network + desktop session"]
fn real_lists_block_real_ads() {
    let dir: PathBuf =
        std::env::temp_dir().join(format!("flux-shield-real-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let sp = std::env::var("SCRATCH").unwrap();
    let mut g = Guard(vec![]);
    g.0.push(
        Command::new(env!("CARGO_BIN_EXE_flux"))
            .env("FLUX_AUTOMATION", "1")
            .env("FLUX_DATA_DIR", &dir)
            .env_remove("FLUX_SHIELD_LISTS")
            .spawn()
            .unwrap(),
    );
    let mut api = Api::connect(&dir);
    let end = Instant::now() + Duration::from_secs(120);
    loop {
        let st = api.call(json!({"cmd":"get_state"}))["state"].clone();
        let l = st["settings"]["shields"]["lists"].clone();
        let ok = l
            .as_array()
            .map(|a| {
                a.iter()
                    .any(|x| x["enabled"] == true && x["rules"].as_u64().unwrap_or(0) > 0)
            })
            .unwrap_or(false);
        if ok {
            println!("RESULT lists={l}");
            break;
        }
        if Instant::now() > end {
            println!("RESULT lists TIMEOUT {l}");
            break;
        }
        sleep(Duration::from_secs(2));
    }
    let tab = api.call(json!({"cmd":"new_tab","url":"about:blank","mode":"isolated"}))
        ["active_tab_id"]
        .as_str()
        .unwrap()
        .to_string();
    sleep(Duration::from_secs(2));
    api.call(json!({"cmd":"net_capture","id":tab,"on":true}));
    let sites = [
        ("speedtest", "https://www.speedtest.net", "speedtest.net"),
        ("cnn", "https://edition.cnn.com", "edition.cnn.com"),
        ("verge", "https://www.theverge.com", "www.theverge.com"),
    ];
    for (n, u, h) in sites {
        visit(
            &mut api,
            &tab,
            u,
            &format!("{n}-UP"),
            &format!("{sp}/shield-{n}-up.png"),
        );
        api.call(json!({"cmd":"shield_site","host":h,"enabled":false}));
        visit(
            &mut api,
            &tab,
            u,
            &format!("{n}-DOWN"),
            &format!("{sp}/shield-{n}-down.png"),
        );
        api.call(json!({"cmd":"shield_site","host":h,"enabled":true}));
    }
    api.call(json!({"cmd":"navigate","id":tab,"url":"https://d3ward.github.io/toolz/adblock"}));
    sleep(Duration::from_secs(5));
    let _ = api.raw(
        json!({"cmd":"eval","id":tab,"script":"document.querySelector('#start,.start,button')&&0"}),
    );
    sleep(Duration::from_secs(20));
    let txt = api.eval(&tab, "document.body.innerText");
    println!(
        "RESULT adblocktest text={}",
        txt.as_str()
            .unwrap_or("")
            .chars()
            .take(1500)
            .collect::<String>()
    );
    let r = api.call(json!({"cmd":"screenshot","id":tab}));
    let _ = std::fs::copy(
        r["path"].as_str().unwrap(),
        format!("{sp}/shield-adblocktest.png"),
    );
    quit(&mut g.0[0]);
}
