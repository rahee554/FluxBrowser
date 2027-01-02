//! Downloads of this run: names, progress and the actions behind the downloads panel. WebView2 raises
//! every event on the UI thread and the app reads the list there too, so it lives in a thread-local
//! (the COM operation is not `Send`). Nothing is written to disk: the list ends with the app.
use crate::{model::now_ms, Ev};
use serde::{Deserialize, Serialize};
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::time::{Duration, Instant};
use tao::event_loop::EventLoopProxy;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::{take_pwstr, BytesReceivedChangedEventHandler, StateChangedEventHandler};

const MAX: usize = 100;
/// Progress reaches the UI at most this often.
const PROGRESS_EVERY: Duration = Duration::from_millis(250);

#[derive(Deserialize, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Open,
    Show,
    Pause,
    Resume,
    Cancel,
    Remove,
}

#[derive(Serialize, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    InProgress,
    Paused,
    Completed,
    Cancelled,
    Failed,
}

impl Phase {
    fn ended(self) -> bool {
        !matches!(self, Self::InProgress | Self::Paused)
    }
}

#[derive(Serialize, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum What {
    File,
    /// An extension package on its way to the review dialog. It leaves the list once it is there.
    Extension,
}

/// What the UI sees. The full path stays in Rust.
#[derive(Serialize, Debug, Clone)]
pub struct View {
    pub id: u32,
    pub kind: What,
    pub name: String,
    pub host: String,
    pub received: i64,
    pub total: Option<i64>,
    pub state: Phase,
    pub at: i64,
}

struct Item {
    view: View,
    path: PathBuf,
    tab: String,
    op: Option<ICoreWebView2DownloadOperation>,
    private: bool,
    /// Extension packages are fetched by our own code: this stops it.
    stop: Option<Arc<AtomicBool>>,
}

thread_local! {
    static LIST: RefCell<Vec<Item>> = const { RefCell::new(Vec::new()) };
    static NEXT: Cell<u32> = const { Cell::new(1) };
    static SENT: Cell<Option<Instant>> = const { Cell::new(None) };
}

/// Paused and interrupted share one WebView2 state; the reason tells them apart.
fn phase(st: COREWEBVIEW2_DOWNLOAD_STATE, why: COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON) -> Phase {
    match st {
        COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED => Phase::Completed,
        COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED => match why {
            COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_PAUSED => Phase::Paused,
            COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_CANCELED => Phase::Cancelled,
            _ => Phase::Failed,
        },
        _ => Phase::InProgress,
    }
}

fn update(id: u32, f: impl FnOnce(&mut Item)) {
    LIST.with_borrow_mut(|l| {
        if let Some(i) = l.iter_mut().find(|i| i.view.id == id) {
            f(i);
        }
    });
}

/// Track a download that is about to start. Also keeps its tab awake (`Ev::Download` +1/-1).
pub fn begin(
    op: ICoreWebView2DownloadOperation,
    path: PathBuf,
    tab: &str,
    private: bool,
    px: &EventLoopProxy<Ev>,
) {
    let id = NEXT.replace(NEXT.get() + 1);
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "download".into());
    let mut total = 0i64;
    let mut uri = windows::core::PWSTR::null();
    // SAFETY: `op` is an owned COM reference used on the UI thread that created it; `total` and `uri` are
    // live out-params and `take_pwstr` frees the string WebView2 allocated. The handlers own their
    // captures (cloned proxy, Strings, a Cell) and read the operation only through the argument.
    let host = unsafe {
        let _ = op.TotalBytesToReceive(&mut total);
        let _ = op.Uri(&mut uri);
        let (p, mut tk) = (px.clone(), 0i64);
        let _ = op.add_BytesReceivedChanged(
            &BytesReceivedChangedEventHandler::create(Box::new(move |op, _| {
                let Some(op) = op else { return Ok(()) };
                let (mut got, mut total) = (0i64, 0i64);
                op.BytesReceived(&mut got)?;
                let _ = op.TotalBytesToReceive(&mut total);
                update(id, |i| {
                    i.view.received = got;
                    i.view.total = (total > 0).then_some(total);
                });
                if SENT.get().is_none_or(|t| t.elapsed() >= PROGRESS_EVERY) {
                    SENT.set(Some(Instant::now()));
                    let _ = p.send_event(Ev::Downloads);
                }
                Ok(())
            })),
            &mut tk,
        );
        let (p, t, n, done) = (px.clone(), tab.to_string(), name.clone(), Cell::new(false));
        let _ = op.add_StateChanged(
            &StateChangedEventHandler::create(Box::new(move |op, _| {
                let Some(op) = op else { return Ok(()) };
                let mut st = COREWEBVIEW2_DOWNLOAD_STATE(0);
                let mut why = COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON(0);
                op.State(&mut st)?;
                let _ = op.InterruptReason(&mut why);
                let ph = phase(st, why);
                // A small file is done before its progress was ever told.
                let mut got = 0i64;
                let _ = op.BytesReceived(&mut got);
                update(id, |i| {
                    i.view.state = ph;
                    i.view.received = i.view.received.max(got);
                    if ph.ended() {
                        i.op = None;
                    }
                });
                if ph.ended() && !done.replace(true) {
                    let _ = p.send_event(Ev::Download(t.clone(), -1));
                    match ph {
                        Phase::Completed => drop(p.send_event(Ev::DownloadDone(Ok(n.clone())))),
                        Phase::Failed => drop(p.send_event(Ev::DownloadDone(Err(format!(
                            "{n} (interrupted, reason {})",
                            why.0
                        ))))),
                        _ => {}
                    }
                }
                let _ = p.send_event(Ev::Downloads);
                Ok(())
            })),
            &mut tk,
        );
        crate::browser::host_of(&take_pwstr(uri)).unwrap_or_default()
    };
    LIST.with_borrow_mut(|l| {
        l.insert(
            0,
            Item {
                view: View {
                    id,
                    kind: What::File,
                    name,
                    host,
                    received: 0,
                    total: (total > 0).then_some(total),
                    state: Phase::InProgress,
                    at: now_ms(),
                },
                path,
                tab: tab.to_string(),
                op: Some(op),
                private,
                stop: None,
            },
        );
        // Oldest finished entries fall off; a running download is never dropped from the list.
        while l.len() > MAX {
            let Some(i) = l.iter().rposition(|i| i.view.state.ended()) else {
                break;
            };
            l.remove(i);
        }
    });
    let _ = px.send_event(Ev::Download(tab.to_string(), 1));
    let _ = px.send_event(Ev::Downloads);
}

/// Show an extension package that our own code is fetching. Returns its id and the flag that cancels it.
pub fn ext_begin(name: &str) -> (u32, Arc<AtomicBool>) {
    let id = NEXT.replace(NEXT.get() + 1);
    let stop = Arc::new(AtomicBool::new(false));
    let item = Item {
        view: View {
            id,
            kind: What::Extension,
            name: name.to_string(),
            host: "Chrome Web Store".into(),
            received: 0,
            total: None,
            state: Phase::InProgress,
            at: now_ms(),
        },
        path: PathBuf::new(),
        tab: String::new(),
        op: None,
        private: false,
        stop: Some(stop.clone()),
    };
    LIST.with_borrow_mut(|l| l.insert(0, item));
    (id, stop)
}

pub fn ext_progress(id: u32, received: i64, total: Option<i64>) {
    update(id, |i| {
        i.view.received = received;
        i.view.total = total;
    });
}

pub fn ext_end(id: u32) {
    LIST.with_borrow_mut(|l| l.retain(|i| i.view.id != id));
}

/// `hide` = tabs whose downloads must not be told about now.
pub fn list(hide: impl Fn(&str, bool) -> bool) -> Vec<View> {
    LIST.with_borrow(|l| {
        let shown = l.iter().filter(|i| !hide(&i.tab, i.private));
        shown.map(|i| i.view.clone()).collect()
    })
}

/// The tab a download came from, and whether that was a private one.
pub fn of(id: u32) -> Option<(String, bool)> {
    LIST.with_borrow(|l| {
        let i = l.iter().find(|i| i.view.id == id)?;
        Some((i.tab.clone(), i.private))
    })
}

/// Forget finished entries. The files stay.
pub fn clear() {
    LIST.with_borrow_mut(|l| l.retain(|i| !i.view.state.ended()));
}

/// The last private tab was closed: its downloads leave the list (the files stay). True = there were some.
pub fn forget_private() -> bool {
    LIST.with_borrow_mut(|l| {
        let n = l.len();
        l.retain(|i| !i.private || !i.view.state.ended());
        l.len() != n
    })
}

/// Is anything still coming in?
pub fn running() -> bool {
    LIST.with_borrow(|l| l.iter().any(|i| !i.view.state.ended()))
}

/// An unfinished download already has this name. The file itself appears only at the end.
pub fn writing_to(path: &Path) -> bool {
    LIST.with_borrow(|l| {
        l.iter()
            .any(|i| i.path.as_os_str().eq_ignore_ascii_case(path) && !i.view.state.ended())
    })
}

/// The view of a tab is gone: WebView2 ends its downloads without telling us. Returns the tab of each.
pub fn view_closed(alive: impl Fn(&str) -> bool) -> Vec<String> {
    LIST.with_borrow_mut(|l| {
        let mut any = vec![];
        for i in l
            .iter_mut()
            .filter(|i| i.stop.is_none() && !i.view.state.ended() && !alive(&i.tab))
        {
            i.view.state = Phase::Cancelled;
            i.op = None;
            any.push(i.tab.clone());
        }
        any
    })
}

pub fn act(id: u32, a: Action) -> Result<(), String> {
    let own = LIST.with_borrow(|l| l.iter().find(|i| i.view.id == id)?.stop.clone());
    if let Some(stop) = own {
        return match a {
            Action::Cancel | Action::Remove => {
                stop.store(true, Ordering::Relaxed);
                ext_end(id);
                Ok(())
            }
            _ => Err("The extension is still downloading".into()),
        };
    }
    // Take what is needed out of the list first: Pause/Cancel raise StateChanged synchronously, and that
    // handler borrows the list again.
    let Some((op, path, st)) = LIST.with_borrow(|l| {
        l.iter()
            .find(|i| i.view.id == id)
            .map(|i| (i.op.clone(), i.path.clone(), i.view.state))
    }) else {
        return Err("That download is no longer in the list".into());
    };
    // SAFETY: `op` is an owned reference to a download created on this (UI) thread; the calls take no pointers.
    let run = |f: unsafe fn(&ICoreWebView2DownloadOperation) -> windows_core::Result<()>| match &op
    {
        Some(op) => unsafe { f(op) }.map_err(|e| e.message()),
        None => Err("That download has already ended".into()),
    };
    match a {
        Action::Pause => run(ICoreWebView2DownloadOperation::Pause),
        Action::Resume => run(ICoreWebView2DownloadOperation::Resume),
        Action::Cancel => run(ICoreWebView2DownloadOperation::Cancel),
        Action::Remove => {
            if st.ended() {
                LIST.with_borrow_mut(|l| l.retain(|i| i.view.id != id));
            }
            Ok(())
        }
        Action::Open | Action::Show if st != Phase::Completed => {
            Err("The download has not finished".into())
        }
        Action::Open | Action::Show if !path.is_file() => {
            Err("The file was moved or deleted".into())
        }
        Action::Open => open(&path),
        Action::Show => show(&path),
    }
}

/// Open a finished download with its default program. The path comes from our own list, never from the UI.
fn open(path: &Path) -> Result<(), String> {
    use windows::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
    let file = windows::core::HSTRING::from(path.as_os_str());
    // SAFETY: `file` is an owned NUL-terminated string that outlives the synchronous call; the verb is a
    // static literal and every other argument is empty.
    let r = unsafe {
        ShellExecuteW(
            None,
            windows::core::w!("open"),
            &file,
            None,
            None,
            SW_SHOWNORMAL,
        )
    };
    if r.0 as usize > 32 {
        Ok(())
    } else {
        Err("Windows could not open the file".into())
    }
}

fn show(path: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    // A Windows file name cannot contain a quote, so the quoted path is a single argument.
    std::process::Command::new("explorer.exe")
        .raw_arg(format!("/select,\"{}\"", path.display()))
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paused_is_not_a_failure() {
        let i = COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED;
        let p = |r| phase(i, r);
        assert_eq!(
            p(COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_PAUSED),
            Phase::Paused
        );
        assert_eq!(
            p(COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_CANCELED),
            Phase::Cancelled
        );
        assert_eq!(
            p(COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_NETWORK_FAILED),
            Phase::Failed
        );
        assert!(!Phase::Paused.ended() && Phase::Failed.ended());
    }

    #[test]
    fn extension_package_lifecycle() {
        let (id, stop) = ext_begin("Probe");
        ext_progress(id, 5, Some(10));
        // It belongs to no tab, so closing tabs or clearing the list leaves it alone.
        assert!(view_closed(|_| false).is_empty());
        assert!(!forget_private());
        clear();
        let v = list(|_, _| false);
        assert_eq!(
            (v[0].received, v[0].total, v[0].kind),
            (5, Some(10), What::Extension)
        );
        assert!(act(id, Action::Open).is_err());
        assert!(act(id, Action::Cancel).is_ok() && stop.load(Ordering::Relaxed));
        assert!(list(|_, _| false).is_empty());
    }

    #[test]
    fn unknown_id_is_an_error() {
        assert!(act(999_999, Action::Open).is_err());
    }
}
