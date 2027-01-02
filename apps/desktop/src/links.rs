//! Links from other programs (OD-051): `flux.exe --open-link "<address>"` opens it in a normal tab, in the Flux that runs or in
//! this one. The installer tells Windows that Flux is a browser (installer/flux.iss); only the user can make it the default
//! one, in the settings of Windows.
//!
//! Files (OD-052): `flux.exe --open-file "<path>"` opens a PDF or SVG file the same way. Only the very files that came in like
//! this may open: no website, link, typed address or agent gets to another file of the computer.
//!
//! Anybody can send an address here, so nothing but a web address or such a file counts, and nothing else of the command
//! line does.
use crate::Ev;
use std::{
    collections::HashSet,
    path::{Component, Path, Prefix},
    sync::{Mutex, OnceLock, RwLock},
};
use tao::event_loop::EventLoopProxy;
use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    System::DataExchange::COPYDATASTRUCT,
    UI::{
        Shell::{
            AssocQueryStringW, DefSubclassProc, IsUserAnAdmin, SetWindowSubclass, ASSOCF_NONE,
            ASSOCSTR_PROGID,
        },
        WindowsAndMessaging::{
            ChangeWindowMessageFilterEx, SendMessageTimeoutW, MSGFLT_ALLOW, SMTO_ABORTIFHUNG,
            WM_COPYDATA,
        },
    },
};

const FLAG: &str = "--open-link";
const FILE_FLAG: &str = "--open-file";
/// The kinds of files installer/flux.iss registers.
const KINDS: [&str; 2] = ["pdf", "svg"];
/// The name installer/flux.iss registers for web addresses.
const PROG_ID: &str = "FluxHTML";
const MAX: usize = 32_000;
/// Marks a message as one of ours ("Flux").
const MARK: usize = 0x466c_7578;

/// The address in a form a tab may open. `None` for everything that is not a web address.
pub fn web(address: &str) -> Option<String> {
    let a = address.trim();
    if a.len() > MAX || a.chars().any(char::is_control) {
        return None;
    }
    let u = url::Url::parse(a).ok()?;
    let ok = matches!(u.scheme(), "http" | "https") && u.host_str().is_some_and(|h| !h.is_empty());
    let u = String::from(u);
    (ok && crate::webviews::allowed_nav(&u)).then_some(u)
}

/// The address of a PDF or SVG file on a drive or a network share. Whether it is there shows when it opens.
fn file(path: &str) -> Option<String> {
    if path.len() > MAX || path.chars().any(char::is_control) {
        return None;
    }
    let p = Path::new(path);
    let kind = p.extension()?.to_str()?.to_ascii_lowercase();
    let on = match p.components().next()? {
        Component::Prefix(x) => matches!(x.kind(), Prefix::Disk(_) | Prefix::UNC(..)),
        _ => false,
    };
    // A second colon names a hidden stream of a file, not a file.
    let plain = !path.get(2..)?.contains(':');
    (KINDS.contains(&kind.as_str()) && on && plain && p.is_absolute())
        .then(|| url::Url::from_file_path(p).ok().map(String::from))?
}

/// The same for an address made by `file`.
fn file_url(address: &str) -> Option<String> {
    let u = url::Url::parse(address).ok()?;
    (u.scheme() == "file").then(|| file(u.to_file_path().ok()?.to_str()?))?
}

static OPENED: RwLock<Option<HashSet<String>>> = RwLock::new(None);

/// From now on a tab may show this file. Only for what another program sent, and for the tabs of the last time.
pub fn open_file(address: &str) -> Option<String> {
    let u = file_url(address)?;
    let mut m = OPENED.write().unwrap_or_else(|e| e.into_inner());
    m.get_or_insert_default().insert(u.clone());
    Some(u)
}

/// No tab may show this file any more.
pub fn close_file(address: &str) {
    let u = address.split('#').next().unwrap_or("");
    let mut m = OPENED.write().unwrap_or_else(|e| e.into_inner());
    m.get_or_insert_default().remove(u);
}

/// This is the address of a file that came in through `open_file`. A place in it (`#page=2`) does not matter.
pub fn is_open_file(address: &str) -> bool {
    let u = address.split('#').next().unwrap_or("");
    let m = OPENED.read().unwrap_or_else(|e| e.into_inner());
    m.as_ref().is_some_and(|m| m.contains(u))
}

/// The address of a file that no page may load: every one the user did not open, other than a picture beside one that is
/// open or in a folder there.
pub fn shut(address: &str, image: bool) -> bool {
    let beside = || {
        // A coded slash would lead out of the folder.
        let low = address.to_ascii_lowercase();
        let m = OPENED.read().unwrap_or_else(|e| e.into_inner());
        let dir = |f: &String| f.rfind('/').is_some_and(|i| address.starts_with(&f[..=i]));
        !low.contains("%5c")
            && !low.contains("%2f")
            && m.as_ref().is_some_and(|m| m.iter().any(dir))
    };
    let Ok(u) = url::Url::parse(address) else {
        return address
            .get(..5)
            .is_some_and(|s| s.eq_ignore_ascii_case("file:"));
    };
    let here = u.host_str().is_none_or(str::is_empty);
    u.scheme() == "file" && !is_open_file(address) && !(image && here && beside())
}

/// What another program wants opened. Nothing that follows the address is read: it could carry a switch of its own.
pub fn asked(args: &[String]) -> Option<String> {
    match args {
        [flag, address, ..] if flag == FLAG => web(address),
        [flag, path, ..] if flag == FILE_FLAG => file(path),
        [address, ..] => web(address).or_else(|| file(address)),
        [] => None,
    }
}

/// This start is for a link, whether it can be opened or not: the other switches do not count.
pub fn is_link_start(args: &[String]) -> bool {
    args.first().is_some_and(|a| a == FLAG || a == FILE_FLAG) || asked(args).is_some()
}

/// Hand the address to the window of the Flux that runs. False = it did not take it.
pub fn hand_over(window: HWND, address: &str) -> bool {
    let data = COPYDATASTRUCT {
        dwData: MARK,
        cbData: address.len() as u32,
        lpData: address.as_ptr() as *mut _,
    };
    let mut r = 0usize;
    // SAFETY: `data` and the bytes it points to outlive the call, which returns only when the window has answered or the time
    // is over; the system copies them for the other process, which does not write to them.
    let sent = unsafe {
        SendMessageTimeoutW(
            window,
            WM_COPYDATA,
            WPARAM(0),
            LPARAM(std::ptr::from_ref(&data) as isize),
            SMTO_ABORTIFHUNG,
            10_000,
            Some(&mut r),
        )
    };
    sent.0 != 0 && r == 1
}

static TO: OnceLock<Mutex<EventLoopProxy<Ev>>> = OnceLock::new();

/// Let `window` take addresses that `hand_over` sends.
pub fn listen(window: isize, proxy: EventLoopProxy<Ev>) {
    let _ = TO.set(Mutex::new(proxy));
    // SAFETY: our own live window, on its thread; `taken` matches the signature and the id is used for nothing else.
    let ok = unsafe { SetWindowSubclass(HWND(window as _), Some(taken), 0xD08, 0) };
    // SAFETY: as above. Also from programs with fewer rights, should Flux run as administrator: `web` checks what comes.
    let _ =
        unsafe { ChangeWindowMessageFilterEx(HWND(window as _), WM_COPYDATA, MSGFLT_ALLOW, None) };
    if !ok.as_bool() {
        tracing::warn!("links of other programs cannot be taken");
    }
}

unsafe extern "system" fn taken(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    if msg == WM_COPYDATA {
        // SAFETY: Windows gives a pointer to a structure and a copy of its bytes, both valid while this message is handled.
        // A null pointer or an unlikely size is not followed.
        let bytes = unsafe {
            (l.0 as *const COPYDATASTRUCT)
                .as_ref()
                .filter(|d| d.dwData == MARK && !d.lpData.is_null() && d.cbData as usize <= MAX)
                .map(|d| std::slice::from_raw_parts(d.lpData as *const u8, d.cbData as usize))
        };
        let url = bytes
            .and_then(|b| std::str::from_utf8(b).ok())
            .and_then(|a| web(a).or_else(|| file_url(a)))
            // An administrator signs in to no server for a program with fewer rights.
            // SAFETY: asks about our own process.
            .filter(|u| {
                !u.starts_with("file:")
                    || u.starts_with("file:///")
                    || !unsafe { IsUserAnAdmin() }.as_bool()
            });
        let to = TO.get().and_then(|p| p.lock().ok());
        // Opened later, not inside this message (see `Views::may_build`).
        let sent = url
            .zip(to)
            .map(|(u, p)| p.send_event(Ev::OpenLink(u)).is_ok());
        return LRESULT(isize::from(sent == Some(true)));
    }
    // SAFETY: hands on what this procedure was given.
    unsafe { DefSubclassProc(hwnd, msg, w, l) }
}

/// "yes" / "no": Flux opens the links of other programs. `None`: this copy is not registered with Windows as a browser.
pub fn default_browser() -> Option<&'static str> {
    registered().then(|| match prog_id(w!("https")).as_deref() {
        Some(PROG_ID) => "yes",
        _ => "no",
    })
}

fn prog_id(scheme: PCWSTR) -> Option<String> {
    let mut buf = [0u16; 260];
    let mut n = buf.len() as u32;
    // SAFETY: `n` is the size of `buf`, which the call fills with a string that ends in a zero.
    let r = unsafe {
        AssocQueryStringW(
            ASSOCF_NONE,
            ASSOCSTR_PROGID,
            scheme,
            None,
            Some(PWSTR(buf.as_mut_ptr())),
            &mut n,
        )
    };
    let end = buf.iter().position(|c| *c == 0)?;
    r.is_ok().then(|| String::from_utf16_lossy(&buf[..end]))
}

/// The command Windows has for our links starts this very program.
fn registered() -> bool {
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_SZ};
    let mut buf = [0u16; 1024];
    let mut n = std::mem::size_of_val(&buf) as u32;
    // SAFETY: `n` is the size of `buf` in bytes; the value is a string, which this call always ends with a zero.
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Classes\\FluxHTML\\shell\\open\\command"),
            None,
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut n),
        )
    };
    let Some(end) = buf.iter().position(|c| *c == 0).filter(|_| r.is_ok()) else {
        return false;
    };
    let command = String::from_utf16_lossy(&buf[..end]).to_lowercase();
    std::env::current_exe().is_ok_and(|exe| {
        command.starts_with(&format!("\"{}\"", exe.to_string_lossy().to_lowercase()))
    })
}

/// The page of Flux in the settings of Windows, where the user chooses.
pub fn open_settings() {
    let r = std::process::Command::new("rundll32")
        .args([
            "url.dll,FileProtocolHandler",
            "ms-settings:defaultapps?registeredAppUser=Flux%20Browser",
        ])
        .spawn();
    if let Err(e) = r {
        tracing::warn!("the settings of Windows did not open: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_web_addresses_come_in() {
        assert_eq!(
            web(" https://a.b/x?y=1#z ").as_deref(),
            Some("https://a.b/x?y=1#z")
        );
        assert_eq!(web("HTTP://A.b").as_deref(), Some("http://a.b/"));
        for bad in [
            "",
            "a.b",
            "javascript:alert(1)",
            "file:///c:/x.html",
            "data:text/html,x",
            "chrome-extension://abc/x.html",
            "about:settings",
            "about:sessions",
            "view-source:https://a.b",
            "flux://ui/",
            "https://flux.ui/",
            "http://",
            "https://a.b/\nx",
            "--headless",
        ] {
            assert_eq!(web(bad), None, "{bad}");
        }
        assert_eq!(web(&format!("https://a.b/{}", "x".repeat(MAX))), None);
    }

    #[test]
    fn only_pdf_and_svg_files_come_in_and_each_by_itself() {
        let pdf = file(r"C:\Files\My plan #1.PDF").unwrap();
        assert_eq!(pdf, "file:///C:/Files/My%20plan%20%231.PDF");
        assert_eq!(file_url(&pdf).as_deref(), Some(pdf.as_str()));
        assert!(file(r"\\server\share\a.svg").is_some());
        for bad in [
            r"C:\a.html",
            r"C:\a.pdf.exe",
            r"C:\a",
            r"a.pdf",
            r"\a.pdf",
            r"C:a.pdf",
            r"C:\a.txt:b.pdf",
            r"\\.\pipe\a.pdf",
            r"\\?\C:\a.pdf",
            "C:\\a\n.pdf",
            "https://a.b/x.pdf",
            "--headless",
        ] {
            assert_eq!(file(bad), None, "{bad}");
        }
        for bad in ["file:///C:/x.html", "https://a.b/x.pdf", "file:///C:/"] {
            assert_eq!(file_url(bad), None, "{bad}");
        }
        let other = "file:///C:/Files/other.pdf";
        assert!(shut("file://server/share/a.png", true) && shut("FILE://1.2.3.4/a", true));
        assert!(shut(other, false) && shut(other, true) && !shut("https://a.b/", false));
        assert!(!crate::webviews::allowed_nav(&pdf));
        assert_eq!(open_file(&pdf).as_deref(), Some(pdf.as_str()));
        let dir = &pdf[..=pdf.rfind('/').unwrap()];
        assert!(!shut(&pdf, false) && !shut(&format!("{dir}img/a.png"), true));
        assert!(shut(&format!("{dir}a.js"), false));
        assert!(shut(&format!("{dir}..%5C..%5Ca.png"), true));
        assert!(shut("file:///C:/Users/a.png", true));
        assert!(crate::webviews::allowed_nav(&format!("{pdf}#page=2")));
        assert!(!crate::webviews::allowed_nav(other));
        assert!(!crate::webviews::allowed_nav(&format!("view-source:{pdf}")));
        assert!(crate::browser::normalize_url(&pdf, "https://s/?q={q}").is_ok());
        assert!(crate::browser::normalize_url(other, "https://s/?q={q}").is_err());
    }

    #[test]
    fn an_address_cannot_bring_switches_along() {
        let of = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let a = of(&[FLAG, "https://a.b/", "--headless", "--mcp"]);
        assert_eq!(asked(&a).as_deref(), Some("https://a.b/"));
        assert!(is_link_start(&a));
        assert!(is_link_start(&of(&[FLAG, "nonsense", "--headless"])));
        assert_eq!(asked(&of(&[FLAG, "file:///c:/x"])), None);
        assert_eq!(asked(&of(&[FLAG, r"C:\x.pdf"])), None);
        let f = of(&[FILE_FLAG, r"C:\x.pdf", "--headless"]);
        assert_eq!(asked(&f).as_deref(), Some("file:///C:/x.pdf"));
        assert!(is_link_start(&f) && is_link_start(&of(&[r"C:\x.pdf", "--headless"])));
        assert!(is_link_start(&of(&[FILE_FLAG, r"C:\x.exe", "--headless"])));
        assert_eq!(
            asked(&of(&["https://a.b/"])).as_deref(),
            Some("https://a.b/")
        );
        for other in [
            &["--headless"][..],
            &["--headless", "https://a.b/"],
            &[FLAG],
            &[],
        ] {
            assert_eq!(asked(&of(other)), None);
        }
        assert!(!is_link_start(&of(&["--headless"])));
    }
}
