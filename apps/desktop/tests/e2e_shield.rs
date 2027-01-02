//! End-to-end Flux Shields (docs/PRIVACY.md) against the real app (GUI + WebView2 required).
//! Uses a LOCAL filter list (FLUX_SHIELD_LISTS): no network access.
//! Run: cargo test -p flux --test e2e_shield -- --ignored --nocapture
use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader, Write},
    net::TcpStream,
    path::{Path, PathBuf},
    process::{Child, Command},
    thread::sleep,
    time::{Duration, Instant},
};

const PORT: &str = "8795";
const FIX: &str = "http://127.0.0.1:8795";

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
            if let Ok(j) = std::fs::read_to_string(dir.join("automation.json"))
                && let Ok(v) = serde_json::from_str::<Value>(&j)
                && let Ok(s) = TcpStream::connect(format!("127.0.0.1:{}", v["port"]))
            {
                s.set_read_timeout(Some(Duration::from_secs(45))).unwrap();
                return Api {
                    r: BufReader::new(s.try_clone().unwrap()),
                    w: s,
                    token: v["token"].as_str().unwrap().into(),
                };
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
    /// Poll `js` until it is truthy.
    fn until(&mut self, id: &str, js: &str) -> Value {
        let end = Instant::now() + Duration::from_secs(20);
        loop {
            let v = self.raw(json!({"cmd":"eval","id":id,"script":js}));
            if v["ok"] == true
                && !v["result"].is_null()
                && v["result"] != false
                && v["result"] != ""
            {
                return v["result"].clone();
            }
            assert!(Instant::now() < end, "timed out waiting for {js}: {v}");
            sleep(Duration::from_millis(250));
        }
    }
    /// Poll `js` until it equals `want`.
    fn until_eq(&mut self, id: &str, js: &str, want: Value) {
        let end = Instant::now() + Duration::from_secs(25);
        loop {
            let v = self.raw(json!({"cmd":"eval","id":id,"script":js}));
            if v["ok"] == true && v["result"] == want {
                return;
            }
            assert!(
                Instant::now() < end,
                "timed out waiting for {js} == {want}: {v}"
            );
            sleep(Duration::from_millis(250));
        }
    }
    /// Wait until `Tab.error` is as asked.
    fn until_error(&mut self, id: &str, want: fn(&Value) -> bool) {
        let end = Instant::now() + Duration::from_secs(20);
        loop {
            let st = self.call(json!({"cmd":"get_state"}))["state"].clone();
            let mut tabs = st["tabs"].as_array().unwrap().iter();
            let got = tabs.find(|t| t["id"] == id).unwrap()["error"].clone();
            if want(&got) {
                return;
            }
            assert!(Instant::now() < end, "the error of the tab stays {got}");
            sleep(Duration::from_millis(250));
        }
    }
    fn list(&mut self, id: &str, extra: Value) -> Vec<Value> {
        let mut req = json!({"cmd":"net_list","id":id});
        req.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        self.call(req)["entries"].as_array().unwrap().clone()
    }
    /// Wait for a completed (or failed) request matching `pat` (glob).
    fn wait_req(&mut self, id: &str, pat: &str) -> Value {
        self.call(json!({"cmd":"net_wait_for","id":id,"url_pattern":pat,"timeout_ms":20000}))
            ["entry"]
            .clone()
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

fn blocked_count(api: &mut Api, tab: &str) -> u64 {
    let st = api.call(json!({"cmd":"get_state"}))["state"].clone();
    st["tabs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == tab)
        .unwrap()["shield_blocked"]
        .as_u64()
        .unwrap()
}

#[test]
#[ignore = "needs a desktop session + WebView2; run with --ignored"]
fn shields_block_hide_strip_and_gpc() {
    let dir: PathBuf = std::env::temp_dir().join(format!("flux-shield-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let list =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/shield/test-list.txt");
    let mut g = Guard(vec![]);
    g.0.push(
        Command::new(env!("CARGO_BIN_EXE_fixture-server"))
            .arg(PORT)
            .spawn()
            .expect("spawn fixture-server"),
    );
    let end = Instant::now() + Duration::from_secs(10);
    while TcpStream::connect(format!("127.0.0.1:{PORT}")).is_err() {
        assert!(Instant::now() < end, "fixture server not up");
        sleep(Duration::from_millis(100));
    }
    g.0.push(
        Command::new(env!("CARGO_BIN_EXE_flux"))
            .env("FLUX_AUTOMATION", "1")
            .env("FLUX_DATA_DIR", &dir)
            .env("FLUX_SHIELD_LISTS", list.canonicalize().unwrap())
            .spawn()
            .expect("spawn flux"),
    );
    let mut api = Api::connect(&dir);

    // The settings snapshot reports the local list as loaded.
    let st = api.call(json!({"cmd":"get_state"}))["state"].clone();
    assert_eq!(
        st["settings"]["shields"]["lists"][0]["id"], "custom",
        "{st}"
    );
    assert!(
        st["settings"]["shields"]["lists"][0]["rules"]
            .as_u64()
            .unwrap()
            >= 3
    );
    assert_eq!(st["settings"]["privacy"]["gpc"], true);

    let tab = api
        .call(json!({"cmd":"new_tab","url":format!("{FIX}/index.html"),"mode":"isolated"}))
        ["active_tab_id"]
        .as_str()
        .unwrap()
        .to_string();
    api.until(
        &tab,
        "location.pathname==='/index.html' && document.readyState==='complete'",
    );
    api.call(json!({"cmd":"net_capture","id":tab,"on":true}));
    api.call(json!({"cmd":"navigate","id":tab,"url":format!("{FIX}/shield-ads.html")}));
    api.until(
        &tab,
        "location.pathname==='/shield-ads.html' && document.readyState==='complete'",
    );

    // 1. Network blocking: script never ran, pixel failed, the allowed script ran.
    api.until_eq(
        &tab,
        "window.__banner===undefined && window.__ok===1",
        json!(true),
    );
    api.until_eq(&tab, "document.getElementById('px').naturalWidth", json!(0));
    // Logged with the shield flag, and counted.
    let banner = api.wait_req(&tab, "*/ads/banner.js");
    assert_eq!(banner["blocked_by_shield"], true, "{banner}");
    let pixel = api.wait_req(&tab, "*/track/pixel.gif");
    assert_eq!(pixel["blocked_by_shield"], true, "{pixel}");
    let ok = api.list(&tab, json!({"text":"ads/ok.js"}));
    assert_eq!(ok[0]["blocked_by_shield"], false, "{ok:?}");
    assert_eq!(ok[0]["status"], 200);
    assert_eq!(blocked_count(&mut api, &tab), 2);
    let st = api.call(json!({"cmd":"get_state"}))["state"].clone();
    assert_eq!(st["shield_stats"]["total_blocked"], 2);
    assert_eq!(st["shield_stats"]["per_tab"][&tab], 2);

    // 2. Cosmetic: generic `##.ad-banner` hides the element; other content stays.
    api.until_eq(
        &tab,
        "getComputedStyle(document.getElementById('ad')).display",
        json!("none"),
    );
    assert_eq!(
        api.eval(
            &tab,
            "getComputedStyle(document.getElementById('content')).display"
        ),
        "block"
    );

    // 3. Tracking parameters are stripped from top-level navigations; others stay.
    api.call(json!({"cmd":"navigate","id":tab,"url":format!("{FIX}/shield-ads.html?utm_source=x&keep=1&fbclid=abc")}));
    api.until_eq(&tab, "location.search", json!("?keep=1"));

    // 4. GPC: header on requests (seen by the server) and navigator.globalPrivacyControl.
    let hdr = "fetch('/api/echo-headers',{cache:'no-store'}).then(r=>r.json()).then(j=>j.headers['sec-gpc']||'')";
    api.until_eq(&tab, hdr, json!("1"));
    api.until_eq(&tab, "navigator.globalPrivacyControl===true", json!(true));

    // 5. Shields down for the host: everything loads, nothing is hidden or counted.
    api.call(json!({"cmd":"shield_site","host":"127.0.0.1","enabled":false}));
    let st = api.call(json!({"cmd":"get_state"}))["state"].clone();
    assert_eq!(st["shield_sites_disabled"], json!(["127.0.0.1"]));
    api.call(json!({"cmd":"navigate","id":tab,"url":format!("{FIX}/shield-ads.html?n=2")}));
    api.until_eq(&tab, "window.__banner===1", json!(true));
    api.until_eq(&tab, "document.getElementById('px').naturalWidth", json!(1));
    assert_eq!(
        api.eval(
            &tab,
            "getComputedStyle(document.getElementById('ad')).display"
        ),
        "block"
    );
    assert_eq!(blocked_count(&mut api, &tab), 0);
    api.until_eq(&tab, "location.search", json!("?n=2"));
    api.call(json!({"cmd":"navigate","id":tab,"url":format!("{FIX}/shield-ads.html?utm_a=1&n=3")}));
    api.until_eq(&tab, "location.search", json!("?utm_a=1&n=3"));

    // 6. Back on: blocked again.
    api.call(json!({"cmd":"shield_site","host":"127.0.0.1","enabled":true}));
    api.call(json!({"cmd":"navigate","id":tab,"url":format!("{FIX}/shield-ads.html?n=4")}));
    api.until_eq(
        &tab,
        "window.__banner===undefined && window.__ok===1",
        json!(true),
    );
    api.until_eq(
        &tab,
        "getComputedStyle(document.getElementById('ad')).display",
        json!("none"),
    );

    // 7. Per-session override beats the global switch in both directions.
    let sid = api.call(json!({"cmd":"get_state"}))["state"]["tabs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == tab.as_str())
        .unwrap()["session_id"]
        .as_str()
        .unwrap()
        .to_string();
    api.call(json!({"cmd":"shield_session","session_id":sid,"enabled":false}));
    api.call(json!({"cmd":"navigate","id":tab,"url":format!("{FIX}/shield-ads.html?n=5")}));
    api.until_eq(&tab, "window.__banner===1", json!(true));
    api.call(json!({"cmd":"set_settings","settings":{"shields":{"enabled":false}}}));
    api.call(json!({"cmd":"shield_session","session_id":sid,"enabled":true}));
    api.call(json!({"cmd":"navigate","id":tab,"url":format!("{FIX}/shield-ads.html?n=6")}));
    api.until_eq(
        &tab,
        "window.__banner===undefined && window.__ok===1",
        json!(true),
    );
    api.call(json!({"cmd":"shield_session","session_id":sid,"enabled":null}));
    api.call(json!({"cmd":"navigate","id":tab,"url":format!("{FIX}/shield-ads.html?n=7")}));
    api.until_eq(&tab, "window.__banner===1", json!(true)); // global off, no override
    api.call(json!({"cmd":"set_settings","settings":{"shields":{"enabled":true}}}));

    // 8. Local addresses are never upgraded to https.
    api.call(json!({"cmd":"navigate","id":tab,"url":"http://localhost:8795/shield-ads.html?n=8"}));
    api.until_eq(
        &tab,
        "location.protocol+location.host",
        json!("http:localhost:8795"),
    );

    // 8b. Public hosts are upgraded (and cleaned of tracking params); the .invalid host cannot load, which
    // is reported instead of silently falling back to http.
    api.call(
        json!({"cmd":"navigate","id":tab,"url":"http://shield-upgrade.invalid/p?utm_a=1&k=2"}),
    );
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        let st = api.call(json!({"cmd":"get_state"}))["state"].clone();
        let url = st["tabs"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["id"] == tab.as_str())
            .unwrap()["url"]
            .as_str()
            .unwrap()
            .to_string();
        if url == "https://shield-upgrade.invalid/p?k=2" {
            break;
        }
        assert!(Instant::now() < end, "never upgraded, url is {url}");
        sleep(Duration::from_millis(250));
    }

    // 9. A third-party frame cannot keep a cookie (block_3p_cookies is on by default).
    api.call(json!({"cmd":"navigate","id":tab,"url":format!("{FIX}/shield-3p.html")}));
    let tp = api.until(&tab, "window.tp!=='pending' ? 'done:'+window.tp : ''");
    println!("third-party frame cookie probe: {tp}");
    assert!(
        !tp.as_str().unwrap_or("").contains("tp=1"),
        "third-party cookie was stored: {tp}"
    );

    // 9b. Frames and workers are filtered too: a cross-origin iframe script, a worker importScripts and
    // a worker fetch are all blocked and counted (3 total).
    api.call(json!({"cmd":"navigate","id":tab,"url":format!("{FIX}/shield-frames.html")}));
    let wr = api.until(&tab, "window.w!=='pending' ? JSON.stringify(window.w) : ''");
    let wr: Value = serde_json::from_str(wr.as_str().unwrap()).unwrap();
    assert_eq!(
        wr["imp"], "blocked",
        "worker importScripts not blocked: {wr}"
    );
    assert_eq!(wr["ran"], false, "{wr}");
    assert_eq!(wr["fetch"], 403, "worker fetch not blocked: {wr}");
    let end = Instant::now() + Duration::from_secs(10);
    while blocked_count(&mut api, &tab) < 3 && Instant::now() < end {
        sleep(Duration::from_millis(250));
    }
    assert_eq!(
        blocked_count(&mut api, &tab),
        3,
        "frame/worker blocks not counted"
    );

    // 9c. A whole page that is blocked says so, also with a fragment, and opens once the site is allowed.
    api.call(
        json!({"cmd":"navigate","id":tab,"url":"http://blocked.localhost:8795/index.html#part"}),
    );
    api.until_error(&tab, |e| e == "blocked");
    api.call(json!({"cmd":"shield_site","host":"blocked.localhost","enabled":false}));
    api.call(json!({"cmd":"reload","id":tab}));
    api.until_error(&tab, |e| e.is_null());
    api.call(json!({"cmd":"shield_site","host":"blocked.localhost","enabled":true}));
    api.call(json!({"cmd":"navigate","id":tab,"url":format!("{FIX}/index.html")}));
    api.until_error(&tab, |e| e.is_null());

    // 10. WebRTC does not expose local/public addresses.
    let rtc = "new Promise(res=>{const pc=new RTCPeerConnection({iceServers:[{urls:'stun:stun.l.google.com:19302'}]});pc.createDataChannel('x');const c=[];pc.onicecandidate=e=>{if(e.candidate)c.push(e.candidate.candidate)};pc.createOffer().then(o=>pc.setLocalDescription(o));setTimeout(()=>{pc.close();res(c.join('|'))},4000)})";
    let cands = api.eval(&tab, rtc);
    println!("webrtc candidates: {cands}");
    assert_eq!(cands, "", "WebRTC leaked ICE candidates");
    quit(&mut g.0[1]);
}
