//! What belongs to one website, for "Clear this site" (OD-044).
use crate::browser::Browser;
use url::{Host, Url};

/// A website: the registrable name with everything below it (`google.com` with `mail.google.com`), or a single host with
/// its port where there is no such name (this computer, a number, a name in the local network).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Site {
    pub name: String,
    wide: bool,
}

impl Site {
    pub fn of(url: &str) -> Option<Self> {
        let u = Url::parse(url).ok()?;
        if !matches!(u.scheme(), "http" | "https") {
            return None;
        }
        let host = u.host_str()?.trim_end_matches('.');
        let known = |h: &str| psl::suffix(h.as_bytes()).is_some_and(|s| s.is_known());
        if matches!(u.host()?, Host::Domain(_))
            && known(host)
            && let Some(d) = psl::domain(host.as_bytes())
        {
            let name = host.get(host.len() - d.as_bytes().len()..)?.to_string();
            return Some(Self { name, wide: true });
        }
        let port = u.port().map_or(String::new(), |p| format!(":{p}"));
        Some(Self {
            name: format!("{host}{port}"),
            wide: false,
        })
    }

    pub fn has_url(&self, url: &str) -> bool {
        Self::of(url).as_ref() == Some(self)
    }

    /// `host` without a port, as cookies, zoom levels and exceptions of the blocker name it.
    pub fn has_host(&self, host: &str) -> bool {
        let h = host.trim_start_matches('.').trim_end_matches('.');
        let own = if self.wide {
            self.name.as_str()
        } else {
            // Those know no port, so on one computer they belong to all of its ports.
            let port = self.name.rsplit_once(':');
            port.filter(|(_, p)| p.bytes().all(|b| b.is_ascii_digit()))
                .map_or(self.name.as_str(), |(h, _)| h)
        };
        h.eq_ignore_ascii_case(own)
            || (self.wide
                && h.len() > own.len()
                && h.as_bytes()[h.len() - own.len() - 1] == b'.'
                && h[h.len() - own.len()..].eq_ignore_ascii_case(own))
    }

    /// Origins whose stored data goes: of the page itself, and of every host that is known to belong to the site.
    pub fn origins<'a>(&self, page: &str, hosts: impl Iterator<Item = &'a str>) -> Vec<String> {
        let mut v: Vec<String> = Url::parse(page)
            .map(|u| u.origin().ascii_serialization())
            .into_iter()
            .collect();
        if self.wide {
            let www = format!("www.{}", self.name);
            let own = [self.name.clone(), www].into_iter();
            let more = hosts.filter(|h| self.has_host(h)).take(200);
            let more = more.map(|h| h.trim_start_matches('.').to_ascii_lowercase());
            for h in own.chain(more) {
                v.extend([format!("https://{h}"), format!("http://{h}")]);
            }
        }
        v.sort();
        v.dedup();
        v
    }
}

impl Browser {
    /// Forget one line of the history.
    pub fn remove_visit(&mut self, id: &str) {
        let url = self.history.iter().find(|h| h.id == id).map(|h| &h.url);
        if let Some(site) = url.and_then(|u| Site::of(u)) {
            self.forget_habits(Some(&site));
        }
        self.keep_visits(|h| h.id != id);
    }

    /// Forget that a site was visited: history and closed tabs. Bookmarks stay.
    pub fn clear_site_history(&mut self, site: &Site) {
        self.keep_visits(|h| !site.has_url(&h.url));
        self.forget_habits(Some(site));
        let n = self.recently_closed.len();
        self.recently_closed.retain(|c| !site.has_url(&c.url));
        self.dirty |= n != self.recently_closed.len();
    }

    fn keep_visits(&mut self, keep: impl Fn(&crate::model::HistoryEntry) -> bool) {
        let n = self.history.len();
        self.history.retain(keep);
        if n != self.history.len() {
            self.history_rev += 1;
            self.dirty = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn site(u: &str) -> Site {
        Site::of(u).unwrap()
    }

    #[test]
    fn a_site_is_the_registrable_name() {
        let g = site("https://mail.google.com/mail/u/0");
        assert_eq!(g.name, "google.com");
        for u in ["https://google.com", "http://accounts.google.com/x?y"] {
            assert!(g.has_url(u), "{u}");
        }
        for u in [
            "https://notgoogle.com",
            "https://google.com.evil.example",
            "https://google.co.uk",
            "about:blank",
            "file:///google.com",
        ] {
            assert!(!g.has_url(u), "{u}");
        }
        assert!(g.has_host(".google.com") && g.has_host("mail.google.com"));
        assert!(!g.has_host("notgoogle.com") && !g.has_host("com") && !g.has_host(""));
        // Everybody has a name of their own there.
        assert!(!site("https://anna.github.io").has_url("https://ben.github.io"));
        assert_eq!(site("https://a.b.co.uk/").name, "b.co.uk");
    }

    #[test]
    fn addresses_and_local_names_stand_alone() {
        let l = site("http://localhost:3000/a");
        assert_eq!(l.name, "localhost:3000");
        assert!(l.has_url("http://localhost:3000/b") && !l.has_url("http://localhost:8000/"));
        assert!(l.has_host("localhost") && !l.has_host("x.localhost"));
        assert!(!site("http://10.0.0.1/").has_url("http://110.0.0.1/"));
        assert_eq!(
            l.origins("http://localhost:3000/a", ["localhost"].into_iter()),
            ["http://localhost:3000"]
        );
        assert!(Site::of("chrome-extension://abc/x.html").is_none());
    }

    #[test]
    fn origins_are_only_those_of_the_site() {
        let hosts = [
            ".shop.example.com",
            "example.com",
            "evil.com",
            "badexample.com",
        ];
        let v = site("https://example.com/").origins("https://example.com/a", hosts.into_iter());
        assert!(v.contains(&"https://shop.example.com".to_string()));
        assert!(
            v.iter().all(|o| site("https://example.com").has_url(o)),
            "{v:?}"
        );
    }

    #[test]
    fn only_the_visits_of_that_site_go() {
        let mut b = Browser::default();
        let e = |id: &str, url: &str| crate::model::HistoryEntry {
            id: id.into(),
            url: url.into(),
            title: String::new(),
            at: 1,
        };
        b.history = vec![
            e("1", "https://mail.google.com/"),
            e("2", "https://example.com/"),
            e("3", "https://google.com/x"),
        ];
        let rev = b.history_rev;
        b.clear_site_history(&site("https://google.com"));
        assert_eq!(b.history.iter().map(|h| &*h.id).collect::<Vec<_>>(), ["2"]);
        assert!(b.dirty && b.history_rev > rev);
        b.remove_visit("2");
        assert!(b.history.is_empty());
    }
}
