//! DevTools beside the page. WebView2 only opens its DevTools as a window of their own; that very window is put
//! into ours (OD-025). Nothing of them is copied and no debugging port is opened. UI thread only.
use crate::{platform, Ev};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use tao::event_loop::EventLoopProxy;
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, FindWindowExW, GetClassNameW, GetWindowLongPtrW, GetWindowRect,
    GetWindowTextW, IsWindow, PostMessageW, SetParent, SetWindowLongPtrW, SetWindowPos,
    EVENT_OBJECT_DESTROY, EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_SHOW, GWL_STYLE, HWND_TOP,
    OBJID_WINDOW, SWP_ASYNCWINDOWPOS, SWP_FRAMECHANGED, SWP_HIDEWINDOW, SWP_NOACTIVATE,
    SWP_NOZORDER, SWP_SHOWWINDOW, WINDOW_EX_STYLE, WINEVENT_OUTOFCONTEXT, WM_CLOSE, WS_CHILD,
    WS_CLIPCHILDREN, WS_CLIPSIBLINGS, WS_POPUP,
};

/// Title bar and frame of a normal window: given back when the DevTools become one again.
const FRAME: isize = 0x00CF_0000;

struct Watch {
    px: EventLoopProxy<Ev>,
    /// Browser process -> its hooks.
    hooks: HashMap<u32, Vec<HWINEVENTHOOK>>,
    /// Windows reported as DevTools and not yet gone.
    known: HashSet<isize>,
}

thread_local! {
    static WATCH: RefCell<Option<Watch>> = const { RefCell::new(None) };
}

/// Report the DevTools windows of these browser processes from now on (`Ev::Devtools`). Cheap to call again.
pub fn watch(pids: Vec<u32>, px: &EventLoopProxy<Ev>) {
    WATCH.with_borrow_mut(|w| {
        let w = w.get_or_insert_with(|| Watch {
            px: px.clone(),
            hooks: HashMap::new(),
            known: HashSet::new(),
        });
        for pid in pids {
            w.hooks.entry(pid).or_insert_with(|| {
                [
                    EVENT_OBJECT_SHOW,
                    EVENT_OBJECT_NAMECHANGE,
                    EVENT_OBJECT_DESTROY,
                ]
                .into_iter()
                .map(|e| {
                    // SAFETY: `on_event` has the required signature and touches only this thread's own data;
                    // out-of-context hooks call it on this thread, from its message loop. No module is needed.
                    unsafe {
                        SetWinEventHook(e, e, None, Some(on_event), pid, 0, WINEVENT_OUTOFCONTEXT)
                    }
                })
                .filter(|h| !h.is_invalid())
                .collect()
            });
        }
    });
}

/// DevTools are switched off: no hook stays (OD-020).
pub fn unwatch() {
    let old = WATCH.with_borrow_mut(Option::take);
    for h in old
        .into_iter()
        .flat_map(|w| w.hooks.into_values())
        .flatten()
    {
        // SAFETY: a hook this thread installed and has not removed yet.
        unsafe {
            let _ = UnhookWinEvent(h);
        }
    }
}

unsafe extern "system" fn on_event(
    _: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    object: i32,
    child: i32,
    _: u32,
    _: u32,
) {
    if object != OBJID_WINDOW.0 || child != 0 || hwnd.is_invalid() {
        return;
    }
    let id = hwnd.0 as isize;
    let gone = event == EVENT_OBJECT_DESTROY;
    if !gone && !is_devtools(hwnd) {
        return;
    }
    WATCH.with_borrow_mut(|w| {
        let Some(w) = w else { return };
        let news = if gone {
            w.known.remove(&id)
        } else {
            w.known.insert(id)
        };
        if news {
            let _ = w.px.send_event(Ev::Devtools(id, !gone));
        }
    });
}

fn is_devtools_title(class: &str, title: &str) -> bool {
    class == "Chrome_WidgetWin_1" && title.starts_with("DevTools")
}

fn is_devtools(h: HWND) -> bool {
    let (mut c, mut t) = ([0u16; 32], [0u16; 32]);
    // SAFETY: the buffers are live and passed with their length. For a window of another process
    // GetWindowTextW reads the stored title and sends no message. A window that is gone yields 0.
    let (c_len, t_len, style) = unsafe {
        (
            GetClassNameW(h, &mut c),
            GetWindowTextW(h, &mut t),
            GetWindowLongPtrW(h, GWL_STYLE),
        )
    };
    let s = |b: &[u16], n: i32| String::from_utf16_lossy(&b[..n.max(0) as usize]);
    style & WS_CHILD.0 as isize == 0 && is_devtools_title(&s(&c, c_len), &s(&t, t_len))
}

/// The DevTools of one tab: docked while `host` is set, else a window of their own.
pub struct DevWin {
    pub tab: String,
    win: HWND,
    /// Our child window that clips the title bar of the DevTools away.
    host: Option<HWND>,
    /// What was applied last, so that nothing is repainted for nothing.
    at: Option<([i32; 4], Vec<[i32; 5]>)>,
}

impl DevWin {
    pub fn new(tab: String, id: isize) -> Self {
        Self {
            tab,
            win: HWND(id as _),
            host: None,
            at: None,
        }
    }

    pub fn is(&self, id: isize) -> bool {
        self.win.0 as isize == id
    }

    pub fn docked(&self) -> bool {
        self.host.is_some()
    }

    pub fn alive(&self) -> bool {
        // SAFETY: IsWindow accepts any value.
        unsafe { IsWindow(Some(self.win)).as_bool() }
    }

    /// Put the window into `main` (hidden until `place`).
    pub fn dock(&mut self, main: isize) {
        if self.docked() || !self.alive() {
            return;
        }
        // SAFETY: `main` is the live main window of this thread. `win` may vanish at any time because another
        // process owns it: every call then fails without effect. The host is owned by `self`.
        unsafe {
            let Ok(host) = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                None,
                WS_CHILD | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
                0,
                0,
                1,
                1,
                Some(HWND(main as _)),
                None,
                None,
                None,
            ) else {
                return;
            };
            let _ = SetWindowPos(self.win, None, 0, 0, 0, 0, HIDE);
            let style = GetWindowLongPtrW(self.win, GWL_STYLE);
            let child = (style & !(FRAME | WS_POPUP.0 as isize)) | WS_CHILD.0 as isize;
            SetWindowLongPtrW(self.win, GWL_STYLE, child);
            if SetParent(self.win, Some(host)).is_err() {
                SetWindowLongPtrW(self.win, GWL_STYLE, style);
                let _ = DestroyWindow(host);
                return;
            }
            self.host = Some(host);
            self.at = None;
        }
    }

    /// Show the docked DevTools at `r` (x, y, w, h in physical px of the main window), or hide them.
    pub fn place(&mut self, r: Option<[i32; 4]>, holes: Vec<[i32; 5]>, scale: f64) {
        let Some(host) = self.host else { return };
        let want = r.map(|r| (r, holes));
        if self.at == want {
            return;
        }
        // SAFETY: as in `dock`. SetWindowPos on the other process's window is asynchronous: a busy DevTools
        // window cannot hold up this thread.
        unsafe {
            if let Some(([x, y, w, h], holes)) = &want {
                let [l, t, r, b] = self.frame(scale);
                let flags = SWP_NOACTIVATE | SWP_NOZORDER | SWP_ASYNCWINDOWPOS | SWP_SHOWWINDOW;
                if self.at.as_ref().is_none_or(|a| a.0 != [*x, *y, *w, *h]) {
                    let _ = SetWindowPos(self.win, None, -l, -t, w + l + r, h + t + b, flags);
                }
                platform::cut_window(host, holes);
                let _ = SetWindowPos(
                    host,
                    Some(HWND_TOP),
                    *x,
                    *y,
                    *w,
                    *h,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            } else {
                let _ = SetWindowPos(host, None, 0, 0, 1, 1, SWP_NOACTIVATE | SWP_HIDEWINDOW);
            }
        }
        self.at = want;
    }

    /// Title bar and borders the DevTools draw themselves (left, top, right, bottom).
    fn frame(&self, scale: f64) -> [i32; 4] {
        let px = |v: f64| (v * scale).round() as i32;
        let (mut a, mut b) = (RECT::default(), RECT::default());
        // SAFETY: both RECTs are live out-params; a window that is gone leaves them empty.
        unsafe {
            let page = FindWindowExW(
                Some(self.win),
                None,
                w!("Chrome_RenderWidgetHostHWND"),
                None,
            );
            if let Ok(page) = page {
                let _ = GetWindowRect(self.win, &mut a);
                let _ = GetWindowRect(page, &mut b);
            }
        }
        let f = [
            b.left - a.left,
            b.top - a.top,
            a.right - b.right,
            a.bottom - b.bottom,
        ];
        let ok = b.right > b.left && f[1] > 0 && f.iter().all(|v| (0..=px(80.0)).contains(v));
        if ok {
            f
        } else {
            [px(7.0), px(30.0), px(7.0), px(7.0)]
        }
    }

    /// Back to a window of its own, near the main one.
    pub fn undock(&mut self, main: isize) {
        let Some(host) = self.host.take() else { return };
        self.at = None;
        // SAFETY: as in `dock`; the DevTools leave the host before it is destroyed.
        unsafe {
            let _ = SetWindowPos(self.win, None, 0, 0, 0, 0, HIDE);
            let _ = SetParent(self.win, None);
            let style = GetWindowLongPtrW(self.win, GWL_STYLE);
            let top = (style & !(WS_CHILD.0 as isize)) | FRAME;
            SetWindowLongPtrW(self.win, GWL_STYLE, top);
            let mut m = RECT::default();
            let _ = GetWindowRect(HWND(main as _), &mut m);
            let (w, h) = ((m.right - m.left) * 3 / 4, (m.bottom - m.top) * 3 / 4);
            let _ = SetWindowPos(
                self.win,
                Some(HWND_TOP),
                m.left + 60,
                m.top + 60,
                w,
                h,
                SWP_SHOWWINDOW | SWP_FRAMECHANGED | SWP_ASYNCWINDOWPOS,
            );
            let _ = DestroyWindow(host);
        }
    }

    /// Ask the DevTools to close, as their own close button does. `Ev::Devtools(_, false)` follows.
    pub fn close(&self) {
        // SAFETY: posting to a window that is gone fails without effect.
        unsafe {
            let _ = PostMessageW(Some(self.win), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
}

const HIDE: windows::Win32::UI::WindowsAndMessaging::SET_WINDOW_POS_FLAGS =
    windows::Win32::UI::WindowsAndMessaging::SET_WINDOW_POS_FLAGS(
        SWP_HIDEWINDOW.0
            | SWP_NOACTIVATE.0
            | SWP_NOZORDER.0
            | windows::Win32::UI::WindowsAndMessaging::SWP_NOMOVE.0
            | windows::Win32::UI::WindowsAndMessaging::SWP_NOSIZE.0,
    );

impl Drop for DevWin {
    fn drop(&mut self) {
        if let Some(h) = self.host.take() {
            // SAFETY: the host belongs to `self` and this thread; what is still in it goes with it.
            unsafe {
                let _ = DestroyWindow(h);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::is_devtools_title;

    #[test]
    fn only_devtools_windows_are_taken() {
        let c = "Chrome_WidgetWin_1";
        assert!(is_devtools_title(c, "DevTools - example.com/"));
        assert!(!is_devtools_title(c, "Browser Task Manager"));
        assert!(!is_devtools_title(c, ""));
        assert!(!is_devtools_title("Window Class", "DevTools"));
    }
}
