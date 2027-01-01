//! Saved passwords: storage, matching against a page, and CSV. No IPC, page or UI code here.
//!
//! Both values of a row are always sealed, also in a portable copy. A normal scope uses a key of its own
//! (`login_key` in app_state, wrapped by DPAPI), so another Windows user or computer gets an error and
//! nothing is touched. The Secret profile's scope is sealed to its public key (vault.rs): it can be
//! written while only that is known, and read only with the private half.
//! Errors and logs never carry an origin, a username or a password.

use crate::crypt::Key;
use crate::model::now_ms;
use crate::store::Store;
use crate::vault::{self, Private, Public};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use url::{Host, Url};

const KEY: &str = "login_key";
pub const MAX_URL: usize = 4096;
pub const MAX_USERNAME: usize = 512;
pub const MAX_PASSWORD: usize = 4096;
pub const MAX_CSV: usize = 10 * 1024 * 1024;
const MAX_CSV_ROWS: usize = 20_000;
/// Longest CSV field of any column (notes and the like, which are not kept).
const MAX_CSV_FIELD: usize = 64 * 1024;
const MAX_CSV_COLUMNS: usize = 64;

/// A password, or text that holds passwords (an export). Wiped when dropped; `Debug` shows nothing.
pub struct Password(String);

impl Password {
    pub fn new(s: String) -> Self {
        Self(s)
    }
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Password {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("[redacted]")
    }
}

impl Drop for Password {
    fn drop(&mut self) {
        let mut b = std::mem::take(&mut self.0).into_bytes();
        b.fill(0);
        std::hint::black_box(&b);
    }
}

/// How the values of a scope are sealed. The caller picks `Vault` for the Secret profile's scope.
#[derive(Clone, Copy)]
pub enum Seal<'a> {
    /// The login key of this database.
    Own,
    /// `private` is needed for everything but adding.
    Vault {
        public: &'a Public,
        private: Option<&'a Private>,
    },
}

#[derive(Debug, PartialEq)]
pub enum Error {
    /// The login key cannot be used here (another Windows user or computer, or it is damaged).
    Key,
    /// The Secret profile is locked, or this is not its key.
    Locked,
    NotFound,
    /// Not an http or https address, or too long.
    Address,
    /// Empty or too long.
    Value,
    /// The import file; says what is wrong with it, without any of its content.
    Csv(&'static str),
    Database(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Key => f.write_str(
                "Saved passwords cannot be opened: they belong to another Windows user or computer",
            ),
            Error::Locked => f.write_str("These passwords need the Secret profile to be unlocked"),
            Error::NotFound => f.write_str("That saved password no longer exists"),
            Error::Address => f.write_str("Passwords can only be saved for web addresses"),
            Error::Value => f.write_str("The username or password is empty or too long"),
            Error::Csv(why) => write!(f, "The file cannot be imported: {why}"),
            Error::Database(e) => write!(f, "The password store failed: {e}"),
        }
    }
}

impl From<rusqlite::Error> for Error {
    fn from(e: rusqlite::Error) -> Self {
        Error::Database(e.to_string())
    }
}

pub type Result<T> = std::result::Result<T, Error>;

/// The sealed `meta` column.
#[derive(Serialize, Deserialize, Clone)]
struct Meta {
    origin: String,
    username: String,
    created: i64,
    changed: i64,
    used: i64,
    never: bool,
}

/// A saved login (or, with `never`, an origin not to offer saving on) without its password.
pub struct Login {
    pub id: String,
    pub origin: String,
    pub username: String,
    pub created: i64,
    pub changed: i64,
    pub used: i64,
    pub never: bool,
}

/// A login that fits a page. `exact`: same origin; otherwise another subdomain of the same site.
pub struct Candidate {
    pub id: String,
    pub origin: String,
    pub username: String,
    pub changed: i64,
    pub exact: bool,
}

#[derive(Debug, Default, PartialEq)]
pub struct Imported {
    pub added: usize,
    pub updated: usize,
    pub skipped: usize,
}

// ---- addresses ----

fn parse(url: &str) -> Result<Url> {
    if url.len() > MAX_URL {
        return Err(Error::Address);
    }
    Url::parse(url)
        .ok()
        .filter(|u| matches!(u.scheme(), "http" | "https") && u.has_host())
        .ok_or(Error::Address)
}

/// `scheme://host[:port]`, host in punycode, default port and any userinfo left out.
pub fn origin_of(url: &str) -> Result<String> {
    Ok(parse(url)?.origin().ascii_serialization())
}

/// The registrable domain of a host that may share logins with its sibling subdomains. None for
/// addresses, localhost, unknown suffixes, a bare suffix and internationalised (look-alike prone) names.
fn site(u: &Url) -> Option<&str> {
    let Some(Host::Domain(host)) = u.host() else {
        return None;
    };
    if host.ends_with('.') || host.split('.').any(|l| l.starts_with("xn--")) {
        return None;
    }
    if !psl::suffix(host.as_bytes())?.is_known() {
        return None;
    }
    let len = psl::domain(host.as_bytes())?.as_bytes().len();
    host.get(host.len() - len..)
}

/// Some(true): the same origin. Some(false): another https subdomain of the same site.
fn matches(saved: &str, page: &Url) -> Option<bool> {
    if saved == page.origin().ascii_serialization() {
        return Some(true);
    }
    let saved = Url::parse(saved).ok()?;
    let weak = saved.scheme() == "https"
        && page.scheme() == "https"
        && saved.port() == page.port()
        && saved.host_str() != page.host_str()
        && site(&saved)? == site(page)?;
    weak.then_some(false)
}

// ---- sealing ----

fn about(column: &str, scope: &str, id: &str) -> String {
    format!("logins.{column}:{scope}:{id}")
}

/// `Seal` with the login key at hand.
enum Cipher<'a> {
    Own(Key),
    Vault {
        public: &'a Public,
        private: Option<&'a Private>,
    },
}

impl Cipher<'_> {
    fn seal(&self, plain: &str, about: &str) -> Result<String> {
        match self {
            Cipher::Own(k) => Ok(k.seal(plain, about)),
            Cipher::Vault { public, .. } => {
                vault::seal_text(public, about, plain).map_err(|_| Error::Locked)
            }
        }
    }

    fn open(&self, sealed: &str, about: &str) -> Option<String> {
        match self {
            Cipher::Own(k) => k.open(sealed, about),
            Cipher::Vault { private, .. } => vault::open_text((*private)?, about, sealed),
        }
    }

    fn readable(&self) -> bool {
        !matches!(self, Cipher::Vault { private: None, .. })
    }
}

impl Store {
    /// The cipher of a scope. A login key is made only when `create` is set and none was ever stored;
    /// an existing one is never replaced.
    fn login_cipher<'a>(&self, seal: Seal<'a>, create: bool) -> Result<Cipher<'a>> {
        let stored = match seal {
            Seal::Vault { public, private } => return Ok(Cipher::Vault { public, private }),
            Seal::Own => self.kv_get(KEY)?,
        };
        match (stored, create) {
            (Some(wrapped), _) => Key::unwrap(&wrapped)
                .map(Cipher::Own)
                .map_err(|_| Error::Key),
            (None, true) => {
                // Rows of this kind without their key: a new key must not hide that.
                let orphans: bool = self.conn.query_row(
                    "SELECT EXISTS(SELECT 1 FROM logins WHERE meta LIKE 'enc1:%')",
                    [],
                    |r| r.get(0),
                )?;
                if orphans {
                    return Err(Error::Key);
                }
                let (key, wrapped) = Key::generate().map_err(|_| Error::Key)?;
                self.kv_set(KEY, &wrapped)?;
                Ok(Cipher::Own(key))
            }
            (None, false) => Err(Error::Key),
        }
    }

    /// The readable rows of a scope, oldest first. An error when there are rows and none can be read.
    fn login_rows(&self, scope: &str, seal: Seal) -> Result<Vec<(String, Meta)>> {
        let stored: Vec<(String, String)> = self
            .conn
            .prepare("SELECT id,meta FROM logins WHERE scope=? ORDER BY rowid")?
            .query_map([scope], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<std::result::Result<_, _>>()?;
        if stored.is_empty() {
            return Ok(Vec::new());
        }
        let cipher = self.login_cipher(seal, false)?;
        if !cipher.readable() {
            return Err(Error::Locked);
        }
        let total = stored.len();
        let rows: Vec<(String, Meta)> = stored
            .into_iter()
            .filter_map(|(id, sealed)| {
                let json = cipher.open(&sealed, &about("meta", scope, &id))?;
                Some((id, serde_json::from_str(&json).ok()?))
            })
            .collect();
        if rows.is_empty() {
            return Err(match seal {
                Seal::Own => Error::Key,
                Seal::Vault { .. } => Error::Locked,
            });
        }
        if rows.len() < total {
            tracing::warn!("{} saved logins cannot be read; kept", total - rows.len());
        }
        Ok(rows)
    }

    /// One entry per (origin, username, never): adding without the private key can leave older copies,
    /// and the latest change wins.
    fn login_latest(&self, scope: &str, seal: Seal) -> Result<Vec<(String, Meta)>> {
        let mut at: HashMap<(String, String, bool), usize> = HashMap::new();
        let mut out: Vec<(String, Meta)> = Vec::new();
        for (id, m) in self.login_rows(scope, seal)? {
            match at.entry((m.origin.clone(), m.username.clone(), m.never)) {
                std::collections::hash_map::Entry::Occupied(e) => {
                    let old = &mut out[*e.get()];
                    if m.changed >= old.1.changed {
                        *old = (id, m);
                    }
                }
                std::collections::hash_map::Entry::Vacant(e) => {
                    e.insert(out.len());
                    out.push((id, m));
                }
            }
        }
        Ok(out)
    }

    fn login_write(
        &self,
        cipher: &Cipher,
        scope: &str,
        id: &str,
        meta: &Meta,
        password: &str,
    ) -> Result<()> {
        let json = serde_json::to_string(meta).map_err(|e| Error::Database(e.to_string()))?;
        let meta_sealed = cipher.seal(&json, &about("meta", scope, id))?;
        let secret = if meta.never {
            String::new()
        } else {
            cipher.seal(password, &about("secret", scope, id))?
        };
        self.conn.execute(
            "INSERT INTO logins(id,scope,meta,secret) VALUES(?1,?2,?3,?4) \
             ON CONFLICT(id) DO UPDATE SET meta=?3, secret=?4 WHERE scope=?2",
            params![id, scope, meta_sealed, secret],
        )?;
        Ok(())
    }

    pub fn login_list(&self, scope: &str, seal: Seal) -> Result<Vec<Login>> {
        let rows = self.login_latest(scope, seal)?;
        Ok(rows
            .into_iter()
            .map(|(id, m)| Login {
                id,
                origin: m.origin,
                username: m.username,
                created: m.created,
                changed: m.changed,
                used: m.used,
                never: m.never,
            })
            .collect())
    }

    /// Logins for a page: exact matches first, then the most recently used and changed.
    pub fn login_candidates(&self, scope: &str, seal: Seal, url: &str) -> Result<Vec<Candidate>> {
        let Ok(page) = parse(url) else {
            return Ok(Vec::new());
        };
        let mut found: Vec<(bool, i64, Candidate)> = self
            .login_latest(scope, seal)?
            .into_iter()
            .filter(|(_, m)| !m.never)
            .filter_map(|(id, m)| {
                let exact = matches(&m.origin, &page)?;
                let c = Candidate {
                    id,
                    origin: m.origin,
                    username: m.username,
                    changed: m.changed,
                    exact,
                };
                Some((exact, m.used, c))
            })
            .collect();
        found.sort_by_key(|(exact, used, c)| std::cmp::Reverse((*exact, *used, c.changed)));
        Ok(found.into_iter().map(|(_, _, c)| c).collect())
    }

    pub fn login_password(&self, scope: &str, seal: Seal, id: &str) -> Result<Password> {
        let sealed: String = self
            .conn
            .query_row(
                "SELECT secret FROM logins WHERE id=? AND scope=?",
                [id, scope],
                |r| r.get(0),
            )
            .optional()?
            .ok_or(Error::NotFound)?;
        if sealed.is_empty() {
            return Err(Error::NotFound);
        }
        let cipher = self.login_cipher(seal, false)?;
        cipher
            .open(&sealed, &about("secret", scope, id))
            .map(Password::new)
            .ok_or(match seal {
                Seal::Own => Error::Key,
                Seal::Vault { .. } => Error::Locked,
            })
    }

    /// Adds, or updates the login with the same origin and username. Returns its id.
    /// Without the Secret profile's private key it can only add (reading later keeps the newest).
    pub fn login_put(
        &self,
        scope: &str,
        seal: Seal,
        url: &str,
        username: &str,
        password: &Password,
    ) -> Result<String> {
        let origin = origin_of(url)?;
        check(username, password.expose())?;
        let tx = self.conn.unchecked_transaction()?;
        let cipher = self.login_cipher(seal, true)?;
        let old = if cipher.readable() {
            self.login_latest(scope, seal)?
                .into_iter()
                .find(|(_, m)| !m.never && m.origin == origin && m.username == username)
        } else {
            None
        };
        let now = now_ms();
        let (id, meta) = match old {
            Some((id, m)) => (id, Meta { changed: now, ..m }),
            None => (new_id(), Meta::new(origin, username.into(), now, false)),
        };
        self.login_write(&cipher, scope, &id, &meta, password.expose())?;
        tx.commit()?;
        Ok(id)
    }

    pub fn login_is_never(&self, scope: &str, seal: Seal, url: &str) -> Result<bool> {
        let origin = origin_of(url)?;
        Ok(self
            .login_rows(scope, seal)?
            .iter()
            .any(|(_, m)| m.never && m.origin == origin))
    }

    /// Whether to never offer saving on the origin of `url`. Saved logins of it stay.
    pub fn login_set_never(&self, scope: &str, seal: Seal, url: &str, never: bool) -> Result<()> {
        let origin = origin_of(url)?;
        let tx = self.conn.unchecked_transaction()?;
        let cipher = self.login_cipher(seal, never)?;
        let marked: Vec<String> = if never && !cipher.readable() {
            Vec::new()
        } else {
            self.login_rows(scope, seal)?
                .into_iter()
                .filter(|(_, m)| m.never && m.origin == origin)
                .map(|(id, _)| id)
                .collect()
        };
        if !never {
            for id in marked {
                self.conn.execute("DELETE FROM logins WHERE id=?", [id])?;
            }
        } else if marked.is_empty() {
            let meta = Meta::new(origin, String::new(), now_ms(), true);
            self.login_write(&cipher, scope, &new_id(), &meta, "")?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Deletes a login and any older copies of it.
    pub fn login_delete(&self, scope: &str, seal: Seal, id: &str) -> Result<()> {
        let rows = self.login_rows(scope, seal)?;
        let Some((_, t)) = rows.iter().find(|(i, _)| i == id) else {
            return Err(Error::NotFound);
        };
        let tx = self.conn.unchecked_transaction()?;
        for (i, m) in &rows {
            if (&m.origin, &m.username, m.never) == (&t.origin, &t.username, t.never) {
                self.conn.execute(
                    "DELETE FROM logins WHERE id=? AND scope=?",
                    [i.as_str(), scope],
                )?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Everything of a scope, for a profile that is deleted or a user who clears it. Needs no key.
    pub fn login_delete_scope(&self, scope: &str) -> Result<usize> {
        Ok(self
            .conn
            .execute("DELETE FROM logins WHERE scope=?", [scope])?)
    }

    /// Marks a login as just used.
    pub fn login_touch(&self, scope: &str, seal: Seal, id: &str) -> Result<()> {
        let (_, meta) = self
            .login_rows(scope, seal)?
            .into_iter()
            .find(|(i, _)| i == id)
            .ok_or(Error::NotFound)?;
        let cipher = self.login_cipher(seal, false)?;
        let used = Meta {
            used: now_ms(),
            ..meta
        };
        let sealed = serde_json::to_string(&used).map_err(|e| Error::Database(e.to_string()))?;
        self.conn.execute(
            "UPDATE logins SET meta=? WHERE id=? AND scope=?",
            params![cipher.seal(&sealed, &about("meta", scope, id))?, id, scope],
        )?;
        Ok(())
    }

    /// The logins of a scope as Chrome's CSV. It holds every password in plain text.
    /// Values are written unchanged: guarding against spreadsheet formulas would alter passwords.
    pub fn login_export(&self, scope: &str, seal: Seal) -> Result<Password> {
        let mut out = String::from("name,url,username,password,note\r\n");
        for l in self.login_list(scope, seal)? {
            if l.never {
                continue;
            }
            let password = self.login_password(scope, seal, &l.id)?;
            let name = Url::parse(&l.origin)
                .ok()
                .and_then(|u| u.host_str().map(str::to_owned))
                .unwrap_or_default();
            let url = format!("{}/", l.origin);
            for field in [&name, &url, &l.username, password.expose(), ""] {
                out.push('"');
                for c in field.chars() {
                    if c == '"' {
                        out.push('"');
                    }
                    out.push(c);
                }
                out.push_str("\",");
            }
            out.pop();
            out.push_str("\r\n");
        }
        Ok(Password::new(out))
    }

    /// Imports a CSV of Chrome, Edge or Firefox, all or nothing. Rows without a web address or a
    /// password, or with a value that is too long, are skipped.
    pub fn login_import(&self, scope: &str, seal: Seal, csv: &[u8]) -> Result<Imported> {
        let (header, rows) = read_csv(csv)?;
        let column = |name: &str| {
            header
                .iter()
                .position(|h| h.expose().trim().eq_ignore_ascii_case(name))
                .ok_or(Error::Csv("it has no url, username and password columns"))
        };
        let (u, n, p) = (column("url")?, column("username")?, column("password")?);
        let tx = self.conn.unchecked_transaction()?;
        let cipher = self.login_cipher(seal, true)?;
        let mut known: HashMap<(String, String), (String, Meta)> = if cipher.readable() {
            self.login_latest(scope, seal)?
                .into_iter()
                .filter(|(_, m)| !m.never)
                .map(|(id, m)| ((m.origin.clone(), m.username.clone()), (id, m)))
                .collect()
        } else {
            HashMap::new()
        };
        let mut done = Imported::default();
        let now = now_ms();
        for row in rows {
            let field = |i: usize| row.get(i).map_or("", Password::expose);
            let (username, password) = (field(n), field(p));
            let Ok(origin) = origin_of(field(u)) else {
                done.skipped += 1;
                continue;
            };
            if check(username, password).is_err() {
                done.skipped += 1;
                continue;
            }
            let key = (origin.clone(), username.to_string());
            let (id, meta) = match known.get(&key) {
                Some((id, m)) => {
                    done.updated += 1;
                    let changed = Meta {
                        changed: now,
                        ..m.clone()
                    };
                    (id.clone(), changed)
                }
                None => {
                    done.added += 1;
                    (new_id(), Meta::new(origin, username.into(), now, false))
                }
            };
            self.login_write(&cipher, scope, &id, &meta, password)?;
            known.insert(key, (id, meta));
        }
        tx.commit()?;
        Ok(done)
    }
}

impl Meta {
    fn new(origin: String, username: String, now: i64, never: bool) -> Self {
        Meta {
            origin,
            username,
            created: now,
            changed: now,
            used: 0,
            never,
        }
    }
}

fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

fn check(username: &str, password: &str) -> Result<()> {
    let ok =
        username.len() <= MAX_USERNAME && !password.is_empty() && password.len() <= MAX_PASSWORD;
    ok.then_some(()).ok_or(Error::Value)
}

// ---- CSV ----

type Row = Vec<Password>;

/// The header and the rows. Fields are wiped when dropped, as any of them may be a password.
fn read_csv(bytes: &[u8]) -> Result<(Row, Vec<Row>)> {
    if bytes.len() > MAX_CSV {
        return Err(Error::Csv("it is larger than 10 MB"));
    }
    let text = std::str::from_utf8(bytes).map_err(|_| Error::Csv("it is not UTF-8 text"))?;
    let mut chars = text
        .strip_prefix('\u{feff}')
        .unwrap_or(text)
        .chars()
        .peekable();
    let mut rows: Vec<Row> = Vec::new();
    let mut row = Row::new();
    while chars.peek().is_some() {
        // Sized up front so that growing does not leave copies of a password behind.
        let mut field = Password(String::with_capacity(128));
        let push = |f: &mut Password, c: char| {
            if f.0.len() + c.len_utf8() > MAX_CSV_FIELD {
                return Err(Error::Csv("a field is too long"));
            }
            f.0.push(c);
            Ok(())
        };
        if chars.next_if_eq(&'"').is_some() {
            loop {
                match chars.next() {
                    None => return Err(Error::Csv("a quoted field does not end")),
                    Some('"') if chars.next_if_eq(&'"').is_none() => break,
                    Some(c) => push(&mut field, c)?,
                }
            }
            if !matches!(chars.peek(), None | Some(',' | '\r' | '\n')) {
                return Err(Error::Csv("text follows a closing quote"));
            }
        } else {
            while let Some(c) = chars.next_if(|c| !matches!(c, ',' | '\r' | '\n')) {
                push(&mut field, c)?;
            }
        }
        row.push(field);
        if row.len() > MAX_CSV_COLUMNS {
            return Err(Error::Csv("it has too many columns"));
        }
        match chars.next() {
            // A comma at the very end still opens one more, empty field.
            Some(',') => {
                if chars.peek().is_some() {
                    continue;
                }
                row.push(Password(String::new()));
            }
            Some('\r') => {
                chars.next_if_eq(&'\n');
            }
            _ => {}
        }
        // Blank lines are not rows.
        if row.len() > 1 || !row[0].0.is_empty() {
            if rows.len() > MAX_CSV_ROWS {
                return Err(Error::Csv("it has too many rows"));
            }
            rows.push(std::mem::take(&mut row));
        }
        row.clear();
    }
    if rows.is_empty() {
        return Err(Error::Csv("it is empty"));
    }
    let header = rows.remove(0);
    Ok((header, rows))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};

    const ORIGIN: &str = "https://secret-origin.example.com";
    const USER: &str = "secret-user";
    const PASS: &str = "secret-pass-123";

    fn pw(s: &str) -> Password {
        Password::new(s.into())
    }

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("flux-logins-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn assert_nothing_plain(d: &Path) {
        for f in std::fs::read_dir(d).unwrap() {
            let bytes = std::fs::read(f.unwrap().path()).unwrap();
            for s in ["secret-origin", USER, PASS] {
                assert!(!bytes.windows(s.len()).any(|w| w == s.as_bytes()), "{s}");
            }
        }
    }

    /// A key pair of the Secret profile.
    fn pair() -> (Public, Private) {
        let r = vault::Record::create("test-pin", false).unwrap();
        (r.public().unwrap(), r.open("test-pin").unwrap().unwrap())
    }

    fn put(s: &Store, scope: &str, url: &str, user: &str, pass: &str) -> String {
        s.login_put(scope, Seal::Own, url, user, &pw(pass)).unwrap()
    }

    fn password(s: &Store, scope: &str, id: &str) -> Result<String> {
        s.login_password(scope, Seal::Own, id)
            .map(|p| p.expose().to_string())
    }

    fn count(s: &Store) -> i64 {
        s.conn
            .query_row("SELECT COUNT(*) FROM logins", [], |r| r.get(0))
            .unwrap()
    }

    #[test]
    fn nothing_plain_on_disk_installed_or_portable() {
        for portable in [false, true] {
            let d = dir(&format!("disk{portable}"));
            let db = d.join("flux.db");
            let s = Store::open(&db, portable).unwrap();
            let id = put(&s, "main", ORIGIN, USER, PASS);
            assert!(d.join("flux.db-wal").exists());
            assert_nothing_plain(&d);
            drop(s);
            assert_nothing_plain(&d);
            // Also after the general encryption is added or removed.
            for p in [!portable, portable] {
                let s = Store::open(&db, p).unwrap();
                assert_eq!(password(&s, "main", &id).unwrap(), PASS);
                drop(s);
                assert_nothing_plain(&d);
            }
            let _ = std::fs::remove_dir_all(d);
        }
    }

    #[test]
    fn put_updates_touches_deletes() {
        let s = Store::memory().unwrap();
        assert!(s.login_list("main", Seal::Own).unwrap().is_empty());
        let id = put(&s, "main", "https://a.example.com/login?x=1", "u", "one");
        assert_eq!(
            put(&s, "main", "https://A.example.com:443/", "u", "two"),
            id
        );
        put(&s, "main", "https://a.example.com/", "v", "three");
        assert_eq!(password(&s, "main", &id).unwrap(), "two");
        assert_eq!(s.login_list("main", Seal::Own).unwrap().len(), 2);
        s.login_touch("main", Seal::Own, &id).unwrap();
        let c = s
            .login_candidates("main", Seal::Own, "https://a.example.com/x")
            .unwrap();
        assert_eq!((c[0].id.as_str(), c.len()), (id.as_str(), 2));
        s.login_delete("main", Seal::Own, &id).unwrap();
        assert_eq!(password(&s, "main", &id), Err(Error::NotFound));
        assert_eq!(s.login_delete("main", Seal::Own, &id), Err(Error::NotFound));
        let bad = s.login_put("main", Seal::Own, "file:///c:/x", "u", &pw("p"));
        assert_eq!(bad, Err(Error::Address));
        let empty = s.login_put("main", Seal::Own, ORIGIN, "u", &pw(""));
        assert_eq!(empty, Err(Error::Value));
    }

    #[test]
    fn never_is_per_origin_and_is_no_login() {
        let s = Store::memory().unwrap();
        let url = "https://n.example.com/a";
        assert!(!s.login_is_never("main", Seal::Own, url).unwrap());
        s.login_set_never("main", Seal::Own, url, true).unwrap();
        s.login_set_never("main", Seal::Own, url, true).unwrap();
        assert_eq!(count(&s), 1);
        assert!(s.login_is_never("main", Seal::Own, url).unwrap());
        assert!(!s.login_is_never("other", Seal::Own, url).unwrap());
        assert!(s.login_list("main", Seal::Own).unwrap()[0].never);
        assert!(s
            .login_candidates("main", Seal::Own, url)
            .unwrap()
            .is_empty());
        let csv = s.login_export("main", Seal::Own).unwrap();
        assert_eq!(csv.expose().lines().count(), 1);
        s.login_set_never("main", Seal::Own, url, false).unwrap();
        assert_eq!(count(&s), 0);
    }

    #[test]
    fn scopes_are_apart() {
        let s = Store::memory().unwrap();
        let a = put(&s, "main", ORIGIN, "u", "main-pass");
        let b = put(&s, "work", ORIGIN, "u", "work-pass");
        assert_ne!(a, b);
        assert_eq!(password(&s, "work", &a), Err(Error::NotFound));
        assert_eq!(s.login_delete("work", Seal::Own, &a), Err(Error::NotFound));
        let c = s.login_candidates("work", Seal::Own, ORIGIN).unwrap();
        assert_eq!((c.len(), c[0].id.as_str()), (1, b.as_str()));
        assert_eq!(s.login_delete_scope("work").unwrap(), 1);
        assert_eq!(password(&s, "main", &a).unwrap(), "main-pass");
    }

    #[test]
    fn swapped_rows_columns_and_scopes_fail() {
        let s = Store::memory().unwrap();
        let a = put(&s, "main", "https://a.example.com", "a", "pa");
        let b = put(&s, "main", "https://b.example.com", "b", "pb");
        let swap = |sql: &str| {
            s.conn.execute_batch(sql).unwrap();
        };
        // Another row's password.
        swap(&format!(
            "UPDATE logins SET secret=(SELECT secret FROM logins WHERE id='{b}') WHERE id='{a}'"
        ));
        assert_eq!(password(&s, "main", &a), Err(Error::Key));
        // Another column of the same row.
        swap(&format!("UPDATE logins SET secret=meta WHERE id='{b}'"));
        assert_eq!(password(&s, "main", &b), Err(Error::Key));
        // Another row's meta: left out.
        swap(&format!(
            "UPDATE logins SET meta=(SELECT meta FROM logins WHERE id='{b}') WHERE id='{a}'"
        ));
        assert_eq!(s.login_list("main", Seal::Own).unwrap().len(), 1);
        // Another scope.
        swap("UPDATE logins SET scope='work'");
        assert!(matches!(s.login_list("work", Seal::Own), Err(Error::Key)));
    }

    #[test]
    fn unusable_key_errors_and_changes_nothing() {
        let s = Store::memory().unwrap();
        let id = put(&s, "main", ORIGIN, "u", "p");
        let dump = |s: &Store| -> (String, String) {
            s.conn
                .query_row("SELECT meta,secret FROM logins", [], |r| {
                    Ok((r.get(0)?, r.get(1)?))
                })
                .unwrap()
        };
        let before = dump(&s);
        // A blob of another account looks like this to DPAPI: one it cannot open.
        for stored in [Some("AAAA"), None] {
            match stored {
                Some(v) => s.kv_set(KEY, v).unwrap(),
                None => s.kv_del(KEY),
            }
            assert!(matches!(s.login_list("main", Seal::Own), Err(Error::Key)));
            assert_eq!(password(&s, "main", &id), Err(Error::Key));
            let put = s.login_put("main", Seal::Own, ORIGIN, "u", &pw("new"));
            assert_eq!(put, Err(Error::Key));
            let put = s.login_put("new-scope", Seal::Own, ORIGIN, "u", &pw("new"));
            assert_eq!(put, Err(Error::Key));
            assert_eq!(
                s.login_set_never("main", Seal::Own, ORIGIN, true),
                Err(Error::Key)
            );
            assert_eq!(s.login_delete("main", Seal::Own, &id), Err(Error::Key));
            assert_eq!(s.kv_get(KEY).unwrap().as_deref(), stored);
            assert_eq!(dump(&s), before);
        }
        // A different, valid key.
        s.kv_set(KEY, &Key::generate().unwrap().1).unwrap();
        assert!(matches!(s.login_list("main", Seal::Own), Err(Error::Key)));
        assert_eq!(password(&s, "main", &id), Err(Error::Key));
        assert_eq!(dump(&s), before);
    }

    #[test]
    fn vault_scope_needs_the_private_key() {
        let d = dir("vault");
        let s = Store::open(&d.join("flux.db"), true).unwrap();
        let (public, private) = pair();
        let locked = Seal::Vault {
            public: &public,
            private: None,
        };
        let open = Seal::Vault {
            public: &public,
            private: Some(&private),
        };
        // Adding works while locked; the newer copy wins.
        let put = |seal, pass| {
            s.login_put("secret", seal, ORIGIN, USER, &pw(pass))
                .unwrap()
        };
        put(locked, "old");
        put(locked, PASS);
        assert_eq!(s.kv_get(KEY).unwrap(), None);
        assert_nothing_plain(&d);
        for seal in [locked, Seal::Own] {
            assert!(s.login_list("secret", seal).is_err());
            assert!(s.login_export("secret", seal).is_err());
        }
        let list = s.login_list("secret", open).unwrap();
        assert_eq!((list.len(), count(&s)), (1, 2));
        let id = list[0].id.clone();
        assert_eq!(
            s.login_password("secret", open, &id).unwrap().expose(),
            PASS
        );
        assert_eq!(
            s.login_password("secret", locked, &id).unwrap_err(),
            Error::Locked
        );
        assert_eq!(put(open, "newer"), id);
        let (other_public, other) = pair();
        let wrong = Seal::Vault {
            public: &other_public,
            private: Some(&other),
        };
        assert!(matches!(s.login_list("secret", wrong), Err(Error::Locked)));
        assert_eq!(
            s.login_password("secret", wrong, &id).unwrap_err(),
            Error::Locked
        );
        s.login_delete("secret", open, &id).unwrap();
        assert_eq!(count(&s), 0, "older copies go too");
        drop(s);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn matching_table() {
        // (saved, page, result)
        let same = Some(true);
        let sub = Some(false);
        let table: &[(&str, &str, Option<bool>)] = &[
            ("https://example.com", "https://example.com/a?b", same),
            ("https://example.com", "https://EXAMPLE.com:443/", same),
            ("https://example.com", "https://user:pw@example.com/", same),
            ("https://example.com", "https://example.com@evil.com/", None),
            ("https://example.com", "https://login.example.com/", sub),
            ("https://a.example.com", "https://b.example.com/", sub),
            ("https://a.example.co.uk", "https://example.co.uk/", sub),
            ("https://a.co.uk", "https://b.co.uk/", None),
            ("https://co.uk", "https://a.co.uk/", None),
            ("https://alice.github.io", "https://bob.github.io/", None),
            ("https://github.io", "https://bob.github.io/", None),
            ("https://x.alice.github.io", "https://alice.github.io/", sub),
            ("https://example.com", "https://example.com.evil.net/", None),
            ("https://example.com", "https://examp1e.com/", None),
            // Cyrillic "a".
            ("https://apple.com", "https://\u{430}pple.com/", None),
            ("https://bücher.de", "https://xn--bcher-kva.de/", same),
            ("https://bücher.de", "https://shop.bücher.de/", None),
            (
                "https://xn--x-7sb.example.com",
                "https://example.com/",
                None,
            ),
            ("http://example.com", "http://example.com/", same),
            ("http://example.com", "https://example.com/", None),
            ("https://example.com", "http://example.com/", None),
            ("http://a.example.com", "http://b.example.com/", None),
            ("https://example.com:8443", "https://example.com/", None),
            (
                "https://example.com:8443",
                "https://example.com:8443/",
                same,
            ),
            ("https://a.example.com:8443", "https://b.example.com/", None),
            ("https://192.168.0.1", "https://192.168.0.1/", same),
            ("https://192.168.0.1", "https://192.168.0.2/", None),
            ("https://10.0.0.1", "https://11.0.0.1/", None),
            ("https://[::1]", "https://[::1]/", same),
            ("http://localhost:3000", "http://localhost:3000/", same),
            ("http://localhost:3000", "http://localhost:4000/", None),
            ("https://localhost", "https://a.localhost/", None),
            ("https://a.corp", "https://b.a.corp/", None),
            ("https://example.com", "https://example.com./", None),
            ("https://example.com", "ftp://example.com/", None),
            ("https://example.com", "blob:https://example.com/1", None),
            ("https://example.com", "data:text/html,x", None),
        ];
        for (saved, page, want) in table {
            let got = parse(page)
                .ok()
                .and_then(|p| matches(&origin_of(saved).unwrap(), &p));
            assert_eq!(got, *want, "{saved} on {page}");
        }
    }

    #[test]
    fn csv_round_trip_with_nasty_fields() {
        let s = Store::memory().unwrap();
        let nasty = [
            ("a,b", "p\"q\"\",r"),
            ("line\r\nbreak", "new\nline"),
            (" spaced ", "  =1+1  "),
            ("", "@SUM(A1),\u{feff}ü🔑"),
        ];
        for (u, p) in nasty {
            put(&s, "main", ORIGIN, u, p);
        }
        let csv = s.login_export("main", Seal::Own).unwrap();
        let to = Store::memory().unwrap();
        let done = to
            .login_import("main", Seal::Own, csv.expose().as_bytes())
            .unwrap();
        assert_eq!((done.added, done.updated, done.skipped), (4, 0, 0));
        for l in to.login_list("main", Seal::Own).unwrap() {
            let want = nasty.iter().find(|(u, _)| *u == l.username).unwrap().1;
            assert_eq!(password(&to, "main", &l.id).unwrap(), want);
        }
        let again = to
            .login_import("main", Seal::Own, csv.expose().as_bytes())
            .unwrap();
        assert_eq!((again.added, again.updated, count(&to)), (0, 4, 4));
    }

    #[test]
    fn csv_from_browsers_and_bad_files() {
        let s = Store::memory().unwrap();
        let import = |text: &str| s.login_import("main", Seal::Own, text.as_bytes());
        let firefox = "\u{feff}\"url\",\"username\",\"password\",\"httpRealm\"\r\n\
            \"https://f.example.com\",\"u\",\"p\",\r\n\r\n\
            \"android://x@y/\",\"u\",\"p\",\"\"\r\n\
            \"https://f.example.com\",\"u2\",\"\",\"\"\r\n\
            https://f.example.com,u";
        let done = import(firefox).unwrap();
        assert_eq!((done.added, done.skipped), (1, 3));
        let edge = "name,URL,Username,Password\nx,https://e.example.com/,u,p";
        assert_eq!(import(edge).unwrap().added, 1);
        for bad in [
            "",
            "a,b\n1,2",
            "url,username,password\n\"open",
            "url,username,password\n\"a\"b,c,d",
        ] {
            assert!(matches!(import(bad), Err(Error::Csv(_))), "{bad}");
        }
        let long = format!(
            "url,username,password\nhttps://l.example.com,u,{}",
            "x".repeat(MAX_CSV_FIELD + 1)
        );
        assert!(import(&long).is_err());
        let many = format!("url,username,password\n{}", "a\n".repeat(MAX_CSV_ROWS + 1));
        assert!(import(&many).is_err());
        assert!(import(&" ".repeat(MAX_CSV + 1)).is_err());
        assert_eq!(count(&s), 2);
    }

    #[test]
    fn debug_and_errors_show_nothing() {
        assert_eq!(
            format!("{:?} {:#?}", pw(PASS), Some(pw(PASS))).find(PASS),
            None
        );
        assert_eq!(format!("{:?}", pw(PASS)), "[redacted]");
    }

    #[test]
    fn version_10_database_gets_the_table() {
        let d = dir("v10");
        let db = d.join("flux.db");
        let s = Store::open(&db, false).unwrap();
        s.kv_set("snap:x", "kept").unwrap();
        s.conn
            .execute_batch("ALTER TABLE sessions DROP COLUMN site; ALTER TABLE tabs DROP COLUMN picture; ALTER TABLE recently_closed DROP COLUMN picture; ALTER TABLE tabs DROP COLUMN icon_background; DROP TABLE logins; PRAGMA user_version=10")
            .unwrap();
        drop(s);
        let s = Store::open(&db, false).unwrap();
        assert_eq!(s.kv_get("snap:x").unwrap().as_deref(), Some("kept"));
        let id = put(&s, "main", ORIGIN, "u", "p");
        assert_eq!(password(&s, "main", &id).unwrap(), "p");
        drop(s);
        let _ = std::fs::remove_dir_all(d);
    }
}
