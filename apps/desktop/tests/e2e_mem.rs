//! Memory & app management end-to-end (docs/MEMORY.md): idle with snapshot/restore, audio exemption,
//! task manager rows with tab mapping, free memory, end process. Needs a desktop session + WebView2.
//! Run: cargo test -p flux --test e2e_mem -- --ignored --nocapture --test-threads=1
use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader, Write},
    net::TcpStream,
    path::{Path, PathBuf},
    process::{Child, Command},
    thread::sleep,
    time::{Duration, Instant},
};

const PORT: &str = "8791";
const FIX: &str = "http://127.0.0.1:8791";

struct Guard(Vec<Child>);
impl Drop for Guard {
    fn drop(&mut self) {
        for c in &mut self.0 {
            if let Ok(Some(st)) = c.try_wait() {
                eprintln!("child exited early: {st:?}");
            }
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
    fn state(&mut self) -> Value {
        self.call(json!({"cmd":"get_state"}))["state"].clone()
    }
    fn tab(&mut self, id: &str) -> Value {
        self.state()["tabs"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["id"] == id)
            .cloned()
            .unwrap_or(Value::Null)
    }
    fn new_tab(&mut self, url: &str) -> String {
        self.call(json!({"cmd":"new_tab","url":url,"mode":"isolated"}))["active_tab_id"]
            .as_str()
            .unwrap()
            .to_string()
    }
    fn live(&mut self) -> u64 {
        self.state()["metrics"]["live_webviews"].as_u64().unwrap()
    }
    fn rows(&mut self) -> Vec<Value> {
        self.call(json!({"cmd":"processes"}))["rows"]
            .as_array()
            .cloned()
            .unwrap_or_default()
    }
}

fn wait_for(what: &str, secs: u64, mut ok: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(secs);
    while !ok() {
        assert!(Instant::now() < end, "timed out: {what}");
        sleep(Duration::from_millis(400));
    }
}

fn total_mb(rows: &[Value]) -> f64 {
    rows.iter()
        .map(|r| r["mem_mb"].as_f64().unwrap_or(0.0))
        .sum()
}

fn start(tag: &str) -> (Guard, Api, PathBuf) {
    let dir: PathBuf =
        std::env::temp_dir().join(format!("flux-e2e-mem-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut g = Guard(vec![]);
    g.0.push(
        Command::new(env!("CARGO_BIN_EXE_fixture-server"))
            .arg(PORT)
            .spawn()
            .expect("spawn fixture-server"),
    );
    wait_for("fixture server", 10, || {
        TcpStream::connect(format!("127.0.0.1:{PORT}")).is_ok()
    });
    g.0.push(
        Command::new(env!("CARGO_BIN_EXE_flux"))
            .env("FLUX_AUTOMATION", "1")
            .env("FLUX_DATA_DIR", &dir)
            .spawn()
            .expect("spawn flux"),
    );
    let mut api = Api::connect(&dir);
    // Manual control only: no timers, no pressure.
    api.call(
        json!({"cmd":"set_settings","settings":{"memory_saver":{"mode":"off","ram_cap_mb":null}}}),
    );
    (g, api, dir)
}

/// Ten pages that call a server all the time. Shown as paused, none of them may get through. The engine may refuse a
/// pause at first: then the tab must not be shown as paused, and the pause comes later.
#[test]
#[ignore = "needs a desktop session + WebView2; run with --ignored"]
fn a_paused_tab_sends_nothing() {
    use std::sync::{Arc, Mutex};
    const N: usize = 10;
    let (g, mut api, dir) = start("pause");
    let hits = Arc::new(Mutex::new([0u32; N]));
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let at = l.local_addr().unwrap();
    let h = hits.clone();
    std::thread::spawn(move || {
        for mut s in l.incoming().flatten() {
            let mut line = String::new();
            let _ = BufReader::new(s.try_clone().unwrap()).read_line(&mut line);
            let n = line.strip_prefix("GET /beat/");
            let n = n.and_then(|r| r.split(['?', ' ']).next()?.parse::<usize>().ok());
            if let Some(n) = n {
                h.lock().unwrap()[n] += 1;
            }
            // The page calls by itself: a script run in it from outside would keep it awake.
            let body = "<!doctype html><title>calls</title><script>setInterval(()=>fetch('/beat/'+location.pathname.slice(6)+'?'+Math.random()),500)</script>";
            let _ = write!(
                s,
                "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    let open = |n: usize| format!("http://{at}/page/{n}");
    let ids: Vec<String> = (0..N).map(|n| api.new_tab(&open(n))).collect();
    api.new_tab(&format!("{FIX}/index.html"));
    wait_for("every page calls", 60, || {
        hits.lock().unwrap().iter().all(|n| *n > 1)
    });
    // Half of them were used by an agent before.
    for id in &ids[..N / 2] {
        assert_eq!(api.eval(id, "1+1"), json!(2));
    }
    *hits.lock().unwrap() = [0; N];
    wait_for("every page calls while it runs", 20, || {
        hits.lock().unwrap().iter().all(|n| *n > 1)
    });
    // A tab that an agent has just used is not paused.
    let shown = |api: &mut Api| -> Vec<bool> {
        ids.iter()
            .map(|i| api.tab(i)["state"] == "frozen")
            .collect()
    };
    wait_for("all are paused, in the end", 120, || {
        let left: Vec<&String> = ids
            .iter()
            .zip(shown(&mut api))
            .filter(|t| !t.1)
            .map(|t| t.0)
            .collect();
        if !left.is_empty() {
            api.raw(json!({"cmd":"tab_lifecycle","ids":left,"action":"freeze"}));
            sleep(Duration::from_secs(2));
        }
        left.is_empty()
    });
    sleep(Duration::from_secs(3));
    let before = shown(&mut api);
    *hits.lock().unwrap() = [0; N];
    sleep(Duration::from_secs(10));
    let (got, after) = (*hits.lock().unwrap(), shown(&mut api));
    println!("shown as paused: {before:?}, calls in 10 s: {got:?}");
    assert_eq!((before, after), (vec![true; N], vec![true; N]));
    assert_eq!(got, [0; N], "a tab shown as paused went on");
    // The agent can use such a tab again, and it is not shown as paused then.
    wait_for("the page has focus again", 10, || {
        api.eval(&ids[0], "document.hasFocus()") == json!(true)
    });
    assert_ne!(api.tab(&ids[0])["state"], "frozen");
    drop(g);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
#[ignore = "needs a desktop session + WebView2; run with --ignored"]
fn memory_management() {
    let (_g, mut api, _dir) = start("all");

    // ---- idle with snapshot, wake restores ----
    let a = api.new_tab(&format!("{FIX}/mem.html"));
    wait_for("mem.html loaded", 30, || {
        api.eval(
            &a,
            "document.readyState==='complete'&&!!document.getElementById('name')",
        ) == json!(true)
    });
    api.eval(
        &a,
        "(()=>{document.getElementById('name').value='alice';notes.value='line1\\nline2';pw.value='secret';chk.checked=true;sel.value='c';nope.value='x';\
          box.scrollTop=150;window.scrollTo(0,1200);return 1})()",
    );
    wait_for("scrolled", 10, || {
        api.eval(&a, "Math.round(scrollY)") == json!(1200)
    });
    let b = api.new_tab(&format!("{FIX}/index.html"));
    wait_for("tab b loaded", 30, || {
        api.eval(&b, "document.readyState==='complete'") == json!(true)
    });
    let live_before = api.live();
    api.call(json!({"cmd":"tab_lifecycle","ids":[a],"action":"idle"}));
    wait_for("tab a idle", 20, || api.tab(&a)["state"] == "idle");
    let t = api.tab(&a);
    let thumb = t["thumb"].as_str().expect("thumb present").to_string();
    assert!(thumb.starts_with("data:image/jpeg;base64,"), "thumb format");
    let live_after = api.live();
    assert_eq!(live_after + 1, live_before, "webview destroyed");
    println!(
        "idle ok: live webviews {live_before} -> {live_after}, thumb {} bytes (data URL)",
        thumb.len()
    );
    // keep a copy to look at
    if let Some(b64) = thumb.strip_prefix("data:image/jpeg;base64,") {
        use base64::Engine;
        if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(b64) {
            let p = std::env::temp_dir().join("flux-e2e-mem-thumb.jpg");
            let _ = std::fs::write(&p, bytes);
            println!("thumbnail saved: {}", p.display());
        }
    }
    api.call(json!({"cmd":"tab_lifecycle","ids":[a],"action":"wake"}));
    wait_for("values restored", 30, || {
        api.eval(&a, "document.readyState==='complete'&&document.getElementById('name')&&document.getElementById('name').value")
            == json!("alice")
    });
    wait_for("scroll restored", 10, || {
        api.eval(&a, "Math.round(scrollY)")
            .as_i64()
            .is_some_and(|y| (1195..=1205).contains(&y))
    });
    let got = api.eval(
        &a,
        "JSON.stringify({name:document.getElementById('name').value,notes:notes.value,chk:chk.checked,sel:sel.value,pw:pw.value,nope:nope.value,\
          box:Math.round(box.scrollTop),hs:history.state,ev:events.slice().sort().join()})",
    );
    let got: Value = serde_json::from_str(got.as_str().unwrap()).unwrap();
    println!("restored: {got}");
    assert_eq!(got["notes"], "line1\nline2");
    assert_eq!(got["chk"], true);
    assert_eq!(got["sel"], "c");
    assert_eq!(got["pw"], "", "password must NOT be restored");
    assert_eq!(got["nope"], "", "autocomplete=off must NOT be restored");
    assert!(
        (148..=152).contains(&got["box"].as_i64().unwrap()),
        "container scroll"
    );
    assert_eq!(got["hs"]["n"], 42, "history.state");
    assert!(
        got["ev"].as_str().unwrap().contains("name"),
        "input events dispatched"
    );
    assert_ne!(api.tab(&a)["state"], "idle");
    assert!(api.tab(&a)["thumb"].is_null(), "thumb cleared on wake");

    // ---- audio tab is never idled ----
    let au = api.new_tab(&format!("{FIX}/audio.html"));
    wait_for("audio page", 30, || {
        api.eval(&au, "typeof window.play") == json!("function")
    });
    let r = api.call(
        json!({"cmd":"cdp","id":au,"method":"Runtime.evaluate","params":
        {"expression":"play()","awaitPromise":true,"userGesture":true,"returnByValue":true}}),
    );
    println!("audio start: {}", r["result"]);
    let c = api.new_tab(&format!("{FIX}/index.html")); // audio tab goes to the background
    wait_for("tab c loaded", 30, || {
        api.eval(&c, "document.readyState==='complete'") == json!(true)
    });
    sleep(Duration::from_secs(2));
    let live_audio = api.live();
    api.call(json!({"cmd":"tab_lifecycle","ids":[au],"action":"idle"}));
    sleep(Duration::from_secs(4));
    let st = api.tab(&au)["state"].clone();
    println!(
        "audio tab state after idle request: {st}, live webviews {live_audio} -> {}",
        api.live()
    );
    assert_ne!(st, "idle", "audio tab must not be idled");
    assert_eq!(api.api_live_check(live_audio), 0);

    // ---- task manager ----
    api.call(json!({"cmd":"task_manager","on":true}));
    wait_for("process rows with tab mapping", 30, || {
        let rows = api.rows();
        let live_tabs: Vec<String> = api.state()["tabs"]
            .as_array()
            .unwrap()
            .iter()
            // The start page is drawn by the window itself: no process of its own.
            .filter(|t| t["url"] != "about:blank")
            .filter(|t| {
                !["idle", "unloaded", "suspended", "crashed"]
                    .contains(&t["state"].as_str().unwrap())
            })
            .map(|t| t["id"].as_str().unwrap().to_string())
            .collect();
        live_tabs.iter().all(|id| {
            rows.iter().any(|r| {
                r["kind"] == "tab"
                    && r["tab_ids"]
                        .as_array()
                        .is_some_and(|v| v.iter().any(|x| x == id.as_str()))
            })
        }) && rows.iter().any(|r| r["kind"] == "browser")
    });
    let rows = api.rows();
    for r in &rows {
        println!(
            "  row {} pid={} mem={}MB cpu={}% tabs={}",
            r["kind"], r["pid"], r["mem_mb"], r["cpu"], r["tab_ids"]
        );
    }
    let show = |what: &str, rows: &[Value]| {
        let of = |k: &str| {
            let own: Vec<_> = rows.iter().filter(|r| r["kind"] == k).cloned().collect();
            format!("{k} {}x {:.0}", own.len(), total_mb(&own))
        };
        let kinds = ["browser", "gpu", "utility", "tab"].map(of).join(", ");
        println!("  {what}: {kinds}, all {:.0} MB", total_mb(rows));
    };
    let tabs = |rows: &[Value]| rows.iter().filter(|r| r["kind"] == "tab").count();
    let awake = tabs(&rows);
    let base = total_mb(&rows);
    show("before", &rows);
    let browser_pid = rows.iter().find(|r| r["kind"] == "browser").unwrap()["pid"]
        .as_u64()
        .unwrap();
    let denied = api.raw(json!({"cmd":"end_process","pid":browser_pid}));
    assert_eq!(
        denied["ok"], false,
        "browser process must not be endable: {denied}"
    );
    let denied = api.raw(json!({"cmd":"end_process","pid":4}));
    assert_eq!(denied["ok"], false, "foreign pid must not be endable");

    // ---- free memory now ----
    let before = total_mb(&api.rows());
    // Tabs an agent used in the last five minutes are spared, unless it says that it is done with them.
    api.call(json!({"cmd":"tab_lifecycle","ids":[a, b],"action":"trim"}));
    api.call(json!({"cmd":"free_memory_now"}));
    sleep(Duration::from_secs(6));
    let after = total_mb(&api.rows());
    show("freed", &api.rows());
    println!("free_memory_now: app memory {before:.0} MB -> {after:.0} MB (base {base:.0})");
    let frozen = api.state()["tabs"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|t| t["state"] == "frozen")
        .count();
    assert!(frozen >= 1, "eligible background tabs were frozen");
    // idle for real: sleeping tabs free their renderer memory
    let ids: Vec<String> = api.state()["tabs"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|t| t["state"] == "frozen")
        .map(|t| t["id"].as_str().unwrap().to_string())
        .collect();
    api.call(json!({"cmd":"tab_lifecycle","ids":ids,"action":"idle"}));
    wait_for("frozen tabs idle", 30, || {
        api.state()["tabs"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|t| t["state"] == "idle")
            .count()
            >= ids.len()
    });
    // A window in the background is measured only every six seconds (`procs::period`), so wait for fresh numbers.
    wait_for("the pages' processes are gone", 30, || {
        tabs(&api.rows()) + ids.len() == awake
    });
    // Taking the pictures of the tabs needs graphics memory for some seconds.
    wait_for("less memory", 30, || total_mb(&api.rows()) < before);
    let rows = api.rows();
    let slept = total_mb(&rows);
    show("asleep", &rows);
    println!(
        "after idling {} frozen tab(s): app memory {slept:.0} MB (saved estimate {} MB)",
        ids.len(),
        api.call(json!({"cmd":"processes"}))["saved_mb_est"]
    );
    assert_eq!(
        tabs(&rows) + ids.len(),
        awake,
        "the pages' processes are gone"
    );

    // ---- end process -> crashed -> reload recovers ----
    api.call(json!({"cmd":"activate_tab","id":a}));
    api.call(json!({"cmd":"reload","id":a}));
    wait_for("tab a mapped", 30, || {
        api.eval(&a, "document.readyState==='complete'") == json!(true)
            && api.rows().iter().any(|r| {
                r["kind"] == "tab"
                    && r["tab_ids"]
                        .as_array()
                        .is_some_and(|v| v.iter().any(|x| x == a.as_str()))
            })
    });
    let row = api
        .rows()
        .into_iter()
        .find(|r| {
            r["kind"] == "tab"
                && r["tab_ids"]
                    .as_array()
                    .is_some_and(|v| v.iter().any(|x| x == a.as_str()))
        })
        .unwrap();
    println!("ending renderer pid {} of tab {a}", row["pid"]);
    api.call(json!({"cmd":"end_process","pid":row["pid"]}));
    // The tab in front loads again by itself, once, in a new process.
    let of_a = |r: &Value| {
        r["tab_ids"]
            .as_array()
            .is_some_and(|v| v.iter().any(|x| x == a.as_str()))
    };
    wait_for("tab a in a new process", 30, || {
        api.rows().iter().any(|r| of_a(r) && r["pid"] != row["pid"])
    });
    wait_for("tab recovered", 30, || {
        api.tab(&a)["state"] != "crashed"
            && api.eval(&a, "document.readyState==='complete'") == json!(true)
    });
    println!("end_process: the tab came back in a new process");
    // One behind it waits for the user.
    let row = api.rows().into_iter().find(|r| {
        r["tab_ids"]
            .as_array()
            .is_some_and(|v| v.iter().any(|x| x == c.as_str()))
    });
    api.call(json!({"cmd":"end_process","pid":row.unwrap()["pid"]}));
    wait_for("tab c crashed", 15, || api.tab(&c)["state"] == "crashed");
    api.call(json!({"cmd":"reload","id":c}));
    wait_for("tab c recovered", 30, || {
        api.tab(&c)["state"] != "crashed"
            && api.eval(&c, "document.readyState==='complete'") == json!(true)
    });
    api.call(json!({"cmd":"task_manager","on":false}));

    // ---- clear cache keeps logins (smoke) ----
    api.call(json!({"cmd":"clear_cache_keep_logins"}));
}

impl Api {
    /// Live webview count unchanged vs `before` (0 = same).
    fn api_live_check(&mut self, before: u64) -> i64 {
        self.live() as i64 - before as i64
    }
}

/// The window gets messages of other programs all the time, and Flux used to read its clock in the middle of them. With one of
/// the engine itself, the page that the clock asked for was never finished (0.3.2, after an update). The engine cannot be
/// made to send one here; this floods the window from outside while the clock loads a page.
#[test]
#[ignore = "needs a desktop session + WebView2; run with --ignored"]
fn a_page_made_by_the_clock_never_stops_the_browser() {
    use windows::Win32::{
        Foundation::{HWND, LPARAM, WPARAM},
        UI::WindowsAndMessaging::*,
    };
    let dir = std::env::temp_dir().join(format!("flux-e2e-clock-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let start = || {
        let _ = std::fs::remove_file(dir.join("automation.json"));
        let flux = Command::new(env!("CARGO_BIN_EXE_flux"))
            .env("FLUX_AUTOMATION", "1")
            .env("FLUX_DATA_DIR", &dir)
            // The page of the messenger need not come, only its tab.
            .env(
                "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS",
                "--host-resolver-rules=\"MAP * 127.0.0.1\"",
            )
            .spawn()
            .unwrap();
        (Guard(vec![flux]), Api::connect(&dir))
    };
    let window = |pid: u32| {
        let mut w = HWND::default();
        loop {
            // SAFETY: only looks for the next window with this title and reads whose it is.
            unsafe {
                let title = windows::core::w!("Flux Browser");
                w = FindWindowExW(None, Some(w), None, title).expect("the window of Flux");
                let mut of = 0;
                GetWindowThreadProcessId(w, Some(&mut of));
                if of == pid {
                    return w;
                }
            }
        }
    };
    let (mut g, mut api) = start();
    let chat = api.call(json!({"cmd":"new_tab","url":"https://web.whatsapp.com/","mode":"shared"}));
    let chat = chat["active_tab_id"].as_str().unwrap().to_string();
    api.call(json!({"cmd":"new_tab"}));
    sleep(Duration::from_secs(1));
    // SAFETY: asks our own child's window to close.
    unsafe { PostMessageW(Some(window(g.0[0].id())), WM_CLOSE, WPARAM(0), LPARAM(0)) }.unwrap();
    let end = Instant::now() + Duration::from_secs(20);
    while g.0[0].try_wait().unwrap().is_none() {
        assert!(Instant::now() < end, "Flux did not close");
        sleep(Duration::from_millis(100));
    }

    let (g, mut api) = start();
    assert_eq!(
        api.tab(&chat)["state"],
        "unloaded",
        "loads only after a while"
    );
    let w = window(g.0[0].id());
    // Past the time at which tabs with messages are loaded (perf::WAKE_AFTER) and the next look at the clock.
    let end = Instant::now() + Duration::from_secs(16);
    while Instant::now() < end {
        for (m, on) in [(WM_SETFOCUS, 0), (WM_NCACTIVATE, 0), (WM_NCACTIVATE, 1)] {
            // SAFETY: a message without pointers to our own child's window; gives up after a moment.
            unsafe { SendMessageTimeoutW(w, m, WPARAM(on), LPARAM(0), SMTO_NORMAL, 500, None) };
        }
    }
    api.w
        .set_read_timeout(Some(Duration::from_secs(8)))
        .unwrap();
    let state = api.tab(&chat)["state"].clone();
    assert!(state != "unloaded" && !state.is_null(), "{state}");
    let log = std::fs::read_to_string(dir.join("logs/flux.log")).unwrap_or_default();
    assert!(log.matches(&format!("webview created tab={chat}")).count() >= 2);
}

/// A link of another program (`--open-link`) opens in the Flux that runs, as a normal tab, and nothing else comes in that way.
#[test]
#[ignore = "needs a desktop session + WebView2; run with --ignored"]
fn links_of_other_programs_open_in_the_browser_that_runs() {
    let dir = std::env::temp_dir().join(format!("flux-e2e-link-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let flux = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_flux"))
            .args(args)
            .env("FLUX_AUTOMATION", "1")
            .env("FLUX_DATA_DIR", &dir)
            .spawn()
            .unwrap()
    };
    // The first start is for a link already. What follows the address is not read, or this would have no window.
    let first = "http://127.0.0.1:8791/first?a=1&b=%20x#y";
    let _g = Guard(vec![flux(&["--open-link", first, "--headless"])]);
    let mut api = Api::connect(&dir);
    let urls = |api: &mut Api| -> Vec<String> {
        let s = api.state();
        let tabs = s["tabs"].as_array().unwrap().iter();
        tabs.map(|t| t["url"].as_str().unwrap().to_string())
            .collect()
    };
    assert!(urls(&mut api).contains(&first.to_string()));
    let ask = |args: &[&str]| {
        let t = Instant::now();
        assert!(flux(args).wait().unwrap().success());
        assert!(t.elapsed() < Duration::from_secs(5), "{:?}", t.elapsed());
        sleep(Duration::from_millis(500));
    };
    let n = urls(&mut api).len();
    // From an isolated tab in front, too, it is a normal tab.
    api.call(json!({"cmd":"new_tab","mode":"isolated"}));
    let second = "http://127.0.0.1:8791/second";
    ask(&["--open-link", second]);
    let s = api.state();
    let tabs = s["tabs"].as_array().unwrap();
    assert_eq!(tabs.len(), n + 2);
    let front = tabs.iter().find(|t| t["id"] == s["active_tab_id"]).unwrap();
    assert_eq!(front["url"], second);
    let other = tabs.iter().find(|t| t["url"] == first).unwrap();
    assert_eq!(front["session_id"], other["session_id"]);
    for bad in [
        "file:///C:/Windows/win.ini",
        "javascript:alert(1)",
        "about:settings",
        "flux://ui/",
    ] {
        ask(&["--open-link", bad]);
    }
    assert_eq!(urls(&mut api).len(), n + 2, "{:?}", urls(&mut api));
}
