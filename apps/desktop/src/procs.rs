//! Process sampler for the task manager (docs/MEMORY.md). Native sampling (Toolhelp, private working
//! set, CPU times) runs off the UI thread; the WebView2 renderer -> tab mapping needs the UI thread
//! and lives in `app/perfcmd.rs`. Row building and the `end_process` allow-list are pure and tested.
use crate::{ipc::is_chrome_origin, Ev};
use serde::Serialize;
use std::{
    cell::RefCell,
    collections::HashMap,
    rc::Rc,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc, Mutex, OnceLock,
    },
    time::{Duration, Instant},
};
use tao::event_loop::EventLoopProxy;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::*;
use windows::Win32::Foundation::{CloseHandle, FILETIME};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::ProcessStatus::{
    GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX2,
};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetProcessTimes, OpenProcess, TerminateProcess, WaitForSingleObject,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
};
use windows_core::Interface;
use wry::{WebView, WebViewExtWindows};

// COREWEBVIEW2_PROCESS_KIND values.
pub const K_BROWSER: i32 = 0;
pub const K_RENDERER: i32 = 1;
pub const K_GPU: i32 = 4;

#[derive(Clone, Debug)]
pub struct Proc {
    pub pid: u32,
    pub ppid: u32,
    pub mem_mb: f64,
    pub cpu: f64,
}

/// One native sample: Flux itself plus every descendant process.
#[derive(Clone, Debug)]
pub struct Sample {
    pub at_ms: i64,
    pub total_mb: f64,
    pub avail_mb: f64,
    pub me: u32,
    pub procs: Vec<Proc>,
}

/// What WebView2 says about one process (UI thread query).
#[derive(Clone, Debug, Default)]
pub struct ProcInfo {
    pub pid: u32,
    pub kind: i32,
    /// Tabs whose main frame lives in this process.
    pub tabs: Vec<String>,
    /// Hosts the browser chrome UI.
    pub chrome: bool,
    /// Hosts a chrome-extension:// page.
    pub ext: bool,
}

#[derive(Serialize, Clone, Copy, Debug)]
pub struct Sys {
    pub total_mb: f64,
    pub avail_mb: f64,
}

#[derive(Serialize, Clone, Debug)]
pub struct Row {
    pub kind: &'static str,
    pub pid: u32,
    pub mem_mb: f64,
    pub cpu: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tab_ids: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
}

pub struct TabInfo {
    pub id: String,
    pub title: String,
    pub state: String,
}

fn r1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

/// Group processes into task-manager rows. The browser row folds in this process, the WebView2
/// browser process(es) and the chrome UI renderer. Returns the rows and the pids that must never
/// be ended (every browser-row pid). Renderers are never given per-tab numbers they do not have:
/// a renderer hosting several tabs is one row listing all of them.
pub fn build_rows(s: &Sample, map: &[ProcInfo], tabs: &[TabInfo]) -> (Vec<Row>, Vec<u32>) {
    let mut browser = Row {
        kind: "browser",
        pid: s.me,
        mem_mb: 0.0,
        cpu: 0.0,
        tab_ids: None,
        title: None,
        state: None,
    };
    let mut protected = vec![s.me];
    let mut rows = vec![];
    for p in &s.procs {
        let i = map.iter().find(|m| m.pid == p.pid);
        // The WebView2 browser process is a direct child of ours (also when the query is unavailable).
        if p.pid == s.me || p.ppid == s.me || i.is_some_and(|i| i.kind == K_BROWSER || i.chrome) {
            browser.mem_mb += p.mem_mb;
            browser.cpu += p.cpu;
            if p.pid != s.me {
                protected.push(p.pid);
            }
            continue;
        }
        let (kind, tab_ids, title) = match i {
            Some(i) if i.kind == K_GPU => ("gpu", None, None),
            Some(i) if i.kind == K_RENDERER && !i.tabs.is_empty() => {
                ("tab", Some(i.tabs.clone()), None)
            }
            Some(i) if i.ext => ("extension", None, Some("Extension".to_string())),
            Some(i) if i.kind == K_RENDERER => ("utility", None, Some("Subframe renderer".into())),
            _ => ("utility", None, None),
        };
        let first = tab_ids
            .as_ref()
            .and_then(|ids| tabs.iter().find(|t| t.id == ids[0]));
        rows.push(Row {
            kind,
            pid: p.pid,
            mem_mb: r1(p.mem_mb),
            cpu: r1(p.cpu),
            title: first.map(|t| t.title.clone()).or(title),
            state: first.map(|t| t.state.clone()),
            tab_ids,
        });
    }
    browser.mem_mb = r1(browser.mem_mb);
    browser.cpu = r1(browser.cpu);
    rows.insert(0, browser);
    (rows, protected)
}

/// `end_process` allow-list: only a process of our own tree, never a protected (browser) one.
pub fn pid_allowed(pid: u32, tree: &[u32], protected: &[u32]) -> bool {
    pid != 0 && tree.contains(&pid) && !protected.contains(&pid)
}

/// Descendants of `root` (not including it) from (pid, parent pid) pairs.
pub fn descendants(all: &[(u32, u32)], root: u32) -> Vec<u32> {
    let mut tree = vec![root];
    let mut i = 0;
    while i < tree.len() {
        let parent = tree[i];
        for &(pid, ppid) in all {
            if ppid == parent && !tree.contains(&pid) {
                tree.push(pid);
            }
        }
        i += 1;
    }
    tree.remove(0);
    tree
}

/// (pid, parent pid) of every WebView2 process. Programs a person opened from Flux (a downloaded installer)
/// are its children too, but not part of it.
fn all_procs() -> Vec<(u32, u32)> {
    let mut v = vec![];
    each_proc(|e, name| {
        if name.eq_ignore_ascii_case("msedgewebview2.exe") {
            v.push((e.th32ProcessID, e.th32ParentProcessID));
        }
    });
    v
}

/// File name of every running program, by process id.
pub fn names() -> HashMap<u32, String> {
    let mut v = HashMap::new();
    each_proc(|e, name| {
        v.insert(e.th32ProcessID, name);
    });
    v
}

fn each_proc(mut f: impl FnMut(&PROCESSENTRY32W, String)) {
    // SAFETY: the snapshot handle is created here and owned by this function. It is used only after
    // the `Ok` check (the let-else returns before any handle exists) and closed once on the success path.
    // `PROCESSENTRY32W` is a local with `dwSize` set as the API requires, and `&mut e` is a valid
    // out-pointer for each call.
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return;
        };
        let mut e = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut ok = Process32FirstW(snap, &mut e).is_ok();
        while ok {
            let end = e.szExeFile.iter().position(|c| *c == 0).unwrap_or(0);
            let name = String::from_utf16_lossy(&e.szExeFile[..end]);
            f(&e, name);
            ok = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
    }
}

/// Fresh list of our descendant pids (checked again right before ending one).
pub fn tree_pids() -> Vec<u32> {
    descendants(&all_procs(), std::process::id())
}

/// Private working set in MB (falls back to the working set on old Windows).
pub(crate) fn mem_mb(h: windows::Win32::Foundation::HANDLE) -> Option<f64> {
    // SAFETY: `h` is a process handle borrowed from the caller (`sample`), which owns and closes it; this
    // function does not close it. `c` is a local whose `cb` is set to its own size, so the API writes
    // within it. The pointer cast to `PROCESS_MEMORY_COUNTERS` is the documented pattern for
    // `_EX`/`_EX2` structs, whose leading fields match that layout; `cb` tells the API the real size.
    unsafe {
        let mut c = PROCESS_MEMORY_COUNTERS_EX2 {
            cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32,
            ..Default::default()
        };
        let p = &mut c as *mut _ as *mut PROCESS_MEMORY_COUNTERS;
        if GetProcessMemoryInfo(h, p, c.cb).is_ok() && c.PrivateWorkingSetSize > 0 {
            return Some(c.PrivateWorkingSetSize as f64 / 1_048_576.0);
        }
        let mut c = PROCESS_MEMORY_COUNTERS::default();
        let cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        GetProcessMemoryInfo(h, &mut c, cb).ok()?;
        Some(c.WorkingSetSize as f64 / 1_048_576.0)
    }
}

/// When the process began. With the id it names one process for good; an id alone is used again.
fn born(h: windows::Win32::Foundation::HANDLE) -> Option<u64> {
    let z = FILETIME::default();
    let (mut c, mut e, mut k, mut u) = (z, z, z, z);
    // SAFETY: `h` is a live handle of the caller; the four locals are valid out-pointers.
    unsafe { GetProcessTimes(h, &mut c, &mut e, &mut k, &mut u) }.ok()?;
    Some(((c.dwHighDateTime as u64) << 32) | c.dwLowDateTime as u64)
}

/// Engine processes that had not ended when Flux did, one `id began` per line.
const LEFT: &str = "engine.left";

/// Before Flux ends: write down which of its engine processes still run.
pub fn note_left(root: &std::path::Path, pids: &[u32]) {
    let line = |&pid: &u32| {
        // SAFETY: the handle is owned here, only asked for its times, and closed once.
        let began = unsafe {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
            let b = born(h);
            let _ = CloseHandle(h);
            b?
        };
        Some(format!("{pid} {began}\n"))
    };
    let text: String = pids.iter().filter_map(line).collect();
    if let Err(e) = std::fs::write(root.join(LEFT), text) {
        tracing::warn!("leftover engine not noted: {e}");
    }
}

/// A new engine that meets a half-closed one can wait for it for ever, and Flux with it. So give what the last Flux
/// left `patience`, then end it. Only with the lock of the data folder held.
pub fn end_left(root: &std::path::Path, patience: Duration) {
    let file = root.join(LEFT);
    let Ok(text) = std::fs::read_to_string(&file) else {
        return;
    };
    let _ = std::fs::remove_file(&file);
    let end = Instant::now() + patience;
    let left = text.lines().filter_map(|l| {
        let (pid, began) = l.split_once(' ')?;
        Some((pid.parse::<u32>().ok()?, began.parse::<u64>().ok()?))
    });
    for (pid, began) in left {
        let access = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE | PROCESS_TERMINATE;
        // SAFETY: the handle is owned here and closed once. It keeps naming the same process, and that one is only
        // ended if it began when the noted one did.
        unsafe {
            let Ok(h) = OpenProcess(access, false, pid) else {
                continue; // it has ended
            };
            if born(h) == Some(began) {
                let ms = end.saturating_duration_since(Instant::now()).as_millis() as u32;
                if WaitForSingleObject(h, ms).0 != 0 {
                    let r = TerminateProcess(h, 1);
                    WaitForSingleObject(h, 3000);
                    tracing::warn!(
                        "an engine process of the last run is still there; told to end: {r:?}"
                    );
                }
            }
            let _ = CloseHandle(h);
        }
    }
}

/// While Flux closes: the engine gets `after`, then its processes are ended, so that no call waits for them for ever.
/// Dropping the answer calls it off.
pub fn limit_engine(after: Duration) -> mpsc::Sender<()> {
    let (tx, rx) = mpsc::channel::<()>();
    std::thread::spawn(move || {
        if rx.recv_timeout(after) != Err(mpsc::RecvTimeoutError::Timeout) {
            return;
        }
        let n = end_engine();
        tracing::warn!("the engine did not close in time: {n} process(es) told to end");
    });
    tx
}

/// End every engine process below this one.
fn end_engine() -> usize {
    let names = names();
    // SAFETY: a pseudo handle of this process, which needs no closing.
    let own = born(unsafe { GetCurrentProcess() });
    let ours = |pid: &u32| {
        names
            .get(pid)
            .is_some_and(|n| n.eq_ignore_ascii_case("msedgewebview2.exe"))
    };
    let end = |pid: u32| {
        // SAFETY: the handle is owned here and closed once. It keeps naming the same process, and that one is only
        // ended if it began after Flux: an older one is a child of a program that had our id before.
        unsafe {
            let access = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE;
            let Ok(h) = OpenProcess(access, false, pid) else {
                return false; // it has ended
            };
            let r = born(h) >= own && TerminateProcess(h, 1).is_ok();
            let _ = CloseHandle(h);
            r
        }
    };
    let tree = tree_pids();
    tree.into_iter().filter(ours).filter(|&p| end(p)).count()
}

fn cpu_100ns(h: windows::Win32::Foundation::HANDLE) -> Option<u64> {
    // SAFETY: `h` is a process handle borrowed from the caller, which owns and closes it. The four
    // `FILETIME` values are locals passed as valid `&mut` out-pointers, and the call only writes to them.
    unsafe {
        let z = FILETIME::default();
        let (mut c, mut e, mut k, mut u) = (z, z, z, z);
        GetProcessTimes(h, &mut c, &mut e, &mut k, &mut u).ok()?;
        let q = |f: FILETIME| ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64;
        Some(q(k) + q(u))
    }
}

/// One sample. `prev` holds the last CPU times per pid (CPU % = share of all cores since then).
pub fn sample(prev: &mut HashMap<u32, (u64, Instant)>) -> Sample {
    let me = std::process::id();
    let all = all_procs();
    let ppids = ppid_map(&all);
    let mut pids = vec![me];
    pids.extend(descendants(&all, me));
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get()) as f64;
    let now = Instant::now();
    let mut procs = vec![];
    for pid in pids {
        // SAFETY: on `Ok`, `h` is a new handle owned by this loop iteration. It is passed to the borrowing
        // helpers above and closed exactly once below. The `else` branch returns no handle.
        let Ok(h) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }) else {
            continue;
        };
        let mem = mem_mb(h).unwrap_or(0.0);
        let cpu = cpu_100ns(h).map_or(0.0, |t| {
            let r = prev.get(&pid).map_or(0.0, |&(t0, at)| {
                let wall = now.duration_since(at).as_secs_f64() * 1e7; // 100 ns units
                if wall > 0.0 {
                    (t.saturating_sub(t0) as f64 / wall / cores * 100.0).min(100.0)
                } else {
                    0.0
                }
            });
            prev.insert(pid, (t, now));
            r
        });
        // SAFETY: `h` came from a successful `OpenProcess` above and has not been closed. This is its only
        // close, and it is not used after this point.
        unsafe {
            let _ = CloseHandle(h);
        }
        let ppid = ppids.get(&pid).copied().unwrap_or(0);
        procs.push(Proc {
            pid,
            ppid,
            mem_mb: mem,
            cpu,
        });
    }
    prev.retain(|pid, _| procs.iter().any(|p| p.pid == *pid));
    let (total_mb, avail_mb) = memory();
    Sample {
        at_ms: crate::model::now_ms(),
        total_mb,
        avail_mb,
        me,
        procs,
    }
}

/// Memory of this computer in MB: all, and what is free. Zero if Windows does not say.
pub fn memory() -> (f64, f64) {
    let mut ms = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    // SAFETY: `ms` is a local with `dwLength` set to its size, as the API requires, and `&mut ms` is a
    // valid out-pointer. No handle is involved. On failure the zeroed fields are harmless.
    let _ = unsafe { GlobalMemoryStatusEx(&mut ms) };
    let mb = |n: u64| n as f64 / 1_048_576.0;
    (mb(ms.ullTotalPhys), mb(ms.ullAvailPhys))
}

enum Msg {
    /// Task manager opened: sample until the flag is set.
    Run(Arc<AtomicBool>),
    /// One sample now (saver, task manager closed).
    Once,
}

static WORKER: OnceLock<Mutex<mpsc::Sender<Msg>>> = OnceLock::new();
static FOCUSED: AtomicBool = AtomicBool::new(true);

/// Sampling period while the task manager is open: slower when the window is unfocused.
fn period(focused: bool) -> Duration {
    Duration::from_secs(if focused { 2 } else { 6 })
}

/// The window gained or lost focus (slows the task-manager sampler while in the background).
pub fn set_focused(f: bool) {
    FOCUSED.store(f, Ordering::Relaxed);
}

/// pid -> parent pid lookup (O(1) per process instead of a scan of the snapshot).
fn ppid_map(all: &[(u32, u32)]) -> HashMap<u32, u32> {
    all.iter().copied().collect()
}

/// Send to the single long-lived sampler thread, starting it on first use.
fn send(proxy: &EventLoopProxy<Ev>, m: Msg) {
    let w = WORKER.get_or_init(|| {
        let (tx, rx) = mpsc::channel();
        let proxy = proxy.clone();
        std::thread::spawn(move || {
            let mut prev = HashMap::new();
            let mut run: Option<Arc<AtomicBool>> = None;
            loop {
                let m = match &run {
                    Some(_) => rx.recv_timeout(period(FOCUSED.load(Ordering::Relaxed))),
                    None => rx.recv().map_err(|_| mpsc::RecvTimeoutError::Disconnected),
                };
                match m {
                    Ok(Msg::Run(f)) => run = Some(f),
                    Ok(Msg::Once) => {}
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                    Err(_) => return,
                }
                if run.as_ref().is_some_and(|f| f.load(Ordering::Relaxed)) {
                    run = None;
                    continue;
                }
                let ev = Ev::Sample(Box::new(sample(&mut prev)));
                if proxy.send_event(ev).is_err() {
                    return;
                }
            }
        });
        Mutex::new(tx)
    });
    if let Ok(tx) = w.lock() {
        let _ = tx.send(m);
    }
}

/// Sample periodically (see `period`) on the shared worker until `stop` is set.
pub fn start(proxy: EventLoopProxy<Ev>, stop: Arc<AtomicBool>) {
    send(&proxy, Msg::Run(stop));
}

/// One sample, for the saver when the task manager is closed.
pub fn once(proxy: EventLoopProxy<Ev>) {
    send(&proxy, Msg::Once);
}

/// TerminateProcess. The caller has already checked `pid_allowed`.
pub fn terminate(pid: u32) -> std::result::Result<(), String> {
    // SAFETY: `h` is a new handle owned by this function. `?` returns before any handle exists on
    // failure, and the handle is closed once after `TerminateProcess` on every later path. The
    // `PROCESS_TERMINATE` right was requested for this handle only.
    unsafe {
        let h = OpenProcess(PROCESS_TERMINATE, false, pid).map_err(|e| e.to_string())?;
        let r = TerminateProcess(h, 1).map_err(|e| e.to_string());
        let _ = CloseHandle(h);
        r
    }
}

/// `name`, or `stem (n).ext` for the first n >= 1 that `exists` does not report as taken.
fn unique_name(name: &str, exists: impl Fn(&str) -> bool) -> String {
    if !exists(name) {
        return name.to_string();
    }
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > 0 => name.split_at(i),
        _ => (name, ""),
    };
    (1..)
        .map(|n| format!("{stem} ({n}){ext}"))
        .find(|c| !exists(c))
        .unwrap()
}

/// Extension id of a Web Store package file name `<32 letters a-p>_<version>.crx`.
fn crx_id(name: &str) -> Option<String> {
    // The store serves the blob as `EIMADPB..._4_9_135_0.crx` (upper case): match case-insensitively.
    let name = name.to_ascii_lowercase();
    let stem = name.strip_suffix(".crx")?;
    let (id, ver) = stem.split_once('_')?;
    let ok = id.len() == 32
        && id.bytes().all(|b| (b'a'..=b'p').contains(&b))
        && !ver.is_empty()
        && ver.bytes().all(|b| b.is_ascii_digit() || b == b'_');
    ok.then(|| id.to_string())
}

/// Per page view: the document-start WebRTC counter and a download tracker (an open download keeps
/// its tab awake). Best effort.
pub fn hook_view(view: &WebView, tab: &str, private: bool, proxy: &EventLoopProxy<Ev>) {
    // SAFETY: WebView2 COM calls on the WebView owned by `view`, which the caller keeps alive for this
    // call. The COM interface pointers are released by their wrappers on drop. The boxed handlers
    // capture only owned values (cloned proxy, `String`, `AtomicBool`), not borrows. Each `token` or
    // `tk` out-param is a local valid for its call. The `args`/`op` pointers are used only inside the
    // handler that WebView2 invokes for them. Callers run on the UI thread (see `perfcmd.rs`).
    unsafe {
        let wv = view.webview();
        let _ = wv.AddScriptToExecuteOnDocumentCreated(
            &windows::core::HSTRING::from(crate::perf::INIT_JS),
            &AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(|_, _| Ok(()))),
        );
        if let Ok(w27) = wv.cast::<ICoreWebView2_27>() {
            let (p, t, mut k) = (proxy.clone(), tab.to_string(), 0i64);
            let _ = w27.add_ScreenCaptureStarting(
                &ScreenCaptureStartingEventHandler::create(Box::new(move |_, _| {
                    let _ = p.send_event(Ev::Records(t.clone()));
                    Ok(())
                })),
                &mut k,
            );
        }
        let Ok(w4) = wv.cast::<ICoreWebView2_4>() else {
            return;
        };
        let (p, t) = (proxy.clone(), tab.to_string());
        let mut token = 0i64;
        let _ = w4.add_DownloadStarting(
            &DownloadStartingEventHandler::create(Box::new(move |page, args| {
                let Some(args) = args else { return Ok(()) };
                let Ok(op) = args.DownloadOperation() else {
                    return Ok(());
                };
                let mut cur = windows::core::PWSTR::null();
                let name = args
                    .ResultFilePath(&mut cur)
                    .ok()
                    .map(|_| take_pwstr(cur))
                    .and_then(|p| {
                        std::path::Path::new(&p)
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                    })
                    .unwrap_or_else(|| "download".into());
                // Web Store "Add to Chrome" fetches <id>_<version>.crx in the page, which fails here
                // (reason 12): cancel it and install through our own downloader instead. Only for the store's own
                // pages: another site must not be able to open the install dialog.
                let store = || {
                    let mut u = windows::core::PWSTR::null();
                    page.as_ref().is_some_and(|w| w.Source(&mut u).is_ok())
                        && crate::ext::is_store_page(&take_pwstr(u))
                };
                if let Some(id) = crx_id(&name).filter(|_| store()) {
                    let _ = args.SetCancel(true);
                    let _ = p.send_event(Ev::ExtStore(id));
                    return Ok(());
                }
                let dir = dirs::download_dir().or_else(|| {
                    std::env::var_os("USERPROFILE")
                        .map(|u| std::path::PathBuf::from(u).join("Downloads"))
                });
                let dest = dir.and_then(|d| {
                    std::fs::create_dir_all(&d).ok()?;
                    let taken = |n: &str| {
                        let p = d.join(n);
                        p.exists() || crate::downloads::writing_to(&p)
                    };
                    Some(d.join(unique_name(&name, taken)))
                });
                if let Some(dest) = &dest {
                    let w = windows::core::HSTRING::from(dest.as_os_str());
                    let _ = args.SetResultFilePath(&w);
                    let _ = args.SetHandled(true);
                }
                let path = dest.unwrap_or_else(|| name.into());
                crate::downloads::begin(op, path, &t, private, &p);
                Ok(())
            })),
            &mut token,
        );
    }
}

/// Ask every distinct WebView2 environment (one view each) which processes it runs and which frames
/// live in them. `tab_frames` = (tab id, main frame id). `done` gets one entry per process.
/// UI thread only; `done` runs on the UI thread too.
pub fn query(
    views: &[&WebView],
    tab_frames: Vec<(String, u32)>,
    done: impl FnOnce(Vec<ProcInfo>) + 'static,
) {
    let left = Rc::new(RefCell::new((views.len(), vec![])));
    let done = Rc::new(RefCell::new(Some(done)));
    let frames = Rc::new(tab_frames);
    if views.is_empty() {
        if let Some(d) = done.borrow_mut().take() {
            d(vec![]);
        }
        return;
    }
    let finish = {
        let (left, done) = (left.clone(), done.clone());
        Rc::new(move || {
            let mut l = left.borrow_mut();
            l.0 = l.0.saturating_sub(1);
            if l.0 == 0
                && let Some(d) = done.borrow_mut().take()
            {
                d(std::mem::take(&mut l.1));
            }
        })
    };
    for v in views {
        let (left2, frames2, fin) = (left.clone(), frames.clone(), finish.clone());
        let fin2 = finish.clone();
        // SAFETY: `v` is a live view borrowed for this call. The completion handler captures `Rc`s, which
        // is sound only because WebView2 invokes it on this same UI thread. `coll` is valid only inside the
        // callback, and `read_infos` finishes using it before the callback returns. A failed `started`
        // result means no callback will run, so `fin2` balances the count.
        let started = unsafe {
            v.environment()
                .cast::<ICoreWebView2Environment13>()
                .and_then(|e| {
                    e.GetProcessExtendedInfos(&GetProcessExtendedInfosCompletedHandler::create(
                        Box::new(move |hr, coll| {
                            if let (Ok(()), Some(c)) = (hr, coll)
                                && let Ok(v) = read_infos(&c, &frames2)
                            {
                                left2.borrow_mut().1.extend(v);
                            }
                            fin();
                            Ok(())
                        }),
                    ))
                })
        };
        if started.is_err() {
            fin2();
        }
    }
}

// SAFETY (caller contract): `c` must be the live collection passed to a `GetProcessExtendedInfos`
// completion callback on the UI thread. It must not be stored or used after that callback returns.
// `tab_frames` is a plain slice that the function only reads.
unsafe fn read_infos(
    c: &ICoreWebView2ProcessExtendedInfoCollection,
    tab_frames: &[(String, u32)],
) -> windows_core::Result<Vec<ProcInfo>> {
    unsafe {
        let mut out = vec![];
        let mut n = 0u32;
        c.Count(&mut n)?;
        for i in 0..n {
            let e = c.GetValueAtIndex(i)?;
            let pi = e.ProcessInfo()?;
            let (mut pid, mut kind) = (0i32, COREWEBVIEW2_PROCESS_KIND(0));
            pi.ProcessId(&mut pid)?;
            pi.Kind(&mut kind)?;
            let mut info = ProcInfo {
                pid: pid as u32,
                kind: kind.0,
                ..Default::default()
            };
            // The collection must outlive its iterator (WebView2 does not ref-count it for us).
            let fr = e.AssociatedFrameInfos();
            if let Ok(it) = fr
                .as_ref()
                .map_err(|e| e.clone())
                .and_then(|f| f.GetIterator())
            {
                loop {
                    let mut has = windows_core::BOOL(0);
                    if it.HasCurrent(&mut has).is_err() || !has.as_bool() {
                        break;
                    }
                    if let Ok(fi) = it.GetCurrent() {
                        let mut s = windows::core::PWSTR::null();
                        if fi.Source(&mut s).is_ok() {
                            let src = take_pwstr(s);
                            info.chrome |= is_chrome_origin(&src);
                            info.ext |= src.starts_with("chrome-extension://");
                        }
                        let mut fid = 0u32;
                        if fi
                            .cast::<ICoreWebView2FrameInfo2>()
                            .and_then(|f2| f2.FrameId(&mut fid))
                            .is_ok()
                            && let Some((t, _)) = tab_frames.iter().find(|(_, f)| *f == fid)
                            && !info.tabs.contains(t)
                        {
                            info.tabs.push(t.clone());
                        }
                    }
                    let mut more = windows_core::BOOL(0);
                    if it.MoveNext(&mut more).is_err() {
                        break;
                    }
                }
            }
            out.push(info);
        }
        Ok(out)
    }
}

/// Main frame id of a page view (ICoreWebView2_20), if the runtime has it.
pub fn main_frame_id(view: &WebView) -> Option<u32> {
    // SAFETY: `view` is borrowed and keeps the WebView alive. `cast` performs a `QueryInterface` and
    // returns an owned interface, released on drop. `id` is a local out-pointer for `FrameId`.
    unsafe {
        let w = view.webview().cast::<ICoreWebView2_20>().ok()?;
        let mut id = 0u32;
        w.FrameId(&mut id).ok()?;
        Some(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only the very process that was noted is ended, never another one that got its number.
    #[test]
    fn a_left_engine_is_ended_and_nothing_else() {
        let dir = std::env::temp_dir().join(format!("flux-left-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut c = std::process::Command::new("ping")
            .args(["-n", "60", "127.0.0.1"])
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let patience = Duration::from_millis(200);
        end_left(&dir, patience); // nothing noted
        note_left(&dir, &[c.id()]);
        let noted = std::fs::read_to_string(dir.join(LEFT)).unwrap();
        std::fs::write(dir.join(LEFT), format!("{} 7\nnonsense\n", c.id())).unwrap();
        end_left(&dir, patience);
        assert!(c.try_wait().unwrap().is_none(), "another process");
        std::fs::write(dir.join(LEFT), noted).unwrap();
        end_left(&dir, patience);
        let ended = c.try_wait().unwrap().is_some();
        let _ = c.kill();
        assert!(ended && !dir.join(LEFT).exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn unique_name_never_overwrites() {
        let taken = ["a.txt", "a (1).txt", "noext", "b.tar.gz"];
        let ex = |n: &str| taken.contains(&n);
        assert_eq!(unique_name("free.txt", ex), "free.txt");
        assert_eq!(unique_name("a.txt", ex), "a (2).txt");
        assert_eq!(unique_name("noext", ex), "noext (1)");
        assert_eq!(unique_name("b.tar.gz", ex), "b.tar (1).gz");
    }

    #[test]
    fn crx_id_accepts_store_file_names() {
        let id = "eimadpbcbfnmbkopoojfekhnkhdbieeh";
        let want = Some(id.to_string());
        assert_eq!(crx_id(&format!("{id}_4_9_135_0.crx")), want);
        // the real store serves the blob with an upper-case name
        assert_eq!(
            crx_id(&format!("{}_4_9_135_0.crx", id.to_uppercase())),
            want
        );
        assert_eq!(crx_id("report.crx"), None);
        assert_eq!(crx_id(&format!("{id}_x.crx")), None);
        assert_eq!(crx_id("EIMADPBCBFNMBKOPOOJFEKHNKHDBIEEZ_1_0.crx"), None);
    }

    fn p(pid: u32, ppid: u32, mem: f64) -> Proc {
        Proc {
            pid,
            ppid,
            mem_mb: mem,
            cpu: 1.0,
        }
    }

    #[test]
    fn ppid_lookup_matches_scan() {
        let all = [(10, 1), (11, 10), (12, 11), (13, 10), (20, 2)];
        let m = ppid_map(&all);
        for pid in [10, 11, 12, 13, 20, 99] {
            let scan = all.iter().find(|a| a.0 == pid).map_or(0, |a| a.1);
            assert_eq!(m.get(&pid).copied().unwrap_or(0), scan);
        }
    }

    #[test]
    fn unfocused_samples_slower() {
        assert!(period(false) > period(true));
    }

    #[test]
    fn tree_walk() {
        let all = [(10, 1), (11, 10), (12, 11), (13, 10), (20, 2)];
        let mut t = descendants(&all, 10);
        t.sort();
        assert_eq!(t, [11, 12, 13]);
        assert!(descendants(&all, 99).is_empty());
    }

    #[test]
    fn pid_allow_list() {
        let tree = [11, 12, 13];
        let prot = [11];
        assert!(pid_allowed(12, &tree, &prot));
        assert!(!pid_allowed(11, &tree, &prot), "browser process");
        assert!(!pid_allowed(20, &tree, &prot), "not ours");
        assert!(!pid_allowed(10, &tree, &prot), "ourselves");
        assert!(!pid_allowed(0, &[0], &[]));
    }

    #[test]
    fn rows_group_processes() {
        let s = Sample {
            at_ms: 0,
            total_mb: 16000.0,
            avail_mb: 8000.0,
            me: 10,
            procs: vec![
                p(10, 1, 50.0),
                p(11, 10, 100.0), // webview2 browser process
                p(12, 11, 70.0),  // chrome UI renderer
                p(13, 11, 200.0), // tab renderer, shared by a and b
                p(14, 11, 150.0), // gpu
                p(15, 11, 90.0),  // tab renderer c
                p(16, 11, 30.0),  // unknown utility
            ],
        };
        let map = vec![
            ProcInfo {
                pid: 11,
                kind: K_BROWSER,
                ..Default::default()
            },
            ProcInfo {
                pid: 12,
                kind: K_RENDERER,
                chrome: true,
                ..Default::default()
            },
            ProcInfo {
                pid: 13,
                kind: K_RENDERER,
                tabs: vec!["a".into(), "b".into()],
                ..Default::default()
            },
            ProcInfo {
                pid: 14,
                kind: K_GPU,
                ..Default::default()
            },
            ProcInfo {
                pid: 15,
                kind: K_RENDERER,
                tabs: vec!["c".into()],
                ..Default::default()
            },
        ];
        let tabs: Vec<TabInfo> = ["a", "b", "c"]
            .iter()
            .map(|i| TabInfo {
                id: i.to_string(),
                title: format!("T{i}"),
                state: "background".into(),
            })
            .collect();
        let (rows, prot) = build_rows(&s, &map, &tabs);
        assert_eq!(rows[0].kind, "browser");
        assert_eq!(rows[0].mem_mb, 220.0);
        assert_eq!(rows[0].pid, 10);
        let mut prot2 = prot.clone();
        prot2.sort();
        assert_eq!(prot2, [10, 11, 12]);
        let kinds: Vec<_> = rows.iter().map(|r| (r.kind, r.pid)).collect();
        assert_eq!(
            kinds,
            [
                ("browser", 10),
                ("tab", 13),
                ("gpu", 14),
                ("tab", 15),
                ("utility", 16)
            ]
        );
        assert_eq!(
            rows[1].tab_ids.as_ref().unwrap().len(),
            2,
            "shared renderer"
        );
        assert_eq!(rows[1].mem_mb, 200.0);
        assert_eq!(rows[1].title.as_deref(), Some("Ta"));
        // query unavailable: still a browser row plus plain rows
        let (rows, _) = build_rows(&s, &[], &tabs);
        assert_eq!(rows[0].mem_mb, 150.0);
        assert!(rows[1..].iter().all(|r| r.kind == "utility"));
    }
}
