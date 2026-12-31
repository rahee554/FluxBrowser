//! Page notifications as real Windows toasts. WebView2 hands `new Notification()` to the host
//! (`NotificationReceived`); we show it natively, and report shown/clicked/closed back so the page's
//! handlers run. Service-worker notifications are not raised to the host and keep WebView2's own popup,
//! as do private tabs (a Windows toast would be written to the Action Center). Content is never logged.
//! A profile can switch its notifications off, and the secret one has a rule of its own while it is locked (OD-028).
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

/// What becomes of the notifications of a profile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Show {
    Full,
    /// Only that there is one: no site, no text.
    Discreet,
    Off,
}

/// How many unread messages a title announces, and the rest of it: "(3) WhatsApp".
fn count(title: &str) -> (u32, &str) {
    let inner = title
        .strip_prefix('(')
        .and_then(|t| t.split_once(')'))
        .and_then(|(n, rest)| Some((n.trim_end_matches('+').parse().ok()?, rest.trim_start())));
    inner.unwrap_or((0, title))
}

/// What a new title of a messaging site says: Some(true) = more unread messages than before, Some(false) = none are
/// left (read on the phone). Sites that blink with "Ann wrote to you" change the rest of the title, which says nothing.
pub fn title_says(before: &mut (u32, String), title: &str) -> Option<bool> {
    let (n, rest) = count(title);
    if n == 0 && rest != before.1 {
        return None;
    }
    let was = std::mem::replace(before, (n, rest.to_string())).0;
    (n != was && (n == 0 || n > was)).then_some(n > 0)
}

/// Whether the rule of this session lets anything be told about it.
pub fn may_tell(session: &str) -> bool {
    RULES.with_borrow(|r| r.get(session) != Some(&Show::Off))
}

/// The rule for a session as it is now.
pub fn rule(s: &crate::model::Session) -> Show {
    let Some(p) = &s.space else { return Show::Full };
    match &p.secret {
        _ if !p.notify => Show::Off,
        Some(x) if x.disabled || (x.locked && !x.notify_locked) => Show::Off,
        Some(x) if x.locked => Show::Discreet,
        _ => Show::Full,
    }
}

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
    /// Session id -> rule, for profiles.
    static RULES: RefCell<HashMap<String, Show>> = RefCell::new(HashMap::new());
}

/// Bring the rules in line with the profiles. Called before any view is made.
pub fn set_rules(sessions: &[crate::model::Session]) {
    RULES.set(rules(sessions));
}

/// A session made from a profile for a DNS server follows the profile.
fn rules(sessions: &[crate::model::Session]) -> HashMap<String, Show> {
    let of = |s: &crate::model::Session| match &s.home {
        Some(h) => sessions.iter().find(|p| p.id == *h).map(rule),
        None => Some(rule(s)),
    };
    sessions
        .iter()
        .filter(|s| s.space.is_some() || s.home.is_some())
        .filter_map(|s| Some((s.id.clone(), of(s)?)))
        .collect()
}

#[cfg(test)]
pub fn show_of(sessions: &[crate::model::Session], id: &str) -> Show {
    rules(sessions).get(id).copied().unwrap_or(Show::Full)
}

/// Name the process so its windows and toasts are grouped as Flux.
pub fn set_app_id() {
    // SAFETY: passes a NUL-terminated HSTRING that lives for the call.
    if let Err(e) = unsafe { SetCurrentProcessExplicitAppUserModelID(&HSTRING::from(AUMID)) } {
        tracing::warn!("app id not set: {e}");
    }
}

/// Toasts of an unpackaged app show the name and icon registered for its id (per user).
fn register((icon, colour): &(std::path::PathBuf, String)) {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let name = "Flux Browser";
        if let Ok(ico) = crate::brand::file(colour) {
            let _ = std::fs::write(icon, ico);
        }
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
fn toast_xml(title: &str, body: &str, origin: &str, silent: bool) -> String {
    let site = origin.split_once("://").map_or(origin, |x| x.1);
    format!(
        "<toast><visual><binding template=\"ToastGeneric\"><text>{}</text><text>{}</text>\
         <text placement=\"attribution\">{}</text></binding></visual>{}</toast>",
        xml_escape(title),
        xml_escape(body),
        xml_escape(site.trim_end_matches('/')),
        if silent {
            "<audio silent=\"true\"/>"
        } else {
            ""
        }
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
/// `profile`: the session is a profile, so it must have a rule; without one nothing is shown.
pub fn hook(
    view: &WebView,
    (tab, session, profile): (&str, &str, bool),
    icon: (std::path::PathBuf, String),
    proxy: EventLoopProxy<Ev>,
) {
    let portable = crate::portable_root().is_some();
    if portable && !profile {
        return; // needs an entry in the registry; a portable copy leaves none, so WebView2 shows its own popup
    }
    let Ok(wv) = view.webview().cast::<ICoreWebView2_24>() else {
        return; // older runtime: WebView2 shows its own popup
    };
    let (tab, session) = (tab.to_string(), session.to_string());
    let mut token = 0i64;
    let handler = NotificationReceivedEventHandler::create(Box::new(move |_, args| {
        let Some(args) = args else { return Ok(()) };
        let known = RULES.with_borrow(|r| r.get(&session).copied());
        let show_as = known.unwrap_or(if profile { Show::Off } else { Show::Full });
        if show_as == Show::Off || (portable && show_as == Show::Discreet) {
            // Taken over and dropped, so that WebView2 does not show it either.
            // SAFETY: `args` is the live COM object of the running event on the UI thread.
            return unsafe { args.SetHandled(true) };
        }
        let _ = proxy.send_event(Ev::News(tab.clone()));
        if portable {
            return Ok(()); // WebView2's own popup
        }
        register(&icon);
        // SAFETY: `args` and the notification are live COM objects on the UI thread; out-params are live.
        let (origin, web) = unsafe { (text(|s| args.SenderOrigin(s)), args.Notification()?) };
        // SAFETY: as above.
        let (title, body) = unsafe { (text(|s| web.Title(s)), text(|s| web.Body(s))) };
        // The page asked for one without a sound.
        let mut silent = windows_core::BOOL(0);
        // SAFETY: as above.
        unsafe { web.IsSilent(&mut silent)? };
        let silent = silent.as_bool();
        let discreet = show_as == Show::Discreet;
        // WebView2 ignores the reports of a notification that was not taken over first.
        // SAFETY: as above.
        unsafe { args.SetHandled(true)? };
        let xml = if discreet {
            toast_xml("Flux", "New notification. Unlock to see it.", "", silent)
        } else {
            toast_xml(&title, &body, &origin, silent)
        };
        show((&tab, &session), &origin, &xml, web, &proxy).or_else(|e| {
            tracing::warn!("toast not shown: {e}");
            if discreet {
                return Ok(()); // WebView2's popup would show the text
            }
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
    text: &str,
    web: ICoreWebView2Notification,
    proxy: &EventLoopProxy<Ev>,
) -> windows_core::Result<()> {
    let id = NEXT.get().wrapping_add(1);
    NEXT.set(id);
    let xml = XmlDocument::new()?;
    xml.LoadXml(&HSTRING::from(text))?;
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
    // Forgotten ones are taken down: nobody could do it later, and their text would stay in the Action Center.
    let old: Vec<u32> = OPEN.with_borrow(|m| {
        let old = m.keys().filter(|k| id.wrapping_sub(**k) >= MAX_OPEN);
        old.copied().collect()
    });
    old.into_iter().for_each(close);
    OPEN.with_borrow_mut(|m| {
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

/// Take down the toasts of a session, whose text could still be read in the Action Center.
pub fn close_session(session: &str) {
    let ids: Vec<u32> = OPEN.with_borrow(|m| {
        let of = m.iter().filter(|(_, o)| o.session == session);
        of.map(|(id, _)| *id).collect()
    });
    ids.into_iter().for_each(close);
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
    use super::Show;
    use crate::model::ProfileSpace;

    #[test]
    fn rules_of_a_locked_profile() {
        let mut b = crate::browser::Browser::default();
        let id = b.create_session("a", None, false, 1).unwrap();
        let mut s = b.session(&id).unwrap().clone();
        assert_eq!(super::rule(&s), Show::Full);
        let mut p = ProfileSpace::unreadable();
        let mut is = |notify, locked, notify_locked, disabled| {
            p.notify = notify;
            let x = p.secret.as_mut().unwrap();
            (x.locked, x.notify_locked, x.disabled) = (locked, notify_locked, disabled);
            s.space = Some(p.clone());
            super::rule(&s)
        };
        assert_eq!(is(true, false, false, false), Show::Full);
        assert_eq!(is(false, false, true, false), Show::Off);
        assert_eq!(is(true, true, false, false), Show::Off);
        assert_eq!(is(true, true, true, false), Show::Discreet);
        assert_eq!(is(false, true, true, false), Show::Off);
        assert_eq!(is(true, true, true, true), Show::Off);
    }

    #[test]
    fn unread_messages_in_a_title() {
        let mut b = (0, String::new());
        let mut is = |t| super::title_says(&mut b, t);
        assert_eq!(is("WhatsApp"), None);
        assert_eq!(is("(2) WhatsApp"), Some(true));
        assert_eq!(is("(2) WhatsApp"), None);
        assert_eq!(is("Ann wrote to you"), None, "it blinks");
        assert_eq!(is("(2) WhatsApp"), None);
        assert_eq!(is("(99+) WhatsApp"), Some(true));
        assert_eq!(is("(1) WhatsApp"), None, "some were read");
        assert_eq!(is("WhatsApp"), Some(false));
        assert_eq!(is("(1) WhatsApp"), Some(true));
        assert_eq!(super::count("(draft) Notes"), (0, "(draft) Notes"));
    }

    #[test]
    fn toast_text_cannot_inject_markup() {
        let x = super::toast_xml("<a b=\"1\">&'", "x\u{0}y", "https://a.com/", false);
        assert!(!x.contains("<audio"));
        assert!(super::toast_xml("a", "b", "", true).ends_with("<audio silent=\"true\"/></toast>"));
        assert!(x.contains("&lt;a b=&quot;1&quot;&gt;&amp;&apos;"));
        assert!(x.contains("<text>xy</text>") && x.contains(">a.com</text>"));
    }
}
