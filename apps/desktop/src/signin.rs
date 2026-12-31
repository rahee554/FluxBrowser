//! Which session to sign in with (OD-042). A website sends the tab to the sign-in page of a provider, and the user has
//! isolated tabs of that provider: ask first. Only state is looked at here, never a page.

use crate::browser::{host_of, Browser};
use crate::model::SessionMode;
use serde::Serialize;
use std::collections::{HashMap, HashSet};

struct Provider {
    name: &'static str,
    /// Pages that ask for the account: host, and what the path begins with.
    pages: &'static [(&'static str, &'static str)],
    /// Its own websites. An isolated tab of one of them holds an account.
    owns: &'static [&'static str],
}

const PROVIDERS: &[Provider] = &[
    Provider {
        name: "Google",
        pages: &[("accounts.google.com", "/")],
        owns: &["google.com", "gmail.com", "youtube.com"],
    },
    Provider {
        name: "Microsoft",
        pages: &[
            ("login.microsoftonline.com", "/"),
            ("login.live.com", "/"),
            ("login.microsoft.com", "/"),
        ],
        owns: &[
            "microsoft.com",
            "microsoftonline.com",
            "live.com",
            "office.com",
            "outlook.com",
            "cloud.microsoft",
        ],
    },
    Provider {
        name: "Apple",
        pages: &[("appleid.apple.com", "/auth/")],
        owns: &["apple.com", "icloud.com"],
    },
    Provider {
        name: "Facebook",
        pages: &[("www.facebook.com", "/login"), ("m.facebook.com", "/login")],
        owns: &["facebook.com", "messenger.com"],
    },
    Provider {
        name: "GitHub",
        pages: &[("github.com", "/login")],
        owns: &["github.com"],
    },
];

impl Provider {
    fn owns(&self, host: &str) -> bool {
        let host = host.split(':').next().unwrap_or(host);
        self.owns.iter().any(|o| {
            host.strip_suffix(o)
                .is_some_and(|sub| sub.is_empty() || sub.ends_with('.'))
        })
    }
    fn owns_url(&self, url: &str) -> bool {
        host_of(url).is_some_and(|h| self.owns(&h))
    }
}

/// The provider whose sign-in page this is.
fn provider_at(url: &str) -> Option<&'static Provider> {
    let u = url::Url::parse(url).ok()?;
    if u.scheme() != "https" || u.path().to_ascii_lowercase().contains("logout") {
        return None;
    }
    let host = u.host_str()?;
    PROVIDERS.iter().find(|p| {
        p.pages
            .iter()
            .any(|(h, path)| *h == host && u.path().starts_with(path))
            // Facebook puts a version before it: /v19.0/dialog/oauth.
            || (host == "www.facebook.com" && p.name == "Facebook" && u.path().ends_with("/dialog/oauth"))
    })
}

/// The website where the sign-in began, without what follows `?` and `#`: that can hold a code of the first session.
fn start_of(url: &str) -> Option<String> {
    let mut u = url::Url::parse(url).ok()?;
    if !matches!(u.scheme(), "http" | "https") {
        return None;
    }
    u.set_query(None);
    u.set_fragment(None);
    let _ = u.set_username("");
    let _ = u.set_password(None);
    // A path can hold a key too (`;jsessionid=`, a link from an e-mail): then only the website itself.
    let odd = |s: &str| s.len() > 20 || s.contains([';', '%', '=']);
    if u.path().split('/').any(odd) {
        u.set_path("/");
    }
    Some(u.into())
}

/// One open question, as the interface gets it.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Ask {
    pub tab: String,
    pub provider: &'static str,
    /// Host of the website where the sign-in began.
    pub site: String,
    /// Session of the tab, then the others that can be chosen.
    pub sessions: Vec<String>,
    /// Address to open in the chosen session. Stays in Rust.
    #[serde(skip)]
    pub url: String,
    /// Address the tab itself goes back to: whole, because it stays in its session.
    #[serde(skip)]
    pub back: Option<String>,
}

/// What to do after a choice.
#[derive(Debug, PartialEq)]
pub struct Go {
    pub session: String,
    pub url: String,
    /// None: a window made only for the sign-in, which can close.
    pub back: Option<String>,
}

#[derive(Default)]
pub struct SignIns {
    pub asks: Vec<Ask>,
    /// Tab opened by a page → address of that page.
    from: HashMap<String, String>,
    /// Tab → the last page it showed.
    shown: HashMap<String, String>,
    /// Those of `from` that showed a page of a website before the sign-in.
    used: HashSet<String>,
    /// The user chose already: tab, provider.
    done: HashSet<(String, &'static str)>,
}

impl SignIns {
    /// A page of tab `by` opened `tab`.
    pub fn opened(&mut self, b: &Browser, by: &str, tab: &str) {
        if let Some(t) = b.tab(by) {
            self.from.insert(tab.into(), t.url.clone());
        }
    }

    /// A page of `tab` has loaded. Only such pages count as the beginning: the address of a tab also names the stops of a
    /// redirect on the way to the provider.
    pub fn page(&mut self, tab: &str, url: &str) {
        self.shown.insert(tab.into(), url.into());
        // An empty page is only the beginning of a new window.
        let Some(host) = host_of(url).filter(|_| provider_at(url).is_none()) else {
            return;
        };
        self.used.insert(tab.into());
        if self.from.get(tab).is_some_and(|f| host_of(f) != Some(host)) {
            self.from.remove(tab); // a tab that went its own way
        }
    }

    /// The user goes somewhere by hand: no website sent the tab there.
    pub fn typed(&mut self, tab: &str) {
        self.shown.remove(tab);
        self.from.remove(tab);
    }

    /// `tab` is at `url` now. True: the questions changed.
    pub fn arrived(&mut self, b: &Browser, tab: &str, url: &str) -> bool {
        let Some(p) = provider_at(url) else {
            let n = self.asks.len();
            self.asks.retain(|a| a.tab != tab);
            return self.asks.len() != n;
        };
        if self.done.contains(&(tab.to_string(), p.name)) || self.asks.iter().any(|a| a.tab == tab)
        {
            return false;
        }
        let Some(began) = self.from.get(tab).or_else(|| self.shown.get(tab)) else {
            return false;
        };
        let Some(mut ask) = question(b, p, tab, began) else {
            return false;
        };
        if self.from.contains_key(tab) && !self.used.contains(tab) {
            ask.back = None;
        }
        self.asks.push(ask);
        true
    }

    /// The answer to the question of `tab`. `None` = go on here. A session that was not offered is refused.
    pub fn answer(&mut self, tab: &str, session: Option<&str>) -> Result<Option<Go>, String> {
        let i = self.asks.iter().position(|a| a.tab == tab);
        let i = i.ok_or("This question is not open any more")?;
        let go = match session {
            Some(s) if !self.asks[i].sessions.iter().any(|x| x == s) => {
                return Err("Unknown session".into());
            }
            Some(s) if s != self.asks[i].sessions[0] => Some(s.to_string()),
            _ => None,
        };
        let a = self.asks.remove(i);
        self.done.insert((a.tab, a.provider));
        Ok(go.map(|session| Go {
            session,
            url: a.url,
            back: a.back,
        }))
    }

    /// `tab` was opened by a choice: do not ask there again.
    pub fn chosen(&mut self, tab: &str, like: &str) {
        let names: Vec<_> = self
            .done
            .iter()
            .filter(|d| d.0 == like)
            .map(|d| d.1)
            .collect();
        self.done
            .extend(names.into_iter().map(|n| (tab.to_string(), n)));
    }

    /// Forget tabs and sessions that are gone. True: the questions changed.
    pub fn sweep(&mut self, b: &Browser) -> bool {
        self.from.retain(|t, _| b.tab(t).is_some());
        self.done.retain(|(t, _)| b.tab(t).is_some());
        self.used.retain(|t| b.tab(t).is_some());
        self.shown.retain(|t, _| b.tab(t).is_some());
        let n = self.asks.len();
        self.asks.retain(|a| {
            b.tab(&a.tab).is_some() && a.sessions.iter().all(|s| b.session(s).is_some())
        });
        self.asks.len() != n
    }
}

fn question(b: &Browser, p: &'static Provider, tab: &str, began: &str) -> Option<Ask> {
    let t = b.tab(tab)?;
    let here = b.session(&t.session_id).filter(|s| s.may_be_main())?;
    let hidden = t.workspace_id == crate::browser::AGENT_SPACE;
    // Signing in to the provider itself is no choice between accounts, nor is a tab of one of its accounts.
    let own = here.site.as_deref().is_some_and(|s| p.owns(s));
    if !b.settings.ask_session || hidden || own || p.owns_url(began) {
        return None;
    }
    let url = start_of(began)?;
    let main = b.main_session()?.id.clone();
    let seen = |t: &&crate::model::Tab| t.workspace_id != crate::browser::AGENT_SPACE;
    // Of an agent: never offered to the user.
    let agents = |s: &crate::model::Session| {
        let mut tabs = b.tabs.iter().filter(|t| t.session_id == s.id).peekable();
        tabs.peek().is_some() && !tabs.any(|t| seen(&t))
    };
    // Another proxy would show the website from where the user is.
    let same_way = |s: &crate::model::Session| s.proxy == here.proxy;
    let accounts = b.sessions.iter().filter(|s| {
        s.may_be_main()
            && same_way(s)
            && !agents(s)
            && s.id != main
            && s.id != here.id
            && (s.site.as_deref().is_some_and(|x| p.owns(x))
                || b.tabs
                    .iter()
                    .filter(seen)
                    .any(|t| t.session_id == s.id && p.owns_url(&t.url)))
    });
    let accounts: Vec<String> = accounts.map(|s| s.id.clone()).collect();
    if accounts.is_empty() {
        return None;
    }
    let mut sessions = vec![here.id.clone()];
    if here.id != main && b.session(&main).is_some_and(same_way) {
        sessions.push(main);
    }
    sessions.extend(accounts);
    Some(Ask {
        tab: tab.into(),
        provider: p.name,
        site: host_of(&url)?,
        sessions,
        url,
        back: Some(began.into()),
    })
}

impl Browser {
    /// Open the website where a sign-in began in the session the user chose.
    pub fn sign_in_there(&mut self, go: &Go, now: i64) -> Result<String, String> {
        self.new_tab(
            Some(&go.url),
            Some(SessionMode::Existing),
            Some(&go.session),
            None,
            now,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SITE: &str = "https://app.example.com/login?next=%2Fa&code=secret#x";
    const PAGE: &str = "https://accounts.google.com/v3/signin/identifier?client_id=1";

    /// Main with a tab at the website, and an isolated Gmail.
    fn two() -> (Browser, String, String) {
        let mut b = Browser::default();
        b.settings.isolated_tabs = true;
        let t = b.new_tab(Some(SITE), Some(SessionMode::Main), None, None, 1);
        let t = t.unwrap();
        let mail = "https://mail.google.com/";
        let m = b.open_behind(Some(mail), Some(SessionMode::Isolated), None, None, 2);
        let m = m.unwrap();
        b.landed(&m);
        let sid = b.tab(&m).unwrap().session_id.clone();
        (b, t, sid)
    }

    #[test]
    fn asks_when_another_session_has_that_account() {
        let (mut b, t, mail) = two();
        let mut s = SignIns::default();
        s.page(&t, SITE);
        s.arrived(&b, &t, "https://app.example.com/auth/google?state=1");
        assert!(s.arrived(&b, &t, PAGE));
        let a = s.asks[0].clone();
        assert_eq!((a.provider, a.site.as_str()), ("Google", "app.example.com"));
        assert_eq!(a.url, "https://app.example.com/login", "no code goes over");
        let main = b.main_session().unwrap().id.clone();
        assert_eq!(a.sessions, [main, mail.clone()]);
        let sent = serde_json::to_string(&a).unwrap();
        assert!(!sent.contains("/login") && !sent.contains("secret"));
        assert!(!s.arrived(&b, &t, PAGE), "once");
        assert!(s.answer(&t, Some("other")).is_err() && s.asks.len() == 1);
        let go = s.answer(&t, Some(&mail)).unwrap().unwrap();
        let new = b.sign_in_there(&go, 3).unwrap();
        s.chosen(&new, &t);
        let n = b.tab(&new).unwrap();
        assert_eq!((n.session_id.as_str(), n.url.as_str()), (&*mail, &*a.url));
        let back = go.back.as_deref();
        assert_eq!(back, Some(SITE), "the tab itself keeps its address");
        assert_ne!(b.tab(&t).unwrap().session_id, mail, "the first tab stays");
        s.page(&new, &a.url);
        assert!(!s.arrived(&b, &new, PAGE) && s.answer(&t, None).is_err());
    }

    #[test]
    fn staying_and_leaving_end_the_question() {
        let (mut b, t, _) = two();
        let mut s = SignIns::default();
        s.page(&t, SITE);
        s.arrived(&b, &t, PAGE);
        assert_eq!(s.answer(&t, None), Ok(None));
        assert!(!s.arrived(&b, &t, PAGE), "not again in this tab");
        let mut s = SignIns::default();
        s.page(&t, SITE);
        s.arrived(&b, &t, PAGE);
        assert!(s.arrived(&b, &t, SITE) && s.asks.is_empty());
        s.arrived(&b, &t, PAGE);
        b.close_tabs(&[t], 4);
        assert!(s.sweep(&b) && s.asks.is_empty());
    }

    #[test]
    fn a_popup_knows_where_it_came_from() {
        let (mut b, t, mail) = two();
        let mut s = SignIns::default();
        let p = b.open_linked(&t, PAGE, false, 3).unwrap();
        s.opened(&b, &t, &p);
        s.page(&p, crate::browser::BLANK);
        s.arrived(&b, &p, "https://app.example.com/auth/google");
        assert!(s.arrived(&b, &p, PAGE));
        assert_eq!(s.asks[0].url, "https://app.example.com/login");
        assert!(s.asks[0].sessions.contains(&mail) && s.asks[0].back.is_none());
        let mut s = SignIns::default();
        s.opened(&b, &t, &p);
        s.page(&p, "https://elsewhere.test/");
        s.arrived(&b, &p, PAGE);
        assert_eq!(s.asks[0].site, "elsewhere.test", "the tab went on");
        assert!(s.asks[0].back.is_some());
    }

    #[test]
    fn stays_quiet_otherwise() {
        let (mut b, t, _) = two();
        let quiet = |b: &Browser, t: &str, was: &str, url: &str| {
            let mut s = SignIns::default();
            s.page(t, was);
            !s.arrived(b, t, url)
        };
        assert!(quiet(&b, &t, "https://www.google.com/", PAGE), "its own");
        assert!(quiet(&b, &t, crate::browser::BLANK, PAGE), "typed");
        assert!(quiet(&b, &t, SITE, "https://login.live.com/"), "no account");
        let mut s = SignIns::default();
        s.page(&t, SITE);
        s.typed(&t);
        assert!(!s.arrived(&b, &t, PAGE), "typed on a website");
        for url in [
            "https://accounts.google.com.evil.test/",
            "http://accounts.google.com/",
            "https://accounts.google.com/Logout",
            "https://evil.test/accounts.google.com/",
        ] {
            assert!(quiet(&b, &t, SITE, url), "{url}");
        }
        let private = Some(SessionMode::Temporary);
        let p = b.new_tab(Some(SITE), private, None, None, 3).unwrap();
        assert!(quiet(&b, &p, SITE, PAGE), "private");
        let agent = b.open_hidden(Some(SITE), Some(SessionMode::Main), None, 4);
        assert!(quiet(&b, &agent.unwrap(), SITE, PAGE), "agent");
        // A hidden Google tab of an agent is no account of the user.
        let mail = "https://accounts.google.com/";
        let (mut b2, t2) = (Browser::default(), "t");
        b2.settings.isolated_tabs = true;
        let t2 = b2
            .new_tab(Some(SITE), Some(SessionMode::Main), None, None, 1)
            .unwrap_or(t2.into());
        let a = b2
            .open_hidden(Some(mail), Some(SessionMode::Isolated), None, 2)
            .unwrap();
        b2.landed(&a);
        assert!(quiet(&b2, &t2, SITE, PAGE), "session of an agent");
        // Another way to the internet.
        let sid = b.tab(&t).unwrap().session_id.clone();
        let proxy = Some(Some("http://proxy.test:1".to_string()));
        b.update_session(&sid, None, None, None, proxy).unwrap();
        assert!(quiet(&b, &t, SITE, PAGE), "proxy");
        b.update_session(&sid, None, None, None, Some(None))
            .unwrap();
        assert!(!quiet(&b, &t, SITE, PAGE));
        for (from, to) in [
            ("https://a.test/x;jsessionid=1/y?q#z", "https://a.test/"),
            (
                "https://u:p@a.test/magic/0123456789012345678901234567890",
                "https://a.test/",
            ),
            (
                "http://a.test:8080/account/login?x=1",
                "http://a.test:8080/account/login",
            ),
        ] {
            assert_eq!(start_of(from).as_deref(), Some(to));
        }
        b.settings.ask_session = false;
        assert!(quiet(&b, &t, SITE, PAGE), "switched off");
    }
}
