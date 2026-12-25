//! Chrome extensions end-to-end (docs/EXTENSIONS.md). Needs a desktop session + WebView2.
//! Run: cargo test -p flux --test e2e_ext -- --ignored --nocapture --test-threads=1
//!
//! `unpacked_extension_lifecycle`: loads tests/fixtures/ext/test-ext (content script + MV3 service worker +
//! action popup + options page), checks it in two accounts, per-account and global disable, the popup view,
//! the options tab and removal.
//! `store_ubo_lite_and_dark_reader` needs internet (Chrome Web Store); it only reports what works.
use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{Child, Command},
    sync::{Arc, Mutex},
    thread::sleep,
    time::{Duration, Instant},
};

const FIX: &str = "http://127.0.0.1:8788";
const BEACON: &str = "127.0.0.1:8799";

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
    fn state(&mut self) -> Value {
        self.call(json!({"cmd":"get_state"}))["state"].clone()
    }
    fn new_tab(&mut self, url: &str) -> String {
        self.call(json!({"cmd":"new_tab","url":url,"mode":"isolated"}))["active_tab_id"]
            .as_str()
            .unwrap()
            .to_string()
    }
}

fn wait_for(what: &str, secs: u64, mut ok: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(secs);
    while !ok() {
        assert!(Instant::now() < end, "timed out: {what}");
        sleep(Duration::from_millis(400));
    }
}

/// Collects the request line of every HTTP request to 127.0.0.1:8799 (extension beacons).
fn beacon_server() -> Arc<Mutex<Vec<String>>> {
    let hits = Arc::new(Mutex::new(vec![]));
    let l = TcpListener::bind(BEACON).expect("bind beacon port 8799");
    let h = hits.clone();
    std::thread::spawn(move || {
        for s in l.incoming().flatten() {
            let h = h.clone();
            std::thread::spawn(move || {
                let mut s = s;
                let mut buf = [0u8; 2048];
                if let Ok(n) = s.read(&mut buf) {
                    let req = String::from_utf8_lossy(&buf[..n]);
                    h.lock()
                        .unwrap()
                        .push(req.lines().next().unwrap_or("").to_string());
                }
                let _ = s.write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                );
            });
        }
    });
    hits
}

fn start(tag: &str) -> (Guard, Api, PathBuf) {
    let dir = std::env::temp_dir().join(format!("flux-e2e-ext-{tag}-{}", std::process::id()));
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
    let api = Api::connect(&dir);
    (g, api, dir)
}

/// Review prompt -> accept. Returns the new extension's id.
fn confirm(api: &mut Api, name_part: &str, secs: u64) -> String {
    let mut token = String::new();
    wait_for("install prompt", secs, || {
        let st = api.state();
        match st["ext_prompt"]["key"].as_str() {
            Some(t) => {
                token = t.to_string();
                true
            }
            None => false,
        }
    });
    api.call(json!({"cmd":"ext_confirm","key":token,"accept":true}));
    let mut id = String::new();
    wait_for("extension registered", 20, || {
        let st = api.state();
        match st["extensions"].as_array().and_then(|a| {
            a.iter()
                .find(|e| e["name"].as_str().unwrap_or("").contains(name_part))
        }) {
            Some(e) => {
                id = e["id"].as_str().unwrap().to_string();
                true
            }
            None => false,
        }
    });
    id
}

fn marker(api: &mut Api, tab: &str) -> String {
    api.eval(tab, "document.documentElement?.dataset.dlExt || ''")
        .as_str()
        .unwrap_or("")
        .to_string()
}

fn session_of(api: &mut Api, tab: &str) -> String {
    let st = api.state();
    st["tabs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == tab)
        .unwrap()["session_id"]
        .as_str()
        .unwrap()
        .to_string()
}

#[test]
#[ignore = "needs a desktop session + WebView2; run with --ignored"]
fn unpacked_extension_lifecycle() {
    let beacons = beacon_server();
    let (_g, mut api, _dir) = start("unpacked");
    let ext_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/ext/test-ext");
    let ext_dir = std::fs::canonicalize(ext_dir).unwrap();

    api.call(json!({"cmd":"ext_load_unpacked","path":ext_dir.to_str().unwrap()}));
    let prompt = api.state()["ext_prompt"].clone();
    assert_eq!(prompt["name"], "Flux Test Extension", "{prompt}");
    assert_eq!(prompt["compat"], "full", "{prompt}");
    let id = confirm(&mut api, "Flux Test", 10);
    assert_eq!(id.len(), 32);

    // Two accounts (isolated sessions), created after the install: each profile gets its own copy.
    let url = format!("{FIX}/index.html");
    let (a, b) = (api.new_tab(&url), api.new_tab(&url));
    let (sa, sb) = (session_of(&mut api, &a), session_of(&mut api, &b));
    assert_ne!(sa, sb, "tabs must be in different accounts");
    wait_for("marker in account A", 60, || marker(&mut api, &a) == "1");
    wait_for("marker in account B", 60, || marker(&mut api, &b) == "1");
    wait_for("service worker beacon", 30, || {
        beacons.lock().unwrap().iter().any(|l| l.contains("sw=1"))
    });

    // Per-account off: B loses it, A keeps it.
    api.call(json!({"cmd":"ext_set_session","id":id,"session_id":sb,"enabled":false}));
    wait_for("B marker gone after reload", 30, || {
        api.call(json!({"cmd":"reload","id":b}));
        sleep(Duration::from_secs(2));
        marker(&mut api, &b).is_empty()
    });
    api.call(json!({"cmd":"reload","id":a}));
    wait_for("A keeps marker", 30, || marker(&mut api, &a) == "1");

    // Global off: gone everywhere after reload.
    api.call(json!({"cmd":"ext_set_enabled","id":id,"enabled":false}));
    wait_for("A marker gone after global disable", 30, || {
        api.call(json!({"cmd":"reload","id":a}));
        sleep(Duration::from_secs(2));
        marker(&mut api, &a).is_empty()
    });

    // Back on everywhere; popup opens chrome-extension://<id>/popup.html in the active account.
    api.call(json!({"cmd":"ext_set_enabled","id":id,"enabled":true}));
    api.call(json!({"cmd":"ext_set_session","id":id,"session_id":sb,"enabled":true}));
    wait_for("A marker back", 30, || {
        api.call(json!({"cmd":"reload","id":a}));
        sleep(Duration::from_secs(2));
        marker(&mut api, &a) == "1"
    });
    api.call(json!({"cmd":"activate_tab","id":a}));
    api.call(json!({"cmd":"ext_popup","id":id,"x":900,"y":90}));
    let want = format!("popup=chrome-extension%3A%2F%2F{id}%2Fpopup.html");
    wait_for("popup beacon from chrome-extension:// page", 30, || {
        beacons.lock().unwrap().iter().any(|l| l.contains(&want))
    });
    api.call(json!({"cmd":"ext_close_popup"}));

    // Options page opens as a tab of the active account.
    api.call(json!({"cmd":"ext_options","id":id}));
    let st = api.state();
    let opt = st["active_tab_id"].as_str().unwrap().to_string();
    wait_for("options page loaded", 30, || {
        api.eval(&opt, "document.title").as_str() == Some("Test options")
    });

    // Remove: registry empty, marker gone after reload.
    api.call(json!({"cmd":"ext_remove","id":id}));
    assert!(api.state()["extensions"].as_array().unwrap().is_empty());
    wait_for("marker gone after remove", 30, || {
        api.call(json!({"cmd":"reload","id":a}));
        sleep(Duration::from_secs(2));
        marker(&mut api, &a).is_empty()
    });
}

/// Ad/tracker URLs that are on the common filter lists. Edge's own tracking prevention already blocks some,
/// so the test compares each URL before and after installing uBOL.
const AD_URLS: [&str; 8] = [
    "https://pagead2.googlesyndication.com/pagead/js/adsbygoogle.js",
    "https://www.googletagservices.com/tag/js/gpt.js",
    "https://securepubads.g.doubleclick.net/tag/js/gpt.js",
    "https://static.ads-twitter.com/uwt.js",
    "https://connect.facebook.net/en_US/fbevents.js",
    "https://cdn.taboola.com/libtrc/loader.js",
    "https://s.yimg.com/wi/ytc.js",
    "https://js.adsrvr.org/up_loader.1.1.0.js",
];

/// Per URL: "loaded" or "blocked" (a no-cors fetch rejects when the request is blocked).
fn probe_ads(api: &mut Api, tab: &str) -> Vec<String> {
    let js = format!(
        "Promise.all({}.map(u=>fetch(u+'?x='+Date.now(),{{mode:'no-cors',cache:'no-store'}}).then(()=>'loaded',()=>'blocked')))",
        serde_json::to_string(&AD_URLS).unwrap()
    );
    serde_json::from_value(api.eval(tab, &js)).unwrap_or_default()
}

#[test]
#[ignore = "needs internet (Chrome Web Store) + a desktop session; reports compat findings"]
fn store_ubo_lite_and_dark_reader() {
    let (_g, mut api, _dir) = start("store");
    // Flux's own Shields would block the probe; the test measures the extension alone.
    api.call(json!({"cmd":"set_settings","settings":{"shields":{"enabled":false}}}));
    let tab = api.new_tab(&format!("{FIX}/index.html"));
    wait_for("page loaded", 30, || {
        api.eval(&tab, "document.readyState").as_str() == Some("complete")
    });
    let before = probe_ads(&mut api, &tab);
    println!("ad URLs before uBOL: {before:?}");

    let ubol = "ddkjiahejlhfcafbddmgiahcphecmpfh";
    api.call(json!({"cmd":"ext_install_store","input":ubol}));
    let id = confirm(&mut api, "uBlock", 120);
    let st = api.state();
    let e = st["extensions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["id"] == id)
        .unwrap()
        .clone();
    println!(
        "uBOL: id={id} (requested {ubol}) compat={} reasons={}",
        e["compat"], e["reasons"]
    );
    assert_eq!(id, ubol, "Web Store id must be preserved");
    let mut newly = vec![];
    wait_for("uBOL blocks a URL that loaded before", 90, || {
        api.call(json!({"cmd":"reload","id":tab}));
        sleep(Duration::from_secs(3));
        let after = probe_ads(&mut api, &tab);
        println!("ad URLs with uBOL: {after:?}");
        newly = (0..AD_URLS.len())
            .filter(|&i| {
                before.get(i).map(String::as_str) == Some("loaded")
                    && after.get(i).map(String::as_str) == Some("blocked")
            })
            .map(|i| AD_URLS[i])
            .collect();
        !newly.is_empty()
    });
    println!("blocked only because of uBOL: {newly:?}");

    let dr = "eimadpbcbfnmbkopoojfekhnkhdbieeh";
    api.call(json!({"cmd":"ext_install_store","input":format!("https://chromewebstore.google.com/detail/dark-reader/{dr}")}));
    let id = confirm(&mut api, "Dark Reader", 120);
    let st = api.state();
    let e = st["extensions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["id"] == id)
        .unwrap()
        .clone();
    println!(
        "Dark Reader: id={id} compat={} reasons={}",
        e["compat"], e["reasons"]
    );
    let mut dark = false;
    wait_for("Dark Reader styles the page", 90, || {
        api.call(json!({"cmd":"reload","id":tab}));
        sleep(Duration::from_secs(3));
        dark = api.eval(
            &tab,
            "!!document.querySelector('style.darkreader, [data-darkreader-mode]')",
        ) == json!(true);
        dark
    });
    println!("Dark Reader active on page: {dark}");
}
