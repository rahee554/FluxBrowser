//! Which extensions run in isolated sessions and in profiles (OD-047). Each of them runs copies of its own, so there they start only
//! when something needs them.
use super::Ext;
use crate::model::Session;
use serde::{Deserialize, Serialize};
use url::Url;

/// What the user chose for isolated sessions and profiles.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Isolated {
    /// By itself, as `Wakes` says.
    #[default]
    Needed,
    Always,
    /// Only after its button was pressed there.
    Click,
}

/// What makes an extension start in an isolated session.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Wakes {
    /// It works on every page, for example a blocker or a dark theme.
    Everywhere,
    /// A password manager: a page with a sign-in form.
    Logins,
    /// A page of one of the sites it is made for.
    Sites,
    /// Its button.
    Click,
}

/// Password managers in the Chrome Web Store. They ask for every page like many others, but are needed only to sign in.
const MANAGERS: &[&str] = &[
    "nngceckbapebfimnlniiiahkandclblb", // Bitwarden
    "aeblfdkhhhdcdjpifhhbdiojplfjncoa", // 1Password
    "hdokiejnpimakedhajhdlcegeplioahd", // LastPass
    "fdjamakpfbbddfjaooikfcpapjohcfmg", // Dashlane
    "ghmbeldphafepmbegfdlkpapadhbakde", // Proton Pass
    "oboonakemofpalcgghocfoadofidjkkk", // KeePassXC
    "eiaeiblijfjekdanodkjadfinkhbfgcd", // NordPass
    "bfogiafebfohielmmehodmfbbebbbpei", // Keeper
    "pnlccmojcmeohlpggmfnbbiapkmbliob", // RoboForm
    "kmcfomidfpdkfieipokbalgegidffkal", // Enpass
    "igkpcodhieompeloncfnbekccinhapdb", // Zoho Vault
    "pejdijmoenmkcjlfddhkhlofifebdhhl", // iCloud Passwords
];

/// These act on requests and pages without naming a site.
const BROAD: &[&str] = &[
    "declarativeNetRequest",
    "declarativeNetRequestWithHostAccess",
    "webRequest",
    "webRequestBlocking",
    "proxy",
    "privacy",
    "contentSettings",
];

/// Says whether the page has a sign-in form, and whether loading it again could lose something: "login typed". Fields of
/// every kind count, in frames too; an editor or a frame of another site that is in use counts, since nobody can look
/// into it. (`navigator.userActivation` is no help: a script from the host counts as the user.)
pub const PAGE_JS: &str = r#"(()=>{try{const seen=i=>i.getClientRects().length>0;let l=false,t=false;const look=d=>{
for(const i of d.querySelectorAll('input,textarea,select')){
if(seen(i)&&(i.type==='password'||/\b(username|webauthn|current-password|new-password)\b/i.test(i.getAttribute('autocomplete')||'')))l=true;
if(i.tagName==='SELECT'){const o=[...i.options];if(o.some(x=>x.defaultSelected)?o.some(x=>x.selected!==x.defaultSelected):i.selectedIndex>0)t=true}
else if(i.type==='checkbox'||i.type==='radio'){if(i.checked!==i.defaultChecked)t=true}
else if(i.type==='file'){if(i.files.length)t=true}
else if((i.tagName==='TEXTAREA'||/^(text|email|password|tel|search|url|number|date|time|month|week|datetime-local)$/.test(i.type))&&i.value!==i.defaultValue)t=true}
if(d.designMode==='on'||[...d.querySelectorAll('[contenteditable]')].some(e=>e.isContentEditable&&seen(e)))t=true;
let a=d.activeElement;while(a&&a.shadowRoot&&a.shadowRoot.activeElement){a=a.shadowRoot.activeElement;if(a.value)t=true}
for(const f of d.querySelectorAll('iframe')){let x=null;try{x=f.contentDocument}catch{}if(x)look(x);else if(a===f)t=true}};
look(document);return (l?'login ':'')+(t?'typed':'')}catch(e){return 'typed'}})()"#;

/// The site part of a match pattern; None = every site.
fn site_of(pattern: &str) -> Option<&str> {
    let host = pattern.split_once("://").map(|(_, r)| r)?;
    let host = host.split('/').next().unwrap_or(host);
    (host != "*").then_some(host)
}

/// Is the page on the site of this match pattern? The path does not count: near enough to start an extension.
fn on_site(pattern: &str, page: &Url) -> bool {
    let (Some(want), Some(host)) = (site_of(pattern), page.host_str()) else {
        return false;
    };
    let want = want.rsplit_once(':').map_or(want, |(h, _)| h);
    match want.strip_prefix("*.") {
        Some(d) => host == d || host.strip_suffix(d).is_some_and(|rest| rest.ends_with('.')),
        None => host == want,
    }
}

impl Ext {
    pub fn wakes(&self) -> Wakes {
        if MANAGERS.contains(&self.id.as_str()) {
            Wakes::Logins
        } else if self.hosts.iter().any(|h| site_of(h).is_none())
            || self.permissions.iter().any(|p| BROAD.contains(&p.as_str()))
        {
            Wakes::Everywhere
        } else if !self.hosts.is_empty() {
            Wakes::Sites
        } else {
            Wakes::Click
        }
    }

    /// It could run in this isolated session, but nothing there has needed it yet.
    pub fn waits_in(&self, isolated: Option<&Session>) -> bool {
        let Some(s) = isolated else { return false };
        let starts = match self.isolated {
            Isolated::Always => true,
            // The websites chosen for it are what calls for it (`sites`).
            Isolated::Needed => !self.sites.is_empty() || self.wakes() == Wakes::Everywhere,
            Isolated::Click => false,
        };
        let listed = |l: &[String]| l.contains(&s.id);
        self.enabled
            && !self.removed
            && !starts
            && !listed(&self.on_sessions)
            && !listed(&self.off_sessions)
    }

    /// Whether it runs in session `sid`. `isolated` = that session, if it is an isolated one or a profile (`Browser::apart`).
    pub fn runs_in(&self, sid: &str, isolated: Option<&Session>) -> bool {
        self.enabled
            && !self.removed
            && !self.off_sessions.iter().any(|s| s == sid)
            && (self.sites.is_empty() || self.here.contains_key(sid))
            && !self.waits_in(isolated)
    }

    /// An update keeps what the user chose for it.
    pub fn keep_choices(&mut self, old: &Ext) {
        (self.enabled, self.pinned, self.isolated) = (old.enabled, old.pinned, old.isolated);
        self.off_sessions.clone_from(&old.off_sessions);
        self.on_sessions.clone_from(&old.on_sessions);
        self.copied.clone_from(&old.copied);
        self.keys.clone_from(&old.keys);
        self.sites.clone_from(&old.sites);
        self.here.clone_from(&old.here);
    }

    /// The page calls for it by its address alone.
    pub fn made_for(&self, page: &Url) -> bool {
        self.isolated == Isolated::Needed
            && self.wakes() == Wakes::Sites
            && self.hosts.iter().any(|h| on_site(h, page))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ext(id: &str, hosts: &[&str], permissions: &[&str]) -> Ext {
        let j = serde_json::json!({"id": id, "name": "x", "version": "1", "mv": 3, "source": "store", "dir": "", "enabled": true,
            "compat": "full", "reasons": [], "hosts": hosts, "permissions": permissions});
        serde_json::from_value(j).unwrap()
    }

    fn session(id: &str) -> Session {
        let mut b = crate::browser::Browser::default();
        b.new_tab(None, None, None, None, 1).unwrap();
        let mut s = b.sessions[0].clone();
        s.id = id.into();
        s
    }

    #[test]
    fn each_kind_starts_by_itself_where_it_is_needed() {
        let all = &["https://*/*"][..];
        assert_eq!(
            ext(MANAGERS[0], all, &["webRequest"]).wakes(),
            Wakes::Logins
        );
        for (h, p) in [
            (all, &[][..]),
            (&["<all_urls>"], &[]),
            (&["*://*/*"], &[]),
            (&[], &["declarativeNetRequest"]),
        ] {
            assert_eq!(ext("x", h, p).wakes(), Wakes::Everywhere, "{h:?}");
        }
        assert_eq!(ext("x", &["https://a.com/*"], &[]).wakes(), Wakes::Sites);
        assert_eq!(ext("x", &[], &["storage"]).wakes(), Wakes::Click);
    }

    #[test]
    fn it_waits_only_in_isolated_sessions() {
        let s = session("i");
        let mut e = ext(MANAGERS[0], &["<all_urls>"], &[]);
        assert!(e.runs_in("main", None), "elsewhere as always");
        assert!(e.waits_in(Some(&s)) && !e.runs_in("i", Some(&s)));
        // Needed once: from then on it runs there, and only there.
        e.on_sessions.push("i".into());
        assert!(e.runs_in("i", Some(&s)) && e.waits_in(Some(&session("other"))));
        // Switched off by the user is off, not waiting.
        e.off_sessions.push("i".into());
        assert!(!e.runs_in("i", Some(&s)) && !e.waits_in(Some(&s)));
        let mut every = ext("x", &["<all_urls>"], &[]);
        assert!(every.runs_in("i", Some(&s)));
        every.isolated = Isolated::Click;
        assert!(every.waits_in(Some(&s)) && every.runs_in("main", None));
        (every.isolated, every.enabled) = (Isolated::Always, false);
        assert!(!every.runs_in("i", Some(&s)) && !every.waits_in(Some(&s)));
    }

    #[test]
    fn an_update_keeps_the_choices() {
        let (mut old, mut new) = (ext("x", &[], &[]), ext("x", &["<all_urls>"], &[]));
        (old.enabled, old.pinned, old.isolated) = (false, true, Isolated::Click);
        old.on_sessions.push("a".into());
        old.off_sessions.push("b".into());
        new.keep_choices(&old);
        assert!(!new.enabled && new.pinned && new.isolated == Isolated::Click);
        assert_eq!(
            (new.on_sessions, new.off_sessions),
            (vec!["a".to_string()], vec!["b".to_string()])
        );
    }

    #[test]
    fn sites_of_an_extension() {
        let e = ext(
            "x",
            &["https://*.example.com/app/*", "http://localhost:5173/*"],
            &[],
        );
        let made = |u: &str| e.made_for(&Url::parse(u).unwrap());
        assert!(made("https://example.com/") && made("https://a.b.example.com/x"));
        assert!(made("http://localhost:5173/"));
        assert!(!made("https://badexample.com/") && !made("https://example.com.evil.org/"));
    }
}
