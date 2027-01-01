//! Smart cache cleaning + memory saver state (docs/EDITIONS.md). Pure helpers; the WebView2 calls
//! live in `platform`, the wiring in `app/perfcmd.rs`.
use crate::{model::TabState, store::Store};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

pub const TRIM_EVERY: Duration = Duration::from_secs(600);
/// Cache-folder walk for the displayed size. Walks the whole WebView2 cache tree, so it runs rarely.
pub const SCAN_EVERY: Duration = Duration::from_secs(300);

/// Messaging tabs load this long after the start, when the page in front is there, and not more than these.
pub const WAKE_AFTER: Duration = Duration::from_secs(10);
pub const WAKE_MAX: usize = 6;

/// Sites whose whole purpose is to receive messages. Any other site counts once the user lets it show notifications.
pub fn messengers() -> [String; 13] {
    [
        "web.whatsapp.com",
        "web.telegram.org",
        "messenger.com",
        "web.snapchat.com",
        "snapchat.com",
        "discord.com",
        "app.slack.com",
        "teams.microsoft.com",
        "teams.live.com",
        "teams.cloud.microsoft",
        "messages.google.com",
        "chat.google.com",
        "app.element.io",
    ]
    .map(String::from)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Normal = 0,
    Low = 1,
    Suspended = 2,
}

/// Stage a background tab should be in after `bg` in the background.
pub fn target_stage(bg: Duration, (trim_s, freeze_s): (u32, u32)) -> Stage {
    if bg >= Duration::from_secs(freeze_s as u64) {
        Stage::Suspended
    } else if bg >= Duration::from_secs(trim_s as u64) {
        Stage::Low
    } else {
        Stage::Normal
    }
}

/// The same for a tab that shares its process with a page on screen: it must not slow that page down.
pub const SHARED_TIMERS: (u32, u32) = (5, 10);

/// Should the tabs of one website share a process in this run? `tabs`: website and session of the tabs in use,
/// one entry for each. It pays from three tabs more than websites on, and with little memory from the first.
pub fn worth_sharing(tabs: &[(String, String)], total_mb: f64, avail_mb: f64) -> bool {
    let sites: HashSet<_> = tabs.iter().collect();
    let extra = tabs.len() - sites.len();
    let tight = total_mb > 0.0 && (total_mb <= 8_600.0 || avail_mb / total_mb < 0.25);
    extra >= if tight { 1 } else { 3 }
}

/// Something was typed or chosen in the page. `ty`: what the snapshot does not keep, such as text in an editor.
pub fn snap_typed(snap: &str) -> bool {
    let v: serde_json::Value = serde_json::from_str(snap).unwrap_or_default();
    v["ty"] != 0 || v["f"].as_array().is_none_or(|f| !f.is_empty())
}

/// The stage for a tab that the engine refused to pause. `due` = it is time to try again.
pub fn after_refusal(to: Stage, due: bool) -> Stage {
    match (to, due) {
        (_, true) => Stage::Suspended,
        (Stage::Suspended, false) => Stage::Low,
        _ => to,
    }
}

pub struct Perf {
    pub root: Option<PathBuf>,
    pub cache_mb: Option<f64>,
    pub freed_mb: f64,
    pub last_trim: Instant,
    pub last_scan: Option<Instant>,
    /// tab id -> (in background since, current stage)
    pub tabs: HashMap<String, (Instant, Stage)>,
    /// Idle in progress, by tab.
    pub pending: HashMap<String, Pend>,
    /// Tabs the user froze/trimmed by hand: kept even when the saver is off.
    pub manual: HashSet<String>,
    /// Tabs whose site may show notifications.
    pub notifies: HashSet<String>,
    /// Tabs whose page records the screen, or asked to. A new page ends it.
    pub records: HashSet<String>,
    /// Unread messages by the title of a messaging tab, and the rest of that title.
    pub unread: HashMap<String, (u32, String)>,
    /// A permission changed: the open pages are asked again at this many ticks to come, as they hear of it a little later.
    pub ask_again: u8,
    /// Messaging tabs were loaded after the start, or after the PIN.
    pub woke: bool,
    pub born: Instant,
    /// Snapshots waiting for their page to finish loading: tab -> (snapshot json, deadline).
    pub restore: HashMap<String, (String, Instant)>,
    /// Do not try to idle this tab again before this time (a probe said no).
    pub retry_after: HashMap<String, Instant>,
    /// Tabs the engine refused to pause, and when to try again.
    pub refused: HashMap<String, Instant>,
    /// Downloads in flight per tab.
    pub downloads: HashMap<String, u32>,
    /// Last known memory (MB) per tab, from the process sampler.
    pub tab_mem: HashMap<String, f64>,
    /// Memory of tabs that are idle right now, taken when they were idled (estimate).
    pub saved: HashMap<String, f64>,
    pub tm_on: bool,
    pub tm_stop: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    pub sample: Option<crate::procs::Sample>,
    pub map: Vec<crate::procs::ProcInfo>,
    pub rows: Vec<crate::procs::Row>,
    /// Tab whose hover card waits for its memory.
    pub card: Option<String>,
    pub map_busy: Option<Instant>,
    /// No RAM-pressure freeing before this time.
    pub pressure_after: Option<Instant>,
    /// Idle snapshots (URL + form values) and where they are kept.
    pub snaps: Snaps,
    pub last_sample: Option<Instant>,
    /// Pids `end_process` must refuse (browser rows).
    pub protected: Vec<u32>,
}

pub struct Pend {
    pub since: Instant,
    pub prev: Stage,
    pub snap: Option<String>,
    /// Earlier than the set time, because nobody comes back to this website: not with something typed in the page.
    pub early: bool,
}

impl Perf {
    pub fn new(root: Option<PathBuf>) -> Self {
        Self {
            root,
            cache_mb: None,
            freed_mb: 0.0,
            last_trim: Instant::now(),
            last_scan: None,
            tabs: HashMap::new(),
            pending: HashMap::new(),
            manual: HashSet::new(),
            notifies: HashSet::new(),
            records: HashSet::new(),
            unread: HashMap::new(),
            ask_again: 0,
            woke: false,
            born: Instant::now(),
            restore: HashMap::new(),
            retry_after: HashMap::new(),
            refused: HashMap::new(),
            downloads: HashMap::new(),
            tab_mem: HashMap::new(),
            saved: HashMap::new(),
            tm_on: false,
            card: None,
            tm_stop: None,
            sample: None,
            map: vec![],
            rows: vec![],
            map_busy: None,
            pressure_after: None,
            snaps: Snaps::default(),
            last_sample: None,
            protected: vec![],
        }
    }
}

/// Folder names that hold regenerable web cache (never cookies/storage/IndexedDB/service workers).
const CACHE_DIRS: [&str; 6] = [
    "Cache",
    "Code Cache",
    "GPUCache",
    "DawnCache",
    "GrShaderCache",
    "CacheStorage",
];

fn dir_size(p: &Path) -> u64 {
    let Ok(rd) = std::fs::read_dir(p) else {
        return 0;
    };
    rd.flatten()
        .map(|e| match e.metadata() {
            Ok(m) if m.is_dir() => dir_size(&e.path()),
            Ok(m) => m.len(),
            Err(_) => 0,
        })
        .sum()
}

fn walk(p: &Path, depth: usize) -> u64 {
    let Ok(rd) = std::fs::read_dir(p) else {
        return 0;
    };
    rd.flatten()
        .filter(|e| e.metadata().is_ok_and(|m| m.is_dir()))
        .map(|e| {
            let name = e.file_name();
            if CACHE_DIRS.iter().any(|c| name.to_string_lossy() == *c) {
                dir_size(&e.path())
            } else if depth < 8 {
                walk(&e.path(), depth + 1)
            } else {
                0
            }
        })
        .sum()
}

/// Size in MB of all cache folders under `<root>/WebView2` (every environment and profile).
pub fn cache_size_mb(root: &Path) -> f64 {
    walk(&root.join("WebView2"), 0) as f64 / (1024.0 * 1024.0)
}

// ---------- idle with snapshot (docs/MEMORY.md) ----------

/// kv key listing the tab ids that have a `snap:{id}` row, so rows of closed tabs can be deleted.
const SNAP_INDEX: &str = "snap_index";

/// Where idle snapshots live. Snapshots of temporary (private) sessions never reach disk (SEC-03).
#[derive(Default)]
pub struct Snaps {
    private: HashMap<String, String>,
    /// Loaded from the store on first use.
    index: Option<HashSet<String>>,
}

impl Snaps {
    fn index(&mut self, store: &Store) -> &mut HashSet<String> {
        self.index.get_or_insert_with(|| {
            store
                .kv_get(SNAP_INDEX)
                .ok()
                .flatten()
                .and_then(|j| serde_json::from_str(&j).ok())
                .unwrap_or_default()
        })
    }

    fn save_index(&self, store: &Store) {
        let j = serde_json::to_string(&self.index).unwrap_or_default();
        let _ = store.kv_set(SNAP_INDEX, &j);
    }

    pub fn put(&mut self, store: &Store, id: &str, snap: &str, private: bool) {
        if private {
            self.private.insert(id.to_string(), snap.to_string());
            return;
        }
        // Index first: a row without an index entry could never be found again.
        if self.index(store).insert(id.to_string()) {
            self.save_index(store);
        }
        let _ = store.kv_set(&format!("snap:{id}"), snap);
    }

    /// The stored snapshot; it stays stored until `remove`.
    pub fn get(&self, store: &Store, id: &str) -> Option<String> {
        self.private
            .get(id)
            .cloned()
            .or_else(|| store.kv_get(&format!("snap:{id}")).ok().flatten())
            .filter(|s| !s.is_empty())
    }

    pub fn remove(&mut self, store: &Store, id: &str) {
        self.private.remove(id);
        store.kv_del(&format!("snap:{id}"));
        if self.index(store).remove(id) {
            self.save_index(store);
        }
    }

    /// Delete every snapshot whose tab is gone. The first call also indexes rows of existing tabs that
    /// were written before the index existed.
    pub fn purge(&mut self, store: &Store, tabs: &[&str]) {
        if self.index.is_none() {
            let old: Vec<String> = tabs
                .iter()
                .filter(|id| matches!(store.kv_get(&format!("snap:{id}")), Ok(Some(_))))
                .map(|id| id.to_string())
                .collect();
            let idx = self.index(store);
            let n = idx.len();
            idx.extend(old);
            if idx.len() != n {
                self.save_index(store);
            }
        }
        self.private.retain(|id, _| tabs.contains(&id.as_str()));
        let gone: Vec<String> = self
            .index(store)
            .iter()
            .filter(|id| !tabs.contains(&id.as_str()))
            .cloned()
            .collect();
        for id in gone {
            self.remove(store, &id);
        }
    }
}

/// Hard cap on a stored snapshot (the script stays well below it).
pub const SNAP_MAX: usize = 64 * 1024;
/// A snapshot script that has not answered after this long is abandoned.
pub const SNAP_TIMEOUT: Duration = Duration::from_secs(5);
pub const RETRY_AFTER: Duration = Duration::from_secs(60);
/// Until a pause that the engine refused is tried again.
pub const PAUSE_AGAIN: Duration = Duration::from_secs(30);
pub const PRESSURE_EVERY: Duration = Duration::from_secs(10);
/// The same while the window is minimised.
pub const QUIET_EVERY: Duration = Duration::from_secs(30);
const PRESSURE_BACKOFF: Duration = Duration::from_secs(60);

/// Everything the idle/freeze decision depends on.
pub struct Facts {
    pub state: TabState,
    pub active: bool,
    pub pinned: bool,
    pub keep_awake: bool,
    pub never_host: bool,
    pub playing: bool,
    pub capturing: bool,
    pub downloading: bool,
}

/// Why a tab must not be frozen/idled right now (None = eligible). WebRTC is only known from the
/// snapshot script, see `snap_parse`.
pub fn block_reason(f: &Facts) -> Option<&'static str> {
    if f.active || !f.state.is_background() {
        Some("not a hidden loaded tab")
    } else if f.pinned {
        Some("pinned")
    } else if f.keep_awake {
        Some("keep awake")
    } else if f.never_host {
        Some("site on the never-freeze list")
    } else if f.playing {
        Some("playing audio")
    } else if f.capturing {
        Some("capturing")
    } else if f.downloading {
        Some("download in progress")
    } else {
        None
    }
}

/// Host part of an http(s) URL, lower-case ("" if none).
pub fn host_of(url: &str) -> String {
    url.split("//")
        .nth(1)
        .map(|r| r.split(['/', '?', '#', ':']).next().unwrap_or(""))
        .unwrap_or("")
        .to_ascii_lowercase()
}

pub fn is_never(url: &str, list: &[String]) -> bool {
    let h = host_of(url);
    !h.is_empty()
        && list
            .iter()
            .any(|n| h == *n || h.ends_with(&format!(".{n}")))
}

/// Validate a snapshot answer. Err(true) = a live WebRTC call (do not touch the tab);
/// Err(false) = unusable (script failed, wrong shape, over the cap).
pub fn snap_parse(raw: &str) -> Result<String, bool> {
    if raw.len() > SNAP_MAX {
        return Err(false);
    }
    let v: serde_json::Value = serde_json::from_str(raw).map_err(|_| false)?;
    if v.get("v").and_then(|x| x.as_u64()) != Some(1) {
        return Err(false);
    }
    if v.get("rtc").and_then(|x| x.as_u64()).unwrap_or(0) > 0 {
        return Err(true);
    }
    Ok(raw.to_string())
}

/// Same document? (fragment ignored) A redirect or login wall must not receive the old form values.
pub fn same_page(a: &str, b: &str) -> bool {
    a.split('#').next() == b.split('#').next()
}

pub fn snap_url(snap: &str) -> String {
    serde_json::from_str::<serde_json::Value>(snap)
        .ok()
        .and_then(|v| v.get("url")?.as_str().map(String::from))
        .unwrap_or_default()
}

/// Runs in the page before it is destroyed. Skips password / file / autocomplete=off fields and
/// anything over its size budget; evaluates to the snapshot object (or null on any error).
pub const SNAP_JS: &str = r#"(function(){try{
var MAXV=8192,BUDGET=48000,used=0;
function css(s){return window.CSS&&CSS.escape?CSS.escape(s):String(s).replace(/[^\w-]/g,'\\$&')}
function sel(el){var p=[];while(el&&el.nodeType===1&&el!==document.documentElement){if(el.id&&document.querySelectorAll('#'+css(el.id)).length===1){p.unshift('#'+css(el.id));break}var s=el.nodeName.toLowerCase(),i=1,b=el;while((b=b.previousElementSibling))if(b.nodeName===el.nodeName)i++;p.unshift(s+':nth-of-type('+i+')');el=el.parentElement}return p.join('>')}
var f=[],ty=0;function off(e){if(e.value&&e.value!==e.defaultValue)ty=1}
document.querySelectorAll('input,textarea,select').forEach(function(e){
 if(f.length>=200)return;
 var t=(e.type||'').toLowerCase();
 if(/^(password|file|hidden|button|submit|reset|image)$/.test(t)){if(t==='password'||t==='file')off(e);return}
 var ac=(e.getAttribute('autocomplete')||'').toLowerCase(),fa=e.form?(e.form.getAttribute('autocomplete')||'').toLowerCase():'';
 if(ac==='off'||fa==='off'||/^(cc-|one-time|new-password|current-password)/.test(ac)){off(e);return}
 var o={s:sel(e)};
 if(t==='checkbox'||t==='radio'){if(e.checked===e.defaultChecked)return;o.c=e.checked}
 else if(e.tagName==='SELECT'){var ch=false,v=[];for(var i=0;i<e.options.length;i++){var op=e.options[i];if(op.selected!==op.defaultSelected)ch=true;if(op.selected)v.push(i)}if(!ch)return;o.i=v}
 else{if(e.value===e.defaultValue)return;o.v=String(e.value).slice(0,MAXV)}
 var n=JSON.stringify(o).length;if(used+n>BUDGET)return;used+=n;f.push(o)});
var sc=[],all=document.querySelectorAll('body *'),lim=Math.min(all.length,4000);
for(var i=0;i<lim&&sc.length<20;i++){var e=all[i];if((e.scrollTop>0||e.scrollLeft>0)&&e.scrollHeight>e.clientHeight)sc.push({s:sel(e),x:Math.round(e.scrollLeft),y:Math.round(e.scrollTop)})}
document.querySelectorAll('[contenteditable]:not([contenteditable=false])').forEach(function(e){if(e.textContent.trim())ty=1});
var hs=null;try{if(history.state!=null){var j=JSON.stringify(history.state);if(j&&j.length<=8192)hs=j}}catch(e){}
return {v:1,url:location.href,sx:Math.round(window.scrollX),sy:Math.round(window.scrollY),sc:sc,f:f,ty:ty,hs:hs,rtc:(typeof window.__dlRtc==='function'?window.__dlRtc():0)}
}catch(e){return null}})()"#;

/// Script that puts a snapshot back (fields once, scroll again after late layout).
pub fn restore_js(snap: &str) -> String {
    let lit = serde_json::to_string(snap).unwrap_or_else(|_| "\"{}\"".into());
    format!(
        r#"(function(S){{try{{
function go(first){{
 if(first)(S.f||[]).forEach(function(o){{try{{var e=document.querySelector(o.s);if(!e)return;var t=(e.type||'').toLowerCase();if(t==='password'||t==='file')return;
  if(o.c!==undefined)e.checked=o.c;else if(o.i){{for(var i=0;i<e.options.length;i++)e.options[i].selected=o.i.indexOf(i)>=0}}else if(o.v!==undefined)e.value=o.v;
  e.dispatchEvent(new Event('input',{{bubbles:true}}));e.dispatchEvent(new Event('change',{{bubbles:true}}))}}catch(x){{}}}});
 (S.sc||[]).forEach(function(o){{try{{var e=document.querySelector(o.s);if(e){{e.scrollLeft=o.x;e.scrollTop=o.y}}}}catch(x){{}}}});
 window.scrollTo({{left:S.sx||0,top:S.sy||0,behavior:'instant'}});
}}
if(S.hs){{try{{history.replaceState(JSON.parse(S.hs),'')}}catch(x){{}}}}
go(true);setTimeout(function(){{go(false)}},300);setTimeout(function(){{go(false)}},1200);
}}catch(x){{}}}})(JSON.parse({lit}))"#
    )
}

/// Document-start script: counts live RTCPeerConnections so a call is never put to sleep.
/// ponytail: top frame only, calls inside iframes are not seen.
pub const INIT_JS: &str = r#"(function(){if(window!==window.top||!window.RTCPeerConnection)return;
var P=window.RTCPeerConnection,live=new Set();
class DLPC extends P{constructor(...a){super(...a);live.add(this);this.addEventListener('connectionstatechange',()=>{if(this.connectionState==='closed')live.delete(this)})}}
window.RTCPeerConnection=DLPC;if(window.webkitRTCPeerConnection)window.webkitRTCPeerConnection=DLPC;
Object.defineProperty(window,'__dlRtc',{value:function(){var n=0;live.forEach(function(p){if(p.connectionState==='connected'||p.connectionState==='connecting')n++});return n}})
})()"#;

// ---------- RAM pressure ----------

/// MB to free: over the cap, or system RAM under 15% free. 0 = fine.
pub fn need_mb(app_mb: f64, cap_mb: Option<u32>, avail_mb: f64, total_mb: f64) -> f64 {
    let over = cap_mb.map_or(0.0, |c| (app_mb - c as f64).max(0.0));
    let low = if total_mb > 0.0 && avail_mb / total_mb < 0.15 {
        total_mb * 0.15 - avail_mb
    } else {
        0.0
    };
    over.max(low)
}

/// Least recently used first, until their memory adds up to `need` (at least one if any).
pub fn pick_lru(cands: &[(String, i64, f64)], need: f64) -> Vec<String> {
    let mut c = cands.to_vec();
    c.sort_by_key(|x| x.1);
    let (mut got, mut out) = (0.0, vec![]);
    for (id, _, mb) in c {
        if got >= need && !out.is_empty() {
            break;
        }
        got += mb;
        out.push(id);
    }
    out
}

/// Wait before the next pressure pass: longer when the last one found nothing to free.
pub fn pressure_wait(freed: usize) -> Duration {
    if freed == 0 {
        PRESSURE_BACKOFF
    } else {
        PRESSURE_EVERY
    }
}

// ---------- thumbnail ----------

/// Decode the picture, scale to at most `width` px wide, JPEG-encode (WIC), return a data URL.
pub fn thumb_data_url(picture: &[u8], width: u32) -> Option<String> {
    use base64::Engine;
    match jpeg_thumb(picture, width) {
        Ok(b) if !b.is_empty() => Some(format!(
            "data:image/jpeg;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(b)
        )),
        Ok(_) => None,
        Err(e) => {
            tracing::warn!("thumbnail encode: {e}");
            None
        }
    }
}

pub fn jpeg_thumb(picture: &[u8], width: u32) -> windows::core::Result<Vec<u8>> {
    use windows::Win32::Graphics::Imaging::*;
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER, STREAM_SEEK_SET};
    use windows::Win32::UI::Shell::SHCreateMemStream;
    // SAFETY: every WIC/COM/Shell call here is a plain FFI call that is sound as used:
    // (1) COM is already initialised on this thread (the UI thread; tao calls OleInitialize
    //     when it creates the window), so CoCreateInstance is valid;
    // (2) SHCreateMemStream copies `picture`, so the stream does not depend on the borrow;
    // (3) out-params (`&mut w`, `&mut h`, `&mut fr`, `&mut pf`) are live locals of the right type;
    // (4) null pointers are passed only where the API documents them as optional;
    // (5) the `windows` crate manages COM refcounts through its smart-pointer wrappers, so no
    //     interface is released twice or used after drop. The stream is read into a bounded
    //     buffer `buf` with its length passed to `Read`.
    unsafe {
        let fac: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let src = SHCreateMemStream(Some(picture)).ok_or_else(windows::core::Error::empty)?;
        let dec =
            fac.CreateDecoderFromStream(&src, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?;
        let frame = dec.GetFrame(0)?;
        let (mut w, mut h) = (0u32, 0u32);
        frame.GetSize(&mut w, &mut h)?;
        if w == 0 || h == 0 {
            return Ok(vec![]);
        }
        let nw = w.min(width);
        let nh = ((h as u64 * nw as u64 / w as u64) as u32).max(1);
        let sc = fac.CreateBitmapScaler()?;
        sc.Initialize(&frame, nw, nh, WICBitmapInterpolationModeFant)?;
        let mem = SHCreateMemStream(None).ok_or_else(windows::core::Error::empty)?;
        let enc = fac.CreateEncoder(&GUID_ContainerFormatJpeg, std::ptr::null())?;
        enc.Initialize(&mem, WICBitmapEncoderNoCache)?;
        let mut fr: Option<IWICBitmapFrameEncode> = None;
        enc.CreateNewFrame(&mut fr, std::ptr::null_mut())?;
        let fr = fr.ok_or_else(windows::core::Error::empty)?;
        fr.Initialize(None)?;
        fr.SetSize(nw, nh)?;
        let mut pf = GUID_WICPixelFormat24bppBGR;
        fr.SetPixelFormat(&mut pf)?;
        fr.WriteSource(&sc, std::ptr::null())?;
        fr.Commit()?;
        enc.Commit()?;
        mem.Seek(0, STREAM_SEEK_SET, None)?;
        let mut out = vec![];
        let mut buf = [0u8; 8192];
        loop {
            let mut n = 0u32;
            mem.Read(buf.as_mut_ptr() as *mut _, buf.len() as u32, Some(&mut n))
                .ok()?;
            if n == 0 {
                break;
            }
            out.extend_from_slice(&buf[..n as usize]);
        }
        Ok(out)
    }
}

/// Remove cache folders (never cookies/storage) of profiles that have no live view. `live` are the
/// loaded profile ids; the "Default" profile (browser UI) is always kept. Returns folders removed.
pub fn clear_dead_caches(root: &Path, live: &[String]) -> usize {
    fn go(p: &Path, depth: usize, live: &[String], n: &mut usize) {
        let Ok(rd) = std::fs::read_dir(p) else { return };
        for e in rd
            .flatten()
            .filter(|e| e.metadata().is_ok_and(|m| m.is_dir()))
        {
            let name = e.file_name().to_string_lossy().into_owned();
            if CACHE_DIRS.contains(&name.as_str()) {
                if std::fs::remove_dir_all(e.path()).is_ok() {
                    *n += 1;
                }
            } else if depth < 8
                && name != "Default"
                && !live
                    .iter()
                    .any(|l| name == *l || name.ends_with(&format!(" {l}")))
            {
                go(&e.path(), depth + 1, live, n);
            }
        }
    }
    let mut n = 0;
    go(&root.join("WebView2"), 0, live, &mut n);
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_snapshots_stay_off_disk_and_orphans_are_purged() {
        let store = Store::memory().unwrap();
        let disk = |id: &str| store.kv_get(&format!("snap:{id}")).unwrap();
        store.kv_set("snap:old", "legacy").unwrap();
        let mut s = Snaps::default();
        s.purge(&store, &["old", "a", "p"]);
        s.put(&store, "a", "A", false);
        s.put(&store, "p", "SECRET", true);
        assert_eq!(disk("a").as_deref(), Some("A"));
        assert_eq!(disk("p"), None);
        assert_eq!(s.get(&store, "p").as_deref(), Some("SECRET"));
        // Next run: the index finds rows of tabs that no longer exist, including the adopted legacy one.
        let mut s2 = Snaps::default();
        s2.purge(&store, &["p"]);
        assert_eq!(disk("a"), None);
        assert_eq!(disk("old"), None);
        // A closed private tab is forgotten.
        s.purge(&store, &[]);
        assert_eq!(s.get(&store, "p"), None);
    }

    #[test]
    fn pressure_backs_off() {
        assert!(pressure_wait(0) > pressure_wait(1));
    }

    #[test]
    fn stages() {
        let s = Duration::from_secs;
        let (bal, max) = ((30, 300), (10, 60));
        assert_eq!(target_stage(s(10), bal), Stage::Normal);
        assert_eq!(target_stage(s(30), bal), Stage::Low);
        assert_eq!(target_stage(s(299), bal), Stage::Low);
        assert_eq!(target_stage(s(300), bal), Stage::Suspended);
        assert_eq!(target_stage(s(59), max), Stage::Low);
        assert_eq!(target_stage(s(60), max), Stage::Suspended);
        // Refused: it runs with less memory for a while, then the pause is tried again, also when the user asked for it
        // and no timer would.
        assert_eq!(after_refusal(Stage::Suspended, false), Stage::Low);
        assert_eq!(after_refusal(Stage::Normal, false), Stage::Normal);
        assert_eq!(after_refusal(Stage::Normal, true), Stage::Suspended);
    }

    #[test]
    fn scan_counts_only_cache_dirs() {
        let d = std::env::temp_dir().join(format!("dl-perf-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let prof = d.join("WebView2/EBWebView/Profile 1");
        std::fs::create_dir_all(prof.join("Cache/Cache_Data")).unwrap();
        std::fs::create_dir_all(prof.join("Local Storage")).unwrap();
        std::fs::write(prof.join("Cache/Cache_Data/f"), vec![0u8; 2 << 20]).unwrap();
        std::fs::write(prof.join("Local Storage/x"), vec![0u8; 5 << 20]).unwrap();
        let mb = cache_size_mb(&d);
        assert!((1.9..2.1).contains(&mb), "{mb}");
        let _ = std::fs::remove_dir_all(&d);
    }

    fn facts() -> Facts {
        Facts {
            state: TabState::Background,
            active: false,
            pinned: false,
            keep_awake: false,
            never_host: false,
            playing: false,
            capturing: false,
            downloading: false,
        }
    }

    #[test]
    fn eligibility_rules() {
        assert_eq!(block_reason(&facts()), None);
        for (f, why) in [
            (
                Facts {
                    pinned: true,
                    ..facts()
                },
                "pinned",
            ),
            (
                Facts {
                    keep_awake: true,
                    ..facts()
                },
                "keep awake",
            ),
            (
                Facts {
                    playing: true,
                    ..facts()
                },
                "playing audio",
            ),
            (
                Facts {
                    downloading: true,
                    ..facts()
                },
                "download in progress",
            ),
            (
                Facts {
                    capturing: true,
                    ..facts()
                },
                "capturing",
            ),
            (
                Facts {
                    never_host: true,
                    ..facts()
                },
                "site on the never-freeze list",
            ),
        ] {
            assert_eq!(block_reason(&f), Some(why));
        }
        for st in [
            TabState::Loading,
            TabState::Active,
            TabState::Idle,
            TabState::Crashed,
        ] {
            assert!(block_reason(&Facts {
                state: st,
                ..facts()
            })
            .is_some());
        }
        assert!(block_reason(&Facts {
            active: true,
            ..facts()
        })
        .is_some());
        assert_eq!(
            block_reason(&Facts {
                state: TabState::Frozen,
                ..facts()
            }),
            None
        );
    }

    #[test]
    fn never_list_matches_subdomains() {
        let l = vec!["example.com".to_string()];
        assert!(is_never("https://example.com/a", &l));
        assert!(is_never("https://www.example.com:8080/", &l));
        assert!(!is_never("https://notexample.com/", &l));
        assert!(!is_never("about:blank", &l));
    }

    #[test]
    fn snapshot_bounds() {
        assert!(snap_parse(r#"{"v":1,"url":"https://a/","f":[],"rtc":0}"#).is_ok());
        assert_eq!(snap_parse(r#"{"v":1,"rtc":1}"#), Err(true), "live call");
        assert_eq!(snap_parse("null"), Err(false));
        assert_eq!(snap_parse(r#"{"v":2}"#), Err(false));
        let big = format!(r#"{{"v":1,"pad":"{}"}}"#, "x".repeat(SNAP_MAX));
        assert_eq!(snap_parse(&big), Err(false), "over the 64 KB cap");
        let edge = format!(r#"{{"v":1,"p":"{}"}}"#, "x".repeat(SNAP_MAX - 14));
        assert_eq!(edge.len(), SNAP_MAX);
        assert!(snap_parse(&edge).is_ok());
        assert!(same_page("https://a/x#1", "https://a/x#2"));
        assert!(!same_page("https://a/x", "https://a/login"));
        assert_eq!(snap_url(r#"{"url":"https://a/"}"#), "https://a/");
    }

    #[test]
    fn restore_script_embeds_snapshot_as_a_string_literal() {
        let js = restore_js(r##"{"v":1,"f":[{"s":"#a","v":"\"+alert(1)+\""}]}"##);
        assert!(js.contains(r#"JSON.parse("{\"v\":1"#), "{js}");
        assert!(
            js.contains(r#"\\\"+alert(1)+\\\""#),
            "quotes stay escaped: {js}"
        );
        // password/file never restored even if a crafted snapshot names them
        assert!(js.contains("t==='password'||t==='file'"));
    }

    #[test]
    fn pressure() {
        assert_eq!(need_mb(1000.0, None, 8000.0, 16000.0), 0.0);
        assert_eq!(need_mb(3000.0, Some(2048), 8000.0, 16000.0), 952.0);
        assert_eq!(
            need_mb(100.0, None, 1600.0, 16000.0),
            800.0,
            "10% free < 15%"
        );
        let c = vec![
            ("new".to_string(), 30, 300.0),
            ("old".to_string(), 10, 100.0),
            ("mid".to_string(), 20, 100.0),
        ];
        assert_eq!(pick_lru(&c, 150.0), ["old", "mid"]);
        assert_eq!(pick_lru(&c, 0.0), ["old"]);
        assert_eq!(pick_lru(&c, 9e9).len(), 3);
        assert!(pick_lru(&[], 5.0).is_empty());
    }

    #[test]
    fn dead_cache_sweep_keeps_live_and_default() {
        let d = std::env::temp_dir().join(format!("dl-dead-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let base = d.join("WebView2/EBWebView");
        for p in ["Default", "Profile s-live000000", "Profile s-dead000000"] {
            std::fs::create_dir_all(base.join(p).join("Cache")).unwrap();
            std::fs::create_dir_all(base.join(p).join("Local Storage")).unwrap();
        }
        let n = clear_dead_caches(&d, &["s-live000000".to_string()]);
        assert_eq!(n, 1);
        assert!(base.join("Default/Cache").exists());
        assert!(base.join("Profile s-live000000/Cache").exists());
        assert!(!base.join("Profile s-dead000000/Cache").exists());
        assert!(base.join("Profile s-dead000000/Local Storage").exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn sharing_has_to_pay() {
        let tabs = |v: &[(&str, &str)]| -> Vec<(String, String)> {
            v.iter()
                .map(|(a, b)| (a.to_string(), b.to_string()))
                .collect()
        };
        let two = tabs(&[("a.com", "main"), ("a.com", "main"), ("b.com", "main")]);
        assert!(!worth_sharing(&two, 16_000.0, 8_000.0));
        assert!(worth_sharing(&two, 8_100.0, 6_000.0), "a small computer");
        assert!(worth_sharing(&two, 16_000.0, 3_000.0), "little is free");
        let four = tabs(&[("a.com", "main"); 4]);
        assert!(worth_sharing(&four, 32_000.0, 20_000.0));
        // Sessions never share, so there is nothing to win.
        let apart = tabs(&[
            ("a.com", "1"),
            ("a.com", "2"),
            ("a.com", "3"),
            ("a.com", "4"),
        ]);
        assert!(!worth_sharing(&apart, 8_000.0, 1_000.0));
        assert!(!worth_sharing(&[], 0.0, 0.0));
    }

    #[test]
    fn typed_text_is_seen_in_a_snapshot() {
        assert!(!snap_typed(r#"{"v":1,"f":[],"ty":0}"#));
        assert!(snap_typed(r#"{"v":1,"f":[],"ty":1}"#));
        assert!(snap_typed(r##"{"v":1,"f":[{"s":"#a","v":"x"}]}"##));
        assert!(snap_typed("damaged"), "when in doubt the page stays");
    }
}
