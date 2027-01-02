//! Chrome extensions end-to-end (docs/EXTENSIONS.md). Needs a desktop session + WebView2.
//! Run: cargo test -p flux --test e2e_ext -- --ignored --nocapture --test-threads=1
//!
//! `unpacked_extension_lifecycle`: loads tests/fixtures/ext/test-ext (content script + MV3 service worker +
//! action popup + options page), checks it in two accounts, per-account and global disable, the popup view,
//! the options tab and removal.
//! `update_keeps_data_and_windows_are_windows`: two versions of a made-up package, and a window of its own.
//! `data_of_main_goes_where_the_user_sends_it`: "Copy from Main" (OD-049).
//! `a_side_panel_stays_beside_its_tab`: a made-up package with a side panel and tab groups.
//! `an_agent_extension_gets_its_tabs`: what Claude in Chrome does, with a made-up package.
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
    let msg = json!({"id":1,"method":"Runtime.evaluate","params":{"expression":js}});
    // Padded, because shorter messages need another kind of frame.
    let msg = format!("{:<130}", msg.to_string());
    // Final text frame, masked with zeros.
    let mut frame = vec![0x81, 0x80 | 126];
    frame.extend((msg.len() as u16).to_be_bytes());
    frame.extend([0; 4]);
    frame.extend(msg.as_bytes());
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

    // "Reload" starts it again wherever it runs, and it keeps what it saved.
    let other = who(&heard("first")[2]);
    let before = heard("again").len();
    as_user(&json!({"cmd":"ext_reload","id":id}));
    wait_for("all three started again", 20, || {
        heard("again").len() == before + 3
    });
    let mut names: Vec<String> = heard("again")[before..].iter().map(|l| who(l)).collect();
    names.sort();
    let mut all = vec![main.clone(), main.clone(), other];
    all.sort();
    assert_eq!(names, all);
    sleep(Duration::from_secs(2));
    assert_eq!(heard("again").len(), before + 3, "once each");
    assert_eq!(heard("first").len(), 3, "nothing was lost");

    // The last page of Main closes in the middle of it: the extension is not left off there.
    let tabs = api.state()["tabs"].as_array().unwrap().clone();
    let home = |t: &&Value| {
        t["session_id"] != others[0].as_str()
            && t["session_id"] != others[1].as_str()
            && t["id"] != private.as_str()
    };
    let ids: Vec<Value> = tabs.iter().filter(home).map(|t| t["id"].clone()).collect();
    let at = tabs.iter().find(home).unwrap()["session_id"].clone();
    let starts = || heard("again").iter().filter(|l| who(l) == main).count();
    let before = starts();
    api.call(json!({"cmd":"ext_reload","id":id}));
    api.call(json!({"cmd":"close_tabs","ids":ids}));
    sleep(Duration::from_secs(3));
    api.call(json!({"cmd":"new_tab","url":url,"mode":"existing","session_id":at}));
    // One of them is the session that has the data of Main.
    wait_for("Main has it again", 20, || starts() >= before + 2);

    // Taken back: nothing of Main is left there, and Main keeps its own. The switch may be off by now.
    let copied = |api: &mut Api| api.state()["extensions"][0]["copied"].clone();
    assert_eq!(copied(&mut api), json!([others[0]]));
    as_user(&json!({"cmd":"set_settings","settings":{"ext_share":false}}));
    let revoke = json!({"cmd":"ext_revoke_data","id":id,"session_id":others[0]});
    let mut req = revoke.clone();
    req["token"] = json!(api.token);
    writeln!(api.w, "{req}").unwrap();
    let mut l = String::new();
    api.r.read_line(&mut l).unwrap();
    assert!(l.contains("only the user"), "{l}");
    as_user(&revoke);
    wait_for("it begins anew there", 20, || heard("first").len() == 4);
    assert_ne!(who(&heard("first")[3]), main);
    assert_eq!(copied(&mut api), json!([]));
    sleep(Duration::from_secs(2));
    let before = starts();
    as_user(&json!({"cmd":"ext_reload","id":id}));
    wait_for("Main has its own", 20, || starts() > before);
    sleep(Duration::from_secs(2));
    assert_eq!(starts(), before + 1, "only Main has the data of Main");
}

/// In a profile an extension rests until a page calls for it. A copy from Main starts it only for the writing.
/// Behind the lock a tab that brings messages goes on, if the user wants that: after the PIN it is the same page.
#[test]
#[ignore = "needs a desktop session + WebView2; run with --ignored"]
fn in_a_profile_it_starts_only_when_needed() {
    let beacons = beacon_server();
    let port = DEBUG.split_once(':').unwrap().1;
    let (_g, mut api, dir) = start_with("profile", &format!("--remote-debugging-port={port} --host-resolver-rules=\"MAP web.snapchat.com 127.0.0.1\""));
    let url = format!("{FIX}/index.html");
    let heard = |kind: &str| -> Vec<String> {
        let all = beacons.lock().unwrap();
        let of = all.iter().filter_map(|l| {
            let rest = l.split_once(&format!("?{kind}="))?.1;
            Some(rest.split('&').next()?.to_string())
        });
        of.collect()
    };
    api.call(json!({"cmd":"new_tab","url":url,"mode":"shared"}));
    let file = saver(&dir);
    api.call(json!({"cmd":"ext_install_file","path":file.to_str().unwrap()}));
    let id = confirm(&mut api, "Flux Saver", 20);
    wait_for("Main has saved", 30, || heard("first").len() == 1);
    let main = heard("first")[0].clone();
    as_user(&json!({"cmd":"set_settings","settings":{"ext_share":true}}));
    as_user(
        &json!({"cmd":"profile_create","name":"Work","color":null,"user_agent":null,"ua_fixed":false,"notify":true,"avatar":null}),
    );
    let mut work = String::new();
    wait_for("the profile", 20, || {
        let st = api.state();
        let s = st["sessions"].as_array().unwrap().iter();
        let mut s = s.filter(|s| s["name"] == "Work").map(|s| s["id"].clone());
        work = s
            .next_back()
            .map_or(String::new(), |s| s.as_str().unwrap().into());
        !work.is_empty()
    });
    let waits = |api: &mut Api| {
        let e = api.state()["extensions"][0].clone();
        e["waiting"].as_array().unwrap().iter().any(|s| *s == *work)
    };
    sleep(Duration::from_secs(3));
    assert!(waits(&mut api));
    assert_eq!(heard("first").len(), 1, "it does not run there");

    as_user(&json!({"cmd":"ext_copy_data","id":id,"session_id":work}));
    wait_for("the data of Main is there", 25, || {
        heard("again").contains(&main)
    });
    // Its worker ends when the copy is over. Opened sooner, the page would find it still running.
    sleep(Duration::from_secs(5));
    assert!(waits(&mut api));
    assert_eq!(api.state()["extensions"][0]["copied"], json!([work]));
    let before = heard("again").len();
    // A page it is made for.
    as_user(&json!({"cmd":"new_tab","url":url,"mode":"existing","session_id":work}));
    wait_for("it starts", 25, || heard("again").len() > before);
    assert!(!waits(&mut api));
    assert!(heard("again").iter().all(|w| *w == main));
    // Switched off there it can still be revoked, and it is off afterwards.
    api.call(json!({"cmd":"ext_set_session","id":id,"session_id":work,"enabled":false}));
    sleep(Duration::from_secs(2));
    // It may have started once, empty, before the data of Main was written.
    let fresh = heard("first").len();
    as_user(&json!({"cmd":"ext_revoke_data","id":id,"session_id":work}));
    wait_for("it begins anew", 20, || heard("first").len() > fresh);
    sleep(Duration::from_secs(4));
    let e = api.state()["extensions"][0].clone();
    assert_eq!(
        (&e["copied"], &e["off_sessions"]),
        (&json!([]), &json!([work]))
    );
    let (again, tab) = (
        heard("again").len(),
        json!({"cmd":"new_tab","url":url,"mode":"existing","session_id":work}),
    );
    as_user(&tab);
    sleep(Duration::from_secs(4));
    assert_eq!(
        (heard("first").len(), heard("again").len()),
        (fresh + 1, again)
    );

    // The secret profile, with a page of a messaging site.
    as_user(
        &json!({"cmd":"profile_create","name":"Hidden","color":null,"user_agent":null,"ua_fixed":false,"notify":true,"avatar":null,
        "secret":{"password":"4711","notify_locked":true,"lock_after_min":0}}),
    );
    let log = || std::fs::read_to_string(dir.join("logs/flux.log")).unwrap_or_default();
    let count = |what: &str| log().matches(what).count();
    sleep(Duration::from_secs(3));
    as_user(&json!({"cmd":"new_tab","url":"http://web.snapchat.com:8788/index.html"}));
    sleep(Duration::from_secs(6));
    let mut made = count("webview created");
    for (n, keep) in [true, false].into_iter().enumerate() {
        let synced = count("ext synced s-");
        as_user(&json!({"cmd":"profile_lock"}));
        wait_for("locked", 10, || count("secret profile locked") == n + 1);
        sleep(Duration::from_secs(4));
        as_user(&json!({"cmd":"profile_unlock","password":"4711","open":true}));
        sleep(Duration::from_secs(6));
        let now = count("webview created");
        assert_eq!(now == made, keep, "{made} pages before, {now} after");
        made = now;
        // Behind the lock what was started goes to rest, so the account is looked at again.
        assert!(keep || count("ext synced s-") > synced);
        if keep {
            let st = log();
            assert!(
                !st.contains("secret profile encrypted: true"),
                "a page runs"
            );
            // Agents do not see this profile, so its id comes from the file.
            let db = rusqlite::Connection::open(dir.join("flux.db")).unwrap();
            let sql = "SELECT id FROM sessions WHERE name = 'Hidden'";
            let hidden: String = db.query_row(sql, [], |r| r.get(0)).unwrap();
            as_user(&json!({"cmd":"profile_update","id":hidden,"notify_locked":false}));
            sleep(Duration::from_secs(1));
        }
    }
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

/// What Claude in Chrome does to begin its work: a window with the new-tab page, a group of its tab, a second tab behind
/// it, then pages in them that it looks at and clicks in through the debugger. Asked by the worker, then by a side panel.
#[test]
#[ignore = "needs a desktop session + WebView2; run with --ignored"]
fn an_agent_extension_gets_its_tabs() {
    let beacons = beacon_server();
    let (_g, mut api, dir) = start("agent");
    api.call(json!({"cmd":"new_tab","url":format!("{FIX}/index.html"),"mode":"shared"}));
    let said = |what: &str| {
        let all = beacons.lock().unwrap();
        let l = all.iter().find(|l| l.contains(what));
        l.map(|l| l.split(' ').nth(1).unwrap_or("").to_string())
    };
    let manifest = json!({"manifest_version":3,"name":"Flux Agent Test","version":"1.0",
        "permissions":["sidePanel","tabs","tabGroups","storage","debugger","scripting"],
        "host_permissions":["http://127.0.0.1/*"],"action":{},"background":{"service_worker":"sw.js"}}).to_string();
    let work = r#"const say=q=>fetch('http://127.0.0.1:8799/?'+q).catch(()=>{}),nap=n=>new Promise(k=>setTimeout(k,n));
const loaded=async i=>{for(let n=0;n<60;n++){const t=await chrome.tabs.get(i);if(t.status==='complete'&&/^http/.test(t.url||''))return t;await nap(100)}return{}};
self.work=async who=>{let at='window';try{
const w=await chrome.windows.create({url:'chrome://newtab',focused:true,type:'normal'}),one=w.tabs[0];
await say(who+'-window='+w.type+'&url='+encodeURIComponent(one.url));
at='group';const g=await chrome.tabs.group({tabIds:one.id});await chrome.tabGroups.update(g,{title:'Claude',color:'orange'});
at='tab';const two=await chrome.tabs.create({windowId:w.id,url:'about:blank',active:false});await chrome.tabs.group({tabIds:two.id,groupId:g});
await say(who+'-tabs='+(two.id!==one.id)+(await chrome.tabs.query({groupId:g})).length);
at='go';await chrome.tabs.update(one.id,{url:'__FIX__/index.html?agent=1'});await chrome.tabs.update(two.id,{url:'__FIX__/index.html?agent=2'});
const a=await loaded(one.id),b=await loaded(two.id);await say(who+'-pages='+(a.url||'').slice(-7)+(b.url||'').slice(-7));
await nap(800);for(const[name,t]of[['front',one],['behind',two]]){at=name+' script';
const[r]=await chrome.scripting.executeScript({target:{tabId:t.id},func:()=>{for(const k of['mousedown','click'])addEventListener(k,e=>document.documentElement.dataset.hit=(document.documentElement.dataset.hit||'')+k+e.isTrusted,true);return document.readyState}});
at=name+' debugger';const d={tabId:t.id},send=(m,p)=>chrome.debugger.sendCommand(d,m,p||{});await chrome.debugger.attach(d,'1.3');
at=name+' click';for(const type of['mousePressed','mouseReleased'])await Promise.race([send('Input.dispatchMouseEvent',{type,x:30,y:30,button:'left',clickCount:1}),nap(4000)]);
at=name+' seen';await nap(300);const v=await send('Runtime.evaluate',{expression:'document.visibilityState+" "+(document.documentElement.dataset.hit||"nothing")'});
at=name+' shot';const s=await Promise.race([send('Page.captureScreenshot',{format:'jpeg',quality:40}),nap(5000)]);await chrome.debugger.detach(d);
await say(who+'-'+name+'='+r.result+'&'+encodeURIComponent(v.result.value)+'&shot='+!!(s&&s.data.length>500))}
await say(who+'-end');
}catch(e){await say(who+'-failed='+at+encodeURIComponent(': '+(e&&e.message||e)))}};"#.replace("__FIX__", FIX);
    let sw = format!(
        "{work}\n{}",
        r#"chrome.action.onClicked.addListener(async t=>{
if(!self.did){self.did=1;return work('worker')}
await chrome.sidePanel.setOptions({tabId:t.id,path:'p.html',enabled:true});await chrome.sidePanel.open({tabId:t.id})});say('up');"#
    );
    let js = format!("{work}\nwork('panel');");
    let files = [
        ("manifest.json", manifest.as_str()),
        ("sw.js", sw.as_str()),
        (
            "p.html",
            "<!doctype html><title>Panel</title><script src=p.js></script>",
        ),
        ("p.js", js.as_str()),
    ];
    let file = pack(dir.join("agent.zip"), &files);
    api.call(json!({"cmd":"ext_install_file","path":file.to_str().unwrap()}));
    let id = confirm(&mut api, "Flux Agent", 20);
    wait_for("its worker", 30, || said("?up").is_some());
    // What an extension opens right after it was added again is not shown.
    sleep(Duration::from_secs(16));
    for who in ["worker", "panel"] {
        let before = api.state();
        let front = before["active_tab_id"].clone();
        api.call(json!({"cmd":"ext_popup","id":id,"x":900,"y":90}));
        let (end, bad) = (format!("{who}-end"), format!("{who}-failed="));
        wait_for("the end of its work", 60, || {
            said(&end).or(said(&bad)).is_some()
        });
        for l in beacons.lock().unwrap().iter() {
            println!("{l}");
        }
        assert_eq!(said(&bad), None);
        let want = |what: &str| assert!(said(what).is_some(), "no {what}");
        want(&format!("{who}-window=normal&url=chrome%3A%2F%2Fnewtab%2F"));
        want(&format!("{who}-tabs=true2"));
        want(&format!("{who}-pages=agent=1agent=2"));
        for (name, at) in [("front", "visible"), ("behind", "visible")] {
            want(&format!(
                "{who}-{name}=complete&{at}%20mousedowntrueclicktrue&shot=true"
            ));
        }
        let after = api.state();
        let n = |s: &Value| s["tabs"].as_array().unwrap().len();
        assert_eq!(n(&after), n(&before) + 2);
        // The window is in front, the tab behind it is not.
        assert_ne!(after["active_tab_id"], front);
        let here = after["tabs"].as_array().unwrap().iter();
        let url = here.clone().find(|t| t["id"] == after["active_tab_id"]);
        assert!(url.unwrap()["url"].as_str().unwrap().ends_with("agent=1"));
    }
    // A website that writes the marks of an extension gets a usual tab: in front, and with a clean address.
    let site = api.state()["active_tab_id"].as_str().unwrap().to_string();
    for (n, marks) in ["#flux-behind", "#flux-behind#flux=guess#flux-worker"]
        .iter()
        .enumerate()
    {
        api.call(json!({"cmd":"activate_tab","id":site}));
        let to = format!("{FIX}/index.html?site={n}");
        api.eval(&site, &format!("window.open('{to}{marks}');1"));
        wait_for("the tab of the website", 15, || {
            let st = api.state();
            let tabs = st["tabs"].as_array().unwrap();
            let new = tabs.iter().find(|t| t["url"] == to.as_str());
            new.is_some_and(|t| t["id"] == st["active_tab_id"])
        });
    }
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
