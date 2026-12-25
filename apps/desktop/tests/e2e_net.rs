//! End-to-end network tools + page control (Phase 10) against the real app (GUI + WebView2 required).
//! Run: cargo test -p flux --test e2e_net -- --ignored --nocapture
use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader, Write},
    net::TcpStream,
    path::{Path, PathBuf},
    process::{Child, Command},
    thread::sleep,
    time::{Duration, Instant},
};

const PORT: &str = "8788";
const FIX: &str = "http://127.0.0.1:8788";
const PROXY_PORT: &str = "8789";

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
    /// Create a session by name, return its id.
    fn session(&mut self, name: &str) -> String {
        self.call(json!({"cmd":"create_session","name":name}));
        let st = self.call(json!({"cmd":"get_state"}))["state"].clone();
        st["sessions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["name"] == name)
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string()
    }
    fn tab_isolated(&mut self, url: &str) -> String {
        self.call(json!({"cmd":"new_tab","url":url,"mode":"isolated"}))["active_tab_id"]
            .as_str()
            .unwrap()
            .to_string()
    }
    fn tab_in(&mut self, sid: &str, url: &str) -> String {
        self.call(json!({"cmd":"new_tab","url":url,"mode":"existing","session_id":sid}))
            ["active_tab_id"]
            .as_str()
            .unwrap()
            .to_string()
    }
    fn rule(&mut self, scope: Value, pattern: &str, action: Value) -> String {
        let id = self.call(
            json!({"cmd":"net_rule_add","rule":{"scope":scope,"pattern":pattern,"action":action}}),
        )["rule_id"]
            .as_str()
            .unwrap()
            .to_string();
        sleep(Duration::from_millis(700)); // Fetch.enable round trip
        id
    }
    fn rule_rm(&mut self, id: &str) {
        self.call(json!({"cmd":"net_rule_delete","rule_id":id}));
        sleep(Duration::from_millis(700));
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

/// `ref` of the first snapshot line containing `needle`.
fn ref_of(snap: &str, needle: &str) -> String {
    let line = snap
        .lines()
        .find(|l| l.contains(needle))
        .unwrap_or_else(|| panic!("no '{needle}' in snapshot:\n{snap}"));
    let i = line.find("[ref=").unwrap() + 5;
    line[i..line[i..].find(']').unwrap() + i].to_string()
}

#[test]
#[ignore = "needs a desktop session + WebView2; run with --ignored"]
fn network_tools_and_page_control() {
    let dir: PathBuf = std::env::temp_dir().join(format!("flux-net-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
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
            .spawn()
            .expect("spawn flux"),
    );
    g.0.push(
        Command::new(env!("CARGO_BIN_EXE_fixture-server"))
            .args(["--proxy", PROXY_PORT])
            .spawn()
            .expect("spawn fixture proxy"),
    );
    let mut api = Api::connect(&dir);

    let tab = api
        .call(json!({"cmd":"new_tab","url":format!("{FIX}/index.html"),"mode":"isolated"}))
        ["active_tab_id"]
        .as_str()
        .unwrap()
        .to_string();
    api.until(&tab, "document.readyState==='complete'");
    api.call(json!({"cmd":"net_capture","id":tab,"on":true}));
    api.call(json!({"cmd":"navigate","id":tab,"url":format!("{FIX}/net.html")}));

    // Capture: /api/json with status 200, body, redacted Set-Cookie.
    let e = api.wait_req(&tab, "*/api/json?from=load");
    assert_eq!(e["status"], 200, "{e}");
    let found = api.list(
        &tab,
        json!({"text":"api/json","status":"2xx","method":"GET"}),
    );
    assert!(!found.is_empty());
    let d = api.call(json!({"cmd":"net_get","id":tab,"req_id":e["req_id"],"body":true}));
    assert!(d["body"]["text"].as_str().unwrap().contains("world"), "{d}");
    assert!(d["curl"].as_str().unwrap().starts_with("curl "));
    let hdrs = d["res_headers"].to_string();
    assert!(
        !hdrs.contains("fxs=server"),
        "Set-Cookie must be redacted: {hdrs}"
    );

    // Console capture.
    api.until(&tab, "document.getElementById('res').textContent");
    let logs = api.call(json!({"cmd":"console_logs","id":tab,"level":"log"}))["logs"].to_string();
    assert!(logs.contains("hello-console"), "{logs}");

    // Cookies of the session.
    let st = api.call(json!({"cmd":"get_state"}))["state"].clone();
    let sid = st["tabs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == tab.as_str())
        .unwrap()["session_id"]
        .as_str()
        .unwrap()
        .to_string();
    let cookies = api.call(json!({"cmd":"cookies_list","session_id":sid}))["cookies"].to_string();
    assert!(cookies.contains("\"fx\""), "{cookies}");
    api.call(json!({"cmd":"cookie_set","session_id":sid,"cookie":{"name":"zz","value":"1","domain":"127.0.0.1","path":"/","expires":null,"http_only":false,"secure":false,"same_site":null}}));
    assert!(
        api.call(json!({"cmd":"cookies_list","session_id":sid}))["cookies"]
            .to_string()
            .contains("\"zz\"")
    );
    api.call(
        json!({"cmd":"cookie_delete","session_id":sid,"name":"zz","domain":"127.0.0.1","path":"/"}),
    );
    assert!(
        !api.call(json!({"cmd":"cookies_list","session_id":sid}))["cookies"]
            .to_string()
            .contains("\"zz\"")
    );

    // Page control: snapshot -> click -> type.
    let snap = api.call(json!({"cmd":"snapshot","id":tab}))["text"]
        .as_str()
        .unwrap()
        .to_string();
    println!("{snap}");
    let btn = ref_of(&snap, "button \"Go\"");
    api.call(json!({"cmd":"click","id":tab,"ref":btn}));
    assert_eq!(
        api.eval(&tab, "document.getElementById('out').textContent"),
        "clicked"
    );
    api.wait_req(&tab, "*from=button*");
    let input = ref_of(&snap, "textbox");
    api.call(json!({"cmd":"type","id":tab,"ref":input,"text":"alice"}));
    assert_eq!(
        api.eval(&tab, "document.getElementById('name').value"),
        "alice"
    );
    api.call(json!({"cmd":"press_key","id":tab,"key":"Backspace"}));
    assert_eq!(
        api.eval(&tab, "document.getElementById('name').value"),
        "alic"
    );
    api.call(json!({"cmd":"wait_for","id":tab,"text":"clicked","timeout_ms":3000}));
    assert_eq!(
        api.raw(json!({"cmd":"wait_for","id":tab,"text":"nope-xyz","timeout_ms":300}))["ok"],
        false
    );

    // Block rule -> reload -> failed + blocked.
    let rid = api.call(json!({"cmd":"net_rule_add","rule":{"scope":{"kind":"global"},"pattern":"*/api/json*","action":{"kind":"block"}}}))["rule_id"]
        .as_str()
        .unwrap()
        .to_string();
    sleep(Duration::from_millis(700));
    api.call(json!({"cmd":"net_clear","id":tab}));
    api.call(json!({"cmd":"reload","id":tab}));
    let e = api.wait_req(&tab, "*/api/json?from=load");
    assert!(e["failed"].is_string(), "blocked request must fail: {e}");
    assert_eq!(e["blocked_by_rule"], rid.as_str(), "{e}");
    assert_eq!(
        api.call(json!({"cmd":"net_rule_list"}))["rules"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    api.call(json!({"cmd":"net_rule_delete","rule_id":rid}));

    // Mock rule -> page fetch returns mocked body.
    api.call(json!({"cmd":"net_rule_add","rule":{"scope":{"kind":"tab","id":tab},"pattern":"*/api/json*","action":{"kind":"mock","status":201,"headers":[],"body":"{\"mocked\":true}"}}}));
    sleep(Duration::from_millis(700));
    let r = api.eval(&tab, "fetch('/api/json?x=2').then(r=>r.status+':'+'')");
    assert_eq!(r, "201:");
    assert!(api
        .eval(&tab, "fetch('/api/json?x=3').then(r=>r.text())")
        .to_string()
        .contains("mocked"));
    let rules = api.call(json!({"cmd":"net_rule_list"}))["rules"].clone();
    api.call(json!({"cmd":"net_rule_delete","rule_id":rules[0]["id"]}));
    sleep(Duration::from_millis(700));
    assert_eq!(
        api.eval(&tab, "fetch('/api/json?x=4').then(r=>r.status)"),
        200
    );

    // Offline condition -> fetch fails; back to none -> works.
    api.call(json!({"cmd":"net_conditions","id":tab,"preset":"offline"}));
    sleep(Duration::from_millis(500));
    assert_eq!(
        api.eval(&tab, "fetch('/api/json?x=5').then(()=>'ok',()=>'fail')"),
        "fail"
    );
    api.call(json!({"cmd":"net_conditions","id":tab,"preset":"none"}));
    sleep(Duration::from_millis(500));
    assert_eq!(
        api.eval(&tab, "fetch('/api/json?x=6').then(()=>'ok',()=>'fail')"),
        "ok"
    );

    // HAR export: file exists, secrets redacted.
    let har = api.call(json!({"cmd":"net_export_har","id":tab}));
    let path = har["path"].as_str().unwrap();
    let text = std::fs::read_to_string(path).expect("HAR file");
    assert!(text.contains("\"version\": \"1.2\"") && text.contains("/api/json"));
    assert!(
        text.contains("[redacted]") && !text.contains("fx=1") && !text.contains("fxs=server"),
        "HAR not redacted"
    );
    println!("HAR: {path} ({} bytes)", text.len());

    // ---- 1. first navigation: a rule that exists BEFORE the tab is opened applies to its very first request.
    let blk = api.rule(
        json!({"kind":"global"}),
        "*from=first*",
        json!({"kind":"block"}),
    );
    let t1 = api.tab_isolated(&format!("{FIX}/first.html"));
    api.until_eq(
        &t1,
        "document.title==='pending'?'':document.title",
        json!("blocked"),
    );
    api.rule_rm(&blk);
    let t1b = api.tab_isolated(&format!("{FIX}/first.html"));
    api.until_eq(
        &t1b,
        "document.title==='pending'?'':document.title",
        json!("ok"),
    );

    // ---- 2a. modify_headers: set X-Flux-Test, remove X-Remove-Me.
    let echo =
        "fetch('/api/echo-headers',{headers:{'X-Remove-Me':'1','X-Keep':'k'}}).then(r=>r.json())";
    let r = api.rule(
        json!({"kind":"tab","id":tab}),
        "*/api/echo-headers*",
        json!({"kind":"modify_headers","set":[["X-Flux-Test","yes"]],"remove":["X-Remove-Me"]}),
    );
    let h = api.eval(&tab, echo)["headers"].clone();
    assert_eq!(h["x-flux-test"], "yes", "{h}");
    assert!(h.get("x-remove-me").is_none(), "header not removed: {h}");
    assert_eq!(h["x-keep"], "k", "{h}");
    api.rule_rm(&r);
    let h = api.eval(&tab, echo)["headers"].clone();
    assert!(
        h.get("x-flux-test").is_none() && h["x-remove-me"] == "1",
        "{h}"
    );

    // ---- 2b. redirect rule: fetch lands on the target body.
    let r = api.rule(
        json!({"kind":"tab","id":tab}),
        "*from=redir*",
        json!({"kind":"redirect","url":format!("{FIX}/api/redirect-target")}),
    );
    let body = api.eval(&tab, "fetch('/api/json?from=redir').then(r=>r.text())");
    assert!(body.as_str().unwrap().contains("redirect_target"), "{body}");
    api.rule_rm(&r);

    // ---- 2c. delay rule: >= 800 ms.
    let timed = "(async()=>{const t=performance.now();await fetch('/api/json?from=timed');return performance.now()-t})()";
    let fast = api.eval(&tab, timed).as_f64().unwrap();
    let r = api.rule(
        json!({"kind":"tab","id":tab}),
        "*from=timed*",
        json!({"kind":"delay","ms":800}),
    );
    let slow = api.eval(&tab, timed).as_f64().unwrap();
    assert!(
        slow >= 780.0,
        "delay rule: {slow:.0} ms (undelayed {fast:.0} ms)"
    );
    println!("delay rule: {slow:.0} ms vs {fast:.0} ms undelayed");
    api.rule_rm(&r);

    // ---- 2d. throttling preset slow3g vs none (2 s latency + 100 KB at 50 KB/s).
    let sized = "(async()=>{const t=performance.now();const r=await fetch('/api/slow-sized?kb=100');await r.text();return performance.now()-t})()";
    let none_ms = api.eval(&tab, sized).as_f64().unwrap();
    api.call(json!({"cmd":"net_conditions","id":tab,"preset":"slow3g"}));
    sleep(Duration::from_millis(500));
    let slow_ms = api.eval(&tab, sized).as_f64().unwrap();
    api.call(json!({"cmd":"net_conditions","id":tab,"preset":"none"}));
    assert!(
        slow_ms >= none_ms + 1000.0,
        "slow3g {slow_ms:.0} ms vs none {none_ms:.0} ms"
    );
    println!("throttling: slow3g {slow_ms:.0} ms vs none {none_ms:.0} ms");
    sleep(Duration::from_millis(500));

    // ---- 2e. replay: a captured POST is re-issued with the same method/body.
    api.call(json!({"cmd":"net_clear","id":tab}));
    api.eval(&tab, "fetch('/api/echo',{method:'POST',headers:{'Content-Type':'text/plain'},body:'replay-me'}).then(r=>r.status)");
    let e = api.wait_req(&tab, "*/api/echo");
    assert_eq!(e["method"], "POST", "{e}");
    api.call(json!({"cmd":"net_replay","id":tab,"req_id":e["req_id"]}));
    let end = Instant::now() + Duration::from_secs(20);
    let posts = loop {
        let l = api.list(&tab, json!({"text":"api/echo","method":"POST"}));
        if l.len() >= 2 && l.iter().all(|x| x["status"] == 200) {
            break l;
        }
        assert!(
            Instant::now() < end,
            "replayed request never appeared: {l:?}"
        );
        sleep(Duration::from_millis(250));
    };
    for p in &posts {
        let d = api.call(json!({"cmd":"net_get","id":tab,"req_id":p["req_id"]}));
        assert_eq!(d["req_body"]["text"], "replay-me", "{d}");
    }
    assert_ne!(posts[0]["req_id"], posts[1]["req_id"]);

    // ---- 3. per-session default User-Agent (+ tab-level override).
    let ua_sid = api.session("ua-session");
    api.call(json!({"cmd":"update_session","id":ua_sid,"user_agent":"FluxTestUA/1.0"}));
    let ut = api.tab_in(&ua_sid, &format!("{FIX}/first.html"));
    api.until(&ut, "window.__ua0");
    assert_eq!(api.eval(&ut, "navigator.userAgent"), "FluxTestUA/1.0");
    assert_eq!(
        api.eval(&ut, "window.__ua0"),
        "FluxTestUA/1.0",
        "UA must already apply at the first document"
    );
    assert_eq!(
        api.eval(
            &ut,
            "fetch('/api/echo-headers').then(r=>r.json()).then(j=>j.headers['user-agent'])"
        ),
        "FluxTestUA/1.0"
    );
    api.call(json!({"cmd":"net_conditions","id":ut,"preset":"none","user_agent":"TabUA/2"}));
    api.until_eq(&ut, "navigator.userAgent", json!("TabUA/2"));
    api.call(json!({"cmd":"net_conditions","id":ut,"preset":"none"}));
    api.until_eq(&ut, "navigator.userAgent", json!("FluxTestUA/1.0"));
    api.call(json!({"cmd":"update_session","id":ua_sid,"user_agent":"FluxTestUA/3.0"}));
    api.until_eq(&ut, "navigator.userAgent", json!("FluxTestUA/3.0"));
    let other = api.session("no-ua-session");
    let ot = api.tab_in(&other, &format!("{FIX}/first.html"));
    api.until(&ot, "window.__ua0");
    assert!(!api
        .eval(&ot, "navigator.userAgent")
        .as_str()
        .unwrap()
        .contains("FluxTestUA"));

    // ---- 4. per-session proxy: own WebView2 environment; other sessions are unaffected.
    let via = "fetch('/api/echo-headers').then(r=>r.headers.get('x-via-flux-proxy'))";
    let px = format!("http://127.0.0.1:{PROXY_PORT}");
    let bad = api.raw(json!({"cmd":"update_session","id":other,"proxy":"ftp://nope:1"}));
    assert_eq!(bad["ok"], false, "invalid proxy must be rejected: {bad}");
    let ps = api.session("proxied");
    api.call(json!({"cmd":"update_session","id":ps,"proxy":px}));
    let pt = api.tab_in(&ps, &format!("{FIX}/index.html"));
    api.until(&pt, "document.readyState==='complete'");
    api.until_eq(&pt, via, json!("1"));
    api.until_eq(&ot, via, Value::Null); // proxy config does not leak to another session
    api.until_eq(&tab, via, Value::Null); // nor to the default environment
                                          // Changing the proxy recreates the session's views (tab metadata kept).
    api.call(json!({"cmd":"update_session","id":other,"proxy":px}));
    api.until_eq(&ot, via, json!("1"));
    api.call(json!({"cmd":"update_session","id":other,"proxy":null}));
    api.until_eq(&ot, via, Value::Null);
    // H1/H2: change the proxy while a fresh tab is still booting; the eval must come back, not hang.
    let bt = api.tab_in(&ps, &format!("{FIX}/index.html"));
    api.call(json!({"cmd":"update_session","id":ps,"proxy":null}));
    api.until_eq(&bt, via, Value::Null);
    api.call(json!({"cmd":"update_session","id":ps,"proxy":px}));
    let st = api.call(json!({"cmd":"get_state"}))["state"].clone();
    let sess = st["sessions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == ps.as_str())
        .unwrap()
        .clone();
    assert_eq!(sess["proxy"], px.as_str());
    assert!(st["tabs"]
        .as_array()
        .unwrap()
        .iter()
        .any(|t| t["id"] == ot.as_str()));
    let dirs: Vec<_> = std::fs::read_dir(dir.join("WebView2"))
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("proxy-"))
        .collect();
    assert!(
        !dirs.is_empty(),
        "proxied sessions must use their own user data dir"
    );
    println!("proxy data dirs: {dirs:?}");

    let _ = api;
    quit(&mut g.0[1]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The request interceptor, worked by an agent in a browser without a window.
#[test]
#[ignore = "needs a desktop session + WebView2; run with --ignored"]
fn agent_intercepts_headless() {
    const PORT: &str = "8793";
    let dir: PathBuf = std::env::temp_dir().join(format!("flux-icpt-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut g = Guard(vec![]);
    g.0.push(
        Command::new(env!("CARGO_BIN_EXE_fixture-server"))
            .arg(PORT)
            .spawn()
            .expect("spawn fixture-server"),
    );
    g.0.push(
        Command::new(env!("CARGO_BIN_EXE_flux"))
            .env("FLUX_AUTOMATION", "1")
            .env("FLUX_HEADLESS", "1")
            .env("FLUX_DATA_DIR", &dir)
            .spawn()
            .expect("spawn flux"),
    );
    let mut api = Api::connect(&dir);
    let tab = api.tab_isolated(&format!("http://127.0.0.1:{PORT}/index.html"));
    api.until(&tab, "document.readyState==='complete'");
    let req = |api: &mut Api, r: Value| api.raw(json!({"cmd":"net_intercept","id":tab,"req":r}));
    let ok = |api: &mut Api, r: Value| {
        let v = req(api, r.clone());
        assert_eq!(v["ok"], true, "{r}: {v}");
        v
    };
    // Starts a request in the page and returns it once it waits.
    let ask = |api: &mut Api, js: &str| -> Value {
        api.eval(
            &tab,
            &format!("window.__r=null;fetch({js}).then(async r=>{{window.__r=r.status+' '+await r.text()}},e=>{{window.__r='failed'}});1"),
        );
        let end = Instant::now() + Duration::from_secs(10);
        loop {
            let v = ok(api, json!({"action":"list"}));
            if let Some(i) = v["items"].as_array().and_then(|i| i.first()) {
                return i.clone();
            }
            assert!(Instant::now() < end, "nothing was stopped: {v}");
            sleep(Duration::from_millis(50));
        }
    };

    assert_eq!(
        req(&mut api, json!({"action":"on","nope":1}))["ok"],
        false,
        "unknown fields are refused"
    );
    ok(&mut api, json!({"action":"on","pattern":"*/api/*"}));
    sleep(Duration::from_millis(500)); // Fetch.enable round trip

    // Headers with secrets are hidden unless asked for; the page waits.
    let h = ask(
        &mut api,
        "'/api/echo',{method:'POST',headers:{Authorization:'Bearer s3cret'},body:'old'}",
    );
    assert_eq!(
        (&h["method"], &h["stage"]),
        (&json!("POST"), &json!("request"))
    );
    assert_eq!(api.eval(&tab, "window.__r"), Value::Null);
    let rid = h["request_id"].clone();
    let d = ok(&mut api, json!({"action":"get","request_id":rid}));
    assert_eq!(d["body"], "old", "{d}");
    assert!(!d.to_string().contains("s3cret"), "{d}");
    let d = ok(
        &mut api,
        json!({"action":"get","request_id":rid,"include_secrets":true}),
    );
    assert!(d.to_string().contains("s3cret"), "{d}");
    // An address outside http(s) is refused and the request still waits.
    let bad = req(
        &mut api,
        json!({"action":"continue","request_id":rid,"edit":{"url":"file:///c:/x"}}),
    );
    assert_eq!(bad["ok"], false);
    ok(
        &mut api,
        json!({"action":"continue","request_id":rid,"edit":{"body":"changed","headers":[["X-Agent","yes"]]}}),
    );
    let r = api.until(&tab, "window.__r").to_string();
    assert!(
        r.contains("changed") && r.contains("yes") && !r.contains("s3cret"),
        "{r}"
    );

    // An answer in place of the server, and a request that fails.
    let h = ask(&mut api, "'/api/json'");
    ok(
        &mut api,
        json!({"action":"respond","request_id":h["request_id"],"status":418,"body":"mine"}),
    );
    assert_eq!(api.until(&tab, "window.__r"), "418 mine");
    let h = ask(&mut api, "'/api/json'");
    ok(
        &mut api,
        json!({"action":"abort","request_id":h["request_id"]}),
    );
    assert_eq!(api.until(&tab, "window.__r"), "failed");
    let gone = req(
        &mut api,
        json!({"action":"continue","request_id":h["request_id"]}),
    );
    assert_eq!(gone["ok"], false);

    // The server's answer: read, then changed.
    ok(
        &mut api,
        json!({"action":"on","pattern":"*/api/*","responses":true}),
    );
    sleep(Duration::from_millis(500));
    let h = ask(&mut api, "'/api/json'");
    ok(
        &mut api,
        json!({"action":"continue","request_id":h["request_id"]}),
    );
    let end = Instant::now() + Duration::from_secs(10);
    let h = loop {
        let v = ok(&mut api, json!({"action":"list"}));
        if v["items"][0]["stage"] == "response" {
            break v["items"][0].clone();
        }
        assert!(Instant::now() < end, "no answer was stopped: {v}");
        sleep(Duration::from_millis(50));
    };
    assert_eq!(h["status"], 200);
    let d = ok(
        &mut api,
        json!({"action":"get","request_id":h["request_id"]}),
    );
    assert_eq!(d["body"], r#"{"hello":"world"}"#, "{d}");
    assert!(!d.to_string().contains("fxs=server"), "{d}");
    ok(
        &mut api,
        json!({"action":"continue","request_id":h["request_id"],"edit":{"status":201,"body":"new"}}),
    );
    assert_eq!(api.until(&tab, "window.__r"), "201 new");

    // Off lets go of what waits, and nothing is stopped any more.
    ask(&mut api, "'/api/json'");
    ok(&mut api, json!({"action":"off"}));
    assert_eq!(api.until(&tab, "window.__r"), r#"200 {"hello":"world"}"#);
    assert_eq!(ok(&mut api, json!({"action":"list"}))["on"], false);
    assert!(api
        .eval(&tab, "fetch('/api/json').then(r=>r.status)")
        .eq(&json!(200)));

    drop(api);
    quit(&mut g.0[1]);
    let _ = std::fs::remove_dir_all(&dir);
}
