//! Chrome extension support (docs/EXTENSIONS.md): CRX3 verification, unpack, manifest analysis, registry,
//! Web Store download/update check. WebView2 calls live in `wv`; App wiring in `app/extcmd.rs`.
pub mod base;
pub mod crx;
pub mod keys;
pub mod manifest;
pub mod need;
pub mod sites;
pub mod worker;
pub mod wv;

use manifest::{Compat, Manifest};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    time::Duration,
};

/// Events from background work and extension views back into the app loop.
pub enum ExtEv {
    /// An install/update finished downloading + unpacking (or failed).
    Prepared(Result<Box<Prepared>, String>),
    /// Bytes so far of the package shown as download `.0`.
    Progress(u32, i64, Option<i64>),
    /// That package is here (or failed): it leaves the downloads list.
    Fetched(u32, String),
    /// A profile finished syncing: profile, and what it has now.
    Synced(String, wv::Synced),
    /// The profile could not be read; nothing is known about what it has.
    SyncFailed(String),
    /// Popup `.0` asked to close, or Esc was pressed.
    PopupClose(u64),
    /// Popup `.0` lost focus, or the page behind it got it.
    PopupBlur(u64),
    PopupLoaded(u64),
    /// Content size of popup `.0`, and whether a text field in it is ready for typing (None: the page went
    /// away before answering).
    PopupSize(u64, Option<(f64, f64, bool)>),
    PopupFocus(u64),
    /// Popup `.0` took too long to report a size: show it as it is.
    PopupShow(u64),
    /// Drop the unused spare view `.0`.
    SpareDrop(u64),
    /// window.open / target=_blank inside popup `.0`: open in a tab of the same account. Its worker is reported the same
    /// way while the account has no page.
    OpenTab(u64, String, Option<crate::Ask>),
    /// Look whether the page that copies data (`app/extcopy.rs`) is ready; `.0` = the step.
    CopyTick(u64),
    /// What that page answered: may hold the data itself, so never to be logged.
    CopySaid(u64, String),
    /// The page in window `.0` closed itself, or the extension closed it.
    WindowClose(u64),
    /// The shortcut `.1` of extension `.0`, and what Flux does with that key where the extension does not run.
    Command(String, String, Option<&'static str>),
    /// What the page of tab `.0` said to `need::PAGE_JS`; `.1` = extensions that just started there.
    Page(String, Option<Vec<String>>, String),
    /// These extensions run in the session of this tab now, and pages get their scripts.
    Started(String, Vec<String>),
    /// Some time after its button was pressed where no page is.
    PanelLate(String),
    /// The document of window `.0` itself, not a frame in it, asks for a page of its extension.
    OwnPage(u64, String, Option<crate::Ask>),
}

/// What Flux has instead of a page of Chrome about extensions.
pub fn chrome_page(url: &str) -> Option<&'static str> {
    let at = url
        .strip_prefix("chrome://")
        .or(url.strip_prefix("edge://"))?;
    match at.trim_end_matches('/') {
        "extensions/shortcuts" => Some("ext_shortcuts"),
        "extensions" => Some("extensions"),
        at if at.starts_with("extensions/?") => Some("extensions"),
        _ => None,
    }
}

/// One installed extension (persisted as JSON in app_state "extensions").
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Ext {
    pub id: String,
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub description: String,
    pub mv: u8,
    /// "store" | "file" | "unpacked"
    pub source: String,
    /// Folder WebView2 loads (absolute).
    pub dir: String,
    pub icon: Option<String>,
    pub popup: Option<String>,
    /// The toolbar button has no popup and its click reaches the worker (`worker::wrap`).
    #[serde(default)]
    pub click: bool,
    /// Lets its worker open its own pages (`worker::own_page`). Empty = not allowed. Never logged.
    #[serde(default)]
    pub page_key: String,
    pub options: Option<String>,
    /// Name and suggested key of its shortcuts (`keys`).
    #[serde(default)]
    pub commands: Vec<(String, String)>,
    /// What they do, and the keys that the user chose instead; empty = none.
    #[serde(default)]
    pub titles: BTreeMap<String, String>,
    #[serde(default)]
    pub keys: BTreeMap<String, String>,
    /// `manifest::RULES` that `compat`, `reasons` and `commands` were made with.
    #[serde(default)]
    pub rules: u8,
    pub enabled: bool,
    #[serde(default)]
    pub pinned: bool,
    /// Sessions where this extension is switched off.
    #[serde(default)]
    pub off_sessions: Vec<String>,
    /// When it runs in isolated sessions, and those where it was needed (`need`).
    #[serde(default)]
    pub isolated: need::Isolated,
    #[serde(default)]
    pub on_sessions: Vec<String>,
    /// Sessions that got what it saved in Main (`app/extcopy.rs`), until that is taken back, and the folder of their
    /// connection (`Env::dir`).
    #[serde(default)]
    pub copied: Vec<(String, String)>,
    /// The only websites it works on; empty = all (`sites`).
    #[serde(default)]
    pub sites: Vec<String>,
    /// With `sites`: the accounts where one of these is open, and when that was last so.
    #[serde(skip)]
    pub here: std::collections::HashMap<String, std::time::Instant>,
    /// profile -> version installed there (WebView2 keeps the extension inside the profile).
    #[serde(default)]
    pub applied: BTreeMap<String, String>,
    /// It has been in an account before. Many open a web page when they are added; once is enough.
    #[serde(default)]
    pub greeted: bool,
    pub compat: Compat,
    pub reasons: Vec<String>,
    #[serde(default)]
    pub permissions: Vec<String>,
    #[serde(default)]
    pub hosts: Vec<String>,
    #[serde(default)]
    pub native_messaging: bool,
    #[serde(default)]
    pub checked_at: i64,
    /// Removed by the user but still installed in some profiles (dropped once all are cleaned).
    #[serde(default)]
    pub removed: bool,
}

/// A prepared (verified, unpacked) package waiting for the user's confirmation.
#[derive(Debug)]
pub struct Prepared {
    pub token: String,
    pub ext: Ext,
    /// Unpacked files to move into `ext.dir` on confirm (None for "load unpacked").
    pub staging: Option<PathBuf>,
    /// Update of an installed extension.
    pub update: bool,
}

/// What the chrome UI sees of an installed extension (State.extensions).
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct ExtView {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub mv: u8,
    pub source: String,
    /// data: URI of the manifest icon.
    pub icon: Option<String>,
    pub has_popup: bool,
    #[serde(default)]
    pub has_click: bool,
    pub has_options: bool,
    pub enabled: bool,
    pub pinned: bool,
    pub off_sessions: Vec<String>,
    /// Sessions that got what it saved in Main.
    #[serde(default)]
    pub copied: Vec<String>,
    pub isolated: need::Isolated,
    /// What starts it there by itself.
    pub wakes: need::Wakes,
    /// Isolated sessions where it has not started yet.
    pub waiting: Vec<String>,
    pub sites: Vec<String>,
    pub shortcuts: Vec<keys::Shortcut>,
    pub compat: Compat,
    pub reasons: Vec<String>,
    pub native_messaging: bool,
}

/// Permission review shown before an install/update is finished (State.ext_prompt).
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct ExtPrompt {
    pub key: String,
    pub name: String,
    pub version: String,
    pub source: String,
    pub update: bool,
    pub icon: Option<String>,
    pub permissions: Vec<String>,
    pub hosts: Vec<String>,
    pub compat: Compat,
    pub reasons: Vec<String>,
    pub native_messaging: bool,
}

pub const STORE_UA: &str = "Flux-Extensions/1";

pub fn root(data_root: &Path) -> PathBuf {
    data_root.join("extensions")
}

/// 32-char id, or a Chrome Web Store URL (`.../detail/<slug>/<id>` or `.../detail/<id>`).
pub fn parse_store_input(s: &str) -> Option<String> {
    let s = s.trim();
    if crx::valid_id(s) {
        return Some(s.to_string());
    }
    let u = s.strip_prefix("https://")?;
    let (host, path) = u.split_once('/')?;
    if !matches!(
        host,
        "chromewebstore.google.com" | "chrome.google.com" | "www.chromewebstore.google.com"
    ) {
        return None;
    }
    path.split(['?', '#'])
        .next()?
        .split('/')
        .find(|seg| crx::valid_id(seg))
        .map(String::from)
}

/// Unofficial but long-stable endpoint used by Chromium itself (docs/EXTENSIONS.md).
fn store_url(id: &str, major: u32, version: Option<&str>) -> String {
    let x = match version {
        Some(v) => format!("id%3D{id}%26v%3D{v}%26uc"),
        None => format!("id%3D{id}%26uc"),
    };
    let resp = if version.is_some() {
        ""
    } else {
        "response=redirect&"
    };
    format!(
        "https://clients2.google.com/service/update2/crx?{resp}prodversion={major}.0.0.0&acceptformat=crx2,crx3&x={x}"
    )
}

/// User-facing text for a failed request: the HTTP status or error class, never the URL.
fn net_err(e: ureq::Error) -> String {
    match e {
        ureq::Error::StatusCode(c) => format!("Download failed: the server answered HTTP {c}"),
        ureq::Error::BodyExceedsLimit(_) => "Download failed: the package is too large".into(),
        ureq::Error::Timeout(_) => "Download failed: the request timed out".into(),
        e => format!("Download failed: network error ({e})"),
    }
}

fn get(url: &str, cap: u64) -> Result<Vec<u8>, String> {
    get_with(url, STORE_UA, cap, &mut |_, _| true)
}

/// `on` gets the bytes so far and the size, if the server gave one; false stops the download.
pub fn get_with(
    url: &str,
    agent: &str,
    cap: u64,
    on: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let mut r = crate::fetch::agent(Duration::from_secs(600))?
        .get(url)
        .header("User-Agent", agent)
        .call()
        .map_err(net_err)?;
    let total = r.body().content_length();
    let mut body = r.body_mut().with_config().limit(cap).reader();
    let (mut out, mut buf) = (Vec::new(), vec![0u8; 64 << 10]);
    loop {
        if !on(out.len() as u64, total) {
            return Err("Cancelled".into());
        }
        let n = body.read(&mut buf).map_err(|e| net_err(e.into()))?;
        if n == 0 {
            return Ok(out);
        }
        out.extend_from_slice(&buf[..n]);
    }
}

/// Runs in pages of the Chrome Web Store only, and tells Flux nothing. The store's "Add to Chrome" button
/// calls Chrome's private install API, which WebView2 exposes without an installer behind it, so the button
/// would spin for ever. Here the call ends at once and points to Flux's own button in the address bar.
pub const STORE_JS: &str = r#"(()=>{const w=window.chrome&&chrome.webstorePrivate;if(!w||w.__dl)return;w.__dl=1;let t;
const go=(d,cb)=>{let e=document.getElementById('dl-tip');if(!e){e=document.createElement('div');e.id='dl-tip';e.setAttribute('role','status');
e.style.cssText='position:fixed;top:14px;right:18px;z-index:2147483647;max-width:320px;padding:12px 16px;border-radius:14px;background:#1f2025;color:#fff;font:500 14px/1.4 Segoe UI,sans-serif;box-shadow:0 8px 28px #0005';document.body.append(e)}
e.textContent='Use “Add to Flux” in the address bar to install this extension.';clearTimeout(t);t=setTimeout(()=>e.remove(),6000);
typeof cb==='function'&&setTimeout(()=>cb('user_cancelled'),0);return Promise.resolve('user_cancelled')};
try{w.beginInstallWithManifest3=go;w.install=go}catch{}})()"#;

/// Runs on the detail pages of the Chrome Web Store, in a world of its own that the page cannot reach. Puts Flux's
/// button where the store's "Add to Chrome" is. Resolves with "add" when the user really clicked it, with "theme" when
/// the page offers a theme (its button goes away: WebView2 cannot run themes), or null when it is called again.
pub const STORE_BUTTON_JS: &str = r#"mode=>new Promise(done=>{const g=globalThis,ours=()=>location.origin==='https://chromewebstore.google.com';if(!ours())return done(null);g.fluxDone&&g.fluxDone(null);g.fluxDone=done;g.fluxMode=mode;
const seen=e=>e&&e.offsetParent!==null,label=b=>(b.querySelector('[jsname="V67aGc"]')||b);
const draw=()=>{if(!/^\/detail\//.test(location.pathname))return;
const theme=[...document.querySelectorAll('a[href*="category/themes"]')].some(seen);
const h=[...document.querySelectorAll('h1')].find(seen);if(!h)return;
let box=h.parentElement,b;
for(let i=0;box&&i<8&&!b;i++,box=box.parentElement)b=[...box.querySelectorAll('button:not([data-flux])')].find(x=>(seen(x)||x.dataset.fluxHid)&&!x.ariaLabel&&/Chrome/.test(label(x).textContent));
if(!b)return;
let mine=b.nextElementSibling;
if(!mine||!mine.dataset.flux){b.dataset.fluxHid='1';b.style.setProperty('display','none','important');
if(theme){mine=document.createElement('span');mine.style.cssText='display:inline-block;padding:10px 16px;border-radius:20px;background:#8882;font:500 14px/1.4 Roboto,Segoe UI,sans-serif'}
else{mine=b.cloneNode(true);mine.style.removeProperty('display');delete mine.dataset.fluxHid;
for(const e of[mine,...mine.querySelectorAll('*')])for(const a of['jsaction','jscontroller','jsmodel','data-idom-class','aria-describedby','id'])e.removeAttribute(a);
mine.addEventListener('click',e=>{e.stopImmediatePropagation();e.preventDefault();if(!e.isTrusted||mine.disabled||!ours())return;g.fluxMode='busy';draw();g.fluxDone('add')},true)}
mine.dataset.flux='1';b.after(mine)}
const text=theme?'Themes do not work in Flux':{added:'Added to Flux',busy:'Adding…'}[g.fluxMode]||'Add to Flux',t=theme?mine:label(mine);
if(t.textContent!==text)t.textContent=text;
if(theme)g.fluxDone('theme');else if(mine.disabled!==!!g.fluxMode)mine.disabled=!!g.fluxMode};
g.fluxDraw=draw;if(!g.fluxSeen){g.fluxSeen=new MutationObserver(()=>g.fluxDraw());g.fluxSeen.observe(document,{childList:true,subtree:true})}
draw()})"#;

/// Runs in extension popups only, and tells Flux nothing. To the extension system each of our views is a
/// window with one active tab, so a popup that asks for "the active tab" finds itself. These wrappers answer
/// with the page the user was on, as in Chrome, and say that a popup is no tab (some lay themselves out as a page
/// otherwise). `openOptionsPage` would open a window Flux does not manage;
/// a normal link becomes a tab.
pub const POPUP_JS: &str = r#"(()=>{const c=window.chrome,T=c&&c.tabs;if(!T||location.protocol!=='chrome-extension:'||window!==top)return;
if(location.pathname==='/manifest.json'){const h=location.hash;if(h==='#flux-copy')return;const m=/^#flux-command=([^&]+)/.exec(h);navigator.serviceWorker.ready.then(r=>{r.active.postMessage([m?'flux-command':'flux-click',m?decodeURIComponent(m[1]):'',h.endsWith('&none')])});return}
const q=T.query.bind(T),me=T.getCurrent.bind(T)().catch(()=>null),set=(o,k,f)=>{try{Object.defineProperty(o,k,{value:f,configurable:true,writable:true})}catch{}};
const pages=async f=>{const m=await me,own=location.origin;return(await q(f)).filter(t=>t.id!==(m&&m.id)&&t.url!=='about:blank'&&!(t.url||'').startsWith(own+'/')).sort((a,b)=>(b.lastAccessed||0)-(a.lastAccessed||0))};
const find=async o=>{o={...o};const m=await me,cur=o.currentWindow||o.lastFocusedWindow||o.windowId===-2||(m&&o.windowId===m.windowId);
if(!cur&&!o.active&&!o.windowType)return q(o);
if(cur)delete o.windowId;for(const k of['currentWindow','lastFocusedWindow','windowType'])delete o[k];
const r=await pages(o);return o.active?r.slice(0,1):r};
const cb=(p,f)=>{if(typeof f==='function'){p.then(f,()=>f());return}return p};
set(T,'query',(o,f)=>cb(find(o||{}),f));set(T,'getCurrent',f=>cb(Promise.resolve(),f));
const X=c.extension,gv=X&&X.getViews&&X.getViews.bind(X);if(gv)set(X,'getViews',o=>o&&o.type==='popup'?[window]:gv(o).filter(w=>w!==window||!(o&&o.type)));
const active=async()=>(await pages({active:true}))[0];
for(const k of['update','reload','executeScript','insertCSS']){const g=T[k]&&T[k].bind(T);if(g)set(T,k,(...a)=>{const f=typeof a[a.length-1]==='function'?a.pop():0;
return cb((async()=>{if(typeof a[0]!=='number'){const t=await active();if(a[0]==null)a.shift();if(t)a.unshift(t.id)}return g(...a)})(),f)})}
const cap=T.captureVisibleTab&&T.captureVisibleTab.bind(T);if(cap)set(T,'captureVisibleTab',(...a)=>{const f=typeof a[a.length-1]==='function'?a.pop():0;
return cb((async()=>{if(typeof a[0]!=='number'||a[0]===-2){const t=await active();if(a[0]==null||a[0]===-2)a.shift();if(t)a.unshift(t.windowId)}return cap(...a)})(),f)});
const R=c.runtime,man=R.getManifest(),opt=(man.options_ui&&man.options_ui.page)||man.options_page;
if(opt)set(R,'openOptionsPage',f=>{window.open(R.getURL(opt));return cb(Promise.resolve(),f)});})()"#;

/// The same for `chrome.windows`, in a popup and in a window of its own (`worker::ASK`). Closing the tab of a window is
/// what WebView2 tells us about; a closed window it does not.
pub const WINDOWS_JS: &str = r#"(()=>{const c=window.chrome,T=c&&c.tabs,W=c&&c.windows;if(!T||!W||!W.create||location.protocol!=='chrome-extension:'||window!==top)return;
const set=(o,k,f)=>{try{Object.defineProperty(o,k,{value:f,configurable:true,writable:true})}catch{}},cb=(p,f)=>{if(typeof f==='function'){p.then(f,()=>f());return}return p};
const mw=W.create.bind(W),up=W.update.bind(W),get=W.get.bind(W),rm=T.remove.bind(T),n=v=>typeof v==='number'?Math.round(v):'',ask=o=>'#flux-window='+[n(o.width),n(o.height),n(o.left),n(o.top)];
const mine=u=>{try{const x=new URL(u,location.href);return x.origin===location.origin?x.href:0}catch{return 0}},of=i=>get(i,{populate:true}).then(w=>w.tabs||[]);
set(W,'create',(o,f)=>{const u=[].concat((o&&o.url)||[]),x=u.length===1&&(o.type==='popup'||o.type==='panel')&&mine(u[0]);return cb(mw(x?{...o,url:x+ask(o)+(o.focused===false?',2':'')}:o),f)});
set(W,'remove',(i,f)=>cb(of(i).then(t=>rm(t.map(t=>t.id))),f));
set(W,'update',(i,o,f)=>cb(of(i).then(([t])=>{const x=t&&mine(t.url);if(x)mw({url:x+ask(o)+','+(o.focused?1:0)}).catch(()=>{});return up(i,o)}),f))})()"#;

/// A page of the Chrome Web Store.
pub fn is_store_page(url: &str) -> bool {
    url.starts_with("https://chromewebstore.google.com/")
}

pub fn download_crx(
    id: &str,
    major: u32,
    on: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<Vec<u8>, String> {
    let b = get_with(&store_url(id, major, None), STORE_UA, 150 << 20, on)?;
    if b.is_empty() {
        // The store answers 204 for removed/unlisted extensions or ones needing a newer browser.
        return Err("The Web Store returned no package (HTTP 204): the extension is delisted, unpublished, or not available for this browser version".into());
    }
    Ok(b)
}

/// Web Store update check: Some((version, codebase url)) when a newer package exists.
pub fn check_update(id: &str, have: &str, major: u32) -> Result<Option<(String, String)>, String> {
    let xml = get(&store_url(id, major, Some(have)), 1 << 20)?;
    let xml = String::from_utf8_lossy(&xml);
    let attr = |name: &str| {
        let tag = xml.find("<updatecheck")?;
        let rest = &xml[tag..];
        let rest = &rest[..rest.find('>')?];
        let i = rest.find(&format!(" {name}=\""))? + name.len() + 3;
        Some(rest[i..i + rest[i..].find('"')?].replace("&amp;", "&"))
    };
    if attr("status").as_deref() != Some("ok") {
        return Ok(None);
    }
    match (attr("version"), attr("codebase")) {
        (Some(v), Some(c)) if version_gt(&v, have) && c.starts_with("https://") => Ok(Some((v, c))),
        _ => Ok(None),
    }
}

pub fn download_url(url: &str) -> Result<Vec<u8>, String> {
    get(url, 150 << 20)
}

pub fn version_gt(a: &str, b: &str) -> bool {
    let p = |s: &str| -> Vec<u64> { s.split('.').map(|x| x.parse().unwrap_or(0)).collect() };
    let (mut a, mut b) = (p(a), p(b));
    let n = a.len().max(b.len());
    a.resize(n, 0);
    b.resize(n, 0);
    a > b
}

/// Chromium's id for an extension loaded from a folder without a manifest "key":
/// SHA-256 of the absolute path as UTF-16LE bytes. Verified against WebView2 in tests/e2e_ext.rs.
pub fn path_id(dir: &Path) -> String {
    use sha2::{Digest, Sha256};
    let s = dir.to_string_lossy().replace('/', "\\"); // Chromium hashes the native form
    let bytes: Vec<u8> = s
        .trim_start_matches(r"\\?\")
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    crx::id_from_hash(&Sha256::digest(bytes))
}

/// Id from a manifest "key" (base64 SPKI) when present.
fn key_id(key: &str) -> Option<String> {
    use base64::Engine;
    use sha2::{Digest, Sha256};
    let der = base64::engine::general_purpose::STANDARD
        .decode(key.split_whitespace().collect::<String>())
        .ok()?;
    Some(crx::id_from_hash(&Sha256::digest(der)))
}

fn make_ext(m: &Manifest, id: String, source: &str, dir: &Path) -> Ext {
    let (compat, reasons) = m.compat();
    Ext {
        id,
        name: m.name.clone(),
        version: m.version.clone(),
        description: m.description.clone(),
        mv: m.mv,
        source: source.into(),
        dir: plain_path(dir),
        icon: m.icon.clone(),
        popup: m.popup.clone(),
        click: m.click,
        page_key: String::new(),
        options: m.options.clone(),
        commands: m.commands(),
        titles: m.titles.clone(),
        keys: BTreeMap::new(),
        rules: manifest::RULES,
        enabled: true,
        pinned: true,
        off_sessions: vec![],
        isolated: need::Isolated::Needed,
        sites: vec![],
        here: Default::default(),
        on_sessions: vec![],
        copied: vec![],
        applied: BTreeMap::new(),
        greeted: false,
        compat,
        reasons,
        permissions: m.permissions.clone(),
        hosts: m.all_hosts(),
        native_messaging: m.native_messaging(),
        checked_at: crate::model::now_ms(),
        removed: false,
    }
}

/// Verify (CRX) / read (zip), unpack into a staging folder and analyse. Runs on a worker thread.
/// `want` = requested Web Store id. `source` = "store" | "file".
pub fn prepare_package(
    data_root: &Path,
    bytes: &[u8],
    want: Option<&str>,
    source: &str,
) -> Result<Prepared, String> {
    let token = crate::model::new_id();
    let staging = root(data_root).join(".staging").join(&token);
    let _ = std::fs::remove_dir_all(&staging);
    let res = (|| {
        let (zip, signed): (&[u8], Option<crx::Crx>) = if bytes.starts_with(b"Cr24") {
            let c = crx::verify(bytes, want)?;
            (c.zip, Some(c))
        } else if bytes.starts_with(b"PK") && want.is_none() {
            (bytes, None)
        } else {
            return Err("Not a CRX3 or zip package".to_string());
        };
        crx::unzip(zip, &staging)?;
        let mut m = manifest::read(&staging)?;
        // The package is verified above; from here on it is our copy.
        let page_key = crate::model::new_id();
        let wrapped = match m.mv {
            3 => worker::wrap(&staging, &mut m.raw, &page_key)?,
            _ => None,
        };
        m.click = wrapped.as_ref().is_some_and(|w| w.click);
        m.keyed = wrapped.as_ref().is_some_and(|w| w.keyed);
        if let Some(c) = &signed {
            // Pin the id: WebView2 derives it from "key" (or the folder path when absent).
            use base64::Engine;
            let key = base64::engine::general_purpose::STANDARD.encode(&c.key_der);
            m.raw["key"] = key.clone().into();
            m.key = Some(key);
        }
        std::fs::write(
            staging.join("manifest.json"),
            serde_json::to_vec_pretty(&m.raw).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
        let folder = match &signed {
            Some(c) => c.id.clone(),
            None => format!("local-{}", &token[..8]),
        };
        let dir = root(data_root).join(&folder).join(&m.version);
        let id = signed
            .as_ref()
            .map(|c| c.id.clone())
            .or_else(|| m.key.as_deref().and_then(key_id))
            .unwrap_or_else(|| path_id(&dir));
        let mut ext = make_ext(&m, id, source, &dir);
        if wrapped.is_some_and(|w| w.keyed) {
            ext.page_key = page_key;
        }
        Ok(Prepared {
            token: token.clone(),
            ext,
            staging: Some(staging.clone()),
            update: false,
        })
    })();
    if res.is_err() {
        let _ = std::fs::remove_dir_all(&staging);
    }
    res
}

/// Its package was signed by the owner of its id: then its folder has the name of the id (`prepare_package`).
fn signed(e: &Ext) -> bool {
    let folder = Path::new(&e.dir).parent().and_then(Path::file_name);
    e.source != "unpacked" && folder.is_some_and(|f| *f == *e.id)
}

/// Whether `new` may go on with what `old` saved. A package without a signature can claim any id, so it never takes over
/// the data of one that has one.
pub fn keeps_data(old: &Ext, new: &Ext) -> bool {
    signed(new) || !signed(old)
}

impl Ext {
    /// Its files changed. No version: every account gets it once more, over the one it has, and keeps what that has saved.
    pub fn again(&mut self) {
        self.greeted |= !self.applied.is_empty();
        for v in self.applied.values_mut().filter(|v| *v != wv::AFRESH) {
            v.clear();
        }
    }
}

/// An installed extension after the data folder moved, or a portable copy did, or Flux itself was updated. Before the engine starts. True = something changed.
pub fn settle(data_root: &Path, e: &mut Ext) -> bool {
    if e.source == "unpacked" || e.removed {
        return false;
    }
    let old = PathBuf::from(&e.dir);
    let (Some(version), Some(folder)) = (
        old.file_name(),
        old.parent().and_then(std::path::Path::file_name),
    ) else {
        return false;
    };
    let dir = root(data_root).join(folder).join(version);
    let moved = dir != old && dir.is_dir();
    if moved {
        // Without a "key" in its manifest the engine makes the id from the path.
        if e.id == path_id(&old) {
            // What it kept belongs to the former id: it starts afresh.
            tracing::warn!("extension {} has a new id after the move", e.name);
            e.id = path_id(&dir);
        }
        e.dir = plain_path(&dir);
    }
    if moved {
        // Every account gets it from where it is now; it is not new there (`greeted`).
        e.greeted |= !e.applied.is_empty();
        e.applied.retain(|_, v| v == wv::AFRESH);
    }
    // Upkeep is for the manifest as it was installed; the websites the user chose are put back at the end.
    let at = Path::new(&e.dir).join("manifest.json");
    let was = std::fs::read(&at).ok();
    if let Err(err) = sites::restore(e) {
        tracing::warn!("manifest of {} not restored: {err}", e.name);
    }
    let renewed = worker::refresh(Path::new(&e.dir), &e.page_key);
    if renewed {
        e.again();
    }
    // What Flux can do for it may be more than when it was installed.
    let mut judged = false;
    if e.rules != manifest::RULES
        && let Ok(mut m) = manifest::read(Path::new(&e.dir))
    {
        (m.click, m.keyed) = (e.click, !e.page_key.is_empty());
        (e.compat, e.reasons) = m.compat();
        e.commands = m.commands();
        e.titles = m.titles.clone();
        e.rules = manifest::RULES;
        judged = true;
    }
    if let Err(err) = sites::apply(e) {
        tracing::warn!("{} not kept to its websites, so it is off: {err}", e.name);
        e.enabled = false;
        judged = true;
    }
    let other = std::fs::read(&at).ok() != was;
    if other {
        e.again();
    }
    moved || renewed || judged || other
}

fn plain_path(p: &Path) -> String {
    p.to_string_lossy().trim_start_matches(r"\\?\").to_string()
}

/// Unpacked downloads left by a run that quit with an install prompt open. Call only at startup.
pub fn clean_staging(data_root: &Path) {
    let _ = std::fs::remove_dir_all(root(data_root).join(".staging"));
}

/// Dev: use a folder in place.
pub fn prepare_unpacked(dir: &Path) -> Result<Prepared, String> {
    check_unpacked_path(dir)?;
    let dir = std::fs::canonicalize(dir).map_err(|e| format!("Folder not found: {e}"))?;
    let m = manifest::read(&dir)?;
    let id = m
        .key
        .as_deref()
        .and_then(key_id)
        .unwrap_or_else(|| path_id(&dir));
    Ok(Prepared {
        token: crate::model::new_id(),
        ext: make_ext(&m, id, "unpacked", &dir),
        staging: None,
        update: false,
    })
}

/// An unpacked extension folder must be an absolute path to a real directory (not a symlink or junction)
/// that holds a manifest.json.
fn check_unpacked_path(dir: &Path) -> Result<(), String> {
    if !dir.is_absolute() {
        return Err("Use the full path of the extension folder".into());
    }
    let meta = std::fs::symlink_metadata(dir).map_err(|_| "Folder not found".to_string())?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return Err("Choose a real folder (symbolic links are not followed)".into());
    }
    if !dir.join("manifest.json").is_file() {
        return Err("No manifest.json in that folder".into());
    }
    Ok(())
}

/// Delete version folders of `id` that are neither current nor still installed in some profile.
pub fn prune_versions(data_root: &Path, e: &Ext) {
    let base = root(data_root).join(&e.id);
    let Ok(rd) = std::fs::read_dir(&base) else {
        return;
    };
    for d in rd.flatten() {
        let v = d.file_name().to_string_lossy().into_owned();
        let of = v.strip_suffix(sites::WHOLE).unwrap_or(&v);
        if of != e.version && !e.applied.values().any(|a| *a == of) {
            let _ = match d.path().is_dir() {
                true => std::fs::remove_dir_all(d.path()),
                false => std::fs::remove_file(d.path()),
            };
        }
    }
}

/// Bytes of an icon as it is, and of one that is worth making smaller.
const ICON_MAX: u64 = 64 * 1024;
const BIG_ICON: u64 = 2 * 1024 * 1024;

/// A picture of at most 64 x 64, each pixel the mean of those it stands for.
fn small_png(bytes: &[u8]) -> Option<Vec<u8>> {
    const TO: usize = 64;
    let mut d = png::Decoder::new(std::io::Cursor::new(bytes));
    d.set_transformations(
        png::Transformations::normalize_to_color8() | png::Transformations::ALPHA,
    );
    let mut r = d.read_info().ok()?;
    let (w, h) = (r.info().width as usize, r.info().height as usize);
    if w == 0 || h == 0 || w > 2048 || h > 2048 {
        return None;
    }
    let mut px = vec![0; r.output_buffer_size()?];
    let f = r.next_frame(&mut px).ok()?;
    let n = f.color_type.samples();
    let k = w.max(h).div_ceil(TO).max(1);
    let (ow, oh) = (w.div_ceil(k), h.div_ceil(k));
    let mut out = Vec::with_capacity(ow * oh * 4);
    for oy in 0..oh {
        for ox in 0..ow {
            // Colour counts by how much of it is seen.
            let (mut sum, mut count) = ([0u32; 4], 0);
            for y in oy * k..((oy + 1) * k).min(h) {
                for x in ox * k..((ox + 1) * k).min(w) {
                    let p = px.get(y * f.line_size + x * n..)?.get(..n)?;
                    let a = u32::from(p[n - 1]);
                    let rgb = if n < 3 { [p[0]; 3] } else { [p[0], p[1], p[2]] };
                    for (s, c) in sum.iter_mut().zip(rgb) {
                        *s += u32::from(c) * a;
                    }
                    sum[3] += a;
                    count += 1;
                }
            }
            let a = sum[3].max(1);
            out.extend(sum[..3].iter().map(|s| (s / a) as u8));
            out.push((sum[3] / count) as u8);
        }
    }
    let mut file = vec![];
    let mut e = png::Encoder::new(&mut file, ow as u32, oh as u32);
    e.set_color(png::ColorType::Rgba);
    e.write_header().ok()?.write_image_data(&out).ok()?;
    Some(file)
}

/// PNG/JPEG/SVG/GIF/WebP of a manifest icon as a data URI (<= 64 KB), for the chrome UI.
pub fn icon_uri(e: &Ext) -> Option<String> {
    icon_uri_at(e, None)
}

/// Same, reading from `base` (a staging folder) instead of the extension folder.
pub fn icon_uri_at(e: &Ext, base: Option<&Path>) -> Option<String> {
    use base64::Engine;
    let rel = e.icon.as_deref()?;
    let p = base.unwrap_or(Path::new(&e.dir)).join(rel);
    let mime = match p.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "svg" => "image/svg+xml",
        "gif" => "image/gif",
        "webp" => "image/webp",
        _ => return None,
    };
    // The icons travel with every state: a large one is made small first.
    let size = std::fs::metadata(&p).ok()?.len();
    let b = match size {
        0..=ICON_MAX => std::fs::read(p).ok()?,
        ..=BIG_ICON if mime == "image/png" => small_png(&std::fs::read(p).ok()?)?,
        _ => return None,
    };
    Some(format!(
        "data:{mime};base64,{}",
        base64::engine::general_purpose::STANDARD.encode(b)
    ))
}

#[cfg(test)]
mod tests {
    #[test]
    fn pages_of_chrome_about_extensions() {
        let to = chrome_page;
        assert_eq!(to("chrome://extensions/shortcuts"), Some("ext_shortcuts"));
        assert_eq!(to("chrome://extensions/?id=abc"), Some("extensions"));
        for other in [
            "chrome://settings/",
            "chrome://extensionsx",
            "https://extensions/",
        ] {
            assert_eq!(to(other), None, "{other}");
        }
    }

    #[test]
    fn a_large_icon_is_made_small() {
        let file = |w: u32, h: u32, color, px: &[u8]| {
            let mut out = vec![];
            let mut e = png::Encoder::new(&mut out, w, h);
            e.set_color(color);
            let data = px.repeat((w * h) as usize);
            e.write_header().unwrap().write_image_data(&data).unwrap();
            out
        };
        let read = |b: &[u8]| {
            let mut r = png::Decoder::new(std::io::Cursor::new(b))
                .read_info()
                .unwrap();
            let mut px = vec![0; r.output_buffer_size().unwrap()];
            r.next_frame(&mut px).unwrap();
            let i = r.info();
            (
                i.width,
                i.height,
                px[..4].to_vec(),
                px[px.len() - 4..].to_vec(),
            )
        };
        use png::ColorType::{GrayscaleAlpha, Rgb, Rgba};
        let one = |v: [u8; 4]| (v.to_vec(), v.to_vec());
        for (w, h, color, px, to, want) in [
            (
                800,
                801,
                Rgba,
                &[200u8, 100, 50, 255][..],
                (62, 62),
                [200, 100, 50, 255],
            ),
            (65, 3, Rgb, &[1, 2, 3], (33, 2), [1, 2, 3, 255]),
            (
                128,
                128,
                GrayscaleAlpha,
                &[90, 128],
                (64, 64),
                [90, 90, 90, 128],
            ),
        ] {
            let small = read(&super::small_png(&file(w, h, color, px)).unwrap());
            assert_eq!((small.0, small.1), to);
            assert_eq!((small.2, small.3), one(want));
        }
        assert!(super::small_png(b"no picture").is_none());
        assert!(super::small_png(&file(2100, 1, Rgb, &[0, 0, 0])).is_none());
    }

    #[test]
    fn an_installed_extension_is_judged_again_once() {
        let root = std::env::temp_dir().join(format!("flux-judge-{}", std::process::id()));
        let id = "a".repeat(32);
        let dir = super::root(&root).join(&id).join("1");
        std::fs::create_dir_all(&dir).unwrap();
        let m = r#"{"manifest_version":3,"name":"A","version":"1","action":{},"permissions":["sidePanel"],
            "background":{"service_worker":"flux-worker.js"},"commands":{"go":{"suggested_key":{"default":"Ctrl+E"}},"x":{}}}"#;
        std::fs::write(dir.join("manifest.json"), m).unwrap();
        let ext = |key: &str| {
            let v = serde_json::json!({"id":id,"name":"A","version":"1","mv":3,"source":"store","enabled":true,"click":true,
                "dir":dir.to_string_lossy(),"compat":"limited","reasons":["Its side panel will not open."],"page_key":key});
            serde_json::from_value::<Ext>(v).unwrap()
        };
        let mut e = ext("k");
        assert!(settle(&root, &mut e), "stored before there were rules");
        assert_eq!(e.compat, Compat::Full);
        assert!(e.click && !e.reasons.iter().any(|r| r.contains("side panel")));
        assert_eq!(
            e.commands,
            [("go", "Ctrl+E"), ("x", "")].map(|(a, b)| (a.to_string(), b.to_string()))
        );
        assert!(!settle(&root, &mut e));
        // Without a key its panel cannot open.
        let mut e = ext("");
        settle(&root, &mut e);
        assert_eq!(e.compat, Compat::Limited);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn only_the_same_publisher_goes_on_with_saved_data() {
        let id = "a".repeat(32);
        let ext = |folder: &str, source: &str| {
            let m = serde_json::json!({"id":id,"name":"x","version":"1","mv":3,"source":source,"enabled":true,
                "dir":format!(r"C:\d\extensions\{folder}\1"),"compat":"full","reasons":[]});
            serde_json::from_value::<Ext>(m).unwrap()
        };
        let (store, crx) = (ext(&id, "store"), ext(&id, "file"));
        let (zip, folder) = (ext("local-1", "file"), ext(&id, "unpacked"));
        assert!(keeps_data(&store, &store) && keeps_data(&crx, &store) && keeps_data(&store, &crx));
        assert!(
            !keeps_data(&store, &zip) && !keeps_data(&crx, &zip) && !keeps_data(&store, &folder)
        );
        assert!(keeps_data(&zip, &zip) && keeps_data(&zip, &store) && keeps_data(&folder, &folder));
    }

    #[test]
    fn startup_removes_only_staging() {
        let d = std::env::temp_dir().join(format!("dl-staging-{}", crate::model::new_id()));
        let (staged, kept) = (
            super::root(&d).join(".staging").join("t"),
            super::root(&d).join("abc"),
        );
        std::fs::create_dir_all(&staged).unwrap();
        std::fs::create_dir_all(&kept).unwrap();
        super::clean_staging(&d);
        assert!(!staged.exists() && kept.exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn an_extension_follows_its_data_folder() {
        let l = std::env::temp_dir().join(format!("flux-settle-{}", crate::model::new_id()));
        let new = l.join("FluxBrowser");
        let own = |id: &str| super::root(&new).join(id).join("1.0");
        std::fs::create_dir_all(own("abc")).unwrap();
        std::fs::create_dir_all(own("local-1")).unwrap();
        let ext = |source: &str, dir: std::path::PathBuf, id: String| -> super::Ext {
            serde_json::from_value(serde_json::json!({"id":id,"name":"n","version":"1.0","mv":3,"source":source,
                "dir":dir,"icon":null,"popup":null,"options":null,"enabled":true,"applied":{"p":"1.0"},
                "compat":"full","reasons":[],"permissions":[],"hosts":[],"native_messaging":false}))
            .unwrap()
        };
        let old = |id: &str| super::root(&l.join("Moved")).join(id).join("1.0");
        let mut e = ext("store", old("abc"), "abc".into());
        assert!(super::settle(&new, &mut e));
        assert_eq!(std::path::Path::new(&e.dir), own("abc"));
        assert!(e.id == "abc" && e.greeted && e.applied.is_empty());
        assert!(!super::settle(&new, &mut e)); // once
        let mut e = ext("file", old("local-1"), super::path_id(&old("local-1")));
        assert!(super::settle(&new, &mut e));
        assert_eq!(e.id, super::path_id(&own("local-1")));
        // A folder of the user, and one that did not come along, stay as they are.
        for mut e in [
            ext("unpacked", old("abc"), "x".into()),
            ext("store", old("gone"), "g".into()),
        ] {
            assert!(!super::settle(&new, &mut e) && !e.applied.is_empty());
        }
        let _ = std::fs::remove_dir_all(&l);
    }

    #[test]
    fn unpacked_path_checks() {
        assert!(super::check_unpacked_path(std::path::Path::new("rel/dir")).is_err());
        let d = std::env::temp_dir().join(format!("dl-unpacked-{}", crate::model::new_id()));
        std::fs::create_dir_all(&d).unwrap();
        assert!(super::check_unpacked_path(&d).is_err()); // no manifest.json
        std::fs::write(d.join("manifest.json"), "{}").unwrap();
        assert!(super::check_unpacked_path(&d).is_ok());
        let _ = std::fs::remove_dir_all(&d);
    }

    use super::*;

    #[test]
    fn store_input_parsing() {
        let id = "ddkjiahejlhfcafbddmgiahcphecmpfh";
        assert_eq!(parse_store_input(id).as_deref(), Some(id));
        for u in [
            format!("https://chromewebstore.google.com/detail/ublock-origin-lite/{id}"),
            format!("https://chromewebstore.google.com/detail/{id}?hl=en"),
            format!("https://chrome.google.com/webstore/detail/x/{id}"),
        ] {
            assert_eq!(parse_store_input(&u).as_deref(), Some(id), "{u}");
        }
        assert!(
            parse_store_input("https://evil.com/detail/x/ddkjiahejlhfcafbddmgiahcphecmpfh")
                .is_none()
        );
        assert!(parse_store_input(
            "http://chromewebstore.google.com/detail/ddkjiahejlhfcafbddmgiahcphecmpfh"
        )
        .is_none());
        assert!(parse_store_input("short").is_none());
    }

    #[test]
    fn store_page_is_exact() {
        assert!(is_store_page("https://chromewebstore.google.com/detail/x"));
        assert!(!is_store_page(
            "https://chromewebstore.google.com.evil.test/"
        ));
        assert!(!is_store_page("http://chromewebstore.google.com/"));
    }

    #[test]
    fn versions_and_ids() {
        assert!(
            version_gt("1.10", "1.9") && !version_gt("1.0", "1.0.0") && version_gt("2", "1.9.9")
        );
        let a = path_id(Path::new(r"C:\x\y"));
        assert!(crx::valid_id(&a) && a == path_id(Path::new(r"\\?\C:\x\y")));
    }

    #[test]
    fn package_prepare_pins_id_and_rejects_bad() {
        let root_dir = std::env::temp_dir().join(format!("dl-ext-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root_dir);
        let man = br#"{"manifest_version":3,"name":"T","version":"1.0","permissions":["storage"]}"#;
        let z = crx::tests::zip_of(&[("manifest.json", man)]);
        let (c, id, _) = crx::tests::make_crx(&z);
        let p = prepare_package(&root_dir, &c, Some(&id), "store").unwrap();
        assert_eq!(p.ext.id, id);
        let staged = std::fs::read_to_string(p.staging.unwrap().join("manifest.json")).unwrap();
        assert!(staged.contains("\"key\""));
        // wrong id and unsigned zip with a requested id are refused
        assert!(prepare_package(&root_dir, &c, Some(&"b".repeat(32)), "store").is_err());
        assert!(prepare_package(&root_dir, &z, Some(&id), "store").is_err());
        // a plain zip is accepted as a local package
        assert!(prepare_package(&root_dir, &z, None, "file").is_ok());
        let _ = std::fs::remove_dir_all(&root_dir);
    }
}

#[cfg(test)]
mod live_repro {
    /// Network check, run manually: cargo test -p flux --bins live_store -- --ignored --nocapture
    #[test]
    #[ignore]
    fn live_store_download() {
        let id = std::env::var("EXT_ID").unwrap_or("eimadpbcbfnmbkopoojfekhnkhdbieeh".into());
        let id = id.as_str();
        let r = super::download_crx(id, 130, &mut |_, _| true);
        match &r {
            Ok(b) => {
                println!("OK {} bytes, magic {:?}", b.len(), &b[..4.min(b.len())]);
                let d = std::env::temp_dir().join("dl-live-test");
                let p = super::prepare_package(&d, b, Some(id), "store");
                println!(
                    "prepare: {:?}",
                    p.as_ref().map(|_| "ok").map_err(|e| e.clone())
                );
                let _ = std::fs::remove_dir_all(&d);
            }
            Err(e) => println!("ERR {e}"),
        }
        assert!(r.is_ok());
    }
}
