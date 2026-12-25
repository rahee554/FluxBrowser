//! Drives `flux --mcp` over stdio against the real app (GUI + WebView2 required). Run:
//!   cargo test -p flux --test e2e_mcp -- --ignored --nocapture
use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader, Write},
    net::TcpStream,
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    thread::sleep,
    time::Duration,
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

struct Mcp {
    w: ChildStdin,
    r: BufReader<ChildStdout>,
    n: u32,
}
impl Mcp {
    fn rpc(&mut self, method: &str, params: Value) -> Value {
        self.n += 1;
        writeln!(
            self.w,
            "{}",
            json!({"jsonrpc":"2.0","id":self.n,"method":method,"params":params})
        )
        .unwrap();
        let mut l = String::new();
        self.r.read_line(&mut l).unwrap();
        let v: Value = serde_json::from_str(&l).unwrap();
        assert_eq!(v["id"], self.n);
        v["result"].clone()
    }
    fn tool(&mut self, name: &str, args: Value) -> Value {
        let r = self.rpc("tools/call", json!({"name":name,"arguments":args}));
        assert_ne!(r["isError"], true, "{name} failed: {r}");
        r
    }
    fn text(&mut self, name: &str, args: Value) -> String {
        // Without the fence around text that comes from a page.
        self.tool(name, args)["content"][0]["text"]
            .as_str()
            .unwrap()
            .lines()
            .filter(|l| {
                !l.starts_with("<untrusted page content") && !l.starts_with("</untrusted page")
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}

/// The id from an `open_tab` answer: `tab_id: X` followed by the load result.
fn tab_id(answer: &str) -> String {
    answer
        .strip_prefix("tab_id: ")
        .and_then(|t| t.split_whitespace().next())
        .expect("open_tab names the new tab")
        .to_string()
}

#[test]
#[ignore = "needs a desktop session + WebView2; run with --ignored"]
fn drive_flux_over_mcp() {
    let dir = std::env::temp_dir().join(format!("flux-mcp-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut g = Guard(vec![]);
    g.0.push(
        Command::new(env!("CARGO_BIN_EXE_fixture-server"))
            .arg("8787")
            .spawn()
            .expect("fixture-server"),
    );
    for _ in 0..100 {
        if TcpStream::connect("127.0.0.1:8787").is_ok() {
            break;
        }
        sleep(Duration::from_millis(100));
    }

    // Flux is NOT running yet: tools must report it readably, and launch_browser must start it.
    let mut child = Command::new(env!("CARGO_BIN_EXE_flux"))
        .arg("--mcp")
        .env("FLUX_DATA_DIR", &dir)
        .env("FLUX_AUTOMATION", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut m = Mcp {
        w: child.stdin.take().unwrap(),
        r: BufReader::new(child.stdout.take().unwrap()),
        n: 0,
    };
    g.0.push(child);

    let init = m.rpc("initialize", json!({"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"t","version":"0"}}));
    assert_eq!(init["serverInfo"]["name"], "flux-browser");
    let tools = m.rpc("tools/list", json!({}));
    let names: Vec<_> = tools["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_string())
        .collect();
    println!("tools: {}", names.join(", "));
    assert!(names.contains(&"open_tab".into()) && names.contains(&"screenshot".into()));

    let r = m.rpc("tools/call", json!({"name":"get_state","arguments":{}}));
    assert_eq!(r["isError"], true);
    assert!(r["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("Flux is not reachable"));

    println!("{}", m.text("launch_browser", json!({})));

    let url = "http://127.0.0.1:8787/idb.html";
    let a = m.text("open_tab", json!({"url":url,"session":"isolated"}));
    let b = m.text("open_tab", json!({"url":url,"session":"isolated"}));
    let (a, b) = (tab_id(&a), tab_id(&b));
    assert_ne!(a, b);
    sleep(Duration::from_secs(2));
    let set = "localStorage.setItem('probe','A');localStorage.getItem('probe')";
    assert_eq!(m.text("eval_js", json!({"tab_id":a,"script":set})), "\"A\"");
    assert_eq!(
        m.text(
            "eval_js",
            json!({"tab_id":b,"script":"localStorage.getItem('probe')"})
        ),
        "null",
        "isolated sessions must not share storage"
    );

    let st = m.text("get_state", json!({}));
    let st: Value = serde_json::from_str(&st).unwrap();
    assert!(st["tabs"].as_array().unwrap().len() >= 2);

    let shot = m.tool("screenshot", json!({"tab_id":a}));
    let img = &shot["content"][0];
    assert_eq!(img["type"], "image");
    assert_eq!(img["mimeType"], "image/png");
    // PNG magic base64-encoded starts with "iVBORw0KGgo"
    assert!(
        img["data"].as_str().unwrap().starts_with("iVBORw0KGgo"),
        "not a PNG"
    );
    println!(
        "screenshot ok: {} base64 chars; {}",
        img["data"].as_str().unwrap().len(),
        shot["content"][1]["text"]
    );

    let multi = m.text(
        "multi_session_test",
        json!({"url":url,"sessions":["acct-1","acct-2"],"script":"document.title"}),
    );
    println!("multi_session_test: {multi}");
    assert_eq!(
        serde_json::from_str::<Value>(&multi)
            .unwrap()
            .as_array()
            .unwrap()
            .len(),
        2
    );

    // Phase 10: network capture + page control over MCP.
    let n = m.text(
        "open_tab",
        json!({"url":"http://127.0.0.1:8787/index.html","session":"isolated"}),
    );
    let n = tab_id(&n);
    sleep(Duration::from_secs(2));
    m.text("net_start_capture", json!({"tab_id":n}));
    m.text(
        "navigate",
        json!({"tab_id":n,"url":"http://127.0.0.1:8787/net.html"}),
    );
    let hit = m.text(
        "net_wait_for",
        json!({"tab_id":n,"url_pattern":"*/api/json*","timeout_ms":15000}),
    );
    assert!(hit.contains("/api/json"), "{hit}");
    let list = m.text("net_list", json!({"tab_id":n,"text":"api/json"}));
    assert!(
        list.contains("/api/json") && list.contains(" 200 "),
        "{list}"
    );
    let snap = m.text("snapshot", json!({"tab_id":n}));
    let i = snap
        .find("button \"Go\" [ref=")
        .expect("button in snapshot")
        + 17;
    let r = &snap[i..i + snap[i..].find(']').unwrap()];
    m.text("click", json!({"tab_id":n,"ref":r}));
    assert_eq!(
        m.text(
            "eval_js",
            json!({"tab_id":n,"script":"document.getElementById('out').textContent"})
        ),
        "\"clicked\""
    );
    let logs = m.text("console_logs", json!({"tab_id":n}));
    assert!(logs.contains("hello-console"), "{logs}");

    let info: Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("automation.json")).unwrap())
            .unwrap();
    let _ = Command::new("taskkill")
        .args(["/F", "/PID", &info["pid"].to_string()])
        .output();
    let _ = std::fs::remove_dir_all(&dir);
}

/// GET on the debugging port; "" when nothing listens there.
fn port_get(port: u16, path: &str) -> String {
    use std::io::Read;
    let Ok(mut s) = TcpStream::connect(("127.0.0.1", port)) else {
        return String::new();
    };
    let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = write!(
        s,
        "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n"
    );
    let mut out = vec![];
    let mut buf = [0u8; 4096];
    while let Ok(n) = s.read(&mut buf) {
        if n == 0 {
            break;
        }
        out.extend_from_slice(&buf[..n]);
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// OD-022: no port unless asked for; when open it lists pages but never Flux's own interface.
#[test]
#[ignore = "needs a desktop session + WebView2; run with --ignored"]
fn debugging_port_shows_pages_only() {
    for on in [false, true] {
        let dir = std::env::temp_dir().join(format!("flux-port-{on}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let g = Guard(vec![Command::new(env!("CARGO_BIN_EXE_flux"))
            .env("FLUX_DATA_DIR", &dir)
            .env("FLUX_AUTOMATION", "1")
            .env("FLUX_DEBUG_PORT", if on { "1" } else { "0" })
            .spawn()
            .unwrap()]);
        let log = dir.join("logs/flux.log");
        let mut list = String::new();
        for _ in 0..if on { 60 } else { 25 } {
            sleep(Duration::from_millis(200));
            // The app names the port in its log; without a port there is no such line.
            let port = std::fs::read_to_string(&log).ok().and_then(|l| {
                let at = l.find("debugging port ")? + "debugging port ".len();
                l[at..].split(' ').next()?.parse::<u16>().ok()
            });
            list = port.map_or(String::new(), |p| port_get(p, "/json/list"));
            if list.contains("webSocketDebuggerUrl") {
                break;
            }
        }
        println!("{on}: {list}");
        assert!(dir.join("automation.json").exists(), "the app started");
        assert_eq!(list.contains("webSocketDebuggerUrl"), on, "port open");
        assert!(!list.contains("flux:") && !list.contains("ui/index.html"));
        // The interface has a browser process of its own while the port is open.
        assert_eq!(dir.join("WebView2/chrome-ui").exists(), on);
        drop(g);
        sleep(Duration::from_secs(1));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// A browser of the agent's own without a window: the new tools work in it, and nothing of it stays behind.
#[test]
#[ignore = "needs a desktop session + WebView2; run with --ignored"]
fn isolated_headless_run() {
    let mut g = Guard(vec![]);
    g.0.push(
        Command::new(env!("CARGO_BIN_EXE_fixture-server"))
            .arg("8792")
            .spawn()
            .expect("fixture-server"),
    );
    sleep(Duration::from_millis(500));
    let mut c = Command::new(env!("CARGO_BIN_EXE_flux"))
        .args(["--mcp", "--isolated", "--headless"])
        .env_remove("FLUX_DATA_DIR")
        .env_remove("FLUX_AUTOMATION")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let dir = std::env::temp_dir().join(format!("flux-agent-{}", c.id()));
    let mut m = Mcp {
        w: c.stdin.take().unwrap(),
        r: BufReader::new(c.stdout.take().unwrap()),
        n: 0,
    };
    g.0.push(c);
    m.rpc("initialize", json!({"protocolVersion":"2025-06-18"}));
    m.text("launch_browser", json!({}));
    let page = "http://localhost:8792/";
    let front = m.text("open_tab", json!({"url":"about:blank"}));
    let tab = tab_id(&m.text("open_tab", json!({"url":page,"background":true})));
    assert_ne!(tab_id(&front), tab);
    let body = "document.body.innerHTML='<label>Email <input></label><button>Go</button>'";
    m.text("eval_js", json!({"tab_id":tab,"script":body}));
    // Away from every screen, and the size is still ours to choose.
    let at = json!({"tab_id":tab,"script":"[innerWidth, screenX < -5000]"});
    m.text(
        "window",
        json!({"action":"resize","width":900,"height":700}),
    );
    sleep(Duration::from_millis(500));
    assert_eq!(m.text("eval_js", at), "[900,true]");
    m.text(
        "script",
        json!({"action":"run","name":"fill","tab_id":tab,"args":{"values":{"Email":"a@b.c"}}}),
    );
    let s = m.text("snapshot", json!({"tab_id":tab,"find":"email"}));
    assert!(s.contains("a@b.c") && !s.contains("Go"), "{s}");
    let shot = m.tool("screenshot", json!({"tab_id":tab,"quality":60}));
    assert_eq!(shot["content"][0]["mimeType"], "image/jpeg");
    let wrong = m.rpc(
        "tools/call",
        json!({"name":"screenshot","arguments":{"tab":tab}}),
    );
    assert!(wrong.to_string().contains("no argument 'tab'"), "{wrong}");
    assert!(dir.exists());
    drop(m); // the client is gone
    let mut c = g.0.pop().unwrap();
    assert!(c.wait().unwrap().success());
    assert!(!dir.exists(), "{} was left behind", dir.display());
}
