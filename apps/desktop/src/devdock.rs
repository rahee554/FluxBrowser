//! DevTools beside the page. WebView2 only opens its DevTools as a window of their own; that very window is put
//! into ours (OD-025). Nothing of them is copied and no debugging port is opened. UI thread only.
use crate::{platform, Ev};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use tao::event_loop::EventLoopProxy;
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, MOD_NOREPEAT, VK_ESCAPE,
};
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, FindWindowExW, GetClassNameW, GetGUIThreadInfo,
    GetWindowLongPtrW, GetWindowRect, GetWindowTextW, IsChild, IsIconic, IsWindow, PostMessageW,
    SetForegroundWindow, SetParent, SetWindowLongPtrW, SetWindowPos, ShowWindowAsync,
    EVENT_OBJECT_CREATE, EVENT_OBJECT_DESTROY, EVENT_OBJECT_FOCUS, EVENT_OBJECT_NAMECHANGE,
    EVENT_OBJECT_SHOW, EVENT_SYSTEM_FOREGROUND, GUITHREADINFO, GWL_STYLE, HWND_MESSAGE, HWND_TOP,
    OBJID_WINDOW, SWP_ASYNCWINDOWPOS, SWP_FRAMECHANGED, SWP_HIDEWINDOW, SWP_NOACTIVATE,
    SWP_NOZORDER, SWP_SHOWWINDOW, SW_RESTORE, WINDOW_EX_STYLE, WINEVENT_OUTOFCONTEXT, WM_CLOSE,
    WM_HOTKEY, WS_CHILD, WS_CLIPCHILDREN, WS_CLIPSIBLINGS, WS_POPUP,
};

/// Title bar and frame of a normal window: given back when the DevTools become one again.
const FRAME: isize = 0x00CF_0000;

struct Watch {
    px: EventLoopProxy<Ev>,
    /// Browser process -> its hooks.
    hooks: HashMap<u32, Vec<HWINEVENTHOOK>>,
    /// Windows reported as DevTools and not yet gone.
    known: HashSet<isize>,
    /// Our main window while DevTools belong inside it; None = they stay windows of their own.
    main: Option<isize>,
    /// Closes the DevTools with Esc; there while any are open and the setting is on.
    esc: Option<Rc<Esc>>,
    esc_on: bool,
    /// Windows taken in when they were created, before they had a name or were shown: no window flashes up.
    early: HashMap<isize, (DevWin, isize)>,
}

/// How long such a window may stay without a name.
const UNNAMED: std::time::Duration = std::time::Duration::from_secs(4);

thread_local! {
    static WATCH: RefCell<Option<Watch>> = const { RefCell::new(None) };
}

/// Report the DevTools windows of these browser processes from now on (`Ev::Devtools`). Cheap to call again.
/// `main` = the window they are docked in.
pub fn watch(pids: Vec<u32>, main: Option<isize>, px: &EventLoopProxy<Ev>) {
    // Nothing of `Esc` is made or dropped while WATCH is borrowed: that may bring window events in.
    let old = WATCH.with_borrow_mut(|w| {
        let w = w.get_or_insert_with(|| Watch {
            px: px.clone(),
            hooks: HashMap::new(),
            known: HashSet::new(),
            main: None,
            esc: None,
            esc_on: false,
            early: HashMap::new(),
        });
        w.main = main;
        let had = w.hooks.len();
        for pid in pids {
            w.hooks.entry(pid).or_insert_with(|| {
                [
                    EVENT_OBJECT_CREATE,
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
        // Esc listens for the focus in each browser process: a new one needs new hooks (`esc` follows).
        w.esc.take_if(|_| w.hooks.len() != had)
    });
    drop(old);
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
    if event == EVENT_OBJECT_CREATE {
        return take_early(hwnd);
    }
    let gone = event == EVENT_OBJECT_DESTROY;
    if gone {
        let early = WATCH.with_borrow_mut(|w| w.as_mut().and_then(|w| w.early.remove(&id)));
        drop(early); // its host window goes after the borrow
    } else if !is_devtools(hwnd) {
        // A name of something else: not ours after all.
        if event == EVENT_OBJECT_NAMECHANGE && named(hwnd) {
            give_back(id);
        }
        return;
    }
    let news = WATCH.with_borrow_mut(|w| {
        let Some(w) = w else { return false };
        let news = if gone {
            w.known.remove(&id)
        } else {
            w.known.insert(id)
        };
        if news {
            let _ = w.px.send_event(Ev::Devtools(id, !gone));
        }
        news
    });
    if news {
        esc_sync();
    }
}

/// Whether Esc closes the DevTools that have the keyboard.
pub fn esc(on: bool) {
    WATCH.with_borrow_mut(|w| {
        if let Some(w) = w {
            w.esc_on = on;
        }
    });
    esc_sync();
}

/// Make or drop `Esc` as needed: decided under a borrow of WATCH, done after it.
fn esc_sync() {
    let (old, pids) = WATCH.with_borrow_mut(|w| match w {
        Some(w) if !w.wants_esc() => (w.esc.take(), None),
        Some(w) if w.esc.is_none() => (None, Some(w.hooks.keys().copied().collect::<Vec<_>>())),
        _ => (None, None),
    });
    drop(old);
    let Some(new) = pids.and_then(|p| Esc::new(p.into_iter())) else {
        return;
    };
    let new = Rc::new(new);
    // An event meanwhile may have made one, or the last DevTools are gone.
    let inside = WATCH.with_borrow_mut(|w| {
        let w = w.as_mut().filter(|w| w.wants_esc() && w.esc.is_none())?;
        w.esc = Some(new.clone());
        Some(w.focused().is_some())
    });
    if let Some(inside) = inside {
        new.hold(inside);
    }
}

impl Watch {
    fn wants_esc(&self) -> bool {
        self.esc_on && !self.known.is_empty()
    }

    /// The DevTools window that has the keyboard now.
    fn focused(&self) -> Option<HWND> {
        let mut g = GUITHREADINFO {
            cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: `g` is a live out-param with its size set; thread 0 = the one in front. IsChild accepts any
        // window, also one that is gone.
        unsafe {
            GetGUIThreadInfo(0, &mut g).ok()?;
            let at = g.hwndFocus;
            self.known
                .iter()
                .map(|w| HWND(*w as _))
                .find(|w| *w == at || IsChild(*w, at).as_bool())
        }
    }
}

/// Esc in the DevTools. They are a window of the browser process that takes its own keys, so Windows is asked for
/// this one key, and only while the keyboard is inside a DevTools window: everywhere else Esc is as ever, and no
/// other key is ever seen.
struct Esc {
    /// A window of ours that is never shown; it gets the key.
    win: HWND,
    hooks: Vec<HWINEVENTHOOK>,
    held: Cell<bool>,
}

impl Esc {
    fn new(pids: impl Iterator<Item = u32>) -> Option<Self> {
        // SAFETY: a plain message-only window of this thread; `esc_proc` has the signature of a subclass and is
        // removed with the window. `on_focus` is as `on_event` in `watch`.
        unsafe {
            let win = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                None,
                Default::default(),
                0,
                0,
                0,
                0,
                Some(HWND_MESSAGE),
                None,
                None,
                None,
            )
            .ok()?;
            if !SetWindowSubclass(win, Some(esc_proc), 1, 0).as_bool() {
                let _ = DestroyWindow(win);
                return None;
            }
            let hook =
                |e, pid| SetWinEventHook(e, e, None, Some(on_focus), pid, 0, WINEVENT_OUTOFCONTEXT);
            let mut hooks = vec![hook(EVENT_SYSTEM_FOREGROUND, 0)];
            hooks.extend(
                pids.chain([std::process::id()])
                    .map(|p| hook(EVENT_OBJECT_FOCUS, p)),
            );
            hooks.retain(|h| !h.is_invalid());
            Some(Self {
                win,
                hooks,
                held: Cell::new(false),
            })
        }
    }

    /// Never called while WATCH is borrowed.
    fn hold(&self, on: bool) {
        // Set first: a nested event then finds it done.
        if self.held.replace(on) == on {
            return;
        }
        // SAFETY: the window is ours and alive as long as `self`.
        unsafe {
            if on {
                // Another program may have the key already: then Esc does not close, nothing else changes.
                if RegisterHotKey(Some(self.win), 1, MOD_NOREPEAT, VK_ESCAPE.0 as u32).is_err() {
                    self.held.set(false);
                }
            } else {
                let _ = UnregisterHotKey(Some(self.win), 1);
            }
        }
    }
}

impl Drop for Esc {
    fn drop(&mut self) {
        self.hold(false);
        // SAFETY: hooks and window were made by this thread and are given up once.
        unsafe {
            for h in self.hooks.drain(..) {
                let _ = UnhookWinEvent(h);
            }
            let _ = DestroyWindow(self.win);
        }
    }
}

unsafe extern "system" fn on_focus(
    _: HWINEVENTHOOK,
    _: u32,
    _: HWND,
    _: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    focus_changed();
}

/// Hold Esc only while the keyboard is inside a DevTools window.
fn focus_changed() {
    let now = WATCH.with(|w| {
        let w = w.try_borrow().ok()?;
        let w = w.as_ref()?;
        Some((w.esc.clone()?, w.focused()))
    });
    if let Some((esc, at)) = now {
        esc.hold(at.is_some());
    }
}

// SAFETY: called by Windows on this thread with valid arguments; everything but our key goes on to DefSubclassProc.
unsafe extern "system" fn esc_proc(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    unsafe {
        if msg == WM_HOTKEY {
            let at = WATCH.with(|w| w.try_borrow().ok()?.as_ref()?.focused());
            match at {
                Some(at) => DevWin::new(String::new(), at.0 as isize).close(),
                None => focus_changed(), // none of them has the keyboard: give the key back
            }
            return LRESULT(0);
        }
        DefSubclassProc(hwnd, msg, w, l)
    }
}

/// Only the DevTools have a window with a title bar in the browser process (dialogs and menus are drawn in ours or
/// have none). It is created about 30 ms before it is shown and gets its name much later, so it is taken in now; if
/// the name says something else, or never comes, `give_back` undoes it.
fn take_early(hwnd: HWND) {
    let Some(main) = WATCH.with_borrow(|w| w.as_ref().and_then(|w| w.main)) else {
        return;
    };
    let mut c = [0u16; 32];
    // SAFETY: as in `is_devtools`.
    let (n, style) = unsafe {
        (
            GetClassNameW(hwnd, &mut c),
            GetWindowLongPtrW(hwnd, GWL_STYLE),
        )
    };
    let class = String::from_utf16_lossy(&c[..n.max(0) as usize]);
    if class != "Chrome_WidgetWin_1"
        || style & FRAME != FRAME
        || style & (WS_CHILD.0 | WS_POPUP.0) as isize != 0
    {
        return;
    }
    let id = hwnd.0 as isize;
    let mut d = DevWin::new(String::new(), id);
    d.dock(main);
    if !d.docked() {
        return;
    }
    let _replaced = WATCH.with_borrow_mut(|w| {
        let w = w.as_mut()?;
        let replaced = w.early.insert(id, (d, main));
        let px = w.px.clone();
        std::thread::spawn(move || {
            std::thread::sleep(UNNAMED);
            let _ = px.send_event(Ev::DevtoolsUnnamed(id));
        });
        replaced
    });
}

/// A window taken in too early becomes a window of its own again.
pub fn give_back(id: isize) {
    let d = WATCH.with_borrow_mut(|w| w.as_mut()?.early.remove(&id));
    if let Some((mut d, main)) = d {
        d.undock(main);
    }
}

/// The DevTools window that was just reported, already docked when it was taken in early.
pub fn claim(tab: String, id: isize) -> DevWin {
    let early = WATCH.with_borrow_mut(|w| w.as_mut().and_then(|w| w.early.remove(&id)));
    match early {
        Some((mut d, _)) => {
            d.tab = tab;
            d
        }
        None => DevWin::new(tab, id),
    }
}

fn named(h: HWND) -> bool {
    let mut t = [0u16; 8];
    // SAFETY: as in `is_devtools`.
    unsafe { GetWindowTextW(h, &mut t) > 0 }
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
    let early = || {
        WATCH.with_borrow(|w| {
            w.as_ref()
                .is_some_and(|w| w.early.contains_key(&(h.0 as isize)))
        })
    };
    (style & WS_CHILD.0 as isize == 0 || early()) && is_devtools_title(&s(&c, c_len), &s(&t, t_len))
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

    /// Bring a window of its own to the front. Its process may not do that itself while Flux is in front.
    pub fn front(&self) {
        // SAFETY: plain window calls; one that is gone makes them fail without effect.
        unsafe {
            if IsIconic(self.win).as_bool() {
                let _ = ShowWindowAsync(self.win, SW_RESTORE);
            }
            let _ = SetForegroundWindow(self.win);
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
