//! End-to-end session isolation test against the real app (GUI + WebView2 required).
//! Run: cargo test -p flux --test e2e -- --ignored --nocapture
//! Uses the automation API (FLUX_AUTOMATION=1), an isolated FLUX_DATA_DIR and fixture-server :8787.
use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader, Write},
    net::TcpStream,
    path::{Path, PathBuf},
    process::{Child, Command},
    thread::sleep,
    time::{Duration, Instant},
};

const FIX: &str = "http://127.0.0.1:8787";
/// cookie | localStorage | IndexedDB as the page sees them; "wait" until the idb fixture has rendered.
const READ: &str = "(document.readyState==='complete'&&typeof c!=='undefined'&&c.textContent!=='')?document.cookie+'|'+localStorage.getItem('probe')+'|'+c.textContent:'wait'";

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
    fn open(&mut self, url: &str, mode: &str) -> String {
        let v = self.call(json!({"cmd":"new_tab","url":url,"mode":mode}));
        v["active_tab_id"].as_str().unwrap().into()
    }
    fn eval(&mut self, id: &str, js: &str) -> Value {
        self.call(json!({"cmd":"eval","id":id,"script":js}))["result"].clone()
    }
    /// Poll until the expression returns something other than "wait".
    fn wait_read(&mut self, id: &str, js: &str) -> String {
        let end = Instant::now() + Duration::from_secs(30);
        loop {
            if let Some(s) = self.eval(id, js).as_str() {
                if s != "wait" {
                    return s.into();
                }
            }
            assert!(Instant::now() < end, "timed out waiting on tab {id}");
            sleep(Duration::from_millis(250));
        }
    }
    /// Cookie + localStorage directly, IndexedDB through the fixture page's own put().
    fn set(&mut self, id: &str, val: &str) {
        self.wait_read(id, READ);
        let js = format!("document.cookie='probe={val}; Path=/; Max-Age=86400';localStorage.setItem('probe','{val}');v.value='{val}';put();'ok'");
        self.eval(id, &js);
        let want = format!("probe={val}|{val}|{val}");
        let end = Instant::now() + Duration::from_secs(20);
        while self.wait_read(id, READ) != want {
            assert!(Instant::now() < end, "value {val} never settled");
            sleep(Duration::from_millis(250));
        }
    }
    fn state(&mut self) -> Value {
        self.call(json!({"cmd":"get_state"}))["state"].clone()
    }
}

fn spawn_app(dir: &Path) -> Child {
    let _ = std::fs::remove_file(dir.join("automation.json"));
    Command::new(env!("CARGO_BIN_EXE_flux"))
        .env("FLUX_AUTOMATION", "1")
        .env("FLUX_DATA_DIR", dir)
        .spawn()
        .expect("spawn flux")
}

/// Ask the window to close (WM_CLOSE) so the app runs its shutdown path; kill if it ignores us.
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

fn find<'a>(st: &'a Value, key: &str, id: &str) -> Option<&'a Value> {
    st[key].as_array().unwrap().iter().find(|x| x["id"] == id)
}

fn session_of(st: &Value, tab: &str) -> String {
    find(st, "tabs", tab).unwrap_or_else(|| panic!("tab {tab} missing"))["session_id"]
        .as_str()
        .unwrap()
        .into()
}

#[test]
#[ignore = "needs a desktop session + WebView2; run with --ignored"]
fn session_isolation_and_restore() {
    let dir: PathBuf = std::env::temp_dir().join(format!("flux-e2e-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut g = Guard(vec![]);
    g.0.push(
        Command::new(env!("CARGO_BIN_EXE_fixture-server"))
            .arg("8787")
            .spawn()
            .expect("spawn fixture-server"),
    );
    let end = Instant::now() + Duration::from_secs(10);
    while TcpStream::connect("127.0.0.1:8787").is_err() {
        assert!(Instant::now() < end, "fixture server not up");
        sleep(Duration::from_millis(100));
    }

    g.0.push(spawn_app(&dir));
    let mut api = Api::connect(&dir);
    let idb = format!("{FIX}/idb.html");

    // A bad token is rejected.
    let mut bad = Api::connect(&dir);
    writeln!(bad.w, "{}", json!({"token":"nope","cmd":"get_state"})).unwrap();
    let mut l = String::new();
    bad.r.read_line(&mut l).unwrap();
    assert!(l.contains("unauthorized"), "{l}");

    // A and B: isolated, independent.
    let a = api.open(&idb, "isolated");
    api.set(&a, "A");
    let b = api.open(&idb, "isolated");
    assert_eq!(api.wait_read(&b, READ), "|null|(empty)", "B must not see A");
    api.set(&b, "B");
    assert_eq!(api.wait_read(&a, READ), "probe=A|A|A", "A must still be A");
    let st = api.state();
    assert_ne!(session_of(&st, &a), session_of(&st, &b));
    let sa = session_of(&st, &a);

    // C: shared with A.
    api.call(json!({"cmd":"activate_tab","id":a}));
    let c = api.open(&idb, "shared");
    assert_eq!(session_of(&api.state(), &c), sa);
    assert_eq!(
        api.wait_read(&c, READ),
        "probe=A|A|A",
        "C shares A's session"
    );

    // Temporary session data.
    let t = api.open(&idb, "temporary");
    api.set(&t, "T");
    let st = api.state();
    let ts = session_of(&st, &t);
    let temp_profile = find(&st, "sessions", &ts).unwrap()["profile"]
        .as_str()
        .unwrap()
        .to_string();

    // Screenshot of A (PNG, non-empty).
    let shot = api.call(json!({"cmd":"screenshot","id":a}));
    let p = PathBuf::from(shot["path"].as_str().unwrap());
    let png = std::fs::read(&p).expect("screenshot file");
    assert!(
        png.len() > 1000 && png.starts_with(b"\x89PNG"),
        "bad PNG ({} bytes)",
        png.len()
    );
    println!("screenshot: {} ({} bytes)", p.display(), png.len());

    // Restart with the same data dir.
    drop(api);
    drop(bad);
    quit(&mut g.0[1]);
    g.0[1] = spawn_app(&dir);
    let mut api = Api::connect(&dir);
    let st = api.state();
    for id in [&a, &b, &c] {
        session_of(&st, id); // tabs restored
    }
    assert!(
        find(&st, "tabs", &t).is_none(),
        "temporary tab must be gone"
    );
    assert!(
        find(&st, "sessions", &ts).is_none(),
        "temporary session must be gone"
    );
    // Persistent data survived (eval wakes the unloaded tab).
    assert_eq!(api.wait_read(&a, READ), "probe=A|A|A", "A persisted");
    assert_eq!(api.wait_read(&b, READ), "probe=B|B|B", "B persisted");
    // The temporary profile folder is gone.
    // The startup sweep runs on a background thread: poll instead of a fixed sleep.
    let find_left = || -> Vec<_> {
        std::fs::read_dir(dir.join("WebView2").join("EBWebView"))
            .map(|rd| {
                rd.flatten()
                    .filter(|e| e.file_name().to_string_lossy().contains(&temp_profile))
                    .collect()
            })
            .unwrap_or_default()
    };
    let end = std::time::Instant::now() + Duration::from_secs(15);
    while !find_left().is_empty() && std::time::Instant::now() < end {
        sleep(Duration::from_millis(250));
    }
    let leftover = find_left();
    assert!(
        leftover.is_empty(),
        "temporary profile folder still exists: {leftover:?}"
    );

    // Audit log exists and has no script bodies.
    let log = std::fs::read_to_string(dir.join("logs").join("automation.log")).unwrap();
    assert!(log.contains("eval tab=") && !log.contains("localStorage"));

    quit(&mut g.0[1]);
    let _ = std::fs::remove_dir_all(&dir);
}
