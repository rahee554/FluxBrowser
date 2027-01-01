//! Chrome extensions end-to-end (docs/EXTENSIONS.md). Needs a desktop session + WebView2.
//! Run: cargo test -p flux --test e2e_ext -- --ignored --nocapture --test-threads=1
//!
//! `unpacked_extension_lifecycle`: loads tests/fixtures/ext/test-ext (content script + MV3 service worker +
//! action popup + options page), checks it in two accounts, per-account and global disable, the popup view,
//! the options tab and removal.
//! `update_keeps_data_and_windows_are_windows`: two versions of a made-up package, and a window of its own.
//! `data_of_main_goes_where_the_user_sends_it`: "Copy from Main" (OD-049).
//! `a_side_panel_stays_beside_its_tab`: a made-up package with a side panel and tab groups.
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

/// Collects the request line of every HTTP request to 127.0.0.1:8799 (extension beacons). One for all tests of this
/// program; each begins with an empty list.
fn beacon_server() -> Arc<Mutex<Vec<String>>> {
    static ONE: std::sync::OnceLock<Arc<Mutex<Vec<String>>>> = std::sync::OnceLock::new();
    let hits = ONE.get_or_init(listen).clone();
    hits.lock().unwrap().clear();
    hits
}

fn listen() -> Arc<Mutex<Vec<String>>> {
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
    start_with(tag, "")
}

/// `args` go to the engine.
fn start_with(tag: &str, args: &str) -> (Guard, Api, PathBuf) {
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
            .env("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS", args)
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

/// Public half of a throw-away key, so that both versions of the package get the same id.
const PACKAGE_KEY: &str = "MIIBIjANBgkqhkiG9w0BAQEFAAOCAQ8AMIIBCgKCAQEA81n4KgP3tKwb8Zjm1zCBDMZQGm0Feqgc7cJBGhPSx7Q8hgm/CUfG81VcosjW+mL08XSxL3dtu8qQX3CdUeF9zE/NDi7O1W2kvFdF4Pzioh2kPYflkDExGoo/DViRCDTElmHQGJJhATEV9vwBdn7Zpfw61iZGSUJ2ZWysG85mddmmF7B4n0Mj50VY1hVVQ8+xINCvMiJ2fI6KFi5nazRQRsXE2TY6J7pgbDS8xn3bkm6yfvzrFh2Y3Rshjzc9DqhnSKOIR9ykFRoxwngSxSHAMhD2QWNsi4xlS0IR3ufto9otRXJmrQsGYohO0AaEFqIMYiNM2JVjwjYeq0NPG1ECEQIDAQAB";

/// A package with a worker that reports what it had saved, then opens a window of its own and closes it.
fn package(dir: &Path, version: &str) -> PathBuf {
    let manifest = json!({"manifest_version":3,"name":"Flux Window Test","version":version,"key":PACKAGE_KEY,
        "permissions":["storage","tabs"],"host_permissions":["http://127.0.0.1/*"],
        "action":{"default_popup":"w.html"},"background":{"service_worker":"sw.js"}});
    let sw = r#"const say=q=>fetch('http://127.0.0.1:8799/?'+q).catch(()=>{});
(async()=>{const v=chrome.runtime.getManifest().version,{kept}=await chrome.storage.local.get('kept');
await say('had='+(kept||'none')+'&v='+v);await chrome.storage.local.set({kept:v});})();
chrome.runtime.onMessage.addListener(m=>{if(m!=='open')return;(async()=>{
const w=await chrome.windows.create({url:'w.html?own=1#/lock',type:'popup',width:380,height:500});
await say('type='+w.type);await new Promise(k=>setTimeout(k,2500));
const t=await chrome.tabs.query({url:chrome.runtime.getURL('w.html')+'*'});await say('found='+t.length);
await chrome.windows.remove(t[0].windowId)})()});"#;
    let page = "<!doctype html><title>Something else</title><script src=w.js></script>";
    let js = r#"if(location.search)fetch('http://127.0.0.1:8799/?size='+innerWidth+'x'+innerHeight+'&at='+encodeURIComponent(location.search+location.hash)).then(async()=>{
const w=await chrome.windows.getCurrent();await chrome.windows.update(w.id,{width:380});await chrome.windows.update(w.id,{left:w.left,top:w.top,state:'normal'});
fetch('http://127.0.0.1:8799/?sized=1')});
else chrome.runtime.sendMessage('open')"#;
    let path = dir.join(format!("package-{version}.zip"));
    let manifest = manifest.to_string();
    let files = [
        ("manifest.json", manifest.as_str()),
        ("sw.js", sw),
        ("w.html", page),
        ("w.js", js),
    ];
    pack(path, &files)
}

fn pack(path: PathBuf, files: &[(&str, &str)]) -> PathBuf {
    let mut z = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    for (name, text) in files {
        z.start_file(*name, zip::write::SimpleFileOptions::default())
            .unwrap();
        z.write_all(text.as_bytes()).unwrap();
    }
    z.finish().unwrap();
    path
}

/// A window on screen with this title.
fn on_screen(title: &str) -> bool {
    let t = windows::core::HSTRING::from(title);
    // SAFETY: looks for a window by its title; the string lives through the call.
    unsafe { windows::Win32::UI::WindowsAndMessaging::FindWindowW(None, &t) }.is_ok()
}

/// The page of this window is drawn where the window is. WebView2 can move it inside its own frame: the page then says that
/// it is visible and has its size, and the user sees an empty window.
fn drawn_inside(title: &str) -> bool {
    use windows::Win32::{Foundation::RECT, UI::WindowsAndMessaging::*};
    let t = windows::core::HSTRING::from(title);
    let (mut frame, mut page) = (RECT::default(), RECT::default());
    // SAFETY: only reads windows by their handles; a handle that is gone gives an error. The rectangles are local.
    unsafe {
        let own = FindWindowW(None, &t).and_then(|w| GetWindow(w, GW_CHILD));
        let inner = own
            .clone()
            .and_then(|w| GetWindow(w, GW_CHILD))
            .and_then(|w| GetWindow(w, GW_CHILD));
        let (Ok(own), Ok(inner)) = (own, inner) else {
            return false;
        };
        GetWindowRect(own, &mut frame).is_ok()
            && GetWindowRect(inner, &mut page).is_ok()
            && frame == page
    }
}

/// An update keeps what an extension has saved (it used to delete all of it), and an extension that asks for a small
/// window gets one, not a tab, and can close it.
#[test]
#[ignore = "needs a desktop session + WebView2; run with --ignored"]
fn update_keeps_data_and_windows_are_windows() {
    let beacons = beacon_server();
    let (_g, mut api, dir) = start("window");
    api.call(json!({"cmd":"new_tab","url":format!("{FIX}/index.html"),"mode":"shared"}));
    let heard = |what: &str| beacons.lock().unwrap().iter().any(|l| l.contains(what));
    let mut id = String::new();
    for (version, had) in [("1.0", "had=none&v=1.0"), ("1.1", "had=1.0&v=1.1")] {
        let file = package(&dir, version);
        api.call(json!({"cmd":"ext_install_file","path":file.to_str().unwrap()}));
        id = confirm(&mut api, "Flux Window", 20);
        wait_for(had, 30, || heard(had));
    }
    let tabs = api.state()["tabs"].as_array().unwrap().len();
    // What an extension opens right after it was added again is taken for a welcome page and not shown.
    sleep(Duration::from_secs(16));
    // Its popup asks the worker.
    api.call(json!({"cmd":"ext_popup","id":id,"x":900,"y":90}));
    wait_for("the window", 20, || on_screen("Flux Window Test"));
    wait_for("its page, at its size and without our marks", 10, || {
        heard("size=380x500&at=%3Fown%3D1%23%2Flock ")
    });
    wait_for("type", 10, || heard("type=popup"));
    // It gives itself the width and the place it already has, as Bitwarden does.
    wait_for("it set its size", 10, || heard("sized=1"));
    sleep(Duration::from_millis(500));
    assert!(drawn_inside("Flux Window Test"), "drawn outside its window");
    wait_for("it finds its own window", 10, || heard("found=1"));
    wait_for("closed by the extension", 10, || {
        !on_screen("Flux Window Test")
    });
    assert_eq!(
        api.state()["tabs"].as_array().unwrap().len(),
        tabs,
        "a tab opened"
    );
}

const DEBUG: &str = "127.0.0.1:9394";

/// Sends `cmd` as the interface does: the API refuses what only the user may do. A text frame of a WebSocket, as little
/// of it as this needs.
fn as_user(cmd: &Value) {
    let mut s = TcpStream::connect(DEBUG).unwrap();
    write!(s, "GET /json/list HTTP/1.1\r\nHost: {DEBUG}\r\n\r\n").unwrap();
    s.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
    let (mut list, mut buf) = (String::new(), [0u8; 4096]);
    while let Ok(n @ 1..) = s.read(&mut buf) {
        list.push_str(&String::from_utf8_lossy(&buf[..n]));
        if list.trim_end().ends_with(']') {
            break;
        }
    }
    let pages: Value = serde_json::from_str(&list[list.find("\r\n\r\n").unwrap()..]).unwrap();
    let chrome = pages.as_array().unwrap().iter().find(|p| {
        let u = p["url"].as_str().unwrap_or("");
        u.starts_with("flux:") || u.contains("://flux.")
    });
    let path = chrome.expect("the interface")["webSocketDebuggerUrl"]
        .as_str()
        .and_then(|u| u.split_once(DEBUG))
        .unwrap()
        .1
        .to_string();
    let mut s = TcpStream::connect(DEBUG).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    write!(s, "GET {path} HTTP/1.1\r\nHost: {DEBUG}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: AAAAAAAAAAAAAAAAAAAAAA==\r\nSec-WebSocket-Version: 13\r\n\r\n").unwrap();
    let n = s.read(&mut buf).unwrap();
    assert!(buf[..n].starts_with(b"HTTP/1.1 101"), "no socket");
    let js = format!("window.ipc.postMessage({})", json!(cmd.to_string()));
    let msg = json!({"id":1,"method":"Runtime.evaluate","params":{"expression":js}}).to_string();
    // Final text frame, masked with zeros.
    let mut frame = vec![0x81, 0x80 | 126];
    frame.extend((msg.len() as u16).to_be_bytes());
    frame.extend([0; 4]);
    frame.extend(msg.as_bytes());
    assert!(msg.len() > 125);
    s.write_all(&frame).unwrap();
    let n = s.read(&mut buf).unwrap();
    let said = String::from_utf8_lossy(&buf[..n]).to_string();
    assert!(
        said.contains("\"id\":1") && !said.contains("exception"),
        "{said}"
    );
}

/// Its worker says at every start what it has saved, and saves something of its own the first time.
fn saver(dir: &Path) -> PathBuf {
    let manifest =
        json!({"manifest_version":3,"name":"Flux Saver Test","version":"1.0","key":PACKAGE_KEY,
        "permissions":["storage"],"host_permissions":["http://127.0.0.1/*"],
        "action":{"default_popup":"w.html"},"background":{"service_worker":"sw.js"}})
        .to_string();
    let sw = r#"(async()=>{const s=chrome.storage.local,{who,hard,mine}=await s.get(null);
if(!who){const me=crypto.randomUUID();await s.set({who:me,['only-'+me]:1,hard:{q:"'\"`\\</script>\u2028é",n:[1,null]}});await chrome.storage.sync.set({sy:me});}
const a=await s.get(null),y=await chrome.storage.sync.get(null);
await fetch('http://127.0.0.1:8799/?'+(who?'again':'first')+'='+a.who+'&keys='+Object.keys(a).length+'&own='+(('only-'+a.who) in a)+'&sync='+y.sy+'&hard='+(a.hard.q==="'\"`\\</script>\u2028é"&&a.hard.n[1]===null))})()"#;
    let files = [
        ("manifest.json", manifest.as_str()),
        ("sw.js", sw),
        ("w.html", "<!doctype html><title>x</title>"),
    ];
    pack(dir.join("saver.zip"), &files)
}

/// What an extension saved in Main replaces what it saved in one other session, and nowhere else. Only with the switch,
/// only from the interface, never into a private session.
#[test]
#[ignore = "needs a desktop session + WebView2; run with --ignored"]
fn data_of_main_goes_where_the_user_sends_it() {
    let beacons = beacon_server();
    let port = DEBUG.split_once(':').unwrap().1;
    let (_g, mut api, dir) = start_with("copy", &format!("--remote-debugging-port={port}"));
    let url = format!("{FIX}/index.html");
    // The names reported so far by a start of its worker, oldest first.
    let heard = |kind: &str| -> Vec<String> {
        let all = beacons.lock().unwrap();
        let of = all.iter().filter_map(|l| {
            let rest = l.split_once(&format!("?{kind}="))?.1;
            Some(rest.split(' ').next()?.to_string())
        });
        of.collect()
    };
    let who = |l: &str| l.split('&').next().unwrap().to_string();
    api.call(json!({"cmd":"new_tab","url":url,"mode":"shared"}));
    let file = saver(&dir);
    api.call(json!({"cmd":"ext_install_file","path":file.to_str().unwrap()}));
    let id = confirm(&mut api, "Flux Saver", 20);
    wait_for("Main has saved", 30, || heard("first").len() == 1);
    let main = who(&heard("first")[0]);
    let mut others = vec![];
    for n in 2..=3 {
        let t = api.new_tab(&url);
        others.push(session_of(&mut api, &t));
        let s = others.last().unwrap().clone();
        api.call(json!({"cmd":"ext_set_session","id":id,"session_id":s,"enabled":true}));
        wait_for("another session has saved", 30, || {
            heard("first").len() == n
        });
    }
    assert_ne!(who(&heard("first")[1]), main, "each has its own");

    let copy = json!({"cmd":"ext_copy_data","id":id,"session_id":others[0]});
    let mut req = copy.clone();
    req["token"] = json!(api.token);
    writeln!(api.w, "{req}").unwrap();
    let mut l = String::new();
    api.r.read_line(&mut l).unwrap();
    assert!(l.contains("only the user"), "{l}");
    // The switch is off.
    as_user(&copy);
    sleep(Duration::from_secs(4));
    assert!(heard("again").is_empty(), "{:?}", heard("again"));

    as_user(&json!({"cmd":"set_settings","settings":{"ext_share":true}}));
    wait_for("the switch", 10, || {
        api.state()["settings"]["ext_share"] == true
    });
    let private = api.call(json!({"cmd":"new_tab","url":url,"mode":"temporary"}))["active_tab_id"]
        .as_str()
        .unwrap()
        .to_string();
    let p = session_of(&mut api, &private);
    as_user(&json!({"cmd":"ext_copy_data","id":id,"session_id":p}));
    sleep(Duration::from_secs(3));
    assert!(heard("again").is_empty(), "{:?}", heard("again"));

    as_user(&copy);
    // Started again with the data of Main: all of it, and nothing of its own left.
    let want = format!("{main}&keys=3&own=true&sync={main}&hard=true");
    let end = Instant::now() + Duration::from_secs(12);
    while !heard("again").contains(&want) {
        assert!(
            Instant::now() < end,
            "wanted {want}, heard {:?}",
            beacons.lock().unwrap()
        );
        sleep(Duration::from_millis(300));
    }
    sleep(Duration::from_secs(2));
    assert_eq!(heard("again"), [want], "only one session started again");
    assert_eq!(heard("first").len(), 3);
    // Neither the command nor the data is in the log.
    let log = std::fs::read_to_string(dir.join("logs/flux.log")).unwrap_or_default();
    assert!(log.contains("copied from Main"), "where is the log?");
    assert!(!log.contains(&main), "data in the log");
}

/// The button of an extension with a side panel opens it beside the tab in front, and only there; the button closes it
/// again. The extension sees a panel, not a tab, and can put tabs in groups.
#[test]
#[ignore = "needs a desktop session + WebView2; run with --ignored"]
fn a_side_panel_stays_beside_its_tab() {
    let beacons = beacon_server();
    let (_g, mut api, dir) = start("panel");
    let url = format!("{FIX}/index.html");
    let one = api.call(json!({"cmd":"new_tab","url":url,"mode":"shared"}));
    assert!(one["ok"] == true, "{one}");
    let one = api.state()["active_tab_id"].as_str().unwrap().to_string();
    let heard = |what: &str| beacons.lock().unwrap().iter().any(|l| l.contains(what));
    let manifest = json!({"manifest_version":3,"name":"Flux Panel Test","version":"1.0","permissions":["sidePanel","tabs","tabGroups","storage"],
        "host_permissions":["http://127.0.0.1/*"],"action":{},"background":{"service_worker":"sw.js"}}).to_string();
    let sw = r#"const say=q=>fetch('http://127.0.0.1:8799/?'+q).catch(()=>{});say('up');
chrome.action.onClicked.addListener(async t=>{await say('on='+encodeURIComponent(t.url));
await chrome.sidePanel.setOptions({tabId:t.id,path:'p.html?tab='+t.id,enabled:true});
await chrome.sidePanel.open({tabId:t.id}).catch(e=>say('error='+encodeURIComponent(e.message)));
const c=await chrome.runtime.getContexts({contextTypes:['SIDE_PANEL']});
const own=(await chrome.tabs.query({})).filter(t=>(t.url||'').startsWith(chrome.runtime.getURL('')));await say('contexts='+c.length+'&astab='+own.length);
const g=await chrome.tabs.group({tabIds:t.id});await chrome.tabGroups.update(g,{title:'T',color:'red'});
const has=(await chrome.tabs.query({groupId:g})).length,[x]=await chrome.tabGroups.query({title:'T'});await chrome.tabs.ungroup(t.id);
const left=(await chrome.tabGroups.query({})).length;await say('group='+has+x.color+left)});
chrome.runtime.onMessage.addListener((m,s,r)=>{r({tab:!!s.tab,own:s.url.startsWith(chrome.runtime.getURL(''))});return true});
chrome.runtime.onConnect.addListener(p=>{p.postMessage({tab:!!p.sender.tab,name:p.name})});"#;
    let page = "<!doctype html><title>Panel</title><script src=p.js></script>";
    let js = r#"addEventListener('load',async()=>{const t=await chrome.tabs.getCurrent();setTimeout(()=>fetch('http://127.0.0.1:8799/?panel='+(t?'tab':'none')+'&wide='+(innerWidth>250&&innerHeight>250)+'&seen='+document.visibilityState),1500);
const m=await chrome.runtime.sendMessage('x'),p=chrome.runtime.connect({name:'own'});p.onMessage.addListener(c=>fetch('http://127.0.0.1:8799/?sent='+m.tab+m.own+'&port='+c.name+c.tab))})"#;
    let files = [
        ("manifest.json", manifest.as_str()),
        ("sw.js", sw),
        ("p.html", page),
        ("p.js", js),
    ];
    let file = pack(dir.join("panel.zip"), &files);
    api.call(json!({"cmd":"ext_install_file","path":file.to_str().unwrap()}));
    let id = confirm(&mut api, "Flux Panel", 20);
    wait_for("its worker", 30, || heard("?up"));
    api.call(json!({"cmd":"activate_tab","id":one}));
    let button = json!({"cmd":"ext_popup","id":id,"x":900,"y":90});
    api.call(button.clone());
    wait_for("the panel", 20, || api.state()["ext_panel"] == id.as_str());
    wait_for("the page in front", 5, || {
        heard("on=http%3A%2F%2F127.0.0.1%3A8788")
    });
    wait_for("its page, on screen and at its size", 10, || {
        heard("panel=none&wide=true&seen=visible")
    });
    wait_for("a panel is no tab", 10, || heard("contexts=1&astab=0"));
    // Claude refuses messages of its panel that seem to come from a tab.
    wait_for("its messages come from no tab", 10, || {
        heard("sent=falsetrue&port=ownfalse")
    });
    wait_for("a group", 10, || heard("group=1red0"));
    assert!(!heard("error="), "{:?}", beacons.lock().unwrap());

    api.call(json!({"cmd":"new_tab","url":url,"mode":"shared"}));
    wait_for("not beside another tab", 5, || {
        api.state()["ext_panel"].is_null()
    });
    api.call(json!({"cmd":"activate_tab","id":one}));
    wait_for("back with its tab", 5, || {
        api.state()["ext_panel"] == id.as_str()
    });
    api.call(button.clone());
    wait_for("the button closes it", 5, || {
        api.state()["ext_panel"].is_null()
    });
    api.call(button);
    wait_for("and opens it", 20, || {
        api.state()["ext_panel"] == id.as_str()
    });
    api.call(json!({"cmd":"ext_set_enabled","id":id,"enabled":false}));
    wait_for("it ends with its extension", 10, || {
        api.state()["ext_panel"].is_null()
    });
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
