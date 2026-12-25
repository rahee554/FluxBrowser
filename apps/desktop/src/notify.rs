//! Page notifications as real Windows toasts. WebView2 hands `new Notification()` to the host
//! (`NotificationReceived`); we show it natively, and report shown/clicked/closed back so the page's
//! handlers run. Service-worker notifications are not raised to the host and keep WebView2's own popup,
//! as do private tabs (a Windows toast would be written to the Action Center). Content is never logged.
use crate::Ev;
use std::{cell::RefCell, collections::HashMap};
use tao::event_loop::EventLoopProxy;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::*;
use windows::core::{w, Interface, HSTRING, PCWSTR, PWSTR};
use windows::Data::Xml::Dom::XmlDocument;
use windows::Foundation::TypedEventHandler;
use windows::Win32::System::Registry::{RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ};
use windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;
use windows::UI::Notifications::{
    ToastDismissalReason, ToastDismissedEventArgs, ToastNotification, ToastNotificationManager,
};
use wry::{WebView, WebViewExtWindows};

const AUMID: &str = "Flux.Browser";

/// Kept toasts; the oldest is forgotten beyond this.
const MAX_OPEN: u32 = 50;

struct Open {
    tab: String,
    session: String,
    origin: String,
    web: ICoreWebView2Notification,
    toast: ToastNotification,
}

thread_local! {
    /// UI thread only (COM objects).
    static OPEN: RefCell<HashMap<u32, Open>> = RefCell::new(HashMap::new());
    static NEXT: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// Name the process so its windows and toasts are grouped as Flux.
pub fn set_app_id() {
    // SAFETY: passes a NUL-terminated HSTRING that lives for the call.
    if let Err(e) = unsafe { SetCurrentProcessExplicitAppUserModelID(&HSTRING::from(AUMID)) } {
        tracing::warn!("app id not set: {e}");
    }
}

/// Toasts of an unpackaged app show the name and icon registered for its id (per user).
fn register(icon: &std::path::Path) {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let (name, ico) = (
            "Flux Browser",
            include_bytes!("../../../assets/brand/app-icon.ico"),
        );
        let _ = std::fs::write(icon, ico);
        let key = HSTRING::from(format!("Software\\Classes\\AppUserModelId\\{AUMID}"));
        let set = |value: PCWSTR, data: &str| {
            let wide: Vec<u16> = data.encode_utf16().chain([0]).collect();
            // SAFETY: `key`, `value` and `wide` are NUL-terminated and outlive the call; the size passed is
            // the byte length of `wide` including its NUL.
            let r = unsafe {
                RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    &key,
                    value,
                    REG_SZ.0,
                    Some(wide.as_ptr().cast()),
                    (wide.len() * 2) as u32,
                )
            };
            if r.is_err() {
                tracing::warn!("notification identity not registered: {r:?}");
            }
        };
        set(w!("DisplayName"), name);
        set(w!("IconUri"), &icon.to_string_lossy());
    });
}

fn xml_escape(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .take(400)
        .map(|c| match c {
            '&' => "&amp;".into(),
            '<' => "&lt;".into(),
            '>' => "&gt;".into(),
            '"' => "&quot;".into(),
            '\'' => "&apos;".into(),
            c => c.to_string(),
        })
        .collect()
}

/// Title, body, and the site it comes from (as Chrome shows it).
fn toast_xml(title: &str, body: &str, origin: &str) -> String {
    let site = origin.split_once("://").map_or(origin, |x| x.1);
    format!(
        "<toast><visual><binding template=\"ToastGeneric\"><text>{}</text><text>{}</text>\
         <text placement=\"attribution\">{}</text></binding></visual></toast>",
        xml_escape(title),
        xml_escape(body),
        xml_escape(site.trim_end_matches('/'))
    )
}

fn text(f: impl FnOnce(*mut PWSTR) -> windows_core::Result<()>) -> String {
    let mut s = PWSTR::null();
    if f(&mut s).is_err() {
        return String::new();
    }
    take_pwstr(s)
}

/// Show the notifications of a (non-private) tab as Windows toasts. `icon`: where the app icon is kept.
pub fn hook(
    view: &WebView,
    (tab, session): (&str, &str),
    icon: std::path::PathBuf,
    proxy: EventLoopProxy<Ev>,
) {
    if crate::portable_root().is_some() {
        return; // needs an entry in the registry; a portable copy leaves none, so WebView2 shows its own popup
    }
    let Ok(wv) = view.webview().cast::<ICoreWebView2_24>() else {
        return; // older runtime: WebView2 shows its own popup
    };
    let (tab, session) = (tab.to_string(), session.to_string());
    let mut token = 0i64;
    let handler = NotificationReceivedEventHandler::create(Box::new(move |_, args| {
        let Some(args) = args else { return Ok(()) };
        register(&icon);
        // SAFETY: `args` and the notification are live COM objects on the UI thread; out-params are live.
        let (origin, web) = unsafe { (text(|s| args.SenderOrigin(s)), args.Notification()?) };
        // SAFETY: as above.
        let (title, body) = unsafe { (text(|s| web.Title(s)), text(|s| web.Body(s))) };
        // WebView2 ignores the reports of a notification that was not taken over first.
        // SAFETY: as above.
        unsafe { args.SetHandled(true)? };
        show((&tab, &session), &origin, &title, &body, web, &proxy).or_else(|e| {
            tracing::warn!("toast not shown: {e}");
            // WebView2's own popup shows it instead.
            // SAFETY: as above.
            unsafe { args.SetHandled(false) }
        })
    }));
    // SAFETY: `wv` is an owned COM reference on the UI thread, `token` a live out-param, and the handler
    // owns everything it captures.
    if let Err(e) = unsafe { wv.add_NotificationReceived(&handler, &mut token) } {
        tracing::warn!("notification hook failed: {e}");
    }
}

fn show(
    (tab, session): (&str, &str),
    origin: &str,
    title: &str,
    body: &str,
    web: ICoreWebView2Notification,
    proxy: &EventLoopProxy<Ev>,
) -> windows_core::Result<()> {
    let id = NEXT.get().wrapping_add(1);
    NEXT.set(id);
    let xml = XmlDocument::new()?;
    xml.LoadXml(&HSTRING::from(toast_xml(title, body, origin)))?;
    let toast = ToastNotification::CreateToastNotification(&xml)?;
    // The WinRT callbacks run on another thread: they only post an event.
    let p = proxy.clone();
    toast.Activated(&TypedEventHandler::new(move |_, _| {
        let _ = p.send_event(Ev::NotificationClicked(id));
        Ok(())
    }))?;
    let p = proxy.clone();
    toast.Dismissed(&TypedEventHandler::<
        ToastNotification,
        ToastDismissedEventArgs,
    >::new(move |_, a| {
        // A timed-out toast stays clickable in the Action Center.
        if a.as_ref()
            .is_some_and(|a| a.Reason() == Ok(ToastDismissalReason::UserCanceled))
        {
            let _ = p.send_event(Ev::NotificationClosed(id));
        }
        Ok(())
    }))?;
    // The page called `close()`.
    let (p, mut token) = (proxy.clone(), 0i64);
    // SAFETY: `web` is a live COM object on the UI thread, `token` a live out-param; the handler owns `p`.
    unsafe {
        web.add_CloseRequested(
            &NotificationCloseRequestedEventHandler::create(Box::new(move |_, _| {
                let _ = p.send_event(Ev::NotificationClosed(id));
                Ok(())
            })),
            &mut token,
        )?;
    }
    ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(AUMID))?.Show(&toast)?;
    // SAFETY: as above.
    unsafe {
        let _ = web.ReportShown();
    }
    OPEN.with_borrow_mut(|m| {
        m.retain(|k, _| id.wrapping_sub(*k) < MAX_OPEN);
        m.insert(
            id,
            Open {
                tab: tab.to_string(),
                session: session.to_string(),
                origin: origin.to_string(),
                web,
                toast,
            },
        );
    });
    Ok(())
}

/// A toast was clicked: (sending tab, its session, origin). Call `deliver_click` once that tab is in front.
pub fn target(id: u32) -> Option<(String, String, String)> {
    OPEN.with_borrow(|m| {
        let o = m.get(&id)?;
        Some((o.tab.clone(), o.session.clone(), o.origin.clone()))
    })
}

/// Run the page's `onclick`.
pub fn deliver_click(id: u32) {
    if let Some(o) = OPEN.with_borrow_mut(|m| m.remove(&id)) {
        // SAFETY: a live COM object, used on the UI thread that received it.
        unsafe {
            let _ = o.web.ReportClicked();
        }
    }
}

/// Dismissed by the user or closed by the page.
pub fn close(id: u32) {
    let Some(o) = OPEN.with_borrow_mut(|m| m.remove(&id)) else {
        return;
    };
    if let Ok(n) = ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(AUMID)) {
        let _ = n.Hide(&o.toast);
    }
    // SAFETY: as in `deliver_click`.
    unsafe {
        let _ = o.web.ReportClosed();
    }
}

/// Exit: a click could no longer reach any page, so the toasts are taken down.
pub fn clear_all() {
    if OPEN.with_borrow_mut(|m| m.drain().count()) > 0 {
        let _ =
            ToastNotificationManager::History().and_then(|h| h.ClearWithId(&HSTRING::from(AUMID)));
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn toast_text_cannot_inject_markup() {
        let x = super::toast_xml("<a b=\"1\">&'", "x\u{0}y", "https://a.com/");
        assert!(x.contains("&lt;a b=&quot;1&quot;&gt;&amp;&apos;"));
        assert!(x.contains("<text>xy</text>") && x.contains(">a.com</text>"));
    }
}
