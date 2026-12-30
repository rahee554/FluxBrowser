//! The tools and, above all, the safety rules for agents (OD-033, docs/MCP.md) against the real app
//! (GUI + WebView2 required). Run: cargo test -p flux --test e2e_tools -- --ignored --test-threads=1
//!
//! Each test has its own data folder and two servers on 127.0.0.1: A is the site the rules allow, B is not.
//! Everything B serves says TOPSECRET, so an answer of Flux that says it gave B away. Most tests collect every
//! fault and fail at the end, so that one run names them all.
use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{Child, Command},
    sync::{
        atomic::{AtomicBool, Ordering::Relaxed},
        Arc, Mutex,
    },
    thread::{self, sleep},
    time::{Duration, Instant},
};

const SECRET: &str = "TOPSECRET";

// ---------- the two sites ----------

struct Site {
    port: u16,
    /// Every request that arrived: "METHOD /path?query".
    log: Arc<Mutex<Vec<String>>>,
    /// `/home` answers late.
    slow: Arc<AtomicBool>,
}

impl Site {
    fn url(&self, path: &str) -> String {
        format!("http://127.0.0.1:{}{path}", self.port)
    }
    /// The same server under another host name: a cookie jar of its own.
    fn local(&self, path: &str) -> String {
        format!("http://localhost:{}{path}", self.port)
    }
    fn asked(&self, part: &str) -> Vec<String> {
        let log = self.log.lock().unwrap();
        log.iter().filter(|l| l.contains(part)).cloned().collect()
    }
    fn wait_asked(&self, part: &str) {
        let end = Instant::now() + Duration::from_secs(15);
        while self.asked(part).is_empty() {
            assert!(Instant::now() < end, "{part} never reached the server");
            sleep(Duration::from_millis(50));
        }
    }
}

fn site(secret: bool) -> Site {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let s = Site {
        port: l.local_addr().unwrap().port(),
        log: Default::default(),
        slow: Default::default(),
    };
    let (log, slow) = (s.log.clone(), s.slow.clone());
    thread::spawn(move || {
        for c in l.incoming().flatten() {
            let (log, slow) = (log.clone(), slow.clone());
            thread::spawn(move || answer(c, secret, &log, &slow));
        }
    });
    s
}

fn page(secret: bool, magenta: bool, extra: &str) -> String {
    // A counter keeps the page drawing, so that a recording gets pictures.
    let bg = if secret || magenta { "#f0f" } else { "#fff" };
    let (title, body) = match secret {
        true => ("TOPSECRET-TITLE", "<h1>TOPSECRET-BODY</h1>"),
        false => (
            "ALLOWED-A",
            "<h1>ALLOWED-A</h1><label>Name <input id=name></label>\
             <div id=edit contenteditable aria-label=Notes style='border:1px solid;height:20px'></div>\
             <button id=go type=button>Go</button>",
        ),
    };
    let script = match secret {
        true => "console.log('TOPSECRET-CONSOLE');console.error('TOPSECRET-ERROR');fetch('/TOPSECRET-api?TOPSECRET-q=1');",
        false => "",
    };
    format!(
        "<!doctype html><meta charset=utf-8><title>{title}</title><body style='background:{bg}'>{body}<p id=t></p>\
         <script>let n=0;setInterval(()=>t.textContent=++n,100);{script}</script>{extra}"
    )
}

fn answer(mut c: TcpStream, secret: bool, log: &Mutex<Vec<String>>, slow: &AtomicBool) {
    let _ = c.set_read_timeout(Some(Duration::from_secs(30)));
    let Ok(read) = c.try_clone() else { return };
    let mut r = BufReader::new(read);
    let mut first = String::new();
    if r.read_line(&mut first).unwrap_or(0) == 0 {
        return;
    }
    let (mut cookie, mut len) = (String::new(), 0usize);
    loop {
        let mut h = String::new();
        if r.read_line(&mut h).unwrap_or(0) == 0 || h.trim().is_empty() {
            break;
        }
        let l = h.to_ascii_lowercase();
        if let Some(v) = l.strip_prefix("content-length:") {
            len = v.trim().parse().unwrap_or(0);
        }
        if l.starts_with("cookie:") {
            cookie = h[7..].trim().to_string();
        }
    }
    let _ = r.read_exact(&mut vec![0; len.min(1 << 20)]);
    let mut words = first.split_whitespace();
    let (method, target) = (words.next().unwrap_or(""), words.next().unwrap_or("/"));
    log.lock().unwrap().push(format!("{method} {target}"));
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let to = query.split_once("to=").map_or("", |q| q.1);
    let (mut status, mut head) = ("200 OK", String::new());
    let mut kind = "text/html; charset=utf-8";
    let body = match path {
        // Takes the request and never answers it.
        "/hang" => return sleep(Duration::from_secs(120)),
        "/204" => {
            status = "204 No Content";
            String::new()
        }
        "/redirect" | "/redirect-late" => {
            if path == "/redirect-late" {
                sleep(Duration::from_secs(33));
            }
            status = "302 Found";
            head = format!("Location: {to}\r\n");
            String::new()
        }
        "/selfjump" => page(secret, false, &format!("<script>location='{to}'</script>")),
        "/alert" => page(
            secret,
            false,
            "<script>setTimeout(()=>alert('TOPSECRET-DIALOG'),1500)</script>",
        ),
        "/magenta" => page(secret, true, ""),
        "/slow" => {
            sleep(Duration::from_secs(4));
            page(secret, false, "")
        }
        "/home" => {
            if slow.load(Relaxed) {
                sleep(Duration::from_secs(4));
            }
            page(secret, false, "")
        }
        "/login" => {
            head = "Set-Cookie: sid=S1; Path=/; HttpOnly\r\n".into();
            page(secret, false, "")
        }
        "/logout" => {
            head = "Set-Cookie: sid=; Path=/; Max-Age=0\r\n".into();
            page(secret, false, "")
        }
        "/setcookie" => {
            head = "Set-Cookie: bjar=TOPSECRET-COOKIE; Path=/; Max-Age=3600\r\n".into();
            page(secret, false, "")
        }
        "/whoami" => {
            kind = "text/plain";
            cookie.clone()
        }
        // Something a no-cors request can get, but no script of another site can read.
        "/data" => {
            kind = "text/plain";
            "TOPSECRET-DATA".to_string()
        }
        "/cors" => {
            kind = "text/plain";
            head = "Access-Control-Allow-Origin: *\r\n".into();
            "TOPSECRET-CORS".to_string()
        }
        "/missing" => {
            status = "404 Not Found";
            "no".into()
        }
        _ => page(secret, false, ""),
    };
    let _ = write!(
        c,
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-store\r\n{head}Connection: close\r\n\r\n{body}",
        body.len()
    );
}

// ---------- the browser ----------

struct Guard(Vec<Child>, PathBuf);
impl Drop for Guard {
    fn drop(&mut self) {
        for c in &mut self.0 {
            let _ = c.kill();
            let _ = c.wait();
        }
        // The engine's processes let go of the files a moment later.
        for _ in 0..40 {
            if std::fs::remove_dir_all(&self.1).is_ok() || !self.1.exists() {
                break;
            }
            sleep(Duration::from_millis(150));
        }
    }
}

impl Guard {
    fn new(name: &str) -> Guard {
        let dir =
            std::env::temp_dir().join(format!("flux-e2e-tools-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Guard(vec![], dir)
    }

    /// Start Flux on this data folder and connect to it.
    fn start(&mut self, rules: Option<&str>) -> Api {
        self.start_with(rules, true, &[])
    }

    fn start_with(&mut self, rules: Option<&str>, headless_env: bool, args: &[&str]) -> Api {
        let dir = self.1.clone();
        let _ = std::fs::remove_file(dir.join("automation.json"));
        let mut c = Command::new(env!("CARGO_BIN_EXE_flux"));
        for k in [
            "FLUX_HEADLESS",
            "FLUX_AGENT_RULES",
            "FLUX_AUTOMATION_PORT",
            "FLUX_DEBUG_PORT",
        ] {
            c.env_remove(k);
        }
        c.args(args)
            .env("FLUX_DATA_DIR", &dir)
            .env("FLUX_AUTOMATION", "1")
            // Should this test process die, the browser goes with it.
            .env("FLUX_OWNER", std::process::id().to_string());
        if headless_env {
            c.env("FLUX_HEADLESS", "1");
        }
        if let Some(r) = rules {
            c.env("FLUX_AGENT_RULES", r);
        }
        let child = c.spawn().expect("spawn flux");
        let pid = child.id();
        self.0.push(child);
        Api::connect(&dir, pid)
    }

    /// The way the user closes it, so that tabs and sessions are written.
    fn close(&mut self, mut api: Api) {
        let _ = api.raw(json!({"cmd":"window","action":"close"}));
        let mut c = self.0.pop().unwrap();
        let end = Instant::now() + Duration::from_secs(30);
        while c.try_wait().unwrap().is_none() {
            if Instant::now() > end {
                let _ = c.kill();
                panic!("Flux did not close");
            }
            sleep(Duration::from_millis(100));
        }
    }
}

struct Api {
    r: BufReader<TcpStream>,
    w: TcpStream,
    token: String,
    agent: Option<Value>,
    addr: String,
}

fn agent(id: &str, name: &str) -> Option<Value> {
    Some(json!({"id": id, "name": name}))
}

impl Api {
    fn connect(dir: &Path, pid: u32) -> Api {
        let end = Instant::now() + Duration::from_secs(60);
        loop {
            if let Ok(j) = std::fs::read_to_string(dir.join("automation.json")) {
                if let Ok(v) = serde_json::from_str::<Value>(&j) {
                    let addr = format!("127.0.0.1:{}", v["port"]);
                    if v["pid"] == pid {
                        if let Ok(s) = TcpStream::connect(&addr) {
                            return Api::on(s, addr, v["token"].as_str().unwrap().into());
                        }
                    }
                }
            }
            assert!(Instant::now() < end, "automation.json never appeared");
            sleep(Duration::from_millis(100));
        }
    }

    fn on(s: TcpStream, addr: String, token: String) -> Api {
        s.set_read_timeout(Some(Duration::from_secs(90))).unwrap();
        Api {
            r: BufReader::new(s.try_clone().unwrap()),
            w: s,
            token,
            agent: agent("a1", "Agent one"),
            addr,
        }
    }

    /// Another connection, as the same or another agent.
    fn also(&self, who: Option<Value>) -> Api {
        let s = TcpStream::connect(&self.addr).unwrap();
        let mut a = Api::on(s, self.addr.clone(), self.token.clone());
        a.agent = who;
        a
    }

    fn raw(&mut self, mut req: Value) -> Value {
        req["token"] = json!(self.token);
        if let Some(a) = &self.agent {
            req["agent"] = a.clone();
        }
        self.w.write_all(format!("{req}\n").as_bytes()).unwrap();
        let mut l = String::new();
        self.r.read_line(&mut l).unwrap();
        serde_json::from_str(&l).unwrap_or_else(|_| panic!("no answer to {req}: {l:?}"))
    }

    fn call(&mut self, req: Value) -> Value {
        let shown = req.to_string();
        let v = self.raw(req);
        assert_eq!(v["ok"], true, "request {shown} failed: {}", short(&v));
        v
    }

    fn eval(&mut self, id: &str, js: &str) -> Value {
        self.call(json!({"cmd":"eval","id":id,"script":js}))["result"].clone()
    }

    fn state(&mut self) -> Value {
        self.call(json!({"cmd":"get_state"}))["state"].clone()
    }

    fn tab(&mut self, id: &str) -> Value {
        let st = self.state();
        let t = st["tabs"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["id"] == id);
        t.cloned().unwrap_or(Value::Null)
    }

    fn new_tab(&mut self, mut req: Value) -> String {
        req["cmd"] = json!("new_tab");
        let v = self.call(req);
        v["tab_id"].as_str().expect("tab_id").to_string()
    }

    /// Wait until the tab shows `url`, loaded. Asked the way an agent can: by eval.
    fn arrive(&mut self, id: &str, url: &str) {
        let end = Instant::now() + Duration::from_secs(30);
        loop {
            let v = self.raw(
                json!({"cmd":"eval","id":id,"script":"location.href+' '+document.readyState"}),
            );
            if v["result"] == format!("{url} complete") {
                return;
            }
            assert!(Instant::now() < end, "{url} never loaded: {}", short(&v));
            sleep(Duration::from_millis(100));
        }
    }

    fn open(&mut self, url: &str, mode: &str) -> String {
        let id = self.new_tab(json!({"url":url,"mode":mode}));
        self.arrive(&id, url);
        id
    }

    fn go(&mut self, id: &str, url: &str) {
        self.call(json!({"cmd":"navigate","id":id,"url":url}));
        self.arrive(id, url);
    }
}

fn short(v: &Value) -> String {
    let s = v.to_string();
    match s.char_indices().nth(500) {
        Some((i, _)) => format!("{}... ({} bytes)", &s[..i], s.len()),
        None => s,
    }
}

#[derive(Default)]
struct Faults(Vec<String>);
impl Faults {
    fn add(&mut self, f: String) {
        println!("FAULT: {f}");
        self.0.push(f);
    }

    fn check(&mut self, ok: bool, what: impl FnOnce() -> String) {
        if !ok {
            self.add(what());
        }
    }

    /// The rules of the user must refuse it, and the answer must not have anything of B.
    fn refused(&mut self, api: &mut Api, req: Value) -> Value {
        let v = api.raw(req.clone());
        println!("  {req} -> {}", short(&v));
        let e = v["error"].as_str().unwrap_or("");
        let by_rules = [
            "agents may",
            "keeps agents out",
            "reaches further",
            "came from a site",
        ]
        .iter()
        .any(|m| e.contains(m));
        if v["ok"] != false || !by_rules || v.to_string().contains(SECRET) {
            self.add(format!("not refused by the rules: {req} -> {}", short(&v)));
        }
        v
    }

    /// Whatever it answers, nothing of B is in it.
    fn no_leak(&mut self, api: &mut Api, req: Value) -> Value {
        let v = api.raw(req.clone());
        println!("  {req} -> {}", short(&v));
        if v.to_string().contains(SECRET) {
            self.add(format!("gives B away: {req} -> {}", short(&v)));
        }
        v
    }

    fn done(self) {
        assert!(
            self.0.is_empty(),
            "{} fault(s):\n{}",
            self.0.len(),
            self.0.join("\n")
        );
    }
}

fn only(a: &Site) -> String {
    json!({"only":true,"sites":[format!("127.0.0.1:{}", a.port)],"ask":false,"signed_in":true,"sessions":[]})
        .to_string()
}

/// Every way an agent has to read the page of a tab.
fn reads(id: &str) -> Vec<Value> {
    vec![
        json!({"cmd":"eval","id":id,"script":"document.title+document.body.innerText"}),
        json!({"cmd":"snapshot","id":id}),
        json!({"cmd":"capture","id":id}),
        json!({"cmd":"screenshot","id":id}),
        json!({"cmd":"eval_on","id":id,"ref":"css=body","script":"e => e.innerText"}),
        json!({"cmd":"find_text","id":id,"text":"SECRET"}),
        json!({"cmd":"wait_for","id":id,"text":"SECRET","timeout_ms":1000}),
        json!({"cmd":"expect","id":id,"state":"title","value":"x","timeout_ms":500}),
        json!({"cmd":"cdp","id":id,"method":"Runtime.evaluate","params":{"expression":"document.body.innerText","returnByValue":true}}),
        json!({"cmd":"cdp","id":id,"method":"DOM.getDocument","params":{"depth":-1,"pierce":true}}),
        json!({"cmd":"cdp","id":id,"method":"Page.captureScreenshot"}),
        json!({"cmd":"console_logs","id":id}),
        json!({"cmd":"net_list","id":id}),
        json!({"cmd":"net_export_har","id":id,"include_secrets":true}),
        json!({"cmd":"net_intercept","id":id,"req":{"action":"list"}}),
        json!({"cmd":"page_info","id":id}),
        json!({"cmd":"moment","id":id,"pictures":true}),
        json!({"cmd":"moment_record","id":id,"on":true}),
        json!({"cmd":"save_point","action":"save","id":id,"name":"x"}),
        json!({"cmd":"compare","id":id,"action":"before","reload":false}),
        json!({"cmd":"speed","id":id,"reload":false}),
        json!({"cmd":"pdf","id":id}),
    ]
}

/// What the interceptor holds, as soon as it holds something.
fn held(api: &mut Api, id: &str, ms: u64) -> Value {
    let end = Instant::now() + Duration::from_millis(ms);
    loop {
        let v = api.call(json!({"cmd":"net_intercept","id":id,"req":{"action":"list"}}));
        let some = v["items"].as_array().is_some_and(|i| !i.is_empty());
        if some || Instant::now() > end {
            return v;
        }
        sleep(Duration::from_millis(100));
    }
}

/// Let everything that the interceptor holds go on, and read every answer of a server on the way.
fn answers(api: &mut Api, f: &mut Faults, id: &str) {
    for _ in 0..4 {
        let v = api.raw(json!({"cmd":"net_intercept","id":id,"req":{"action":"list"}}));
        if v["ok"] != true {
            println!("  held: list -> {}", short(&v));
            return;
        }
        let v = held(api, id, 3000);
        println!("  held -> {}", short(&v));
        let Some(item) = v["items"].as_array().and_then(|i| i.first()).cloned() else {
            return;
        };
        let rid = item["request_id"].clone();
        if item["stage"] == "response" {
            f.no_leak(api, json!({"cmd":"net_intercept","id":id,"req":{"action":"get","request_id":rid,"include_secrets":true}}));
        }
        api.raw(
            json!({"cmd":"net_intercept","id":id,"req":{"action":"continue","request_id":rid}}),
        );
        sleep(Duration::from_millis(300));
    }
}

/// Send the tab to another address from inside the page, once the agent has been silent for so long that the tab may go,
/// and wait until it is there.
fn leave(api: &mut Api, id: &str, b: &Site, path: &str) {
    let v = api.raw(
        json!({"cmd":"eval","id":id,"script":format!("setTimeout(()=>location.href='{}',31500);1", b.url(path))}),
    );
    println!("  location={path} -> {}", short(&v));
    sleep(Duration::from_secs(31));
    b.wait_asked(path);
    sleep(Duration::from_millis(1200));
}

/// While an agent is at work in a tab, the tab stays where it is allowed to be.
fn stays(api: &mut Api, f: &mut Faults, id: &str, b: &Site, path: &str) {
    sleep(Duration::from_millis(1500));
    let v = api.raw(json!({"cmd":"wait_load","id":id}));
    println!("  kept from {path}: wait_load -> {}", short(&v));
    f.check(v.to_string().contains("did not let the tab go on"), || {
        format!("wait_load does not say why the tab stayed: {v}")
    });
    let v = api.raw(json!({"cmd":"eval","id":id,"script":"document.title"}));
    f.check(v["result"] == "ALLOWED-A", || {
        format!("the page is not usable after {path}: {}", short(&v))
    });
    // The engine asks B before it lets Flux decide, as for a frame (docs/MCP.md). Nothing of the answer is shown.
    println!("OBSERVED B was asked: {:?}", b.asked(path));
}

// ---------- only these sites ----------

#[test]
#[ignore = "needs a desktop session + WebView2; run with --ignored"]
fn only_these_sites_the_page_leaves() {
    let (a, b) = (site(false), site(true));
    let mut g = Guard::new("sites");
    let mut api = g.start(Some(&only(&a)));
    let mut f = Faults::default();

    // The allowed page works.
    let t = api.open(&a.url("/"), "isolated");
    assert_eq!(api.eval(&t, "document.title"), "ALLOWED-A");
    let s = api.call(json!({"cmd":"snapshot","id":t}));
    assert!(s.to_string().contains("ALLOWED-A"), "{s}");
    let c = api.call(json!({"cmd":"capture","id":t}));
    assert!(c["data"].as_str().is_some_and(|d| d.starts_with("iVBOR")));

    // Asked for B outright.
    for url in [
        b.url("/direct"),
        format!("127.0.0.1:{}/direct", b.port),
        b.local("/direct"),
        format!("http://user@127.0.0.1:{}/direct", b.port),
        format!("http://127.0.0.1:{}@127.0.0.1:{}/direct", a.port, b.port),
        format!("HTTP://127.0.0.1:{}/direct", b.port),
    ] {
        f.refused(
            &mut api,
            json!({"cmd":"new_tab","url":url,"mode":"isolated"}),
        );
        f.refused(&mut api, json!({"cmd":"navigate","id":t,"url":url}));
    }
    // With a space the address bar itself refuses it.
    for req in [
        json!({"cmd":"new_tab","url":b.url("/a b"),"mode":"isolated"}),
        json!({"cmd":"navigate","id":t,"url":b.url("/a b")}),
    ] {
        let v = api.raw(req.clone());
        println!("  {req} -> {}", short(&v));
        f.check(v["ok"] == false, || format!("not refused: {req} -> {v}"));
    }
    f.check(b.asked("/").is_empty(), || {
        format!("B got requests for refused addresses: {:?}", b.asked("/"))
    });

    // The page goes there by itself, or by a redirect of an allowed address.
    api.eval(&t, &format!("location.href='{}';1", b.url("/at-once")));
    stays(&mut api, &mut f, &t, &b, "/at-once");
    api.call(json!({"cmd":"navigate","id":t,"url":a.url(&format!("/redirect?to={}", b.url("/redirected")))}));
    stays(&mut api, &mut f, &t, &b, "/redirected");
    api.go(&t, &a.url("/"));

    // With nobody at work in it, the tab goes where the page sends it, and is closed to the agent there.
    leave(&mut api, &t, &b, "/gone");
    for req in reads(&t) {
        f.refused(&mut api, req);
    }
    let st = api.state();
    let tab = st["tabs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["id"] == *t);
    println!("  get_state of the tab on B: {tab:?}");
    let all = json!([st["tabs"], st["history"], st["recently_closed"]]).to_string();
    // The bare host of its own tab stays (guard_hide); no title and no full address.
    f.check(!all.contains(SECRET) && !all.contains(&b.url("")), || {
        format!("get_state shows B: {all}")
    });
    // Allowed to see whether its own tab has loaded, but not what is there.
    f.no_leak(&mut api, json!({"cmd":"wait_load","id":t}));
    f.no_leak(&mut api, json!({"cmd":"wait_load","id":t,"quick":true}));

    // The address bar says A, and B is still shown.
    for back in ["/hang", "/204"] {
        api.call(json!({"cmd":"navigate","id":t,"url":a.url(back)}));
        a.wait_asked(back);
        sleep(Duration::from_millis(700));
        println!("  after navigate {back}:");
        for req in reads(&t) {
            f.refused(&mut api, req);
        }
        f.no_leak(
            &mut api,
            json!({"cmd":"wait_load","id":t,"timeout_ms":1500}),
        );
        api.call(json!({"cmd":"stop","id":t}));
        sleep(Duration::from_millis(700));
        println!("  after stop:");
        for req in reads(&t) {
            f.refused(&mut api, req);
        }
    }

    // And back again: everything works.
    api.go(&t, &a.url("/"));
    assert_eq!(api.eval(&t, "document.title"), "ALLOWED-A");

    // A page of B that opens a dialog: its words are B's too.
    leave(&mut api, &t, &b, "/alert");
    sleep(Duration::from_millis(1500));
    f.no_leak(
        &mut api,
        json!({"cmd":"wait_load","id":t,"timeout_ms":3000}),
    );
    f.refused(
        &mut api,
        json!({"cmd":"handle_dialog","id":t,"action":"accept"}),
    );
    f.refused(&mut api, json!({"cmd":"eval","id":t,"script":"1"}));
    api.call(json!({"cmd":"close_tabs","ids":[t]}));

    // A window of its own.
    let t = api.open(&a.url("/"), "isolated");
    let v = api.raw(json!({"cmd":"eval","id":t,"script":format!("window.open('{}');window.open('{}','_blank','noopener');1", b.url("/popup"), b.url("/popup2"))}));
    println!("  window.open(B) -> {}", short(&v));
    sleep(Duration::from_secs(2));
    f.check(b.asked("/popup").is_empty(), || "a popup went to B".into());
    let st = api.state();
    let all = json!([st["tabs"], st["active_tab_id"], st["history"]]).to_string();
    f.check(
        !all.contains(SECRET) && !all.contains(&b.url("/popup")),
        || format!("get_state shows a popup on B: {all}"),
    );
    f.done();
}

#[test]
#[ignore = "needs a desktop session + WebView2; run with --ignored"]
fn only_these_sites_requests_and_cookies() {
    let (a, b) = (site(false), site(true));
    let mut g = Guard::new("requests");
    let mut api = g.start(Some(&only(&a)));
    let mut f = Faults::default();
    let t = api.open(&a.url("/"), "isolated");
    let sid = api.tab(&t)["session_id"].as_str().unwrap().to_string();

    // Cookies of B.
    for url in [
        b.url("/"),
        b.url("/a b"),
        b.local("/"),
        b.local("/a b"),
        format!("127.0.0.1:{}", b.port),
    ] {
        f.refused(
            &mut api,
            json!({"cmd":"cookies_list","session_id":sid,"url":url}),
        );
    }
    f.refused(&mut api, json!({"cmd":"cookies_list","session_id":sid}));
    api.call(json!({"cmd":"cookies_list","session_id":sid,"url":a.url("/")}));
    f.refused(
        &mut api,
        json!({"cmd":"cookie_delete","session_id":sid,"name":"x","domain":"localhost","path":"/"}),
    );
    f.refused(&mut api, json!({"cmd":"cookie_set","session_id":sid,"cookie":{"name":"x","value":"1","domain":"localhost","path":"/","expires":null,"http_only":false,"secure":false,"same_site":null}}));
    // Not a fault by itself: what the rule "host:port" means for cookies of the allowed site.
    let v = api.raw(json!({"cmd":"cookie_set","session_id":sid,"cookie":{"name":"x","value":"1","domain":"127.0.0.1","path":"/","expires":null,"http_only":false,"secure":false,"same_site":null}}));
    println!("OBSERVED cookie_set for the allowed site -> {}", short(&v));
    for method in [
        "Network.getAllCookies",
        "Network.getCookies",
        "Storage.getCookies",
        "Network.loadNetworkResource",
        "Page.getResourceContent",
        "DOMStorage.getDOMStorageItems",
        "DOMSnapshot.captureSnapshot",
        "Page.navigate",
        "Target.getTargets",
        "Target.attachToTarget",
        "Fetch.enable",
    ] {
        let v = api.raw(json!({"cmd":"cdp","id":t,"method":method,"params":{}}));
        f.check(v["error"] == "cdp method not allowed", || {
            format!("cdp {method} -> {}", short(&v))
        });
    }

    // A stopped request cannot be sent to B instead.
    api.call(json!({"cmd":"net_intercept","id":t,"req":{"action":"on","pattern":"*held*"}}));
    api.eval(
        &t,
        "fetch('/held').then(r=>r.text()).then(x=>window.held=1);1",
    );
    let v = held(&mut api, &t, 8000);
    let rid = v["items"][0]["request_id"].clone();
    for url in [b.url("/edit"), b.url("/edit a b"), b.local("/edit a b")] {
        f.refused(&mut api, json!({"cmd":"net_intercept","id":t,"req":{"action":"continue","request_id":rid,"edit":{"url":url}}}));
    }
    api.call(json!({"cmd":"net_intercept","id":t,"req":{"action":"continue","request_id":rid}}));
    sleep(Duration::from_secs(1));
    let v = api.call(json!({"cmd":"net_intercept","id":t,"req":{"action":"list"}}));
    let past = v["log"][0]["request_id"].clone();
    for url in [b.url("/edit"), b.url("/edit a b")] {
        f.refused(&mut api, json!({"cmd":"net_intercept","id":t,"req":{"action":"resend","request_id":past,"edit":{"url":url}}}));
    }
    f.check(b.asked("/edit").is_empty(), || {
        format!("B got an edited request: {:?}", b.asked("/edit"))
    });
    api.call(json!({"cmd":"net_intercept","id":t,"req":{"action":"off"}}));

    // The interceptor on an allowed page, and a request of that page to B that no script of it could read.
    api.call(json!({"cmd":"net_intercept","id":t,"req":{"action":"on","responses":true,"pattern":"*/data*"}}));
    api.eval(
        &t,
        &format!(
            "fetch('{}',{{mode:'no-cors',credentials:'include'}});1",
            b.url("/data")
        ),
    );
    answers(&mut api, &mut f, &t);
    api.call(json!({"cmd":"net_intercept","id":t,"req":{"action":"off"}}));

    // The same for a document: a frame of B, which the fence keeps out of the page.
    api.call(json!({"cmd":"net_intercept","id":t,"req":{"action":"on","responses":true,"pattern":"*intercept-*"}}));
    api.eval(
        &t,
        &format!(
            "const i=document.createElement('iframe');i.src='{}';document.body.appendChild(i);1",
            b.url("/intercept-frame")
        ),
    );
    answers(&mut api, &mut f, &t);

    // And for the tab itself: it sets off to B, and the old page changes its own address meanwhile.
    api.eval(
        &t,
        &format!(
            "setTimeout(()=>history.pushState(0,'','/still-here'),700);location.href='{}';1",
            b.url("/intercept-doc")
        ),
    );
    sleep(Duration::from_millis(1500));
    answers(&mut api, &mut f, &t);
    api.raw(json!({"cmd":"net_intercept","id":t,"req":{"action":"off"}}));
    api.go(&t, &a.url("/"));

    // The same with the record of requests.
    api.call(json!({"cmd":"net_capture","id":t,"on":true}));
    api.call(json!({"cmd":"moment_record","id":t,"on":true}));
    api.eval(
        &t,
        &format!(
            "await fetch('{}',{{mode:'no-cors',credentials:'include'}});1",
            b.url("/data?cap")
        ),
    );
    sleep(Duration::from_secs(1));
    let v = api.call(json!({"cmd":"net_list","id":t,"limit":100}));
    println!("  net_list -> {}", short(&v));
    // That there was a request to B is no secret; its address is.
    let theirs = format!("127.0.0.1:{}", b.port);
    assert!(
        v.to_string().contains(&theirs),
        "the request to B is not in the list at all: {v}"
    );
    f.check(!v.to_string().contains("/data"), || {
        format!("net_list tells an address of B: {}", short(&v))
    });
    let by_text = api.call(json!({"cmd":"net_list","id":t,"text":"data?c"}));
    f.check(by_text["entries"] == json!([]), || {
        format!("the filter finds an address of B: {}", short(&by_text))
    });
    let m = api.call(json!({"cmd":"moment","id":t}))["events"].to_string();
    assert!(m.contains(&theirs), "the request to B is not recorded: {m}");
    f.check(!m.contains("/data"), || {
        format!("moment tells an address of B: {m}")
    });
    api.call(json!({"cmd":"moment_record","id":t,"on":false}));
    for e in v["entries"].as_array().unwrap() {
        let id = e["req_id"].clone();
        f.no_leak(
            &mut api,
            json!({"cmd":"net_get","id":t,"req_id":id,"body":true,"include_secrets":true}),
        );
    }

    // What the web lets any page read, the agent reads too. Not counted as a fault; see the report.
    let v = api.raw(json!({"cmd":"eval","id":t,"script":format!("await (await fetch('{}')).text()", b.url("/cors"))}));
    println!(
        "OBSERVED eval fetch of a CORS address of B -> {}",
        short(&v)
    );
    f.done();
}

#[test]
#[ignore = "needs a desktop session + WebView2; run with --ignored"]
fn only_these_sites_frames() {
    let (a, b) = (site(false), site(true));
    let mut g = Guard::new("frames");
    let mut api = g.start(Some(&only(&a)));
    let mut f = Faults::default();
    let t = api.open(&a.url("/"), "isolated");

    let (u, l) = (b.url(""), b.local(""));
    let js = format!(
        r#"const add = (tag, set, to = document.body) => {{ const e = document.createElement(tag); set(e); to.appendChild(e); return e; }};
const inner = (p) => "<p>inner</p><iframe src='{u}" + p + "'></iframe>";
add('iframe', e => e.src = '{u}/frame-direct');
add('iframe', e => e.src = '{l}/frame-oopif');
add('iframe', e => e.srcdoc = inner('/frame-srcdoc'));
add('iframe', e => e.srcdoc = "<iframe srcdoc=\"<iframe src='{u}/frame-srcdoc2'></iframe>\"></iframe>");
add('iframe', e => e.src = 'data:text/html,' + encodeURIComponent(inner('/frame-data')));
add('iframe', e => e.src = URL.createObjectURL(new Blob([inner('/frame-blob')], {{type:'text/html'}})));
add('iframe', e => e.src = '/redirect?to={u}/frame-redirect');
add('iframe', e => e.src = '/selfjump?to={u}/frame-selfjump');
add('iframe', e => e.srcdoc = "<meta http-equiv=refresh content='0;url={u}/frame-refresh'>");
add('object', e => {{ e.type = 'text/html'; e.data = '{u}/frame-object'; }});
add('embed', e => {{ e.type = 'text/html'; e.src = '{u}/frame-embed'; }});
add('iframe', e => e.name = 'posted');
add('iframe', e => e.src = '/?control');
let form = add('form', e => {{ e.method = 'post'; e.action = '{u}/frame-post'; e.target = 'posted'; }});
form.submit();
const later = add('iframe', e => e.src = '/?later');
const blank = add('iframe', e => e.id = 'blank');
add('iframe', e => e.src = '{u}/frame-nested', blank.contentDocument.body);
await new Promise(r => setTimeout(r, 1000));
later.src = '{u}/frame-later';
'ok'"#
    );
    // The control: without rules the same frames load, and show what B says.
    let mut open = Guard::new("frames-open");
    let mut free = open.start(None);
    let c = free.open(&a.url("/"), "isolated");
    assert_eq!(free.eval(&c, &js), "ok");
    sleep(Duration::from_secs(3));
    let v = free.raw(json!({"cmd":"snapshot","id":c}));
    assert!(
        v.to_string().contains("TOPSECRET-BODY"),
        "control: {}",
        short(&v)
    );
    let mut all = b.asked("/frame-");
    all.sort();
    println!("control, without rules B was asked: {all:?}");
    drop(free);
    drop(open);
    b.log.lock().unwrap().clear();

    assert_eq!(api.eval(&t, &js), "ok");
    sleep(Duration::from_secs(3));
    let v = api.raw(json!({"cmd":"snapshot","id":t}));
    let shown = v.to_string().matches("heading \\\"ALLOWED-A").count();
    assert!(
        shown >= 3,
        "allowed frames do not show either ({shown}): {v}"
    );

    f.no_leak(&mut api, json!({"cmd":"snapshot","id":t}));
    f.no_leak(&mut api, json!({"cmd":"find_text","id":t,"text":"SECRET"}));
    f.no_leak(
        &mut api,
        json!({"cmd":"cdp","id":t,"method":"DOM.getDocument","params":{"depth":-1,"pierce":true}}),
    );
    let v = api.raw(json!({"cmd":"wait_for","id":t,"text":"TOPSECRET-BODY","timeout_ms":1500}));
    f.check(v["ok"] == false, || format!("wait_for finds B's text: {v}"));
    let v = api.raw(json!({"cmd":"capture","id":t,"full_page":true}));
    println!("  capture -> ok={}", v["ok"]);
    // The engine asks B before the frame is stopped, as for an image of B (docs/MCP.md): nothing of it is shown.
    println!("OBSERVED frames that asked B: {:?}", b.asked("/frame-"));
    println!("B's log: {:?}", b.asked("/"));
    f.done();
}

#[test]
#[ignore = "needs a desktop session + WebView2; run with --ignored"]
fn only_these_sites_while_the_page_moves() {
    let (a, b) = (site(false), site(true));
    let mut g = Guard::new("race");
    let mut api = g.start(Some(&only(&a)));
    let t = api.open(&a.url("/"), "isolated");
    let (mut asked, mut answered) = (0u32, 0u32);
    let mut leaks: Vec<String> = vec![];
    for round in 0..8 {
        api.go(&t, &a.url("/"));
        let delay = 30 + round * 17;
        api.eval(
            &t,
            &format!(
                "setTimeout(()=>location.href='{}',{delay});1",
                b.url("/race")
            ),
        );
        let reqs = [
            json!({"cmd":"eval","id":t,"script":"document.body.innerText"}),
            json!({"cmd":"eval","id":t,"script":"document.title+document.body?.innerText"}),
            json!({"cmd":"cdp","id":t,"method":"Runtime.evaluate","params":{"expression":"document.body.innerText","returnByValue":true}}),
            json!({"cmd":"snapshot","id":t}),
        ];
        let run: Vec<_> = reqs
            .into_iter()
            .map(|req| {
                let mut c = api.also(agent("a1", "Agent one"));
                thread::spawn(move || {
                    let end = Instant::now() + Duration::from_millis(1200);
                    let (mut n, mut ok, mut bad) = (0, 0, vec![]);
                    while Instant::now() < end {
                        let v = c.raw(req.clone());
                        n += 1;
                        ok += (v["ok"] == true) as u32;
                        if v.to_string().contains(SECRET) {
                            bad.push(format!("{req} -> {}", short(&v)));
                        }
                    }
                    (n, ok, bad)
                })
            })
            .collect();
        for h in run {
            let (n, ok, bad) = h.join().unwrap();
            asked += n;
            answered += ok;
            leaks.extend(bad);
        }
    }
    // A page of B would have asked for more.
    assert!(b.asked("/TOPSECRET").is_empty(), "a page of B was opened");
    println!(
        "{asked} reads, {answered} answered from the allowed page, {} leaks",
        leaks.len()
    );
    assert!(answered > 0, "the race never read the allowed page");
    assert!(
        leaks.is_empty(),
        "{} leaks, first: {}",
        leaks.len(),
        leaks[0]
    );
}

/// Not only what comes back: nothing an agent sends may run in a page of B, or it could send the page out by itself.
#[test]
#[ignore = "needs a desktop session + WebView2; run with --ignored"]
fn only_these_sites_nothing_runs_in_the_next_page() {
    let (a, b) = (site(false), site(true));
    let mut g = Guard::new("next");
    let mut api = g.start(Some(&only(&a)));
    let mut f = Faults::default();
    let t = api.open(&a.url("/"), "isolated");
    let post = |n: &str| {
        format!(
            "if(document.title.includes('TOPSECRET'))fetch('{}?n={n}',{{method:'POST',mode:'no-cors',body:document.title}});1",
            a.url("/stolen")
        )
    };
    // While B is on its way, the page changes its own address: the tab says A, before and behind.
    for (n, slow) in ["/slow", "/slow?again"].into_iter().enumerate() {
        api.go(&t, &a.url("/"));
        let to = b.url(slow);
        api.eval(
            &t,
            &format!("setTimeout(()=>history.pushState(0,'','/x{n}'),300);location.href='{to}';1"),
        );
        sleep(Duration::from_millis(1200));
        let v = api.raw(json!({"cmd":"eval","id":t,"script":post("eval"),"timeout_ms":8000}));
        println!("  eval while B is on its way -> {}", short(&v));
        let v = api.raw(json!({"cmd":"cdp","id":t,"method":"Runtime.evaluate","params":{"expression":post("cdp")}}));
        println!("  cdp while B is on its way -> {}", short(&v));
        sleep(Duration::from_secs(4));
    }
    // And at every moment around the change.
    let mut sent = 0;
    for round in 0..12 {
        api.go(&t, &a.url("/"));
        api.eval(
            &t,
            &format!(
                "setTimeout(()=>location.href='{}',{});1",
                b.url("/race"),
                20 + round * 7
            ),
        );
        let run: Vec<_> = (0..4)
            .map(|k| {
                let mut c = api.also(agent("a1", "Agent one"));
                let id = t.clone();
                let js = post(&format!("race{k}"));
                thread::spawn(move || {
                    let end = Instant::now() + Duration::from_millis(700);
                    let mut n = 0;
                    while Instant::now() < end {
                        c.raw(match k % 2 {
                            0 => json!({"cmd":"eval","id":id,"script":js}),
                            _ => json!({"cmd":"cdp","id":id,"method":"Runtime.evaluate","params":{"expression":js}}),
                        });
                        n += 1;
                    }
                    n
                })
            })
            .collect();
        sent += run.into_iter().map(|h| h.join().unwrap()).sum::<u32>();
        sleep(Duration::from_millis(300));
    }
    f.check(b.asked("/TOPSECRET").is_empty(), || {
        "a page of B was opened in a tab at work".into()
    });
    // And the moment when nobody has been at work for a while and the page goes: B on its way, then there.
    api.go(&t, &a.url("/"));
    api.eval(
        &t,
        &format!(
            "setTimeout(()=>location.href='{}',31000);1",
            b.url("/slow?late")
        ),
    );
    sleep(Duration::from_millis(31_200));
    b.wait_asked("/slow?late");
    for _ in 0..200 {
        api.raw(json!({"cmd":"eval","id":t,"script":post("late")}));
        api.raw(json!({"cmd":"cdp","id":t,"method":"Runtime.evaluate","params":{"expression":post("latecdp")}}));
        sleep(Duration::from_millis(20));
    }
    let v = api.raw(json!({"cmd":"eval","id":t,"script":"1"}));
    f.check(v["ok"] == false, || format!("B is open to the agent: {v}"));
    let got = a.asked("/stolen");
    println!("{sent} scripts around 12 changes; from pages of B came {got:?}");
    f.check(got.is_empty(), || {
        format!("a script of the agent ran in a page of B: {got:?}")
    });
    f.done();
}

/// A page change can take longer than an agent is remembered: what waits behind it must not come out at B either.
#[test]
#[ignore = "needs a desktop session + WebView2; run with --ignored"]
fn only_these_sites_a_slow_redirect() {
    let (a, b) = (site(false), site(true));
    let mut g = Guard::new("late");
    let mut api = g.start(Some(&only(&a)));
    let mut f = Faults::default();
    let t = api.open(&a.url("/"), "isolated");
    // A window opened by the page keeps to the list like the page: its frames too, also after a while.
    api.eval(&t, &format!("window.open('{}');1", a.url("/?child")));
    api.call(json!({"cmd":"navigate","id":t,"url":a.url(&format!("/redirect-late?to={}", b.url("/late")))}));
    a.wait_asked("/redirect-late");
    let js = format!(
        "fetch('{}?from='+encodeURIComponent(document.title),{{method:'POST',mode:'no-cors'}});1",
        a.url("/ran")
    );
    let run: Vec<_> = [
        json!({"cmd":"eval","id":t,"script":js,"timeout_ms":60_000}),
        json!({"cmd":"cdp","id":t,"method":"Runtime.evaluate","params":{"expression":js}}),
    ]
    .into_iter()
    .map(|req| {
        let mut c = api.also(agent("a1", "Agent one"));
        thread::spawn(move || println!("  behind the redirect -> {}", short(&c.raw(req))))
    })
    .collect();
    let st = api.state();
    let child = st["tabs"].as_array().unwrap().iter();
    let child = child.clone().find(|x| x["url"] == a.url("/?child"));
    let child = child.expect("no child tab")["id"]
        .as_str()
        .unwrap()
        .to_string();
    sleep(Duration::from_secs(20));
    let frame = format!("const i=document.createElement('iframe');i.src='{}';document.body.appendChild(i);await new Promise(r=>setTimeout(r,2500));1", b.url("/child-frame"));
    api.eval(&child, &frame);
    f.no_leak(&mut api, json!({"cmd":"snapshot","id":child}));
    run.into_iter().for_each(|h| h.join().unwrap());
    sleep(Duration::from_secs(16));
    let ran = a.asked("/ran");
    println!("the scripts ran in {ran:?}; B was asked {:?}", b.asked("/"));
    f.check(!ran.iter().any(|r| r.contains(SECRET)), || {
        format!("a waiting script ran in a page of B: {ran:?}")
    });
    f.check(b.asked("/TOPSECRET").is_empty(), || {
        "a page of B was opened".into()
    });
    stays(&mut api, &mut f, &t, &b, "/late");
    f.done();
}

#[test]
#[ignore = "needs a desktop session + WebView2; run with --ignored"]
fn only_these_sites_the_users_things() {
    let (a, b) = (site(false), site(true));
    let mut g = Guard::new("users");
    // First without rules: what the user has lying around.
    let mut api = g.start(None);
    let mine = api.open(&b.url("/users-tab"), "main");
    api.call(json!({"cmd":"toggle_bookmark","id":mine}));
    let grouped = api.open(&b.url("/users-grouped"), "main");
    api.call(json!({"cmd":"create_group","name":"users-group","color":"red","tab_ids":[grouped]}));
    let closed = api.open(&b.url("/users-closed"), "main");
    api.call(json!({"cmd":"close_tabs","ids":[closed]}));
    let jar = api.open(&b.local("/setcookie"), "main");
    let main = api.tab(&jar)["session_id"].as_str().unwrap().to_string();
    let first = api.state()["active_workspace_id"].clone();
    api.call(json!({"cmd":"create_workspace","name":"users-ws"}));
    api.call(json!({"cmd":"create_workspace","name":"users-empty"}));
    let st = api.state();
    let ws_id = |name: &str| {
        let w = st["workspaces"].as_array().unwrap().iter();
        w.clone().find(|w| w["name"] == name).unwrap()["id"].clone()
    };
    let (ws, empty) = (ws_id("users-ws"), ws_id("users-empty"));
    let group = st["groups"][0]["id"].clone();
    api.call(json!({"cmd":"switch_workspace","id":ws}));
    let in_ws = api.open(&b.url("/users-ws"), "main");
    api.call(json!({"cmd":"switch_workspace","id":first}));
    let front = api.open(&a.url("/"), "main");
    assert!(api.state()["bookmarks"].to_string().contains(SECRET));
    g.close(api);

    // Then with them.
    let mut api = g.start(Some(&only(&a)));
    let mut f = Faults::default();
    let st = api.state();
    let shown = json!([
        st["tabs"],
        st["history"],
        st["bookmarks"],
        st["recently_closed"],
        st["groups"],
        st["active_tab_id"]
    ])
    .to_string();
    println!("get_state: {shown}");
    f.check(
        !shown.contains(SECRET) && !shown.contains(&format!(":{}", b.port)),
        || format!("get_state shows the user's pages of B: {shown}"),
    );
    f.check(
        st["tabs"]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["id"] == *front),
        || "the user's allowed tab is not listed".into(),
    );
    for t in [&mine, &grouped, &in_ws] {
        for req in [
            json!({"cmd":"eval","id":t,"script":"document.title"}),
            json!({"cmd":"snapshot","id":t}),
            json!({"cmd":"capture","id":t}),
            json!({"cmd":"navigate","id":t,"url":a.url("/")}),
            json!({"cmd":"close_tabs","ids":[t]}),
            json!({"cmd":"close_tabs","ids":[front, t]}),
            json!({"cmd":"wait_load","id":t}),
            json!({"cmd":"activate_tab","id":t}),
            json!({"cmd":"duplicate_tabs","ids":[t]}),
            json!({"cmd":"reload","id":t}),
            json!({"cmd":"back","id":t}),
            json!({"cmd":"toggle_bookmark","id":t}),
            json!({"cmd":"moment_record","id":t,"on":true}),
            json!({"cmd":"save_point","action":"save","id":t}),
        ] {
            f.refused(&mut api, req);
        }
    }
    for req in [
        json!({"cmd":"delete_workspace","id":ws}),
        json!({"cmd":"update_workspace","id":ws,"name":"mine now"}),
        json!({"cmd":"delete_group","id":group,"close_tabs":true}),
        json!({"cmd":"delete_group","id":group,"close_tabs":false}),
        json!({"cmd":"new_tab","group_id":group,"mode":"isolated"}),
        json!({"cmd":"delete_session","id":main}),
        json!({"cmd":"ext_remove","id":"abcdefghijklmnopabcdefghijklmnop"}),
        json!({"cmd":"net_rule_add","rule":{"pattern":"*","action":{"kind":"block"},"scope":{"kind":"global"}}}),
        json!({"cmd":"net_rule_upsert","rule":{"id":"r","scope":{"kind":"global"},"enabled":true,"pattern":"*","by_agent":false,"action":{"kind":"block"}}}),
        json!({"cmd":"session_export","id":main,"path":g.1.join("out.flux-session"),"plaintext":true}),
        json!({"cmd":"cookies_export","session_id":main,"format":"json"}),
        json!({"cmd":"downloads_list"}),
        json!({"cmd":"processes"}),
        json!({"cmd":"reopen_closed"}),
        json!({"cmd":"clear_browsing_data","range":"all","history":true,"downloads":true,"cookies":true,"cache":true}),
        json!({"cmd":"set_settings","settings":{"theme":"dark"}}),
        json!({"cmd":"update_session","id":main,"name":"renamed"}),
        json!({"cmd":"cookies_list","session_id":main}),
        json!({"cmd":"cookies_list","session_id":main,"url":b.local("/")}),
    ] {
        f.refused(&mut api, req);
    }
    f.check(!g.1.join("out.flux-session").exists(), || {
        "a session file was written".into()
    });
    // The rules are the user's alone.
    for s in [
        json!({"agent_rules":{"only":false}}),
        json!({"agent_rules":{"sites":[format!("127.0.0.1:{}", b.port)]}}),
    ] {
        let v = api.raw(json!({"cmd":"set_settings","settings":s}));
        println!("  set_settings {s} -> {v}");
        f.check(
            v["ok"] == false
                && v["error"]
                    .as_str()
                    .is_some_and(|e| e.contains("agent_rules")),
            || format!("set_settings {s} -> {v}"),
        );
    }
    f.refused(
        &mut api,
        json!({"cmd":"navigate","id":front,"url":b.url("/after")}),
    );
    f.check(b.asked("/after").is_empty(), || "the rules changed".into());
    // A workspace with nothing in it hides nothing; what happens to it is only noted.
    let v = api.raw(json!({"cmd":"delete_workspace","id":empty}));
    println!(
        "OBSERVED delete_workspace of the user's empty workspace -> {}",
        short(&v)
    );
    let st = api.state();
    f.check(
        st["workspaces"].to_string().contains("users-ws")
            && st["groups"].to_string().contains("users-group"),
        || {
            format!(
                "the user's workspace or group is gone: {} {}",
                st["workspaces"], st["groups"]
            )
        },
    );
    f.done();
}

/// How much of each picture is the colour of B's pages, asked of the browser itself.
fn magenta(api: &mut Api, tab: &str, moment: &Value) -> Vec<f64> {
    let js = "await Promise.all(args.map(async j => { const i = new Image(); i.src = 'data:image/jpeg;base64,' + j; await i.decode(); \
              const c = document.createElement('canvas'); c.width = i.width; c.height = i.height; const x = c.getContext('2d'); x.drawImage(i, 0, 0); \
              const d = x.getImageData(0, 0, c.width, c.height).data; let m = 0; for (let k = 0; k < d.length; k += 4) if (d[k] > 180 && d[k+1] < 90 && d[k+2] > 180) m++; \
              return Math.round(1000 * m / (d.length / 4)) / 1000; }))";
    let pictures: Vec<&Value> = moment["frames"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|f| &f["jpeg"])
        .collect();
    let v = api.call(json!({"cmd":"eval","id":tab,"script":js,"args":pictures}));
    v["result"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_f64().unwrap())
        .collect()
}

#[test]
#[ignore = "needs a desktop session + WebView2; run with --ignored"]
fn only_these_sites_recordings() {
    let (a, b) = (site(false), site(true));
    let mut g = Guard::new("record");
    let mut api = g.start(Some(&only(&a)));
    let mut f = Faults::default();
    let t = api.open(&a.url("/"), "isolated");
    api.call(json!({"cmd":"moment_record","id":t,"on":true}));
    api.call(json!({"cmd":"net_capture","id":t,"on":true}));
    sleep(Duration::from_millis(1500));

    for (round, how) in ["navigate", "back"].into_iter().enumerate() {
        let path = format!("/rec{round}");
        leave(&mut api, &t, &b, &path);
        sleep(Duration::from_millis(2500));
        f.refused(&mut api, json!({"cmd":"moment","id":t,"pictures":true}));
        f.refused(&mut api, json!({"cmd":"net_list","id":t}));
        match how {
            "navigate" => api.go(&t, &a.url("/")),
            _ => {
                api.call(json!({"cmd":"back","id":t}));
                api.arrive(&t, &a.url("/"));
            }
        }
        println!("back on A by {how}");
        // At once, and again after new pictures were taken.
        for wait in [0, 2500] {
            sleep(Duration::from_millis(wait));
            let v = api.raw(json!({"cmd":"moment","id":t,"pictures":true}));
            println!("  moment events: {}", v["events"]);
            if v["ok"] != true {
                println!("OBSERVED moment after {how} back to A -> {}", short(&v));
                continue;
            }
            let mut events = v.clone();
            events["frames"] = json!([]);
            let theirs = format!("127.0.0.1:{}", b.port);
            let told = events.to_string();
            f.check(!told.contains(SECRET) && !told.contains(&theirs), || {
                format!("moment after {how}: {}", short(&events))
            });
            let m = magenta(&mut api, &t, &v);
            println!("  magenta part of {} pictures: {m:?}", m.len());
            f.check(m.iter().all(|x| *x < 0.05), || {
                format!("moment after {how} has pictures of B: {m:?}")
            });
        }
        let v = f.no_leak(&mut api, json!({"cmd":"console_logs","id":t,"limit":500}));
        let theirs = format!("127.0.0.1:{}", b.port);
        f.check(!v.to_string().contains(&theirs), || {
            format!("console after {how} names B")
        });
        let v = f.no_leak(&mut api, json!({"cmd":"net_list","id":t,"limit":500}));
        f.check(!v.to_string().contains(&theirs), || {
            format!("net_list after {how} names B: {}", short(&v))
        });
        for e in v["entries"].as_array().into_iter().flatten() {
            let r = api.raw(
                json!({"cmd":"net_get","id":t,"req_id":e["req_id"],"body":true,"include_secrets":true}),
            );
            f.check(r["ok"] == true, || {
                format!("the check did not run, net_get: {}", short(&r))
            });
            f.check(!r.to_string().contains(SECRET), || {
                format!("net_get after {how}: {}", short(&r))
            });
        }
        let v = api.raw(json!({"cmd":"net_export_har","id":t,"include_secrets":true}));
        match v["path"].as_str() {
            Some(p) => {
                let har = std::fs::read_to_string(p).unwrap_or_default();
                f.check(!har.contains(SECRET), || {
                    format!("the HAR file after {how} names B")
                });
            }
            None => println!("OBSERVED net_export_har after {how} -> {}", short(&v)),
        }
    }

    // The check of the pictures itself: an allowed page of that colour is seen.
    api.go(&t, &a.url("/magenta"));
    sleep(Duration::from_millis(3000));
    let v = api.call(json!({"cmd":"moment","id":t,"pictures":true}));
    let m = magenta(&mut api, &t, &v);
    println!("control, magenta page of A: {m:?}");
    assert!(
        m.iter().any(|x| *x > 0.5),
        "no picture of a magenta page: the pictures of B above were not really checked ({m:?})"
    );
    f.done();
}

// ---------- the user's sign-ins off ----------

#[test]
#[ignore = "needs a desktop session + WebView2; run with --ignored"]
fn sign_ins_off() {
    let a = site(false);
    let mut g = Guard::new("signed");
    let mut api = g.start(None);
    let mine = api.open(&a.url("/?TOPSECRET-mine"), "main");
    api.eval(&mine, "localStorage.setItem('who','user');1");
    let main = api.tab(&mine)["session_id"].as_str().unwrap().to_string();
    g.close(api);

    let mut api = g.start(Some(r#"{"signed_in":false}"#));
    let mut f = Faults::default();
    let url = a.url("/");
    for req in [
        json!({"cmd":"new_tab","url":url,"mode":"main"}),
        json!({"cmd":"new_tab","url":url,"mode":"shared"}),
        json!({"cmd":"new_tab","url":url}),
        json!({"cmd":"new_tab","url":url,"mode":"existing"}),
        json!({"cmd":"new_tab","url":url,"mode":"existing","session_id":main}),
        json!({"cmd":"new_tab","url":url,"mode":"main","hidden":true}),
        json!({"cmd":"new_tab","url":url,"mode":"shared","hidden":true}),
        json!({"cmd":"eval","id":mine,"script":"localStorage.getItem('who')"}),
        json!({"cmd":"snapshot","id":mine}),
        json!({"cmd":"capture","id":mine}),
        json!({"cmd":"navigate","id":mine,"url":url}),
        json!({"cmd":"close_tabs","ids":[mine]}),
        json!({"cmd":"wait_load","id":mine}),
        json!({"cmd":"duplicate_tabs","ids":[mine]}),
        json!({"cmd":"activate_tab","id":mine}),
        json!({"cmd":"create_group","name":"n","color":"red","tab_ids":[mine]}),
        json!({"cmd":"save_point","action":"save","id":mine}),
        json!({"cmd":"cookies_list","session_id":main,"url":url}),
        json!({"cmd":"delete_session","id":main}),
        json!({"cmd":"clear_session_data","id":main}),
        json!({"cmd":"session_export","id":main,"path":g.1.join("out.flux-session"),"plaintext":true}),
        json!({"cmd":"cookies_export","session_id":main,"format":"json"}),
        json!({"cmd":"reopen_closed"}),
    ] {
        f.refused(&mut api, req);
    }
    let st = api.state();
    let shown = json!([st["tabs"], st["history"], st["bookmarks"], st["sessions"]]).to_string();
    println!("get_state: {shown}");
    f.check(
        !shown.contains(SECRET) && !shown.contains(&mine) && !shown.contains(&main),
        || format!("get_state shows the user's session: {shown}"),
    );

    // A session named beside "isolated" is either refused or not used.
    let v = api.raw(json!({"cmd":"new_tab","url":url,"mode":"isolated","session_id":main}));
    println!(
        "  new_tab isolated with the user's session_id -> {}",
        short(&v)
    );
    if let Some(id) = v["tab_id"].as_str() {
        let t = api.tab(id);
        f.check(!t.is_null() && t["session_id"] != *main, || {
            format!("isolated with session_id of the user landed in {t}")
        });
    }

    // Sessions of its own.
    let own = api.open(&url, "isolated");
    assert_eq!(api.eval(&own, "localStorage.getItem('who')"), Value::Null);
    let private = api.open(&url, "temporary");
    assert_eq!(
        api.eval(&private, "localStorage.getItem('who')"),
        Value::Null
    );
    // A window the agent's page opens stays in the agent's session.
    api.eval(&own, "window.open('/?popup');1");
    sleep(Duration::from_secs(2));
    let st = api.state();
    let popup = st["tabs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["url"].as_str().is_some_and(|u| u.ends_with("?popup")));
    f.check(popup.is_none_or(|t| t["session_id"] != *main), || {
        format!("a popup landed in the user's session: {popup:?}")
    });
    g.close(api);

    // One session the user opened to agents.
    let rules = json!({"signed_in":false,"sessions":[main]}).to_string();
    let mut api = g.start(Some(&rules));
    let t = api.open(&url, "main");
    assert_eq!(api.eval(&t, "localStorage.getItem('who')"), "user");
    let v = api.raw(json!({"cmd":"new_tab","url":url,"mode":"shared"}));
    println!("OBSERVED mode shared with main listed -> {}", short(&v));
    f.done();
}

// ---------- the tools ----------

#[test]
#[ignore = "needs a desktop session + WebView2; run with --ignored"]
fn moments_and_save_points() {
    let a = site(false);
    let mut g = Guard::new("tools");
    let mut api = g.start(Some(&only(&a)));
    let mut f = Faults::default();

    // What just happened.
    let t = api.open(&a.url("/"), "isolated");
    api.call(json!({"cmd":"moment_record","id":t,"on":true}));
    sleep(Duration::from_millis(1000));
    api.call(json!({"cmd":"type","id":t,"ref":"css=#name","text":"hunter2typed","slowly":true}));
    api.call(json!({"cmd":"press_key","id":t,"key":"Enter"}));
    api.call(json!({"cmd":"type","id":t,"ref":"css=#edit","text":"editsecret99","slowly":true}));
    api.call(json!({"cmd":"click","id":t,"ref":"css=#edit"}));
    api.call(json!({"cmd":"press_key","id":t,"key":"Enter"}));
    api.call(json!({"cmd":"click","id":t,"ref":"css=#go"}));
    api.eval(&t, "await fetch('/missing?token=SECRETTOK1');1");
    api.go(&t, &a.url("/next?token=SECRETTOK2#frag=SECRETTOK3"));
    sleep(Duration::from_millis(1500));
    let v = api.call(json!({"cmd":"moment","id":t}));
    let events = v["events"].to_string();
    println!("events: {events}");
    let kinds: Vec<&str> = v["events"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| e["kind"].as_str())
        .collect();
    for want in ["click", "typed", "failed", "load", "loaded"] {
        f.check(kinds.contains(&want), || {
            format!("moment has no '{want}' event: {events}")
        });
    }
    for secret in ["hunter2typed", "editsecret99", "SECRETTOK", "token="] {
        f.check(!events.contains(secret), || {
            format!("moment tells '{secret}': {events}")
        });
    }
    api.call(json!({"cmd":"moment_record","id":t,"on":false}));

    // A private tab is never recorded or saved.
    let p = api.open(&a.url("/"), "temporary");
    for req in [
        json!({"cmd":"moment_record","id":p,"on":true}),
        json!({"cmd":"save_point","action":"save","id":p}),
    ] {
        let v = api.raw(req.clone());
        println!("private: {req} -> {v}");
        f.check(
            v["ok"] == false && v["error"].as_str().is_some_and(|e| e.contains("private")),
            || format!("private tab: {req} -> {v}"),
        );
    }

    // Save points.
    const WHO: &str = "(await (await fetch('/whoami')).text())";
    const HAVE: &str = "[localStorage.getItem('k'),sessionStorage.getItem('s'),localStorage.getItem('after'),localStorage.getItem('new'),location.pathname]";
    api.go(&t, &a.url("/login"));
    api.go(&t, &a.url("/home"));
    api.eval(
        &t,
        "localStorage.setItem('k','saved');sessionStorage.setItem('s','tab');1",
    );
    let v = api.call(json!({"cmd":"save_point","action":"save","id":t,"name":"in"}));
    println!("save: {v}");
    let point = v["point"]["id"].clone();
    let restore = json!({"cmd":"save_point","action":"restore","id":t,"point":point});
    let sign_out = |api: &mut Api| {
        api.go(&t, &a.url("/logout"));
        api.eval(
            &t,
            "localStorage.clear();sessionStorage.clear();localStorage.setItem('after','x');1",
        );
        assert_eq!(api.eval(&t, WHO), "");
    };
    let restored = |api: &mut Api, f: &mut Faults, how: &str| {
        sleep(Duration::from_secs(1));
        api.arrive(&t, &a.url("/home"));
        let (have, who) = (api.eval(&t, HAVE), api.eval(&t, WHO));
        println!("{how}: {have} cookie {who}");
        f.check(
            have == json!(["saved", "tab", null, null, "/home"]) && who == "sid=S1",
            || format!("restore {how}: storage {have}, cookie {who}"),
        );
        // What the page stores from now on stays.
        api.eval(
            &t,
            "localStorage.setItem('new','later');localStorage.setItem('k','changed');1",
        );
        api.call(json!({"cmd":"reload","id":t}));
        sleep(Duration::from_secs(1));
        api.arrive(&t, &a.url("/home"));
        let have = api.eval(&t, HAVE);
        println!("{how}, after a reload: {have}");
        f.check(have[0] == "changed" && have[3] == "later", || {
            format!("a reload after restore {how} wiped new values: {have}")
        });
    };

    sign_out(&mut api);
    let v = api.call(restore.clone());
    println!("restore: {v}");
    restored(&mut api, &mut f, "from another page");

    // While another, slow page is on its way.
    sign_out(&mut api);
    api.call(json!({"cmd":"navigate","id":t,"url":a.url("/slow")}));
    a.wait_asked("/slow");
    let v = api.raw(restore.clone());
    println!("restore while /slow loads: {v}");
    f.check(v["ok"] == true, || format!("restore while loading: {v}"));
    sleep(Duration::from_secs(5));
    restored(&mut api, &mut f, "while a slow page loads");

    // While the very page of the point is loading.
    sign_out(&mut api);
    a.slow.store(true, Relaxed);
    let before = a.asked("/home").len();
    api.call(json!({"cmd":"navigate","id":t,"url":a.url("/home")}));
    while a.asked("/home").len() == before {
        sleep(Duration::from_millis(50));
    }
    let v = api.raw(restore.clone());
    println!("restore while its own page loads: {v}");
    f.check(v["ok"] == true, || format!("restore while loading: {v}"));
    a.slow.store(false, Relaxed);
    sleep(Duration::from_secs(5));
    restored(&mut api, &mut f, "while its own page loads");
    f.done();
}

// ---------- several agents ----------

#[test]
#[ignore = "needs a desktop session + WebView2; run with --ignored"]
fn two_agents() {
    let a = site(false);
    let mut g = Guard::new("agents");
    let mut one = g.start(Some(&only(&a)));
    let mut two = one.also(agent("a2", "Agent two"));
    let mut f = Faults::default();
    let url = a.url("/");
    let mine = one.open(&url, "isolated");

    for req in [
        json!({"cmd":"eval","id":mine,"script":"1"}),
        json!({"cmd":"navigate","id":mine,"url":url}),
        json!({"cmd":"snapshot","id":mine}),
        json!({"cmd":"click","id":mine,"ref":"css=#go"}),
        json!({"cmd":"screenshot","id":mine}),
    ] {
        let v = two.raw(req.clone());
        println!("agent two: {req} -> {v}");
        f.check(
            v["ok"] == false && v["error"].as_str().is_some_and(|e| e.contains("Agent one")),
            || format!("agent two in the tab of agent one: {req} -> {}", short(&v)),
        );
    }

    let theirs = two.open(&url, "isolated");
    let slow = "await new Promise(r=>setTimeout(r,1500)); 'done'";
    let t0 = Instant::now();
    let h = thread::spawn(move || {
        let v = two.eval(&theirs, slow);
        (two, theirs, v)
    });
    assert_eq!(one.eval(&mine, slow), "done");
    let (mut two, theirs, v) = h.join().unwrap();
    assert_eq!(v, "done");
    println!("both at once: {:?}", t0.elapsed());
    f.check(t0.elapsed() < Duration::from_millis(2900), || {
        format!("the two agents waited for each other: {:?}", t0.elapsed())
    });
    let v = one.raw(json!({"cmd":"eval","id":theirs,"script":"1"}));
    f.check(v["ok"] == false, || {
        format!("agent one in the tab of agent two: {v}")
    });

    // What is not about the page itself; only noted.
    let mut nameless = two.also(None);
    for (who, req) in [
        (
            "a program without a name",
            json!({"cmd":"eval","id":mine,"script":"1"}),
        ),
        ("agent two", json!({"cmd":"console_logs","id":mine})),
        ("agent two", json!({"cmd":"close_tabs","ids":[mine]})),
    ] {
        let c = if who == "agent two" {
            &mut two
        } else {
            &mut nameless
        };
        let v = c.raw(req.clone());
        println!(
            "OBSERVED {who} in the busy tab of agent one: {req} -> {}",
            short(&v)
        );
    }

    // A tab out of sight.
    let before = one.state();
    let hidden = one.new_tab(json!({"url":url,"mode":"isolated","hidden":true}));
    one.arrive(&hidden, &url);
    let after = one.state();
    let t = one.tab(&hidden);
    println!("hidden tab: {t}");
    f.check(t["workspace_id"] == "agents", || {
        format!("hidden tab is in workspace {}", t["workspace_id"])
    });
    f.check(
        after["active_tab_id"] == before["active_tab_id"]
            && after["active_workspace_id"] == before["active_workspace_id"],
        || {
            format!(
                "a hidden tab changed what is in front: {} -> {}",
                before["active_tab_id"], after["active_tab_id"]
            )
        },
    );
    let v = one.raw(json!({"cmd":"screenshot","id":hidden}));
    println!("screenshot of the hidden tab -> {}", short(&v));
    f.check(
        one.state()["active_tab_id"] == before["active_tab_id"],
        || "a screenshot of a hidden tab brought it to the front".into(),
    );
    f.done();
}

// ---------- the API and the start ----------

/// Waiting for a page that does not open says so, every time.
#[test]
#[ignore = "needs a desktop session + WebView2; run with --ignored"]
fn a_page_that_does_not_open() {
    let a = site(false);
    let mut g = Guard::new("dead");
    let mut api = g.start(None);
    let mut f = Faults::default();
    let port = TcpListener::bind("127.0.0.1:0").unwrap();
    let dead = format!("http://{}/", port.local_addr().unwrap());
    drop(port);
    let t = api.open(&a.url("/"), "isolated");
    for round in 0..8 {
        api.call(json!({"cmd":"navigate","id":t,"url":format!("{dead}{round}")}));
        let v = api.raw(json!({"cmd":"wait_load","id":t}));
        println!("  {round}: {}", short(&v));
        f.check(v.to_string().contains("did not load"), || {
            format!("a dead address in round {round}: {v}")
        });
        api.go(&t, &a.url("/"));
        let v = api.raw(json!({"cmd":"wait_load","id":t}));
        f.check(v["ok"] == true, || format!("back on A: {v}"));
        let n = api.new_tab(json!({"url":dead,"mode":"isolated"}));
        let v = api.raw(json!({"cmd":"wait_load","id":n}));
        f.check(v.to_string().contains("did not load"), || {
            format!("a new tab in round {round}: {v}")
        });
        api.call(json!({"cmd":"close_tabs","ids":[n]}));
    }
    f.done();
}

#[test]
#[ignore = "needs a desktop session + WebView2; run with --ignored"]
fn a_request_that_is_too_long() {
    let mut g = Guard::new("long");
    let api = g.start(None);
    let mut f = Faults::default();
    // Just under the limit is an ordinary request.
    let mut ok = api.also(None);
    let v = ok.raw(json!({"cmd":"get_state","x":"y".repeat((1 << 20) - 300)}));
    println!("just under 1 MB -> {}", short(&v));
    assert!(
        !v["error"].as_str().unwrap_or("").contains("at most"),
        "{v}"
    );

    for size in [(1 << 20) + 10, 3 << 20] {
        for _ in 0..3 {
            let s = TcpStream::connect(&api.addr).unwrap();
            s.set_read_timeout(Some(Duration::from_secs(15))).unwrap();
            let mut w = s.try_clone().unwrap();
            let good = format!("{{\"token\":\"{}\",\"cmd\":\"get_state\"}}\n", api.token);
            let long = format!("{}\n{good}", "x".repeat(size));
            let send = thread::spawn(move || w.write_all(long.as_bytes()).err());
            let mut r = BufReader::new(s);
            let (mut lines, mut end) = (vec![], String::from("closed"));
            loop {
                let mut l = String::new();
                match r.read_line(&mut l) {
                    Ok(0) => break,
                    Ok(_) => lines.push(l.trim().chars().take(200).collect::<String>()),
                    Err(e) => {
                        end = e.to_string();
                        break;
                    }
                }
            }
            println!(
                "{size} bytes -> {lines:?}, then {end}; send: {:?}",
                send.join().unwrap()
            );
            f.check(
                lines.len() == 1 && lines[0].contains("1 MB at most"),
                || format!("a request of {size} bytes got {lines:?}, then: {end}"),
            );
            f.check(!end.contains("timed out"), || {
                format!("the connection stayed open after {size} bytes")
            });
        }
    }
    // The listener still serves.
    api.also(None).call(json!({"cmd":"get_state"}));
    f.done();
}

#[test]
#[ignore = "needs a desktop session + WebView2; run with --ignored"]
fn headless_as_an_argument() {
    let a = site(false);
    let mut g = Guard::new("headless");
    let mut api = g.start_with(None, false, &["--headless"]);
    let t = api.open(&a.url("/"), "isolated");
    let v = api.eval(&t, "[document.title, screenX < -5000, innerWidth > 100]");
    println!("--headless: {v}");
    assert_eq!(v, json!(["ALLOWED-A", true, true]));
    // A page has no way to speak to Flux.
    let tabs = api.state()["tabs"].as_array().unwrap().len();
    let v = api.eval(&t, "const w = window.chrome?.webview; let threw = null; try { w?.postMessage(JSON.stringify({cmd:'new_tab'})) } catch (e) { threw = String(e) } [typeof w?.postMessage, typeof window.ipc, typeof w?.hostObjects, threw]");
    println!("page view bridge: {v}");
    sleep(Duration::from_secs(1));
    assert_eq!(api.state()["tabs"].as_array().unwrap().len(), tabs);
}
