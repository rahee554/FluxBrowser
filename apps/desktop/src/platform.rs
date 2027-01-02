//! Narrow WebView2 / Win32 adapter: everything wry does not expose.
use crate::{model::LoadError, Ev, PageMenu};
use std::os::windows::ffi::OsStrExt;
use tao::event_loop::EventLoopProxy;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::*;
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMSBT_NONE, DWMSBT_TRANSIENTWINDOW, DWMWA_SYSTEMBACKDROP_TYPE,
};
use windows::Win32::Graphics::Gdi::{
    CombineRgn, CreateRectRgn, CreateRoundRectRgn, DeleteObject, SetWindowRgn, RGN_DIFF,
};
use windows::Win32::Networking::NetworkListManager::{INetworkListManager, NetworkListManager};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows::Win32::System::Com::{
    STATFLAG_NONAME, STATSTG, STGM_CREATE, STGM_SHARE_DENY_WRITE, STGM_WRITE, STREAM_SEEK_SET,
};
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, WaitForSingleObject, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_SYNCHRONIZE,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    EnableWindow, GetKeyState, VK_CONTROL, VK_MENU, VK_SHIFT,
};
use windows::Win32::UI::Shell::{
    DefSubclassProc, SHCreateMemStream, SHCreateStreamOnFileW, SetWindowSubclass,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, IsZoomed, SetWindowPos, NCCALCSIZE_PARAMS, SWP_FRAMECHANGED, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, WM_NCCALCSIZE,
};
use windows_core::Interface;
use wry::{WebView, WebViewExtWindows};

/// Pure accelerator map (virtual key + modifiers -> action). Unit-tested.
pub fn map_shortcut(vk: u32, ctrl: bool, shift: bool, alt: bool) -> Option<&'static str> {
    const TABS: [&str; 9] = [
        "tab_1", "tab_2", "tab_3", "tab_4", "tab_5", "tab_6", "tab_7", "tab_8", "tab_9",
    ];
    // Same keys as Chrome and Edge. `ui/src/lib/shortcuts.ts` shows them and must list the same ids.
    Some(match (vk, ctrl, shift, alt) {
        // Tabs
        (0x54 | 0x4E, true, false, false) => "new_tab", // Ctrl+T, Ctrl+N (one window: a new tab)
        (0x54, true, true, false) => "reopen_closed",   // Ctrl+Shift+T
        (0x57 | 0x73, true, false, false) => "close_tab", // Ctrl+W, Ctrl+F4
        (0x57, true, true, false) => "close_window",    // Ctrl+Shift+W
        (0x09, true, false, false) => "flip_next",      // Ctrl+Tab
        (0x09, true, true, false) => "flip_prev",       // Ctrl+Shift+Tab
        (0x22, true, false, false) => "next_tab",       // Ctrl+PageDown
        (0x21, true, false, false) => "prev_tab",       // Ctrl+PageUp
        (k @ 0x31..=0x39, true, false, false) => TABS[(k - 0x31) as usize], // Ctrl+1..9
        (k @ 0x61..=0x69, true, false, false) => TABS[(k - 0x61) as usize], // the same on the number pad
        (0x4E, true, true, false) => "new_temp",                            // Ctrl+Shift+N
        (0x4E, false, true, true) => "split",                               // Alt+Shift+N
        (0x27, false, true, true) => "tile_next",                           // Alt+Shift+Right
        (0x25, false, true, true) => "tile_prev",                           // Alt+Shift+Left
        (0x55, true, true, false) => "profiles",                            // Ctrl+Shift+U
        (0x4C, true, true, false) => "lock_profile",                        // Ctrl+Shift+L
        (0x53, true, true, false) => "new_same",                            // Ctrl+Shift+S
        (0x4B, true, true, false) => "duplicate",                           // Ctrl+Shift+K
        (0x50, true, true, false) => "pin",                                 // Ctrl+Shift+P
        (0x4D, true, false, false) => "mute",                               // Ctrl+M
        (0x21, true, true, false) => "move_left",                           // Ctrl+Shift+PageUp
        (0x22, true, true, false) => "move_right",                          // Ctrl+Shift+PageDown
        (0x47, true, false, false) => "group_tabs",                         // Ctrl+G
        (0x47, true, true, false) => "new_group",                           // Ctrl+Shift+G
        (0x41, true, true, false) => "search_tabs",                         // Ctrl+Shift+A
        // Address and navigation
        (0x4C, true, false, false) | (0x44, false, false, true) => "focus_address", // Ctrl+L, Alt+D
        (0x4B | 0x45, true, false, false) | (0xAA, false, false, false) => "focus_search", // Ctrl+K, Ctrl+E
        (0x75, false, false, false) => "cycle_focus",                                      // F6
        (0x25, false, false, true) | (0xA6, false, false, false) => "back", // Alt+Left, Back key
        (0x27, false, false, true) | (0xA7, false, false, false) => "forward", // Alt+Right, Forward key
        (0x24, false, false, true) | (0xAC, false, false, false) => "home",    // Alt+Home
        (0x52, true, false, false) | (0x74 | 0xA8, false, false, false) => "reload", // Ctrl+R, F5
        (0x52, true, true, false) | (0x74, true, false, false) | (0x74, false, true, false) => {
            "hard_reload" // Ctrl+Shift+R, Ctrl+F5, Shift+F5
        }
        // Page
        (0x46, true, false, false) => "find",        // Ctrl+F
        (0x72, false, false, false) => "find_next",  // F3
        (0x72, false, true, false) => "find_prev",   // Shift+F3
        (0x50, true, false, false) => "print",       // Ctrl+P
        (0x53, true, false, false) => "save_page",   // Ctrl+S
        (0x55, true, false, false) => "view_source", // Ctrl+U
        (0xBB | 0x6B, true, _, false) => "zoom_in",  // Ctrl+= / Ctrl++
        (0xBD | 0x6D, true, _, false) => "zoom_out", // Ctrl+-
        (0x30 | 0x60, true, false, false) => "zoom_reset", // Ctrl+0
        // Library
        (0x44, true, false, false) => "bookmark", // Ctrl+D
        (0x42, true, true, false) => "toggle_bookmarks_bar", // Ctrl+Shift+B
        (0x4F, true, true, false) => "bookmarks", // Ctrl+Shift+O
        (0x48, true, false, false) => "history",  // Ctrl+H
        (0x4A, true, false, false) => "downloads", // Ctrl+J
        (0x2E, true, true, false) => "clear_data", // Ctrl+Shift+Delete
        // Browser
        (0x7A, false, false, false) => "fullscreen", // F11
        (0x1B, false, true, false) => "task_manager", // Shift+Esc
        (0x46, false, false, true) => "menu",        // Alt+F
        (0xBC, true, false, false) => "settings",    // Ctrl+,
        (0xBF, true, false, false) | (0x70, false, false, false) => "shortcuts", // Ctrl+/, F1
        // Developer Mode (ignored by the UI while it is off)
        (0x45, true, true, false) => "toggle_dock", // Ctrl+Shift+E
        (0x4D, true, true, false) => "device_mode", // Ctrl+Shift+M
        _ => return None,
    })
}

/// What the user did to give a page the keyboard, seen from inside its focus event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    Mouse,
    /// A finger or a pen: neither has a button, but something was just done and it was no key.
    Touch,
    /// Nothing: a script or the engine did it.
    None,
}

fn press() -> Press {
    use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    // Now, or since somebody asked last.
    // SAFETY: takes a number and only reads the state of that key.
    let hit = |k: i32| unsafe { GetAsyncKeyState(k) } as u16 & 0x8001 != 0;
    if [1, 2, 4].into_iter().any(hit) {
        Press::Mouse
    } else if idle_time().as_millis() < 300 && !(8..=254).any(hit) {
        Press::Touch
    } else {
        Press::None
    }
}

/// Where the pointer is in the window `hwnd` (physical px).
pub fn pointer(hwnd: isize) -> Option<(f64, f64)> {
    use windows::Win32::Foundation::{HWND, POINT};
    use windows::Win32::{Graphics::Gdi::ScreenToClient, UI::WindowsAndMessaging::GetCursorPos};
    let mut p = POINT::default();
    // SAFETY: `p` is a live out-param; a window handle that is no longer valid makes the second call fail.
    unsafe {
        GetCursorPos(&mut p).ok()?;
        ScreenToClient(HWND(hwnd as *mut _), &mut p).ok().ok()?;
    }
    Some((p.x.into(), p.y.into()))
}

/// The page of this tab is the answer to a form: loading it again would send the form again.
pub fn by_form(tab: &str) -> bool {
    BY_FORM.with_borrow(|f| f.contains(tab))
}

thread_local! {
    static BY_FORM: std::cell::RefCell<std::collections::HashSet<String>> = std::cell::RefCell::default();
    /// The chrome had the keyboard last, not a page (UI thread only).
    pub static CHROME_KEYS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether the user works in the window `hwnd`, in a page of it too.
pub fn in_front(hwnd: isize) -> bool {
    // SAFETY: takes nothing and gives a handle that is only compared.
    unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() }.0 as isize == hwnd
}

/// Whether the window in front belongs to another program and fills a whole screen, as a game does.
/// `Some(true)` = the screen that `hwnd` is on.
pub fn full_screen_over(hwnd: isize) -> Option<bool> {
    use windows::Win32::{
        Foundation::{HWND, RECT},
        Graphics::Gdi::{
            GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
        },
        UI::WindowsAndMessaging::{
            GetClassNameW, GetForegroundWindow, GetWindowLongPtrW, GetWindowRect,
            GetWindowThreadProcessId, IsWindowVisible, GWL_EXSTYLE, GWL_STYLE, WS_CAPTION,
            WS_EX_LAYERED, WS_EX_TOOLWINDOW,
        },
    };
    let (mut r, mut pid, mut name) = (RECT::default(), 0u32, [0u16; 64]);
    let mut mi = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: every call only reads facts about a window or a screen. The pointers are to locals that live through the
    // calls, `mi.cbSize` is set as the API asks, and a window that closes meanwhile makes the calls fail.
    unsafe {
        let w = GetForegroundWindow();
        GetWindowThreadProcessId(w, Some(&mut pid));
        if pid == 0 || pid == std::process::id() || !IsWindowVisible(w).as_bool() {
            return None;
        }
        let style = GetWindowLongPtrW(w, GWL_STYLE) as u32;
        let ex = GetWindowLongPtrW(w, GWL_EXSTYLE) as u32;
        // A maximised window has a title bar. Tools that draw over the screen, such as for a screenshot, are see-through.
        if style & WS_CAPTION.0 == WS_CAPTION.0 || ex & (WS_EX_LAYERED.0 | WS_EX_TOOLWINDOW.0) != 0
        {
            return None;
        }
        let screen = MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST);
        GetWindowRect(w, &mut r).ok()?;
        GetMonitorInfoW(screen, &mut mi).ok().ok()?;
        let m = mi.rcMonitor;
        if r.left > m.left || r.top > m.top || r.right < m.right || r.bottom < m.bottom {
            return None;
        }
        let n = GetClassNameW(w, &mut name);
        if of_windows(&String::from_utf16_lossy(&name[..n.max(0) as usize])) {
            return None;
        }
        Some(MonitorFromWindow(HWND(hwnd as *mut _), MONITOR_DEFAULTTONEAREST) == screen)
    }
}

/// Windows itself: the desktop, the lock screen, Alt+Tab, the start menu.
fn of_windows(class: &str) -> bool {
    [
        "Progman",
        "WorkerW",
        "Shell_TrayWnd",
        "XamlExplorerHostIslandWindow",
        "MultitaskingViewFrame",
        "ForegroundStaging",
        "TaskSwitcherWnd",
        "Windows.UI.Core.CoreWindow",
        "LockScreenControllerProxyWindow",
    ]
    .contains(&class)
}

/// Whether a dialog that belongs to `hwnd` is open, such as the one that picks a file: Windows disables the owner.
pub fn has_dialog(hwnd: isize) -> bool {
    let h = windows::Win32::Foundation::HWND(hwnd as *mut _);
    // SAFETY: only reads the state of the window; a handle that is no longer valid gives false for both calls.
    unsafe {
        use windows::Win32::UI::{
            Input::KeyboardAndMouse::IsWindowEnabled, WindowsAndMessaging::IsWindow,
        };
        IsWindow(Some(h)).as_bool() && !IsWindowEnabled(h).as_bool()
    }
}

/// Time since the last key press or mouse movement anywhere in Windows.
pub fn idle_time() -> std::time::Duration {
    use windows::Win32::System::SystemInformation::GetTickCount;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
    let mut i = LASTINPUTINFO {
        cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    // SAFETY: `i` is a live, correctly sized out-struct; GetTickCount takes nothing.
    let ms = unsafe {
        if !GetLastInputInfo(&mut i).as_bool() {
            return std::time::Duration::MAX; // unknown: counts as away
        }
        GetTickCount().wrapping_sub(i.dwTime)
    };
    std::time::Duration::from_millis(ms.into())
}

fn down(vk: i32) -> bool {
    // SAFETY: GetKeyState reads the calling thread's keyboard state for one virtual-key code. It takes no
    // pointers and has no other preconditions; it is called only from the UI thread.
    unsafe { GetKeyState(vk) < 0 }
}

/// Ctrl+Tab ends when Ctrl is let go, wherever the keyboard is by then: the page, the interface or another window. So
/// the key itself is asked, by one thread that lives as long as the key is down.
fn when_ctrl_is_up(proxy: &EventLoopProxy<Ev>) {
    use std::sync::atomic::{AtomicBool, Ordering};
    static WAITS: AtomicBool = AtomicBool::new(false);
    if WAITS.swap(true, Ordering::AcqRel) {
        return;
    }
    let p = proxy.clone();
    std::thread::spawn(move || {
        // SAFETY: GetAsyncKeyState takes no pointers and has no preconditions; it reads one key of the keyboard.
        let held = || unsafe {
            windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(VK_CONTROL.0 as i32) < 0
        };
        while held() {
            std::thread::sleep(std::time::Duration::from_millis(12));
        }
        WAITS.store(false, Ordering::Release);
        let _ = p.send_event(Ev::Shortcut("flip_done"));
    });
}

/// An extension may have a key that Flux does not use, and Ctrl+E, which is Ctrl+K once more.
pub fn free_for_ext(k: crate::ext::keys::Key) -> bool {
    let tools = k.ctrl && k.shift && matches!(k.vk, 0x49 | 0x4A | 0x43);
    let own = map_shortcut(k.vk, k.ctrl, k.shift, k.alt);
    !tools && (own.is_none() || (own == Some("focus_search") && k.vk == 0x45))
}

/// Browser shortcuts for one view. The chrome and the pages share this, so a key does the same thing
/// wherever the focus is. A key handled here never reaches the document.
pub fn hook_keys(
    controller: &ICoreWebView2Controller,
    proxy: EventLoopProxy<Ev>,
    chrome: bool,
) -> windows_core::Result<()> {
    let mut token = 0i64;
    // SAFETY: `controller` is a live COM reference borrowed for this call on the UI thread. `kind`, `vk` and
    // `token` are live out-params; the handler owns the proxy it captures.
    unsafe {
        controller.add_AcceleratorKeyPressed(
            &AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                let mut kind = COREWEBVIEW2_KEY_EVENT_KIND(0);
                args.KeyEventKind(&mut kind)?;
                if kind != COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN
                    && kind != COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN
                {
                    return Ok(());
                }
                let mut vk = 0u32;
                args.VirtualKey(&mut vk)?;
                let (ctrl, shift, alt) = (
                    down(VK_CONTROL.0 as i32),
                    down(VK_SHIFT.0 as i32),
                    down(VK_MENU.0 as i32),
                );
                let key = crate::ext::keys::Key {
                    vk,
                    ctrl,
                    shift,
                    alt,
                };
                if chrome && crate::ext::keys::asked(key) {
                    return Ok(());
                }
                // F12 and Ctrl+Shift+I open and close the DevTools. Ctrl+Shift+J and C (console, pick an element)
                // are WebView2's own while a page has focus. Nothing at all while DevTools are off.
                if vk == 0x7B || (matches!(vk, 0x49 | 0x4A | 0x43) && ctrl && shift) {
                    let ours = chrome || matches!(vk, 0x7B | 0x49);
                    if ours && devtools_allowed() {
                        let _ = proxy.send_event(Ev::Shortcut("devtools"));
                    }
                    if ours || !devtools_allowed() {
                        args.SetHandled(true)?;
                    }
                    return Ok(());
                }
                let own = map_shortcut(vk, ctrl, shift, alt);
                if let Some((id, name)) = free_for_ext(key)
                    .then(|| crate::ext::keys::find(key))
                    .flatten()
                {
                    args.SetHandled(true)?;
                    let mut s = COREWEBVIEW2_PHYSICAL_KEY_STATUS::default();
                    args.PhysicalKeyStatus(&mut s)?;
                    // Held down it counts once.
                    if !s.WasKeyDown.as_bool() {
                        let ev = crate::ext::ExtEv::Command(id, name, own);
                        let _ = proxy.send_event(Ev::Ext(ev));
                    }
                    return Ok(());
                }
                if let Some(a) = own {
                    args.SetHandled(true)?;
                    let _ = proxy.send_event(Ev::Shortcut(a));
                    if a.starts_with("flip_") {
                        when_ctrl_is_up(&proxy);
                    }
                }
                Ok(())
            })),
            &mut token,
        )
    }
}

/// Hook accelerators, URL/history/favicon/crash events on a page webview (never gives it IPC).
pub fn hook_page(
    view: &WebView,
    tab: String,
    isolated: bool,
    proxy: EventLoopProxy<Ev>,
) -> windows_core::Result<()> {
    let controller = view.controller();
    let mut token = 0i64;
    // SAFETY: `controller` is a COM reference owned by this function, obtained from `view`, which is borrowed
    // for the whole call. Out-params (`token`, `kind`, `vk`, `s`, `b`, `f`) are live locals of the
    // type each API expects. Every handler closure captures only owned values (moved clones of
    // EventLoopProxy/String), so no Rust borrow is referenced after this block returns. COM calls
    // are made on the UI thread that created the WebView2 controller.
    unsafe {
        hook_keys(&controller, proxy.clone(), false)?;
        let (p, t) = (proxy.clone(), tab.clone());
        let got = FocusChangedEventHandler::create(Box::new(move |_, _| {
            let _ = p.send_event(Ev::PageFocus(t.clone(), press()));
            Ok(())
        }));
        controller.add_GotFocus(&got, &mut token)?;
        // Id of the navigation that began last. Rc: all handlers run on this thread.
        let latest = std::rc::Rc::new(std::cell::Cell::new(0u64));
        let broken = std::rc::Rc::new(std::cell::Cell::new(0u64));

        let wv = controller.CoreWebView2()?;
        let (p, t) = (proxy.clone(), tab.clone());
        wv.add_SourceChanged(
            &SourceChangedEventHandler::create(Box::new(move |wv, _| {
                if let Some(wv) = wv {
                    let mut s = windows::core::PWSTR::null();
                    wv.Source(&mut s)?;
                    let _ = p.send_event(Ev::Url(t.clone(), take_pwstr(s)));
                }
                Ok(())
            })),
            &mut token,
        )?;
        if let Ok(wv2) = wv.cast::<ICoreWebView2_2>() {
            let (p, t) = (proxy.clone(), tab.clone());
            let (latest, broken) = (latest.clone(), broken.clone());
            wv2.add_DOMContentLoaded(
                &DOMContentLoadedEventHandler::create(Box::new(move |_, args| {
                    let mut id = 0u64;
                    if let Some(a) = args {
                        a.NavigationId(&mut id)?;
                    }
                    // The engine's error page is no page: that load ends with its error, below.
                    if id == latest.get() && id != broken.get() {
                        let _ = p.send_event(Ev::Ready(t.clone()));
                    }
                    Ok(())
                })),
                &mut token,
            )?;
        }
        let (p, t) = (proxy.clone(), tab.clone());
        wv.add_HistoryChanged(
            &HistoryChangedEventHandler::create(Box::new(move |wv, _| {
                if let Some(wv) = wv {
                    let (mut b, mut f) = (windows_core::BOOL(0), windows_core::BOOL(0));
                    wv.CanGoBack(&mut b)?;
                    wv.CanGoForward(&mut f)?;
                    let _ = p.send_event(Ev::Nav(t.clone(), b.as_bool(), f.as_bool()));
                }
                Ok(())
            })),
            &mut token,
        )?;
        let (p, t) = (proxy.clone(), tab.clone());
        wv.add_ProcessFailed(
            &ProcessFailedEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args {
                    let mut k = COREWEBVIEW2_PROCESS_FAILED_KIND(0);
                    args.ProcessFailedKind(&mut k)?;
                    if k == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED
                        || k == COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED
                    {
                        let _ = p.send_event(Ev::Crashed(t.clone()));
                    }
                }
                Ok(())
            })),
            &mut token,
        )?;
        // In tabs agents work in, frames keep to the sites the user allows (app/guard.rs).
        let t = tab.clone();
        wv.add_FrameNavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(move |_, args| {
                if let Some(a) = args {
                    let mut s = windows::core::PWSTR::null();
                    a.Uri(&mut s)?;
                    let to = take_pwstr(s);
                    // No page shows a file of the computer inside itself (OD-052).
                    if crate::links::shut(&to, false) || !crate::app::guard::frame_ok(&t, &to) {
                        a.SetCancel(true)?;
                    }
                }
                Ok(())
            })),
            &mut token,
        )?;
        // Best effort: an older WebView2 runtime without one of these still browses.
        hook_loads(&wv, &tab, &proxy, latest, broken)?;
        let _ = hook_audio(&wv, &tab, &proxy);
        let (p, t) = (proxy.clone(), tab.clone());
        let _ = wv.add_WindowCloseRequested(
            &WindowCloseRequestedEventHandler::create(Box::new(move |_, _| {
                let _ = p.send_event(Ev::CloseTab(t.clone()));
                Ok(())
            })),
            &mut token,
        );
        let (p, t) = (proxy.clone(), tab.to_string());
        hook_ext_pages(&wv, move |url, size| {
            let _ = p.send_event(Ev::ExtPage(t.clone(), url, size));
        });
        let _ = hook_fullscreen(&wv, &tab, &proxy);
        let _ = hook_find(&wv, &tab, &proxy);
        if let Err(e) = hook_page_menu(&wv, &tab, isolated, &proxy) {
            tracing::warn!("page context menu hook failed: {e}");
        }
        if let Ok(wv15) = wv.cast::<ICoreWebView2_15>() {
            let (p, t) = (proxy, tab);
            wv15.add_FaviconChanged(
                &FaviconChangedEventHandler::create(Box::new(move |wv, _| {
                    if let Some(wv) = wv
                        && let Ok(wv15) = wv.cast::<ICoreWebView2_15>()
                    {
                        let mut s = windows::core::PWSTR::null();
                        wv15.FaviconUri(&mut s)?;
                        let uri = take_pwstr(s);
                        if uri.is_empty() {
                            return Ok(());
                        }
                        // The picture the engine has, not its address: asked for a second time from our interface, many
                        // sites refuse it, and one on http:// is never asked for.
                        let (p, t, page) = (p.clone(), t.clone(), wv15.clone());
                        let done = GetFaviconCompletedHandler::create(Box::new(move |r, png| {
                            let mut s = windows::core::PWSTR::null();
                            let now = page.FaviconUri(&mut s).map(|()| take_pwstr(s));
                            // Another page by now: its icon has its own event.
                            if now.is_ok_and(|n| n == uri) {
                                let icon = png.filter(|_| r.is_ok()).and_then(|s| icon_text(&s));
                                let _ = p.send_event(Ev::Favicon(t, icon.or(Some(uri))));
                            }
                            Ok(())
                        }));
                        wv15.GetFavicon(COREWEBVIEW2_FAVICON_IMAGE_FORMAT_PNG, &done)?;
                    }
                    Ok(())
                })),
                &mut token,
            )?;
        }
    }
    Ok(())
}

/// A PNG as a data: address. None when it is empty or too large to keep with every tab.
fn icon_text(stream: &windows::Win32::System::Com::IStream) -> Option<String> {
    use base64::Engine;
    let (mut all, mut part) = (Vec::new(), [0u8; 8192]);
    loop {
        let mut n = 0u32;
        // SAFETY: a live stream of this call; it writes at most `part.len()` bytes into `part` and their number into `n`.
        let r = unsafe { stream.Read(part.as_mut_ptr().cast(), 8192, Some(&mut n)) };
        if r.is_err() || n == 0 {
            break;
        }
        all.extend_from_slice(&part[..n as usize]);
        if all.len() > crate::browser::ICON_MAX * 3 / 4 - 32 {
            return None;
        }
    }
    let text = base64::prelude::BASE64_STANDARD.encode(&all);
    (!all.is_empty()).then(|| format!("data:image/png;base64,{text}"))
}

/// A page of an extension opens another page of the same extension. We navigate the new tab ourselves, which
/// skips Chromium's check that a website cannot open extension pages, so the opener is checked here.
/// (A worker is reported as the page in front: see `ext::worker`.)
pub fn hook_ext_pages(wv: &ICoreWebView2, ask: impl Fn(String, Option<crate::Ask>) + 'static) {
    let mut token = 0i64;
    // SAFETY: COM calls on the UI thread with a live `wv`; the closure owns what it uses and `pwstr` frees
    // the strings WebView2 allocates.
    unsafe {
        let _ = wv.add_NewWindowRequested(
            &NewWindowRequestedEventHandler::create(Box::new(move |_, a| {
                let Some(a) = a else { return Ok(()) };
                let url = pwstr(|s| a.Uri(s));
                // With a key it came from a worker: `Ev::NewWindow` handles it.
                if !url.starts_with("chrome-extension://")
                    || crate::ext::worker::split_key(&url).is_some()
                {
                    return Ok(());
                }
                let from = a
                    .cast::<ICoreWebView2NewWindowRequestedEventArgs3>()?
                    .OriginalSourceFrameInfo()?;
                if same_extension(&pwstr(|s| from.Source(s)), &url) {
                    let size = asked_size(&a);
                    ask(url, size);
                }
                Ok(())
            })),
            &mut token,
        );
    }
}

/// The window that was asked for (`None` = a tab will do).
fn asked_size(a: &ICoreWebView2NewWindowRequestedEventArgs) -> Option<crate::Ask> {
    let (mut has, mut placed) = (windows_core::BOOL(0), windows_core::BOOL(0));
    let (mut w, mut h, mut x, mut y) = (0u32, 0u32, 0u32, 0u32);
    // SAFETY: COM calls on the UI thread with live arguments; the out-parameters are local.
    unsafe {
        let f = a.WindowFeatures().ok()?;
        f.HasSize(&mut has).ok()?;
        f.HasPosition(&mut placed).ok()?;
        f.Width(&mut w).ok()?;
        f.Height(&mut h).ok()?;
        f.Left(&mut x).ok()?;
        f.Top(&mut y).ok()?;
    }
    has.as_bool().then(|| crate::Ask {
        width: Some(w.into()),
        height: Some(h.into()),
        change: None,
        quiet: false,
        panel: None,
        // A place left of the first screen is a negative number in the same 32 bits.
        at: placed
            .as_bool()
            .then_some((f64::from(x as i32), f64::from(y as i32))),
    })
}

/// Both addresses are pages of one extension.
fn same_extension(a: &str, b: &str) -> bool {
    let id = |u: &str| {
        Some(
            u.strip_prefix("chrome-extension://")?
                .split('/')
                .next()?
                .to_string(),
        )
    };
    id(a).is_some_and(|x| crate::ext::crx::valid_id(&x) && Some(x) == id(b))
}

/// What a failed main-document navigation means for the tab (`None` = not our error page: cancelled,
/// certificate errors keep WebView2's interstitial, downloads, and error statuses that come with a page of the site).
/// `empty`: the engine drew its own page for this navigation.
/// `online` is asked only for a DNS failure.
pub fn load_error(
    status: COREWEBVIEW2_WEB_ERROR_STATUS,
    http_status: i32,
    empty: bool,
    online: impl FnOnce() -> bool,
) -> Option<LoadError> {
    if http_status != 0 {
        return (empty && http_status >= 400)
            .then(|| LoadError::Http(u16::try_from(http_status).unwrap_or(500)));
    }
    Some(match status {
        // Aborted: replaced by another navigation, stopped, or turned into a download.
        COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED
        | COREWEBVIEW2_WEB_ERROR_STATUS_CONNECTION_ABORTED
        | COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_COMMON_NAME_IS_INCORRECT
        | COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_EXPIRED
        | COREWEBVIEW2_WEB_ERROR_STATUS_CLIENT_CERTIFICATE_CONTAINS_ERRORS
        | COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_REVOKED
        | COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_IS_INVALID
        | COREWEBVIEW2_WEB_ERROR_STATUS_VALID_AUTHENTICATION_CREDENTIALS_REQUIRED => return None,
        COREWEBVIEW2_WEB_ERROR_STATUS_DISCONNECTED => LoadError::Offline,
        COREWEBVIEW2_WEB_ERROR_STATUS_HOST_NAME_NOT_RESOLVED => {
            if online() {
                LoadError::NotFound
            } else {
                LoadError::Offline
            }
        }
        COREWEBVIEW2_WEB_ERROR_STATUS_CANNOT_CONNECT
        | COREWEBVIEW2_WEB_ERROR_STATUS_CONNECTION_RESET
        | COREWEBVIEW2_WEB_ERROR_STATUS_SERVER_UNREACHABLE => LoadError::Refused,
        COREWEBVIEW2_WEB_ERROR_STATUS_TIMEOUT => LoadError::Timeout,
        _ => LoadError::Failed,
    })
}

/// Windows' own connectivity verdict (NCSI). Unknown counts as online.
fn has_internet() -> bool {
    // SAFETY: standard in-process COM creation on the UI thread (COM is initialised there by WebView2);
    // both calls have no pointer arguments of ours and the interface is released on drop.
    unsafe {
        CoCreateInstance::<_, INetworkListManager>(&NetworkListManager, None, CLSCTX_ALL)
            .and_then(|m| m.IsConnectedToInternet())
            .map_or(true, |c| c.as_bool())
    }
}

/// Does the DNS server of this computer answer for `host` with an address that leads nowhere (0.0.0.0)?
/// Ad blockers in routers and in the hosts file do that. The engine only says that the name was not found. May take seconds:
/// not on the UI thread.
pub fn sinkholed(host: &str) -> bool {
    use windows::Win32::NetworkManagement::Dns::*;
    let mut first = std::ptr::null_mut::<DNS_RECORDA>();
    // SAFETY: the name is a NUL-terminated HSTRING that outlives the call, `first` a live local. On success it is a list of
    // records owned by us: read only while it is not freed, the union field picked by `wType`, and freed once.
    unsafe {
        let r = DnsQuery_W(
            &windows_core::HSTRING::from(host),
            DNS_TYPE_A,
            DNS_QUERY_STANDARD,
            None,
            &mut first,
            None,
        );
        let (mut at, mut ips) = (first, vec![]);
        while r.is_ok() && !at.is_null() {
            if (*at).wType == DNS_TYPE_A.0 {
                // In network order: the first byte of the address comes first in memory.
                ips.push(std::net::Ipv4Addr::from(
                    (*at).Data.A.IpAddress.to_ne_bytes(),
                ));
            }
            at = (*at).pNext;
        }
        if !first.is_null() {
            DnsFree(Some(first as *const _), DnsFreeRecordList);
        }
        nowhere(&ips)
    }
}

fn nowhere(ips: &[std::net::Ipv4Addr]) -> bool {
    !ips.is_empty() && ips.iter().all(|i| i.is_unspecified())
}

/// What the end of a navigation does to `Tab.error`: `Some(None)` clears it, `Some(Some(e))` sets it, `None` leaves it.
/// `landed`: a document came, also one of the engine's own (certificate warning). Without one (Stop, a download) the view
/// still shows what it had, and after a failed load that is Edge's error page: ours must stay in front of it.
fn settled(ok: bool, landed: bool, failed: Option<LoadError>) -> Option<Option<LoadError>> {
    match failed {
        _ if ok => Some(None),
        Some(e) => Some(Some(e)),
        None if landed => Some(None),
        None => None,
    }
}

/// The start and end of a page load, and `Tab.error`. A failed load sets it. It goes when another document arrives, not when a
/// navigation starts: until then the view still holds Edge's error page, which showed for a moment on "Try again". Only the
/// latest navigation (`latest`, its id) counts: the end of a page that was already replaced must not bring its address back.
fn hook_loads(
    wv: &ICoreWebView2,
    tab: &str,
    px: &EventLoopProxy<Ev>,
    latest: std::rc::Rc<std::cell::Cell<u64>>,
    broken: std::rc::Rc<std::cell::Cell<u64>>,
) -> windows_core::Result<()> {
    let (p1, t1, l1) = (px.clone(), tab.to_string(), latest.clone());
    let (p2, t2) = (px.clone(), tab.to_string());
    let (p3, t3, l3) = (px.clone(), tab.to_string(), latest.clone());
    // The navigation whose document came last.
    let landed = std::rc::Rc::new(std::cell::Cell::new(0u64));
    let landed3 = landed.clone();
    let broken2 = broken.clone();
    let mut tk = 0i64;
    // SAFETY: `wv` is a live COM reference on the UI thread; out-params are live locals and the handlers
    // own what they capture (the Rcs are only touched on this thread).
    unsafe {
        wv.add_NavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(move |wv, args| {
                if let Some(args) = args {
                    let url = pwstr(|s| args.Uri(s));
                    // The handler of the view (webviews.rs) stops these.
                    if !crate::webviews::allowed_nav(&url) {
                        return Ok(());
                    }
                    let mut id = 0u64;
                    args.NavigationId(&mut id)?;
                    // An agent works in this tab, and the user did not allow that site: the page that is there stays.
                    if !crate::app::guard::nav_ok(&t1, id, &url) {
                        args.SetCancel(true)?;
                        let _ = p1.send_event(Ev::Kept(t1.clone(), url));
                        return Ok(());
                    }
                    if let Some(wv) = wv {
                        if let Err(e) = crate::ua::starting(&wv, &t1, &url) {
                            tracing::warn!("user agent not set: {e}");
                        }
                        crate::cachefree::starting(&wv, &t1, id, &url);
                    }
                    // Only a form that is sent has a body, and with it a type.
                    let sent = args.RequestHeaders().and_then(|h| {
                        let mut has = windows_core::BOOL(0);
                        h.Contains(windows::core::w!("Content-Type"), &mut has)?;
                        Ok(has.as_bool())
                    });
                    BY_FORM.with_borrow_mut(|f| match sent {
                        Ok(true) => f.insert(t1.clone()),
                        _ => f.remove(&t1),
                    });
                    l1.set(id);
                    // The user expects the spinner now. The end of the load comes from below, which knows whether it
                    // still is the current one.
                    let _ = p1.send_event(Ev::Load(t1.clone(), true, url));
                    let _ = p1.send_event(Ev::LoadStart(t1.clone()));
                }
                Ok(())
            })),
            &mut tk,
        )?;
        wv.add_ContentLoading(
            &ContentLoadingEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args {
                    let (mut id, mut bad) = (0u64, windows_core::BOOL(0));
                    args.NavigationId(&mut id)?;
                    args.IsErrorPage(&mut bad)?;
                    crate::app::guard::nav_in(&t3, id);
                    if bad.as_bool() {
                        broken.set(id);
                    }
                    if id == l3.get() {
                        landed3.set(id);
                        // An error page waits for the end of the navigation, which says what went wrong.
                        if !bad.as_bool() {
                            let _ = p3.send_event(Ev::LoadError(t3.clone(), None));
                        }
                    }
                }
                Ok(())
            })),
            &mut tk,
        )?;
        wv.add_NavigationCompleted(
            &NavigationCompletedEventHandler::create(Box::new(move |wv, args| {
                let (Some(wv), Some(args)) = (wv, args) else {
                    return Ok(());
                };
                let (mut id, mut ok) = (0u64, windows_core::BOOL(0));
                args.NavigationId(&mut id)?;
                args.IsSuccess(&mut ok)?;
                if ok.as_bool() {
                    crate::app::guard::nav_in(&t2, id); // a page kept in memory may come back without ContentLoading
                }
                crate::app::guard::nav_done(&t2, id);
                if id != latest.get() {
                    return Ok(());
                }
                let mut s = windows::core::PWSTR::null();
                wv.Source(&mut s)?;
                let done = Ev::Load(t2.clone(), false, take_pwstr(s));
                let mut failed = None;
                if !ok.as_bool() {
                    let mut st = COREWEBVIEW2_WEB_ERROR_STATUS(0);
                    args.WebErrorStatus(&mut st)?;
                    let mut http = 0i32;
                    if let Ok(a2) = args.cast::<ICoreWebView2NavigationCompletedEventArgs2>() {
                        let _ = a2.HttpStatusCode(&mut http);
                    }
                    failed = load_error(st, http, broken2.get() == id, has_internet);
                    if failed.is_some() {
                        tracing::info!("page load failed: status {}", st.0);
                    }
                }
                // Cleared before the end of the load, which writes the history; set after it, which takes the visit out.
                let mut evs = vec![done];
                if let Some(e) = settled(ok.as_bool(), landed.get() == id, failed) {
                    let at = usize::from(e.is_some());
                    evs.insert(at, Ev::LoadError(t2.clone(), e));
                }
                for e in evs {
                    let _ = p2.send_event(e);
                }
                Ok(())
            })),
            &mut tk,
        )
    }
}

/// Sound state of a tab (speaker icon, mute).
fn hook_audio(wv: &ICoreWebView2, tab: &str, px: &EventLoopProxy<Ev>) -> windows_core::Result<()> {
    fn report(wv: Option<ICoreWebView2>, p: &EventLoopProxy<Ev>, t: &str) {
        let Some(w8) = wv.and_then(|w| w.cast::<ICoreWebView2_8>().ok()) else {
            return;
        };
        let (mut on, mut muted) = (windows_core::BOOL(0), windows_core::BOOL(0));
        // SAFETY: `w8` is an owned COM reference used on the UI thread; both BOOLs are live out-params.
        unsafe {
            let _ = w8.IsDocumentPlayingAudio(&mut on);
            let _ = w8.IsMuted(&mut muted);
        }
        let _ = p.send_event(Ev::Audio(t.to_string(), on.as_bool(), muted.as_bool()));
    }
    let w8: ICoreWebView2_8 = wv.cast()?;
    let mut tk = 0i64;
    let (p1, t1, p2, t2) = (px.clone(), tab.to_string(), px.clone(), tab.to_string());
    // SAFETY: `w8` is an owned COM reference on the UI thread, `tk` is a live out-param and the handlers
    // own everything they capture.
    unsafe {
        w8.add_IsDocumentPlayingAudioChanged(
            &IsDocumentPlayingAudioChangedEventHandler::create(Box::new(move |wv, _| {
                report(wv, &p1, &t1);
                Ok(())
            })),
            &mut tk,
        )?;
        w8.add_IsMutedChanged(
            &IsMutedChangedEventHandler::create(Box::new(move |wv, _| {
                report(wv, &p2, &t2);
                Ok(())
            })),
            &mut tk,
        )
    }
}

/// A page (video) asked for the whole screen: WebView2 only fills its own area, the app does the rest.
fn hook_fullscreen(
    wv: &ICoreWebView2,
    tab: &str,
    px: &EventLoopProxy<Ev>,
) -> windows_core::Result<()> {
    let (p, t, mut tk) = (px.clone(), tab.to_string(), 0i64);
    // SAFETY: `wv` is a live COM reference on the UI thread; `tk` and `b` are live out-params and the
    // handler owns everything it captures.
    unsafe {
        wv.add_ContainsFullScreenElementChanged(
            &ContainsFullScreenElementChangedEventHandler::create(Box::new(move |wv, _| {
                if let Some(wv) = wv {
                    let mut b = windows_core::BOOL(0);
                    wv.ContainsFullScreenElement(&mut b)?;
                    let _ = p.send_event(Ev::PageFull(t.clone(), b.as_bool()));
                }
                Ok(())
            })),
            &mut tk,
        )
    }
}

fn find_of(wv: &ICoreWebView2) -> windows_core::Result<ICoreWebView2Find> {
    // SAFETY: checked QueryInterface on a live COM reference; Find() returns an owned interface.
    unsafe { wv.cast::<ICoreWebView2_28>()?.Find() }
}

fn hook_find(wv: &ICoreWebView2, tab: &str, px: &EventLoopProxy<Ev>) -> windows_core::Result<()> {
    fn report(f: Option<ICoreWebView2Find>, p: &EventLoopProxy<Ev>, t: &str) {
        let Some(f) = f else { return };
        let (mut i, mut n) = (-1i32, 0i32);
        // SAFETY: `f` is the owned find object of a live view on the UI thread; `i` and `n` are out-params.
        unsafe {
            let _ = f.ActiveMatchIndex(&mut i);
            let _ = f.MatchCount(&mut n);
        }
        let _ = p.send_event(Ev::Found(t.to_string(), i, n));
    }
    let f = find_of(wv)?;
    let mut tk = 0i64;
    let (p1, t1, p2, t2) = (px.clone(), tab.to_string(), px.clone(), tab.to_string());
    // SAFETY: as in `hook_audio`.
    unsafe {
        f.add_MatchCountChanged(
            &FindMatchCountChangedEventHandler::create(Box::new(move |f, _| {
                report(f, &p1, &t1);
                Ok(())
            })),
            &mut tk,
        )?;
        f.add_ActiveMatchIndexChanged(
            &FindActiveMatchIndexChangedEventHandler::create(Box::new(move |f, _| {
                report(f, &p2, &t2);
                Ok(())
            })),
            &mut tk,
        )
    }
}

/// Highlight every match of `text` (no WebView2 dialog: the find bar is ours).
pub fn find_start(view: &WebView, text: &str) -> windows_core::Result<()> {
    let f = find_of(&view.webview())?;
    // SAFETY: owned COM references on the UI thread; the HSTRING outlives the synchronous call and COM
    // keeps its own reference to the completion handler.
    unsafe {
        let env: ICoreWebView2Environment15 = view.environment().cast()?;
        let o = env.CreateFindOptions()?;
        o.SetFindTerm(&windows::core::HSTRING::from(text))?;
        o.SetShouldHighlightAllMatches(true)?;
        o.SetSuppressDefaultFindDialog(true)?;
        f.Start(&o, &FindStartCompletedHandler::create(Box::new(|_| Ok(()))))
    }
}

pub fn find_step(view: &WebView, forward: bool) -> windows_core::Result<()> {
    let f = find_of(&view.webview())?;
    // SAFETY: owned COM reference on the UI thread, no pointers passed.
    unsafe {
        if forward {
            f.FindNext()
        } else {
            f.FindPrevious()
        }
    }
}

pub fn find_stop(view: &WebView) {
    if let Ok(f) = find_of(&view.webview()) {
        // SAFETY: owned COM reference on the UI thread, no pointers passed.
        let _ = unsafe { f.Stop() };
    }
}

pub fn set_muted(view: &WebView, muted: bool) -> windows_core::Result<()> {
    // SAFETY: checked QueryInterface; a synchronous call on the UI thread with a plain bool.
    unsafe { view.webview().cast::<ICoreWebView2_8>()?.SetIsMuted(muted) }
}

/// The system "Save as" dialog for the page.
pub fn save_as(view: &WebView) -> windows_core::Result<()> {
    // SAFETY: checked QueryInterface; COM keeps its own reference to the completion handler.
    unsafe {
        view.webview().cast::<ICoreWebView2_25>()?.ShowSaveAsUI(
            &ShowSaveAsUICompletedHandler::create(Box::new(|_, _| Ok(()))),
        )
    }
}

/// Keep the user's mouse and keyboard away from a page (or let them back in). Input an agent sends goes to the page
/// itself, not through this window, so it still works.
pub fn lock_input(view: &WebView, locked: bool) {
    let mut hwnd = HWND::default();
    // SAFETY: `hwnd` is a live out-param; it receives wry's container window, which lives as long as `view`.
    // EnableWindow only changes whether that window of ours takes input.
    unsafe {
        if view.controller().ParentWindow(&mut hwnd).is_ok() && !hwnd.is_invalid() {
            let _ = EnableWindow(hwnd, !locked);
        }
    }
}

/// Is a process with this id still running?
pub fn process_alive(pid: u32) -> bool {
    // SAFETY: the handle is checked, used for one zero-timeout wait and closed once.
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) else {
            return false;
        };
        let ended = WaitForSingleObject(h, 0) == windows::Win32::Foundation::WAIT_OBJECT_0;
        let _ = CloseHandle(h);
        !ended
    }
}

/// Cut `holes` (physical px relative to the page: x, y, w, h, corner radius) out of the page's window, so
/// the chrome below shows through and gets the mouse there. An empty list restores the full window.
pub fn cut_holes(view: &WebView, holes: &[[i32; 5]]) {
    let mut hwnd = HWND::default();
    // SAFETY: `hwnd` is a live out-param; it receives wry's container window, which lives as long as `view`.
    let ok = unsafe { view.controller().ParentWindow(&mut hwnd).is_ok() };
    if ok && !hwnd.is_invalid() {
        cut_window(hwnd, holes);
    }
}

/// A view of `size` with round corners of radius `r`, and `holes` (all in physical px).
pub fn cut_card(view: &WebView, size: [i32; 2], r: i32, holes: &[[i32; 5]]) {
    let mut hwnd = HWND::default();
    // SAFETY: as in `cut_holes`.
    let ok = unsafe { view.controller().ParentWindow(&mut hwnd).is_ok() };
    if ok && !hwnd.is_invalid() {
        cut(hwnd, Some((size, r)), holes);
    }
}

/// The same for any window of this thread.
pub fn cut_window(hwnd: HWND, holes: &[[i32; 5]]) {
    cut(hwnd, None, holes);
}

fn cut(hwnd: HWND, card: Option<([i32; 2], i32)>, holes: &[[i32; 5]]) {
    // SAFETY: a stale `hwnd` makes SetWindowRgn fail. Every region made here is owned by this function: the hole
    // regions are deleted after use, and `full` is handed to the system by a successful SetWindowRgn (and deleted
    // by us when that fails).
    unsafe {
        if holes.is_empty() && card.is_none() {
            SetWindowRgn(hwnd, None, true);
            return;
        }
        // Larger than any window: Windows clips the region to the window itself.
        let full = match card {
            Some(([w, h], r)) => CreateRoundRectRgn(0, 0, w + 1, h + 1, r * 2, r * 2),
            None => CreateRectRgn(0, 0, 32_000, 32_000),
        };
        for &[x, y, w, h, r] in holes {
            // The right and bottom edges of a rounded region are exclusive by one more pixel.
            let hole = CreateRoundRectRgn(x, y, x + w + 1, y + h + 1, r * 2, r * 2);
            CombineRgn(Some(full), Some(full), Some(hole), RGN_DIFF);
            let _ = DeleteObject(hole.into());
        }
        if SetWindowRgn(hwnd, Some(full), true) == 0 {
            let _ = DeleteObject(full.into());
        }
    }
}

fn pwstr(f: impl FnOnce(*mut windows::core::PWSTR) -> windows_core::Result<()>) -> String {
    let mut s = windows::core::PWSTR::null();
    if f(&mut s).is_err() {
        return String::new();
    }
    take_pwstr(s)
}

fn flag(f: impl FnOnce(*mut windows_core::BOOL) -> windows_core::Result<()>) -> bool {
    let mut b = windows_core::BOOL(0);
    f(&mut b).is_ok() && b.as_bool()
}

/// Put text on the clipboard.
pub fn copy_text(text: &str) -> bool {
    put_clipboard(text, &[])
}

/// Put a password on the clipboard, kept out of the clipboard history, the cloud and clipboard watchers.
/// Returns the number of the clipboard's content, for `clear_clipboard_if`.
pub fn copy_secret(text: &str) -> Option<u32> {
    use windows::Win32::System::DataExchange::GetClipboardSequenceNumber;
    let hidden = [
        "ExcludeClipboardContentFromMonitorProcessing",
        "CanIncludeInClipboardHistory",
        "CanUploadToCloudClipboard",
    ];
    // SAFETY: no arguments.
    put_clipboard(text, &hidden).then(|| unsafe { GetClipboardSequenceNumber() })
}

/// Empty the clipboard if it still holds what had the number `seq`.
pub fn clear_clipboard_if(seq: u32) {
    use windows::Win32::System::DataExchange::*;
    // SAFETY: no pointers; an opened clipboard is always closed.
    unsafe {
        if GetClipboardSequenceNumber() == seq && OpenClipboard(None).is_ok() {
            let _ = EmptyClipboard();
            let _ = CloseClipboard();
        }
    }
}

/// The text, and each of `zeroed` as a format whose value is a zero DWORD.
fn put_clipboard(text: &str, zeroed: &[&str]) -> bool {
    use windows::Win32::System::{DataExchange::*, Memory::*};
    const CF_UNICODETEXT: u32 = 13;
    let mut wide: Vec<u16> = text.encode_utf16().chain([0]).collect();
    // SAFETY: each memory block is as large as what is copied into it, is written only while locked, and belongs
    // to the system after a successful SetClipboardData (freed here when that fails). An opened clipboard is
    // always closed. The format names are owned HSTRINGs that live through the call.
    let ok = unsafe {
        let set = |format: u32, data: &[u8]| {
            let mem = GlobalAlloc(GMEM_MOVEABLE, data.len()).ok()?;
            let at = GlobalLock(mem) as *mut u8;
            if !at.is_null() {
                at.copy_from_nonoverlapping(data.as_ptr(), data.len());
                let _ = GlobalUnlock(mem);
                if SetClipboardData(format, Some(windows::Win32::Foundation::HANDLE(mem.0))).is_ok()
                {
                    return Some(());
                }
            }
            let _ = windows::Win32::Foundation::GlobalFree(Some(mem));
            None
        };
        if OpenClipboard(None).is_err() {
            return false;
        }
        let ok = (|| {
            EmptyClipboard().ok()?;
            // Before the text: a watcher must not see the text without them.
            for name in zeroed {
                let f = RegisterClipboardFormatW(&windows::core::HSTRING::from(*name));
                if f == 0 {
                    return None;
                }
                set(f, &0u32.to_ne_bytes())?;
            }
            let bytes = std::slice::from_raw_parts(wide.as_ptr().cast::<u8>(), wide.len() * 2);
            set(CF_UNICODETEXT, bytes)
        })();
        let _ = CloseClipboard();
        ok.is_some()
    };
    wide.fill(0);
    std::hint::black_box(&wide);
    ok
}

/// What Windows Hello said.
pub enum Hello {
    Yes,
    /// Cancelled or failed.
    No,
    /// This computer or account has no such check.
    Unavailable,
}

/// Ask Windows to check that it is the user, over the window `hwnd`. `done` runs on another thread.
pub fn hello(hwnd: isize, message: &str, done: impl FnOnce(Hello) + Send + 'static) {
    use windows::Security::Credentials::UI::{
        UserConsentVerificationResult as Said, UserConsentVerifier,
    };
    use windows::Win32::System::WinRT::IUserConsentVerifierInterop;
    /// The call for a window returns the same kind of operation as the one for an app without windows. Taking
    /// the type from that one saves a dependency on the crate that names it.
    fn for_window<T: windows::core::Interface>(
        _like: impl FnOnce(&windows::core::HSTRING) -> windows::core::Result<T>,
        hwnd: isize,
        message: &str,
    ) -> windows::core::Result<T> {
        let interop = windows::core::factory::<UserConsentVerifier, IUserConsentVerifierInterop>()?;
        // SAFETY: `hwnd` is the live main window (the caller runs on its thread); the HSTRING is an owned
        // temporary that lives through the call. `T` is the interface asked for, checked by the system.
        unsafe {
            interop.RequestVerificationForWindowAsync(
                HWND(hwnd as _),
                &windows::core::HSTRING::from(message),
            )
        }
    }
    let like = |m: &windows::core::HSTRING| UserConsentVerifier::RequestVerificationAsync(m);
    let op = for_window(like, hwnd, message);
    match op {
        Ok(op) => {
            std::thread::spawn(move || {
                done(match op.join() {
                    Ok(Said::Verified) => Hello::Yes,
                    Ok(
                        Said::DeviceNotPresent
                        | Said::NotConfiguredForUser
                        | Said::DisabledByPolicy,
                    ) => Hello::Unavailable,
                    _ => Hello::No,
                })
            });
        }
        Err(e) => {
            tracing::warn!("Windows Hello is not available: {e}");
            done(Hello::Unavailable);
        }
    }
}

/// First line of a selection, shortened for a menu label.
fn menu_text(sel: &str) -> String {
    let one = sel.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() > 30 {
        format!("{}…", one.chars().take(30).collect::<String>())
    } else {
        one
    }
}

/// Changes the native menu that is about to open (see `hook_page_menu`).
fn page_menu(
    wv: &ICoreWebView2,
    args: &ICoreWebView2ContextMenuRequestedEventArgs,
    tab: &str,
    isolated: bool,
    px: &EventLoopProxy<Ev>,
) -> windows_core::Result<()> {
    // SAFETY: as in `hook_page_menu`: everything is borrowed or owned for this synchronous call on the UI thread.
    unsafe {
        let env: ICoreWebView2Environment9 = wv.cast::<ICoreWebView2_2>()?.Environment()?.cast()?;
        let (items, target) = (args.MenuItems()?, args.ContextMenuTarget()?);
        let count = || {
            let mut n = 0u32;
            items.Count(&mut n).map(|()| n)
        };
        let name = |i: u32| {
            let it = items.GetValueAtIndex(i)?;
            let mut k = COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_COMMAND;
            it.Kind(&mut k)?;
            windows_core::Result::Ok((pwstr(|s| it.Name(s)), k))
        };
        for i in (0..count()?).rev() {
            let (n, k) = name(i)?;
            let useless = match n.as_str() {
                "openLinkInNewWindow" => true, // there is one window: it would be a tab as well
                "moreTools" => true,
                // Edge's "Import passwords". "Writing direction" has the same name, as a submenu.
                "other" => k == COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_COMMAND,
                _ => false,
            };
            if useless {
                items.RemoveValueAtIndex(i)?;
            }
        }
        // Position of a native item, or the end.
        let at = |want: &str| -> windows_core::Result<u32> {
            let n = count()?;
            for i in 0..n {
                if name(i)?.0 == want {
                    return Ok(i);
                }
            }
            Ok(n)
        };
        let line = |at: u32| -> windows_core::Result<()> {
            let sep = env.CreateContextMenuItem(
                &windows::core::HSTRING::new(),
                None,
                COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_SEPARATOR,
            )?;
            items.InsertValueAtIndex(at, &sep)
        };
        let add = |at: u32, label: &str, act: PageMenu| -> windows_core::Result<()> {
            let item = env.CreateContextMenuItem(
                &windows::core::HSTRING::from(label),
                None,
                COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_COMMAND,
            )?;
            let (p, t, mut tk) = (px.clone(), tab.to_string(), 0i64);
            item.add_CustomItemSelected(
                &CustomItemSelectedEventHandler::create(Box::new(move |_, _| {
                    let _ = p.send_event(Ev::PageMenu(t.clone(), act.clone()));
                    Ok(())
                })),
                &mut tk,
            )?;
            items.InsertValueAtIndex(at, &item)
        };
        let opens =
            |u: &str| crate::webviews::allowed_nav(u) && u.to_ascii_lowercase().starts_with("http");
        let (link, editable) = (
            flag(|b| target.HasLinkUri(b)),
            flag(|b| target.IsEditable(b)),
        );
        let mut kind = COREWEBVIEW2_CONTEXT_MENU_TARGET_KIND_PAGE;
        target.Kind(&mut kind)?;
        // The same command with the name people know from Chrome.
        let rename = |native: &str, label: &str, url: &str| -> windows_core::Result<()> {
            let i = at(native)?;
            if i < count()? && !url.is_empty() {
                items.RemoveValueAtIndex(i)?;
                add(i, label, PageMenu::Copy(url.into()))?;
            }
            Ok(())
        };
        if kind == COREWEBVIEW2_CONTEXT_MENU_TARGET_KIND_IMAGE {
            let src = pwstr(|s| target.SourceUri(s));
            rename("copyImageLocation", "Copy image address", &src)?;
            if opens(&src) {
                add(
                    at("saveImageAs")?,
                    "Open image in new tab",
                    PageMenu::Open(src),
                )?;
            }
        }
        if link {
            let url = pwstr(|s| target.LinkUri(s));
            rename("copyLinkLocation", "Copy link address", &url)?;
            if opens(&url) {
                add(0, "Open link in new tab", PageMenu::Open(url.clone()))?;
                let mut n = 1;
                if isolated {
                    let main = PageMenu::OpenMain(url.clone());
                    add(n, "Open link in new tab (Main)", main)?;
                    n += 1;
                }
                add(
                    n,
                    "Open link in split view",
                    PageMenu::OpenSplit(url.clone()),
                )?;
                add(
                    n + 1,
                    "Open link in private tab",
                    PageMenu::OpenPrivate(url),
                )?;
                line(n + 2)?;
            }
        }
        let selected = flag(|b| target.HasSelection(b));
        if selected && !editable {
            let sel = pwstr(|s| target.SelectionText(s));
            let q: String = sel.trim().chars().take(500).collect();
            if !q.is_empty() {
                let label = format!("Search the web for “{}”", menu_text(&q).replace('&', "&&"));
                // After the copy commands, as in Chrome.
                let copy = at("copy")?;
                let next = at("copyLinkToHighlight")?;
                let end = count()?;
                let pos = if next < end {
                    next + 1
                } else {
                    (copy + 1).min(end)
                };
                add(pos, &label, PageMenu::Search(q))?;
            }
        }
        if kind == COREWEBVIEW2_CONTEXT_MENU_TARGET_KIND_PAGE && !link && !selected && !editable {
            let page = pwstr(|s| target.PageUri(s));
            if opens(&page) {
                let i = at("inspectElement")?;
                add(i, "View page source", PageMenu::Source)?;
            }
        }
        // No separator at an end or beside another one.
        let mut below = true;
        for i in (0..count()?).rev() {
            let sep = name(i)?.1 == COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_SEPARATOR;
            if sep && (below || i == 0) {
                items.RemoveValueAtIndex(i)?;
            }
            below = sep;
        }
        Ok(())
    }
}

/// WebView2's own page menu stays (Back, Save as, Copy, spelling, Inspect while DevTools are on), completed with what
/// Chrome and Edge have: links and images open in tabs, a search for selected text, and the page source. Items that
/// lead nowhere in this browser are left out. Ours act in Rust: the page never learns about them.
fn hook_page_menu(
    wv: &ICoreWebView2,
    tab: &str,
    isolated: bool,
    px: &EventLoopProxy<Ev>,
) -> windows_core::Result<()> {
    let w11: ICoreWebView2_11 = wv.cast()?;
    let (px, tab, mut tk) = (px.clone(), tab.to_string(), 0i64);
    // SAFETY: COM references are owned or valid for the callback they arrive in, on the UI thread. Out-params
    // are live locals, `take_pwstr` frees returned strings, and the HSTRING labels outlive the synchronous
    // CreateContextMenuItem calls. The item handlers own what they capture.
    unsafe {
        w11.add_ContextMenuRequested(
            &ContextMenuRequestedEventHandler::create(Box::new(move |wv, args| {
                let (Some(wv), Some(args)) = (wv, args) else {
                    return Ok(());
                };
                // An error handed back to WebView2 would cost the whole menu: then it opens as it is.
                let done = page_menu(&wv, &args, &tab, isolated, &px);
                if let Err(e) = done {
                    tracing::warn!("page menu not completed: {e}");
                }
                Ok(())
            })),
            &mut tk,
        )
    }
}

/// The browser UI is not a web page: right-click shows our own menus, and text fields keep only the
/// editing commands (no Refresh, Save as or Print of the UI itself).
fn hook_chrome_menu(wv: &ICoreWebView2) -> windows_core::Result<()> {
    const KEEP: [&str; 8] = [
        "undo",
        "redo",
        "cut",
        "copy",
        "paste",
        "pasteAndMatchStyle",
        "selectAll",
        "emoji",
    ];
    let w11: ICoreWebView2_11 = wv.cast()?;
    let mut tk = 0i64;
    // SAFETY: as in `hook_page_menu`; the handler captures nothing.
    unsafe {
        w11.add_ContextMenuRequested(
            &ContextMenuRequestedEventHandler::create(Box::new(|_, args| {
                let Some(args) = args else { return Ok(()) };
                let target = args.ContextMenuTarget()?;
                if !flag(|b| target.IsEditable(b)) {
                    return args.SetHandled(true);
                }
                let items = args.MenuItems()?;
                let mut n = 0u32;
                items.Count(&mut n)?;
                for i in (0..n).rev() {
                    let name = pwstr(|s| items.GetValueAtIndex(i).and_then(|it| it.Name(s)));
                    if !KEEP.contains(&name.as_str()) {
                        items.RemoveValueAtIndex(i)?;
                    }
                }
                Ok(())
            })),
            &mut tk,
        )
    }
}

/// Mark this view's WebView2 profile for deletion (ICoreWebView2Profile8::Delete). WebView2 removes the
/// folder when the browser process exits (or at a later start if files are locked).
pub fn delete_profile(view: &WebView) -> windows_core::Result<()> {
    // SAFETY: `view.webview()` returns an ICoreWebView2 valid while the borrowed `view` lives. `cast` is a
    // checked QueryInterface that returns Err if unsupported; the resulting interfaces are owned
    // and released on drop. Profile8::Delete takes no Rust pointers and runs on the UI thread.
    unsafe {
        let wv13: ICoreWebView2_13 = view.webview().cast()?;
        let p8: ICoreWebView2Profile8 = wv13.Profile()?.cast()?;
        p8.Delete()
    }
}

/// A JPEG of the visible page, in memory only: it may show a private tab. `done` runs on the UI thread.
pub fn picture(
    view: &WebView,
    done: impl FnOnce(Option<Vec<u8>>) + 'static,
) -> windows_core::Result<()> {
    // SAFETY: `stream` is an owned memory stream; the clone in the handler keeps it alive until `done` ran. `Stat`
    // fills the live out-param, and `Read` gets a buffer of exactly the length passed with it.
    unsafe {
        let stream = SHCreateMemStream(None).ok_or_else(windows_core::Error::from_thread)?;
        let s2 = stream.clone();
        let handler = CapturePreviewCompletedHandler::create(Box::new(move |r| {
            let read = || -> windows_core::Result<Vec<u8>> {
                let mut st = STATSTG::default();
                s2.Stat(&mut st, STATFLAG_NONAME)?;
                s2.Seek(0, STREAM_SEEK_SET, None)?;
                let mut buf = vec![0u8; st.cbSize as usize];
                let mut n = 0u32;
                s2.Read(buf.as_mut_ptr().cast(), buf.len() as u32, Some(&mut n))
                    .ok()?;
                buf.truncate(n as usize);
                Ok(buf)
            };
            done(r.and_then(|()| read()).ok().filter(|b| !b.is_empty()));
            Ok(())
        }));
        view.webview().CapturePreview(
            COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_JPEG,
            &stream,
            &handler,
        )
    }
}

/// Let Windows draw its blurred desktop behind the window (acrylic). False where Windows cannot.
pub fn set_glass(hwnd: isize, on: bool) -> bool {
    let h = HWND(hwnd as *mut _);
    let kind = if on {
        DWMSBT_TRANSIENTWINDOW
    } else {
        DWMSBT_NONE
    };
    // SAFETY: our own live window; the call copies the value it is pointed to, with its exact size.
    unsafe {
        DwmSetWindowAttribute(
            h,
            DWMWA_SYSTEMBACKDROP_TYPE,
            (&raw const kind).cast(),
            size_of_val(&kind) as u32,
        )
        .is_ok()
            && on
    }
}

/// ICoreWebView2::CapturePreview (PNG) into `path`. `done` runs on the UI thread once the file is
/// complete (or the capture failed). The view should be visible/live or the capture may be blank.
pub fn capture(
    view: &WebView,
    path: &std::path::Path,
    done: impl FnOnce(std::result::Result<(), String>) + 'static,
) -> std::result::Result<(), String> {
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: `wide` is a NUL-terminated UTF-16 buffer owned by this function; SHCreateStreamOnFileW only
    // reads it during the call. `stream` is an owned IStream and `s2` is a clone that keeps it alive
    // inside the completion handler until `done` runs. `&stream` and `&handler` borrow locals that
    // outlive the synchronous CapturePreview call; COM takes its own references to them.
    unsafe {
        let stream = SHCreateStreamOnFileW(
            windows::core::PCWSTR(wide.as_ptr()),
            (STGM_CREATE | STGM_WRITE | STGM_SHARE_DENY_WRITE).0,
        )
        .map_err(|e| e.to_string())?;
        let s2 = stream.clone();
        let handler = CapturePreviewCompletedHandler::create(Box::new(move |r| {
            drop(s2); // closes the file before `done` observes it
            done(r.map_err(|e| e.to_string()));
            Ok(())
        }));
        view.webview()
            .CapturePreview(
                if path.extension().is_some_and(|e| e == "jpg") {
                    COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_JPEG
                } else {
                    COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG
                },
                &stream,
                &handler,
            )
            .map_err(|e| e.to_string())
    }
}

/// Chrome webview: our own shortcuts live in the UI, so WebView2's built-in accelerators are off.
/// A crashed chrome process asks the loop to reload it.
pub fn hook_chrome(view: &WebView, proxy: EventLoopProxy<Ev>) -> windows_core::Result<()> {
    // SAFETY: `view.controller()` and `CoreWebView2()` return owned COM references valid while `view` lives.
    // `cast` is a checked QueryInterface (errors propagate via `?`). The handler moves `proxy` in as
    // an owned value, and `token` is a live out-param. Runs on the UI thread.
    unsafe {
        let wv = view.controller().CoreWebView2()?;
        let st: ICoreWebView2Settings3 = wv.Settings()?.cast()?;
        st.SetAreBrowserAcceleratorKeysEnabled(false)?;
        hook_keys(&view.controller(), proxy.clone(), true)?;
        let got = FocusChangedEventHandler::create(Box::new(|_, _| {
            CHROME_KEYS.set(true);
            Ok(())
        }));
        view.controller().add_GotFocus(&got, &mut 0i64)?;
        if let Err(e) = hook_chrome_menu(&wv) {
            tracing::warn!("chrome context menu hook failed: {e}");
        }
        let mut token = 0i64;
        wv.add_ProcessFailed(
            &ProcessFailedEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args {
                    let mut k = COREWEBVIEW2_PROCESS_FAILED_KIND(0);
                    args.ProcessFailedKind(&mut k)?;
                    let (mut reason, mut code) = (COREWEBVIEW2_PROCESS_FAILED_REASON(0), 0i32);
                    if let Ok(a2) = args.cast::<ICoreWebView2ProcessFailedEventArgs2>() {
                        let _ = a2.Reason(&mut reason);
                        let _ = a2.ExitCode(&mut code);
                    }
                    tracing::warn!(
                        "chrome ProcessFailed: kind={} reason={} exit_code={code:#x}",
                        k.0,
                        reason.0
                    );
                    if k == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED
                        || k == COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED
                    {
                        let all = k == COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED;
                        let _ = proxy.send_event(Ev::ChromeCrashed(all));
                    }
                }
                Ok(())
            })),
            &mut token,
        )?;
    }
    Ok(())
}

/// ICoreWebView2_8::IsDocumentPlayingAudio; false when unsupported.
pub fn playing_audio(view: &WebView) -> bool {
    // SAFETY: `cast` to ICoreWebView2_8 is a checked QueryInterface (let-else returns false on failure). The
    // BOOL `b` is a live local out-param and the call is synchronous on the UI thread.
    unsafe {
        let Ok(w8) = view.webview().cast::<ICoreWebView2_8>() else {
            return false;
        };
        let mut b = windows_core::BOOL(0);
        w8.IsDocumentPlayingAudio(&mut b).is_ok() && b.as_bool()
    }
}

/// Memory saver: lower (or restore) the page's memory target (ICoreWebView2_19). Best effort.
pub fn set_memory_low(view: &WebView, low: bool) {
    // SAFETY: Checked QueryInterface to ICoreWebView2_19 (`if let Ok`); the owned interface is used only
    // inside this block. The call is synchronous on the UI thread and its result is best-effort.
    unsafe {
        if let Ok(w19) = view.webview().cast::<ICoreWebView2_19>() {
            let _ = w19.SetMemoryUsageTargetLevel(if low {
                COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
            } else {
                COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
            });
        }
    }
}

/// ICoreWebView2_3::TrySuspend (needs a hidden view). Page state is kept. Any script Flux runs in the page ends the pause.
/// `refused` runs when the engine did not pause it, which it may do for reasons of its own: the page goes on then.
pub fn try_suspend(view: &WebView, refused: impl Fn() + Clone + 'static) {
    // SAFETY: Checked QueryInterface to ICoreWebView2_3 (`if let Ok`). `h` is an owned handler passed by
    // reference; COM keeps its own reference until the async completion. Runs on the UI thread.
    unsafe {
        if let Ok(w3) = view.webview().cast::<ICoreWebView2_3>() {
            let no = refused.clone();
            let h = TrySuspendCompletedHandler::create(Box::new(move |r, paused| {
                if r.is_err() || !paused {
                    no();
                }
                Ok(())
            }));
            if w3.TrySuspend(&h).is_err() {
                refused();
            }
        }
    }
}

pub fn resume(view: &WebView) {
    // SAFETY: Checked QueryInterface to ICoreWebView2_3 (`if let Ok`); the owned interface is used only
    // inside this block. Resume takes no pointers and runs synchronously on the UI thread.
    unsafe {
        if let Ok(w3) = view.webview().cast::<ICoreWebView2_3>() {
            let _ = w3.Resume();
        }
    }
}

/// Delete browsing data written since `start_epoch_s` (0 = ever) from this view's profile.
pub fn clear_data(
    view: &WebView,
    cookies: bool,
    cache: bool,
    start_epoch_s: f64,
    done: impl FnOnce(bool) + 'static,
) -> windows_core::Result<()> {
    let mut kinds = 0;
    if cookies {
        kinds |= COREWEBVIEW2_BROWSING_DATA_KINDS_ALL_SITE.0;
    }
    if cache {
        kinds |= COREWEBVIEW2_BROWSING_DATA_KINDS_DISK_CACHE.0
            | COREWEBVIEW2_BROWSING_DATA_KINDS_CACHE_STORAGE.0;
    }
    // SAFETY: checked QueryInterfaces on a live view on the UI thread; `done` is moved into the handler,
    // which COM keeps until it completes.
    unsafe {
        let p: ICoreWebView2Profile2 = view
            .webview()
            .cast::<ICoreWebView2_13>()?
            .Profile()?
            .cast()?;
        let h = ClearBrowsingDataCompletedHandler::create(Box::new(move |r| {
            done(r.is_ok());
            Ok(())
        }));
        let kinds = COREWEBVIEW2_BROWSING_DATA_KINDS(kinds);
        p.ClearBrowsingDataInTimeRange(kinds, start_epoch_s, f64::MAX, &h)
    }
}

/// Remove cached HTTP/media files (and optionally CacheStorage) written before `end_epoch_s` from this
/// view's profile. Never cookies, local storage, IndexedDB, service workers or passwords: only these
/// two data kinds are ever passed. `done` runs on the UI thread.
pub fn clear_cache(
    view: &WebView,
    cache_storage: bool,
    end_epoch_s: f64,
    done: impl FnOnce(std::result::Result<(), String>) + 'static,
) -> std::result::Result<(), String> {
    // SAFETY: `cast` calls are checked QueryInterfaces whose errors are propagated. `done` is moved into the
    // 'static handler, `kinds` is a plain value, and `p2`/`h` are owned locals that outlive the
    // synchronous ClearBrowsingDataInTimeRange call; COM holds the handler until it completes.
    unsafe {
        let wv13: ICoreWebView2_13 = view.webview().cast().map_err(|e| e.to_string())?;
        let p2: ICoreWebView2Profile2 = wv13
            .Profile()
            .and_then(|p| p.cast())
            .map_err(|e| e.to_string())?;
        let mut kinds = COREWEBVIEW2_BROWSING_DATA_KINDS_DISK_CACHE;
        if cache_storage {
            kinds = COREWEBVIEW2_BROWSING_DATA_KINDS(
                kinds.0 | COREWEBVIEW2_BROWSING_DATA_KINDS_CACHE_STORAGE.0,
            );
        }
        let h = ClearBrowsingDataCompletedHandler::create(Box::new(move |r| {
            done(r.map_err(|e| e.to_string()));
            Ok(())
        }));
        p2.ClearBrowsingDataInTimeRange(kinds, 0.0, end_epoch_s, &h)
            .map_err(|e| e.to_string())
    }
}

/// Raw CDP call on a page view (main thread only); `session` = an attached iframe target, "" = the page. `done` runs on the UI thread with the result JSON
/// or an error message.
pub fn cdp_call(
    view: &WebView,
    session: &str,
    method: &str,
    params: &str,
    done: impl FnOnce(std::result::Result<String, String>) + 'static,
) -> std::result::Result<(), String> {
    let handler = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |hr, json| {
        done(match hr {
            Err(e) if json.is_empty() => Err(e.to_string()),
            Err(_) => Err(json),
            Ok(()) => Ok(json),
        });
        Ok(())
    }));
    // SAFETY: The HSTRING temporaries are owned and live until the end of the call expression. `handler` is
    // an owned 'static boxed closure (`done` moved in) borrowed for the synchronous call; COM keeps its
    // own reference until completion. Must run on the UI thread (see the doc comment above).
    unsafe {
        let (method, params) = (
            windows::core::HSTRING::from(method),
            windows::core::HSTRING::from(params),
        );
        if session.is_empty() {
            view.webview()
                .CallDevToolsProtocolMethod(&method, &params, &handler)
        } else {
            view.webview().cast::<ICoreWebView2_11>().and_then(|w| {
                w.CallDevToolsProtocolMethodForSession(
                    &windows::core::HSTRING::from(session),
                    &method,
                    &params,
                    &handler,
                )
            })
        }
    }
    .map_err(|e| e.to_string())
}

static DEVTOOLS_ALLOWED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Runtime DevTools switch (Developer Mode + `devtools_shortcut`); read by the key handler and new views.
pub fn set_devtools_allowed(on: bool) {
    DEVTOOLS_ALLOWED.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub fn devtools_allowed() -> bool {
    DEVTOOLS_ALLOWED.load(std::sync::atomic::Ordering::Relaxed)
}

/// Enable or disable WebView2's DevTools (F12, context-menu Inspect) for one view.
pub fn set_devtools_view(view: &WebView, on: bool) {
    // SAFETY: `webview()` is the live ICoreWebView2 of `view`; Settings() returns an owned interface or Err
    // (ignored); SetAreDevToolsEnabled takes a plain bool. Runs on the UI thread.
    unsafe {
        if let Ok(s) = view.webview().Settings() {
            let _ = s.SetAreDevToolsEnabled(on);
        }
    }
}

/// Pages get no way to send Flux a message. Nothing listens to page views anyway; this takes the way itself out.
pub fn no_messages(view: &WebView) {
    // SAFETY: as in `set_devtools_view`; both setters take plain bools.
    unsafe {
        if let Ok(s) = view.webview().Settings() {
            let _ = s.SetIsWebMessageEnabled(false);
            let _ = s.SetAreHostObjectsAllowed(false);
        }
    }
}

/// Open the DevTools window of a page view (caller checked Developer Mode).
pub fn open_devtools(view: &WebView) {
    set_devtools_view(view, true);
    // SAFETY: `webview()` is the live ICoreWebView2 of `view`; OpenDevToolsWindow has no pointer arguments.
    unsafe {
        let _ = view.webview().OpenDevToolsWindow();
    }
}

/// Forward the given CDP events of this view to the event loop as `Ev::Cdp(tab, session, method, params json)`.
/// The returned receivers must stay alive as long as the view does.
pub fn cdp_subscribe(
    view: &WebView,
    tab: &str,
    events: &[&str],
    proxy: &EventLoopProxy<Ev>,
) -> Vec<ICoreWebView2DevToolsProtocolEventReceiver> {
    let mut out = vec![];
    for name in events {
        // SAFETY: GetDevToolsProtocolEventReceiver returns an owned receiver or Err (handled by `let Ok ... else`).
        // `name` is a &str valid for the call and the HSTRING is an owned temporary. Runs on the UI thread.
        let r = unsafe {
            let wv = view.webview();
            wv.GetDevToolsProtocolEventReceiver(&windows::core::HSTRING::from(*name))
        };
        let Ok(rx) = r else { continue };
        let (p, t, n) = (proxy.clone(), tab.to_string(), name.to_string());
        let h = DevToolsProtocolEventReceivedEventHandler::create(Box::new(move |_, args| {
            if let Some(args) = args {
                let mut s = windows::core::PWSTR::null();
                // SAFETY: `args` is a borrowed COM interface supplied by WebView2 for the duration of this callback.
                // `s` is a null PWSTR out-param; ownership of the string it receives passes to the webview2_com
                // `take_pwstr` helper on the next line.
                unsafe { args.ParameterObjectAsJson(&mut s)? };
                let mut from = windows::core::PWSTR::null();
                if let Ok(a) = args.cast::<ICoreWebView2DevToolsProtocolEventReceivedEventArgs2>() {
                    // SAFETY: as above; `a` is an owned interface to the same arguments.
                    let _ = unsafe { a.SessionId(&mut from) };
                }
                let from = take_pwstr(from);
                let _ = p.send_event(Ev::Cdp(t.clone(), from, n.clone(), take_pwstr(s)));
            }
            Ok(())
        }));
        let mut token = 0i64;
        // SAFETY: `rx` is an owned receiver from GetDevToolsProtocolEventReceiver, `h` is an owned handler and
        // `token` a live out-param. Runs on the UI thread. COM keeps `h` alive for the subscription, and
        // `rx` is returned to the caller so the subscription lives as long as the caller keeps it.
        if unsafe { rx.add_DevToolsProtocolEventReceived(&h, &mut token) }.is_ok() {
            out.push(rx);
        }
    }
    out
}

/// Parse a Runtime.evaluate reply: exception -> Err(text), else the by-value result (undefined -> null).
pub fn cdp_result(v: &serde_json::Value) -> std::result::Result<serde_json::Value, String> {
    if let Some(ex) = v.get("exceptionDetails") {
        let msg = ex
            .pointer("/exception/description")
            .or_else(|| ex.get("text"))
            .and_then(|m| m.as_str())
            .unwrap_or("script error");
        return Err(msg.to_string());
    }
    Ok(v.pointer("/result/value")
        .cloned()
        .unwrap_or(serde_json::Value::Null))
}

// SAFETY: Win32 window procedure invoked by the system; `hwnd`, `msg`, `w` and `l` are valid for this
// message. Only the WM_NCCALCSIZE branch dereferences `l`: when `w` is nonzero, lParam points to an
// NCCALCSIZE_PARAMS owned by the system for the duration of this call, and it is read and written
// only here. Every other message goes to DefSubclassProc, which is sound for this subclass chain.
unsafe extern "system" fn edge_proc(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    unsafe {
        if msg == WM_NCCALCSIZE && w.0 != 0 && !IsZoomed(hwnd).as_bool() {
            // Let Windows compute the (invisible) resize borders on left/right/bottom, but keep the
            // original top so content reaches the very top edge. Maximized falls through to tao's work-area fit.
            let p = l.0 as *mut NCCALCSIZE_PARAMS;
            let top = (*p).rgrc[0].top;
            let r = DefWindowProcW(hwnd, msg, w, l);
            (*p).rgrc[0].top = top;
            return r;
        }
        DefSubclassProc(hwnd, msg, w, l)
    }
}

/// Frameless windows: keep the thick frame's invisible side/bottom resize borders, content flush at the top.
pub fn install_edge_resize(hwnd: isize) {
    // SAFETY: PRECONDITION (caller): `hwnd` must be a live top-level window owned by the UI thread; it is not
    // validated here. The block passes it only to SetWindowSubclass and SetWindowPos, and `edge_proc`
    // matches the subclass signature. Subclass id 0xD07 is unique per window.
    unsafe {
        let h = HWND(hwnd as _);
        let _ = SetWindowSubclass(h, Some(edge_proc), 0xD07, 0);
        // Re-run WM_NCCALCSIZE now that the subclass is in place.
        let _ = SetWindowPos(
            h,
            None,
            0,
            0,
            0,
            0,
            SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}

pub enum Nav {
    Back,
    Forward,
    Stop,
}

pub fn navigate(view: &WebView, op: Nav) -> windows_core::Result<()> {
    // SAFETY: `view.webview()` returns an ICoreWebView2 valid while `view` lives. GoBack, GoForward and Stop are
    // synchronous COM calls on the UI thread that take no pointers from Rust.
    unsafe {
        let wv = view.webview();
        match op {
            Nav::Back => wv.GoBack(),
            Nav::Forward => wv.GoForward(),
            Nav::Stop => wv.Stop(),
        }
    }
}

/// Working set of the Flux process in MB.
pub fn app_mem_mb() -> Option<f64> {
    // SAFETY: GetCurrentProcess returns a pseudo-handle valid in this process (no CloseHandle needed). `c` is a
    // default-initialised PROCESS_MEMORY_COUNTERS and `cb` is its exact size, as the API requires.
    unsafe {
        let mut c = PROCESS_MEMORY_COUNTERS::default();
        let cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        GetProcessMemoryInfo(GetCurrentProcess(), &mut c, cb).ok()?;
        Some((c.WorkingSetSize as f64 / 1_048_576.0 * 10.0).round() / 10.0)
    }
}

/// Summed working set (MB) of this app's WebView2 processes (browser, renderers, GPU, utilities). Shared pages
/// are counted once per process, so this over-reports versus Task Manager's private memory.
/// Second value: private memory of the same processes and of this one.
pub fn browser_mem_mb() -> Option<(f64, f64)> {
    let pids = crate::procs::tree_pids();
    let mut bytes = 0usize;
    // SAFETY: GetCurrentProcess is a pseudo-handle that needs no close. Each OpenProcess handle `h` is owned here
    // and closed right after its use; `c` is a local whose size is passed with it.
    unsafe {
        let mut private = crate::procs::mem_mb(GetCurrentProcess())?;
        for pid in pids {
            if let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
                let mut c = PROCESS_MEMORY_COUNTERS::default();
                let cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
                if GetProcessMemoryInfo(h, &mut c, cb).is_ok() {
                    bytes += c.WorkingSetSize;
                }
                private += crate::procs::mem_mb(h).unwrap_or(0.0);
                let _ = CloseHandle(h);
            }
        }
        Some((
            (bytes as f64 / 1_048_576.0 * 10.0).round() / 10.0,
            private.round(),
        ))
    }
}

/// Process id of the WebView2 browser process behind a view.
pub fn browser_pid(view: &WebView) -> Option<u32> {
    let mut pid = 0u32;
    // SAFETY: `view.webview()` returns an ICoreWebView2 valid while `view` lives. `pid` is a live u32 out-param
    // and the call is synchronous on the UI thread.
    unsafe { view.webview().BrowserProcessId(&mut pid).ok()? };
    (pid != 0).then_some(pid)
}

/// Wait (at most `total` overall) for the given processes to exit; returns how many are still running.
pub fn wait_exit(pids: &[u32], total: std::time::Duration) -> usize {
    let end = std::time::Instant::now() + total;
    let mut alive = 0;
    for &pid in pids {
        // SAFETY: OpenProcess returns an owned handle with SYNCHRONIZE access only (let-else skips failures). It is
        // passed to WaitForSingleObject and closed with CloseHandle in the same iteration and is not used
        // afterwards. A reused pid can only yield a handle to a different process; this affects the count
        // returned, not memory safety.
        unsafe {
            let Ok(h) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) else {
                continue; // already gone
            };
            let ms = end
                .saturating_duration_since(std::time::Instant::now())
                .as_millis() as u32;
            if WaitForSingleObject(h, ms).0 != 0 {
                alive += 1;
            }
            let _ = CloseHandle(h);
        }
    }
    alive
}

/// Fresh cache folder size (automation `get_state`, benchmarks).
pub fn cache_now(root: Option<&std::path::Path>) -> Option<f64> {
    root.map(crate::perf::cache_size_mb)
}

/// Out of sight at once, also while the engine does not answer. Hiding a window is not enough for that: the pages in it
/// belong to the engine, and Windows waits for them.
pub fn vanish(hwnd: isize) {
    use windows::core::BOOL;
    use windows::Win32::Graphics::Dwm::DWMWA_CLOAK;
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
    use windows::Win32::UI::Shell::{ITaskbarList, TaskbarList};
    use windows::Win32::UI::WindowsAndMessaging::DisableProcessWindowsGhosting;
    let (hwnd, on) = (HWND(hwnd as *mut _), BOOL(1));
    // SAFETY: `hwnd` is the main window of this process, on its own thread. `on` outlives the call, which gets its exact
    // size and only reads it. The taskbar object is owned here, and COM runs on this thread since the first WebView.
    unsafe {
        let size = std::mem::size_of::<BOOL>() as u32;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_CLOAK, (&raw const on).cast(), size);
        // Or Windows would show a picture of it with "not responding".
        DisableProcessWindowsGhosting();
        let bar = CoCreateInstance::<_, ITaskbarList>(&TaskbarList, None, CLSCTX_INPROC_SERVER);
        if let Ok(bar) = bar {
            let _ = bar.HrInit().and_then(|_| bar.DeleteTab(hwnd));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::map_shortcut as m;

    #[test]
    fn an_error_stays_until_a_document_replaces_it() {
        use super::settled;
        use crate::model::LoadError::Refused;
        // "Try again" fails again: set anew, never cleared in between.
        assert_eq!(settled(false, true, Some(Refused)), Some(Some(Refused)));
        assert_eq!(settled(false, false, Some(Refused)), Some(Some(Refused)));
        // Stop, or a download from an error page: the view still holds Edge's error page.
        assert_eq!(settled(false, false, None), None);
        // A certificate warning is a page of the engine that must be seen.
        assert_eq!(settled(false, true, None), Some(None));
        assert_eq!(settled(true, true, None), Some(None));
        // Back from the page cache: no ContentLoading, but it worked.
        assert_eq!(settled(true, false, None), Some(None));
    }

    #[test]
    fn a_blocking_dns_server_is_recognised() {
        use super::nowhere;
        let ip = |s: &str| s.parse().unwrap();
        assert!(nowhere(&[ip("0.0.0.0")]) && nowhere(&[ip("0.0.0.0"), ip("0.0.0.0")]));
        // A name for development points at this computer.
        assert!(!nowhere(&[ip("127.0.0.1")]));
        assert!(!nowhere(&[]) && !nowhere(&[ip("0.0.0.0"), ip("192.0.2.1")]));
    }

    #[test]
    fn load_errors_map_to_tab_error() {
        use super::load_error;
        use crate::model::LoadError;
        use webview2_com::Microsoft::Web::WebView2::Win32::*;
        let on = |s| load_error(s, 0, false, || true);
        assert_eq!(
            on(COREWEBVIEW2_WEB_ERROR_STATUS_DISCONNECTED),
            Some(LoadError::Offline)
        );
        let dns = COREWEBVIEW2_WEB_ERROR_STATUS_HOST_NAME_NOT_RESOLVED;
        assert_eq!(on(dns), Some(LoadError::NotFound));
        assert_eq!(
            load_error(dns, 0, false, || false),
            Some(LoadError::Offline)
        );
        for s in [
            COREWEBVIEW2_WEB_ERROR_STATUS_CANNOT_CONNECT,
            COREWEBVIEW2_WEB_ERROR_STATUS_CONNECTION_RESET,
            COREWEBVIEW2_WEB_ERROR_STATUS_SERVER_UNREACHABLE,
        ] {
            assert_eq!(on(s), Some(LoadError::Refused));
        }
        assert_eq!(
            on(COREWEBVIEW2_WEB_ERROR_STATUS_TIMEOUT),
            Some(LoadError::Timeout)
        );
        assert_eq!(
            on(COREWEBVIEW2_WEB_ERROR_STATUS_UNEXPECTED_ERROR),
            Some(LoadError::Failed)
        );
        assert_eq!(on(COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED), None);
        assert_eq!(on(COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_EXPIRED), None);
        // The server answered (error status or a download): no error page.
        assert_eq!(
            load_error(
                COREWEBVIEW2_WEB_ERROR_STATUS_CONNECTION_ABORTED,
                200,
                false,
                || true
            ),
            None
        );
        // An error status: the page of the site stays, and without one ours comes instead of Edge's.
        let http = |n, empty| load_error(COREWEBVIEW2_WEB_ERROR_STATUS_UNKNOWN, n, empty, || true);
        assert_eq!(http(403, false), None);
        assert_eq!(http(403, true), Some(LoadError::Http(403)));
        assert_eq!(
            serde_json::to_value([LoadError::Http(503), LoadError::NotFound]).unwrap(),
            serde_json::json!(["http_503", "not_found"])
        );
    }

    #[test]
    fn shortcuts() {
        let c = |vk| m(vk, true, false, false);
        let cs = |vk| m(vk, true, true, false);
        let a = |vk| m(vk, false, false, true);
        let k = |vk| m(vk, false, false, false);
        let is = |got: Option<&str>, want: &str| assert_eq!(got, Some(want));
        is(c(0x54), "new_tab");
        is(cs(0x54), "reopen_closed");
        is(c(0x57), "close_tab");
        is(c(0x73), "close_tab");
        is(c(0x09), "flip_next");
        is(cs(0x09), "flip_prev");
        is(cs(0x55), "profiles");
        is(m(0x4E, false, true, true), "split");
        is(c(0x22), "next_tab");
        is(c(0x21), "prev_tab");
        is(c(0x31), "tab_1");
        is(c(0x39), "tab_9");
        is(c(0x69), "tab_9");
        is(cs(0x21), "move_left");
        is(cs(0x22), "move_right");
        is(cs(0x4E), "new_temp");
        is(cs(0x4C), "lock_profile");
        is(c(0x44), "bookmark");
        is(cs(0x4B), "duplicate");
        is(cs(0x42), "toggle_bookmarks_bar");
        is(cs(0x4F), "bookmarks");
        is(c(0x48), "history");
        is(c(0x4A), "downloads");
        is(cs(0x2E), "clear_data");
        is(c(0x4C), "focus_address");
        is(a(0x44), "focus_address");
        is(c(0x45), "focus_search");
        is(a(0x25), "back");
        is(a(0x27), "forward");
        is(a(0x24), "home");
        is(k(0x74), "reload");
        is(c(0x74), "hard_reload");
        is(cs(0x52), "hard_reload");
        is(c(0x46), "find");
        is(k(0x72), "find_next");
        is(c(0x47), "group_tabs");
        is(cs(0x47), "new_group");
        is(m(0x72, false, true, false), "find_prev");
        is(c(0x50), "print");
        is(c(0x55), "view_source");
        is(cs(0x50), "pin");
        is(c(0x53), "save_page");
        is(cs(0xBB), "zoom_in");
        is(c(0x6D), "zoom_out");
        is(c(0x30), "zoom_reset");
        is(k(0x7A), "fullscreen");
        is(k(0x75), "cycle_focus");
        is(m(0x1B, false, true, false), "task_manager");
        is(cs(0x4D), "device_mode");
        is(cs(0x45), "toggle_dock");
        is(c(0xBC), "settings");
        // Keys that belong to the page: plain typing, Esc, Ctrl+B (bold), Ctrl+A/C/V/X/Z, AltGr (Ctrl+Alt).
        for vk in [0x42, 0x41, 0x43, 0x56, 0x58, 0x5A] {
            assert_eq!(c(vk), None);
        }
        assert_eq!(k(0x54), None);
        assert_eq!(k(0x1B), None);
        assert_eq!(m(0x45, true, false, true), None);
        assert_eq!(m(0xBB, true, false, true), None);
    }

    #[test]
    fn menu_text_is_one_short_line() {
        assert_eq!(super::menu_text(" a\n b "), "a b");
        assert_eq!(super::menu_text(&"é".repeat(50)).chars().count(), 31);
    }

    #[test]
    fn only_the_same_extension_may_open_its_pages() {
        let (a, b) = ("a".repeat(32), "b".repeat(32));
        let u = |id: &str| format!("chrome-extension://{id}/x.html");
        assert!(super::same_extension(&u(&a), &u(&a)));
        assert!(!super::same_extension(&u(&b), &u(&a)));
        assert!(!super::same_extension("https://site.example/", &u(&a)));
        assert!(!super::same_extension("", &u(&a)));
        assert!(!super::same_extension(
            "chrome-extension://",
            "chrome-extension://"
        ));
    }

    #[test]
    fn cdp() {
        use super::*;
        assert_eq!(
            cdp_result(&serde_json::json!({"result":{"type":"number","value":3}})).unwrap(),
            3
        );
        assert!(
            cdp_result(&serde_json::json!({"result":{"type":"undefined"}}))
                .unwrap()
                .is_null()
        );
        let e = cdp_result(
            &serde_json::json!({"result":{},"exceptionDetails":{"text":"Uncaught","exception":{"description":"Error: boom"}}}),
        );
        assert_eq!(e.unwrap_err(), "Error: boom");
    }
}
