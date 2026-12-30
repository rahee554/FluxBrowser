//! One process per data root: two would share the database and the WebView2 folder and overwrite each
//! other's tabs, history and settings.
//!
//! The first instance holds a `Local\` mutex named after the data root and tags its window with a window
//! property of the same name; a later one finds that window, brings it forward and exits.
use std::{
    path::Path,
    sync::OnceLock,
    time::{Duration, Instant},
};
use windows::core::{BOOL, HSTRING};
use windows::Win32::{
    Foundation::{
        GetLastError, ERROR_ACCESS_DENIED, HANDLE, HWND, LPARAM, WAIT_ABANDONED, WAIT_OBJECT_0,
    },
    System::Threading::{CreateMutexW, WaitForSingleObject},
    UI::WindowsAndMessaging::{
        EnumWindows, GetPropW, IsIconic, IsWindowVisible, RemovePropW, SetForegroundWindow,
        SetPropW, ShowWindowAsync, SW_RESTORE,
    },
};

/// How long to wait for an instance that has no visible window (starting up or shutting down; shutdown
/// waits up to 5 s for the WebView2 processes). Generous, because starting anyway puts two on the same data.
const WAIT: Duration = Duration::from_secs(20);

pub enum Start {
    /// Run. `guarded`: this process holds the mutex until it exits.
    Run { guarded: bool },
    /// Another instance for this data root is on screen and was brought forward: exit quietly.
    AlreadyRunning,
}

/// Stable across builds and across spellings of the same folder (relative, different case).
fn instance_name(root: &Path) -> String {
    let p = std::fs::canonicalize(root)
        .or_else(|_| std::path::absolute(root))
        .unwrap_or_else(|_| root.to_path_buf());
    let h = p
        .to_string_lossy()
        .to_lowercase()
        .bytes()
        .fold(0xcbf29ce484222325u64, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x100000001b3)
        });
    // The lock that an old copy of the browser takes too, until the data has moved (`oldname.rs`).
    let old = flux_mcp::new_name(root).is_some();
    format!("Local\\{}-{h:016x}", if old { "Dotlane" } else { "Flux" })
}

/// Call on the main thread (a mutex is owned by a thread) before anything touches the data root.
/// `quiet`: leave the window of the other instance where it is.
pub fn acquire(root: &Path, quiet: bool) -> Start {
    let _ = std::fs::create_dir_all(root); // so it canonicalizes; a failure surfaces later
    let name = HSTRING::from(instance_name(root));
    // SAFETY: `name` is a NUL-terminated string that outlives the call; no security attributes. The
    // returned handle is deliberately never closed: it must live as long as the process.
    let mutex: Option<HANDLE> = match unsafe { CreateMutexW(None, false, &name) } {
        Ok(h) => Some(h),
        // The mutex exists but belongs to a process we may not open (an elevated instance).
        // SAFETY: reads the calling thread's last-error value.
        Err(_) if unsafe { GetLastError() } == ERROR_ACCESS_DENIED => None,
        Err(e) => {
            eprintln!("single-instance guard unavailable: {e}");
            return Start::Run { guarded: false };
        }
    };
    let end = Instant::now() + WAIT;
    loop {
        if let Some(h) = mutex {
            // SAFETY: `h` is the open mutex handle from above; a zero timeout never blocks.
            let r = unsafe { WaitForSingleObject(h, 0) };
            if r == WAIT_OBJECT_0 || r == WAIT_ABANDONED {
                return Start::Run { guarded: true };
            }
        }
        if let Some(w) = find_window(&name) {
            if !quiet {
                activate(w);
            }
            return Start::AlreadyRunning;
        }
        if Instant::now() >= end {
            return Start::Run { guarded: false };
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// The name this instance had before it moved its data (`oldname.rs`).
static FORMER: OnceLock<String> = OnceLock::new();

/// Call with the lock of `root` held, before its data moves: a copy that was started meanwhile waits for that lock
/// and looks for a window with that name.
pub fn moves_from(root: &Path) {
    let _ = FORMER.set(instance_name(root));
}

fn names(root: &Path) -> impl Iterator<Item = HSTRING> {
    let now = instance_name(root);
    let former = FORMER.get().filter(|f| **f != now).map(HSTRING::from);
    std::iter::once(HSTRING::from(now)).chain(former)
}

/// Tag this instance's window so a later launch can find it.
pub fn mark_window(root: &Path, hwnd: isize) {
    for name in names(root) {
        mark(&name, hwnd);
    }
}

fn mark(name: &HSTRING, hwnd: isize) {
    // SAFETY: `hwnd` is our own live window; `name` outlives the call. The "handle" value is an opaque
    // non-null marker that is never dereferenced.
    let r = unsafe {
        SetPropW(
            HWND(hwnd as *mut _),
            name,
            Some(HANDLE(std::ptr::without_provenance_mut(1))),
        )
    };
    if let Err(e) = r {
        tracing::warn!("could not tag the window for single-instance: {e}");
    }
}

/// Untag before shutting down, so a relaunch waits for the exit instead of focusing a closing window.
pub fn unmark_window(root: &Path, hwnd: isize) {
    for name in names(root) {
        // SAFETY: as in `mark`; the removed value is a marker, nothing to free.
        let _ = unsafe { RemovePropW(HWND(hwnd as *mut _), &name) };
    }
}

/// A visible top-level window tagged with `name`. Windows of other programs never carry the tag.
fn find_window(name: &HSTRING) -> Option<HWND> {
    struct Find<'a> {
        name: &'a HSTRING,
        found: Option<HWND>,
    }
    unsafe extern "system" fn each(w: HWND, l: LPARAM) -> BOOL {
        // SAFETY: `l` is the `&mut Find` passed to EnumWindows below, which calls this synchronously on
        // the same thread while that borrow is live.
        let f = unsafe { &mut *(l.0 as *mut Find) };
        // SAFETY: `w` is the window being enumerated; `name` is a valid string. Both calls only read.
        if unsafe { !GetPropW(w, f.name).is_invalid() && IsWindowVisible(w).as_bool() } {
            f.found = Some(w);
            return false.into(); // stop
        }
        true.into()
    }
    let mut f = Find { name, found: None };
    // SAFETY: the callback matches WNDENUMPROC and `f` outlives the (synchronous) enumeration.
    // An early stop is reported as an error, so the result is ignored.
    let _ = unsafe { EnumWindows(Some(each), LPARAM(std::ptr::from_mut(&mut f) as isize)) };
    f.found
}

const SHOW: windows::core::PCWSTR = windows::core::w!("FluxShow");

/// Did a later launch ask this window (which may be outside the screen) to show itself? Asks once.
pub fn asked_to_show(win: &tao::window::Window) -> bool {
    use tao::platform::windows::WindowExtWindows;
    // SAFETY: our own live window; the value is a marker that is never dereferenced.
    unsafe { RemovePropW(HWND(win.hwnd() as *mut _), SHOW) }.is_ok_and(|h| !h.is_invalid())
}

/// Restore if minimised and bring forward. Allowed because this process was just started by the user.
fn activate(w: HWND) {
    // SAFETY: `w` came from the enumeration; these calls tolerate a window that has since closed.
    // ShowWindowAsync does not block on a hung window.
    unsafe {
        let _ = SetPropW(w, SHOW, Some(HANDLE(std::ptr::without_provenance_mut(1))));
        if IsIconic(w).as_bool() {
            let _ = ShowWindowAsync(w, SW_RESTORE);
        }
        let _ = SetForegroundWindow(w);
    }
}

#[cfg(test)]
mod tests {
    use super::instance_name;

    #[test]
    fn name_is_per_data_root() {
        let t = std::env::temp_dir();
        let a = instance_name(&t);
        assert!(a.starts_with("Local\\Flux-"));
        assert_eq!(a, instance_name(&t.join(".")));
        assert_ne!(a, instance_name(&t.join("flux-other-root")));
    }
}
