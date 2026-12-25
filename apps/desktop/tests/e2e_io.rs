//! End-to-end session/cookie import-export, device emulation and User-Agent scopes against the real app
//! (GUI + WebView2 required). Run: cargo test -p flux --test e2e_io -- --ignored --nocapture
use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader, Write},
    net::TcpStream,
    path::{Path, PathBuf},
    process::{Child, Command},
    thread::sleep,
    time::{Duration, Instant},
};

const PORT: &str = "8790";
const FIX: &str = "http://127.0.0.1:8790";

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

fn cookies(api: &mut Api, sid: &str) -> String {
    api.call(json!({"cmd":"cookies_list","session_id":sid}))["cookies"].to_string()
}

fn sessions_len(api: &mut Api) -> usize {
    api.call(json!({"cmd":"get_state"}))["state"]["sessions"]
        .as_array()
        .unwrap()
        .len()
}

#[test]
#[ignore = "needs a desktop session + WebView2; run with --ignored"]
fn session_io_emulation_and_user_agent() {
    let dir: PathBuf = std::env::temp_dir().join(format!("flux-io-{}", std::process::id()));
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
    let mut api = Api::connect(&dir);
    let page = format!("{FIX}/cookie.html"); // has a viewport meta tag and shows document.cookie

    // ---- 1. "log in" in session A: one script cookie + one HttpOnly cookie (set via the cookie API).
    let a = api.session("A");
    let ta = api.tab_in(&a, &page);
    api.until(&ta, "document.readyState==='complete'");
    api.eval(
        &ta,
        "document.cookie='probe=secret123; Path=/; Max-Age=86400'; document.cookie",
    );
    api.call(json!({"cmd":"cookie_set","session_id":a,"cookie":{"name":"hid","value":"httponly456","domain":"127.0.0.1","path":"/","expires":null,"http_only":true,"secure":false,"same_site":null}}));
    let a_before = cookies(&mut api, &a);
    assert!(a_before.contains("secret123") && a_before.contains("httponly456"));

    // ---- 2. encrypted export: file exists, no plaintext, no overwrite, bad paths rejected.
    let pass = "correct horse battery";
    let ex = api.call(json!({"cmd":"session_export","id":a,"passphrase":pass}));
    let path = ex["path"].as_str().unwrap().to_string();
    let raw = std::fs::read_to_string(&path).expect("export file");
    assert!(path.ends_with(".flux-session") && path.contains("exports"));
    assert!(raw.contains("\"encrypted\":true"));
    assert!(
        !raw.contains("secret123") && !raw.contains("httponly456") && !raw.contains("127.0.0.1"),
        "encrypted export leaks plaintext"
    );
    assert!(ex["cookies"].as_u64().unwrap() >= 2, "{ex}");
    let no_pass = api.raw(json!({"cmd":"session_export","id":a}));
    assert_eq!(
        no_pass["ok"], false,
        "plaintext needs explicit consent: {no_pass}"
    );
    let weak = api.raw(json!({"cmd":"session_export","id":a,"passphrase":"short"}));
    assert_eq!(weak["ok"], false);
    let inside = dir.join("WebView2").join("x.flux-session");
    let r = api.raw(json!({"cmd":"session_export","id":a,"passphrase":pass,"path":inside}));
    assert_eq!(
        r["ok"], false,
        "export inside the data dir must be rejected: {r}"
    );
    let r = api.raw(json!({"cmd":"session_export","id":a,"passphrase":pass,"path":path}));
    assert_eq!(r["ok"], false, "existing file must not be overwritten: {r}");
    let r =
        api.raw(json!({"cmd":"session_export","id":a,"passphrase":pass,"path":"rel.flux-session"}));
    assert_eq!(r["ok"], false);

    // ---- 3. import: wrong passphrase fails and creates nothing; the right one makes a NEW session B.
    let n0 = sessions_len(&mut api);
    let bad = api.raw(json!({"cmd":"session_import","path":path,"passphrase":"wrong passphrase!"}));
    assert_eq!(bad["ok"], false, "{bad}");
    assert_eq!(
        sessions_len(&mut api),
        n0,
        "failed import must not create a session"
    );
    let imp = api.call(json!({"cmd":"session_import","path":path,"passphrase":pass}));
    let b = imp["session_id"].as_str().unwrap().to_string();
    assert_ne!(b, a);
    assert_eq!(sessions_len(&mut api), n0 + 1);
    assert!(
        imp["cookies"].as_u64().unwrap() >= 2 && imp["failed"] == 0,
        "{imp}"
    );
    let tb = api.tab_in(&b, &page);
    api.until(&tb, "document.readyState==='complete'");
    let doc = api.eval(&tb, "document.cookie");
    assert!(
        doc.as_str().unwrap().contains("probe=secret123"),
        "B lacks the cookie: {doc}"
    );
    assert!(
        cookies(&mut api, &b).contains("httponly456"),
        "HttpOnly cookie not imported: {}",
        cookies(&mut api, &b)
    );
    // The exported tab list came back as an (unloaded) tab of B.
    let st = api.call(json!({"cmd":"get_state"}))["state"].clone();
    assert!(
        st["tabs"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|t| t["session_id"] == b.as_str())
            .count()
            >= 2,
        "tab list not restored"
    );
    // A is unaffected; later changes in B do not leak back.
    assert_eq!(cookies(&mut api, &a), a_before);
    api.eval(&tb, "document.cookie='bonly=1; Path=/'; 1");
    assert!(
        !cookies(&mut api, &a).contains("bonly"),
        "cookie leaked from B to A"
    );
    // Merging into an existing session needs confirm.
    let r =
        api.raw(json!({"cmd":"session_import","path":path,"passphrase":pass,"into_session_id":a}));
    assert_eq!(r["ok"], false, "{r}");
    api.call(json!({"cmd":"session_import","path":path,"passphrase":pass,"into_session_id":a,"confirm":true}));
    assert_eq!(sessions_len(&mut api), n0 + 1);

    // ---- 4. plaintext export only with the explicit flag.
    let pt = api.call(json!({"cmd":"session_export","id":a,"plaintext":true}));
    let raw = std::fs::read_to_string(pt["path"].as_str().unwrap()).unwrap();
    assert!(raw.contains("\"encrypted\":false") && raw.contains("secret123"));
    assert!(pt["message"].as_str().unwrap().contains("NOT ENCRYPTED"));

    // ---- 5. cookies.txt and JSON round trips (A -> C and A -> D, sessions with no open tab).
    let txt = api.call(json!({"cmd":"cookies_export","session_id":a,"format":"netscape"}));
    let tp = txt["path"].as_str().unwrap().to_string();
    let t = std::fs::read_to_string(&tp).unwrap();
    assert!(t.starts_with("# Netscape HTTP Cookie File") && t.contains("probe\tsecret123"));
    assert!(t.contains("#HttpOnly_127.0.0.1"), "{t}");
    let js = api.call(json!({"cmd":"cookies_export","session_id":a,"format":"json"}));
    let jp = js["path"].as_str().unwrap().to_string();
    assert!(std::fs::read_to_string(&jp)
        .unwrap()
        .contains("\"hostOnly\""));
    let c = api.session("C");
    let r = api.call(json!({"cmd":"cookies_import","session_id":c,"format":"netscape","path":tp}));
    assert!(
        r["imported"].as_u64().unwrap() >= 2 && r["failed"] == 0,
        "{r}"
    );
    let tc = api.tab_in(&c, &page);
    api.until(&tc, "document.readyState==='complete'");
    assert!(api
        .eval(&tc, "document.cookie")
        .as_str()
        .unwrap()
        .contains("probe=secret123"));
    assert!(cookies(&mut api, &c).contains("httponly456"));
    let d = api.session("D");
    let r = api.call(json!({"cmd":"cookies_import","session_id":d,"format":"json","path":jp}));
    assert!(
        r["imported"].as_u64().unwrap() >= 2 && r["failed"] == 0,
        "{r}"
    );
    let td = api.tab_in(&d, &page);
    api.until(&td, "document.readyState==='complete'");
    assert!(api
        .eval(&td, "document.cookie")
        .as_str()
        .unwrap()
        .contains("probe=secret123"));
    let bad = api.raw(json!({"cmd":"cookies_import","session_id":d,"format":"json","path":tp}));
    assert_eq!(bad["ok"], false, "a cookies.txt is not JSON: {bad}");

    // ---- 6. emulation: iPhone 15 (393 wide, iPhone UA, coarse pointer), kept across view recreation.
    let e = api.session("E");
    let te = api.tab_in(&e, &page);
    api.until(&te, "document.readyState==='complete'");
    let normal_w = api.eval(&te, "window.innerWidth").as_f64().unwrap();
    api.call(json!({"cmd":"set_emulation","ids":[te],"emulation":{"preset":"iphone-15"}}));
    api.until_eq(&te, "window.innerWidth", json!(393));
    assert!(api
        .eval(&te, "navigator.userAgent")
        .as_str()
        .unwrap()
        .contains("iPhone"));
    assert_eq!(
        api.eval(&te, "matchMedia('(pointer:coarse)').matches"),
        true
    );
    assert_eq!(api.eval(&te, "window.devicePixelRatio"), 3);
    let st = api.call(json!({"cmd":"get_state"}))["state"].clone();
    let tab = st["tabs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == te.as_str())
        .unwrap()
        .clone();
    assert_eq!(tab["emulation"]["name"], "iphone-15");
    // rotate
    api.call(json!({"cmd":"set_emulation","ids":[te],"emulation":{"rotate":true}}));
    api.until_eq(&te, "window.innerWidth", json!(852));
    api.call(json!({"cmd":"set_emulation","ids":[te],"emulation":{"rotate":true}}));
    api.until_eq(&te, "window.innerWidth", json!(393));
    // suspend + wake recreates the view: the first load is already emulated
    let other = api.tab_in(&e, &page); // activates another tab so `te` can be suspended
    api.call(json!({"cmd":"suspend_tabs","ids":[te]}));
    api.call(json!({"cmd":"wake_tabs","ids":[te]}));
    api.until_eq(&te, "window.innerWidth", json!(393));
    assert!(api
        .eval(&te, "navigator.userAgent")
        .as_str()
        .unwrap()
        .contains("iPhone"));
    // a custom size, a bad preset, then off
    api.call(json!({"cmd":"set_emulation","ids":[te],"emulation":{"width":600,"height":700}}));
    api.until_eq(&te, "window.innerWidth", json!(600));
    assert_eq!(
        api.raw(json!({"cmd":"set_emulation","ids":[te],"emulation":{"preset":"nokia"}}))["ok"],
        false
    );
    // Returning to the native size needs a visible view (hidden views defer viewport changes).
    api.call(json!({"cmd":"activate_tab","id":te}));
    api.call(json!({"cmd":"set_emulation","ids":[te],"emulation":null}));
    api.until_eq(&te, "window.innerWidth", json!(normal_w as u64));
    assert!(!api
        .eval(&te, "navigator.userAgent")
        .as_str()
        .unwrap()
        .contains("iPhone"));
    assert_eq!(
        api.eval(&te, "matchMedia('(pointer:coarse)').matches"),
        false
    );
    // bulk: two tabs at once
    api.call(json!({"cmd":"set_emulation","ids":[te, other],"emulation":{"preset":"pixel-8"}}));
    api.until_eq(&te, "window.innerWidth", json!(412));
    api.until_eq(&other, "window.innerWidth", json!(412));
    api.call(json!({"cmd":"set_emulation","ids":[te, other],"emulation":null}));

    // ---- 7. User-Agent: tab > session > global > engine default.
    let engine_ua = api
        .eval(&te, "navigator.userAgent")
        .as_str()
        .unwrap()
        .to_string();
    let s1 = api.session("U1");
    let s2 = api.session("U2");
    let t1 = api.tab_in(&s1, &page);
    let t2 = api.tab_in(&s2, &page);
    api.until(&t1, "document.readyState==='complete'");
    api.until(&t2, "document.readyState==='complete'");
    api.call(json!({"cmd":"set_user_agent","scope":"all","user_agent":"GlobalUA/1"}));
    api.until_eq(&t1, "navigator.userAgent", json!("GlobalUA/1"));
    api.until_eq(&t2, "navigator.userAgent", json!("GlobalUA/1"));
    let nt = api.tab_in(&s1, &page); // new tabs get the global UA from their first document
    api.until_eq(&nt, "navigator.userAgent", json!("GlobalUA/1"));
    api.call(json!({"cmd":"set_user_agent","scope":"tabs","ids":[t1],"user_agent":"TabUA/2"}));
    api.until_eq(&t1, "navigator.userAgent", json!("TabUA/2"));
    api.until_eq(&t2, "navigator.userAgent", json!("GlobalUA/1"));
    api.call(
        json!({"cmd":"set_user_agent","scope":"session","session_id":s2,"user_agent":"SessUA/3"}),
    );
    api.until_eq(&t2, "navigator.userAgent", json!("SessUA/3"));
    api.until_eq(&t1, "navigator.userAgent", json!("TabUA/2"));
    api.call(json!({"cmd":"set_user_agent","scope":"all","user_agent":"GlobalUA/9"}));
    api.until_eq(&t2, "navigator.userAgent", json!("SessUA/3")); // session still beats global
    api.until_eq(&t1, "navigator.userAgent", json!("TabUA/2")); // tab still beats global
    api.until_eq(&nt, "navigator.userAgent", json!("GlobalUA/9"));
    api.call(json!({"cmd":"set_user_agent","scope":"tabs","ids":[t1],"user_agent":null}));
    api.until_eq(&t1, "navigator.userAgent", json!("GlobalUA/9"));
    api.call(json!({"cmd":"set_user_agent","scope":"all","user_agent":null}));
    api.until_eq(&nt, "navigator.userAgent", json!(engine_ua));
    api.until_eq(&t2, "navigator.userAgent", json!("SessUA/3"));
    assert_eq!(
        api.raw(json!({"cmd":"set_user_agent","scope":"all","user_agent":"bad\nua"}))["ok"],
        false
    );

    // ---- 8. loading state: "loading" until the slow page (1.5 s) finishes, never "active" before it.
    let t0 = Instant::now();
    let sl = api.tab_isolated(&format!("{FIX}/api/slow"));
    let (mut seen_loading, mut polls) = (false, 0);
    loop {
        let st = api.call(json!({"cmd":"get_state"}))["state"]["tabs"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["id"] == sl.as_str())
            .unwrap()["state"]
            .as_str()
            .unwrap()
            .to_string();
        polls += 1;
        if st == "active" {
            assert!(
                t0.elapsed() >= Duration::from_millis(1300),
                "tab went active after {:?}, before the slow page finished",
                t0.elapsed()
            );
            break;
        }
        seen_loading |= st == "loading";
        assert!(t0.elapsed() < Duration::from_secs(20), "stuck in {st}");
        sleep(Duration::from_millis(40));
    }
    assert!(seen_loading, "never observed the loading state");
    println!(
        "loading state held for {:?} over {polls} polls",
        t0.elapsed()
    );

    let _ = api;
    quit(&mut g.0[1]);
    let _ = std::fs::remove_dir_all(&dir);
}
