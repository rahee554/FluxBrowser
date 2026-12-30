//! Agent scripting against the real app (GUI + WebView2 required).
//! Run: cargo test -p flux --test e2e_agent -- --ignored --nocapture --test-threads=1
use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader, Write},
    net::TcpStream,
    path::Path,
    process::{Child, Command},
    thread::sleep,
    time::{Duration, Instant},
};

const PORT: &str = "8793";

struct Guard(Vec<Child>, std::path::PathBuf);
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
                        s.set_read_timeout(Some(Duration::from_secs(60))).unwrap();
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
        let cmd = req["cmd"].clone();
        let v = self.raw(req);
        assert_eq!(v["ok"], true, "request {cmd} failed: {v}");
        v
    }
    fn eval(&mut self, id: &str, js: &str) -> Value {
        self.call(json!({"cmd":"eval","id":id,"script":js}))["result"].clone()
    }
    fn open(&mut self) -> String {
        let url = format!("http://127.0.0.1:{PORT}/index.html");
        let v = self.call(json!({"cmd":"new_tab","url":url,"mode":"isolated"}));
        let id: String = v["active_tab_id"].as_str().unwrap().into();
        let end = Instant::now() + Duration::from_secs(30);
        while self.eval(&id, "location.port+document.readyState") != format!("{PORT}complete") {
            assert!(Instant::now() < end, "page never loaded");
            sleep(Duration::from_millis(200));
        }
        id
    }
    fn front(&mut self) -> Value {
        self.call(json!({"cmd":"get_state"}))["state"]["active_tab_id"].clone()
    }
}

fn start(name: &str, headless: bool) -> (Guard, Api) {
    let dir = std::env::temp_dir().join(format!("flux-e2e-agent-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let server = Command::new(env!("CARGO_BIN_EXE_fixture-server"))
        .arg(PORT)
        .spawn()
        .expect("spawn fixture-server");
    let mut g = Guard(vec![server], dir.clone());
    let mut c = Command::new(env!("CARGO_BIN_EXE_flux"));
    c.env("FLUX_AUTOMATION", "1").env("FLUX_DATA_DIR", &dir);
    if headless {
        c.env("FLUX_HEADLESS", "1");
    }
    g.0.push(c.spawn().expect("spawn flux"));
    let api = Api::connect(&dir);
    (g, api)
}

const PAGE: &str = "document.body.innerHTML='<button id=b>Go</button><input id=i>';window.got=[];\
b.onclick=e=>got.push('click:'+e.isTrusted);i.onkeydown=e=>got.push('key:'+e.key);'ok'";

const MORE: &str = "document.body.insertAdjacentHTML('beforeend','<p id=h>Over</p><p id=from draggable=true>From</p><p id=to>To</p><div style=height:3000px></div>');\
window.more=[];h.onmouseover=()=>more.push('hover');from.ondragstart=e=>e.dataTransfer.setData('text','x');\
to.ondragover=e=>e.preventDefault();to.ondrop=()=>more.push('drop');to.onmouseup=()=>more.push('up');'ok'";

/// Real input into the tab behind the one in front, which stays in front.
fn input_behind(api: &mut Api, how: &str) {
    let a = api.open();
    let b = api.open();
    api.eval(&a, PAGE);
    if how == "minimised" {
        api.call(json!({"cmd":"window","action":"minimize"}));
        sleep(Duration::from_secs(2));
    }
    // Longer than a tab keeps rendering after the last command, so that nothing is left over.
    sleep(Duration::from_secs(12));
    let at = api.eval(
        &a,
        "const r=b.getBoundingClientRect();[r.x+r.width/2,r.y+r.height/2]",
    );
    for req in [
        json!({"cmd":"click","id":a,"ref":"css=#b"}),
        json!({"cmd":"click","id":a,"ref":"css=#i"}),
        json!({"cmd":"type","id":a,"text":"hi","slowly":true}),
        json!({"cmd":"press_key","id":a,"key":"Enter"}),
        json!({"cmd":"mouse","id":a,"action":"click","x":at[0],"y":at[1]}),
    ] {
        let t = Instant::now();
        let v = api.raw(req.clone());
        println!("{how}: {} {:?} -> {v}", req["cmd"], t.elapsed());
    }
    // Raw input after a rest, then the wheel, hovering and both kinds of dragging.
    sleep(Duration::from_secs(12));
    for kind in ["mousePressed", "mouseReleased"] {
        api.call(
            json!({"cmd":"cdp","id":a,"method":"Input.dispatchMouseEvent",
            "params":{"type":kind,"x":at[0],"y":at[1],"button":"left","clickCount":1}}),
        );
    }
    api.eval(&a, MORE);
    for req in [
        json!({"cmd":"hover","id":a,"ref":"css=#h"}),
        json!({"cmd":"drag","id":a,"from":"css=#from","to":"css=#to"}),
        json!({"cmd":"drag","id":a,"from":"css=#h","to":"css=#to"}),
        json!({"cmd":"scroll","id":a,"dy":300}),
    ] {
        let t = Instant::now();
        let v = api.raw(req.clone());
        println!("{how}: {} {:?} -> {v}", req["cmd"], t.elapsed());
    }
    sleep(Duration::from_secs(1));
    let more = api.eval(&a, "[...new Set(more)].sort().join()+'|'+(scrollY>0)");
    println!("{how}: more {more}");
    assert_eq!(more, "drop,hover,up|true", "{how}");

    let got = api.eval(&a, "got.join()+'|'+i.value");
    let front = api.front();
    println!(
        "{how}: got {got}, the other tab is still in front: {}",
        front == b
    );
    assert_eq!(
        got, "click:true,key:h,key:i,key:Enter,click:true,click:true|hi",
        "{how}"
    );
    assert_eq!(front, b, "{how}: the view was pulled away");
}

#[test]
#[ignore = "needs a desktop session + WebView2; run with --ignored"]
fn input_in_a_background_tab() {
    for (how, headless) in [("normal", false), ("minimised", false), ("headless", true)] {
        let (_g, mut api) = start(how, headless);
        input_behind(&mut api, how);
    }
}

#[test]
#[ignore = "needs a desktop session + WebView2; run with --ignored"]
fn scripts() {
    let (_g, mut api) = start("scripts", true);
    let a = api.open();

    // Arguments are data.
    let v = api.call(
        json!({"cmd":"eval","id":a,"script":"args.s + args.n","args":{"s":"\");throw 1//","n":2}}),
    );
    assert_eq!(v["result"], "\");throw 1//2");

    // What the console got comes back; objects show their fields.
    let v = api.call(json!({"cmd":"eval","id":a,"script":"console.log({a:1,b:'x'},[1,2]); await new Promise(r=>setTimeout(r,50)); console.warn('late'); 7"}));
    println!("console: {v}");
    // The test server has no icon, and the engine says so whenever it gets round to asking for it.
    let said = v["console"].as_str().unwrap().lines();
    let said: Vec<_> = said.filter(|l| !l.contains("404")).collect();
    assert_eq!(said, ["log: {a: 1, b: \"x\"} [1, 2]", "warn: late"]);

    // Uncaught errors reach the log.
    api.eval(&a, "setTimeout(function boom(){throw new Error('later')},0); Promise.reject(new Error('rejected')); 1");
    sleep(Duration::from_secs(1));
    let logs = api.call(json!({"cmd":"console_logs","id":a,"level":"error"}))["logs"].to_string();
    println!("errors: {logs}");
    assert!(
        logs.contains("Uncaught Error: later")
            && logs.contains("rejected")
            && logs.contains("at boom")
    );

    // A script error has its stack, with a ref too.
    let v =
        api.raw(json!({"cmd":"eval","id":a,"script":"function f(){throw new Error('deep')}\nf()"}));
    println!("error: {v}");
    assert!(v["error"].as_str().unwrap().contains("at f "));
    let v = api.raw(json!({"cmd":"eval_on","id":a,"ref":"css=body","script":"(el, args) => { function g(){throw new Error(args)} g() }","args":"why"}));
    println!("error with ref: {v}");
    let e = v["error"].as_str().unwrap();
    assert!(e.contains("Error: why") && e.contains("at g "));

    // Scripts that never end are ended, and the page answers again.
    for script in [
        "for(;;){}",
        "await new Promise(r=>setTimeout(r,10)); for(;;){}",
        "new Promise(r=>setTimeout(r,10)).then(()=>{for(;;){}})",
        "await new Promise(()=>{})",
    ] {
        let t = Instant::now();
        let v = api.raw(json!({"cmd":"eval","id":a,"script":script,"timeout_ms":2000}));
        println!("{script:?} after {:?}: {v}", t.elapsed());
        assert_eq!(v["ok"], false);
        assert!(t.elapsed() < Duration::from_secs(15));
        assert_eq!(api.eval(&a, "1+1"), 2, "page stuck after {script}");
    }
    let t = Instant::now();
    let v = api.raw(json!({"cmd":"eval_on","id":a,"ref":"css=body","script":"()=>{for(;;){}}","timeout_ms":2000}));
    println!("ref loop after {:?}: {v}", t.elapsed());
    assert_eq!(api.eval(&a, "1+1"), 2);

    // A long wait within its own limit is not cut off by the usual one.
    let v = api.call(json!({"cmd":"eval","id":a,"script":"await new Promise(r=>setTimeout(r,35000)); 'done'","timeout_ms":45000}));
    assert_eq!(v["result"], "done");
}
