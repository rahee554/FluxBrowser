//! SQLite persistence (WAL, versioned migrations via `PRAGMA user_version`).
//! Write-through: the app calls `save` after every mutation; the changed tables are written in one
//! transaction (history row by row), so a crash leaves either the old or the new state, never a mix.
//! Cookies/passwords are never stored here (they live in the WebView2 profiles).
//! What tells where someone browsed is encrypted per value (crypt.rs, key protected by Windows),
//! except in a portable copy, which has to stay readable on other computers.
use crate::crypt::Key;
use crate::model::*;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Deserialize;
use serde_json::{Map, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

/// (table, column, column that identifies the row) of every encrypted column.
const SEALED: &[(&str, &str, &str)] = &[
    ("tabs", "url", "id"),
    ("tabs", "title", "id"),
    ("tabs", "custom_title", "id"),
    ("tabs", "favicon", "id"),
    ("tabs", "emulation", "id"),
    ("history", "url", "id"),
    ("history", "title", "id"),
    ("bookmarks", "url", "id"),
    ("bookmarks", "title", "id"),
    ("bookmarks", "favicon", "id"),
    ("recently_closed", "url", "pos"),
    ("recently_closed", "title", "pos"),
    ("groups", "name", "id"),
    ("sessions", "proxy", "id"),
    ("sessions", "site", "id"),
    ("net_rules", "json", "id"),
    ("settings", "json", "id"),
    ("app_state", "value", "key"),
];

/// app_state values that stay plain: ids, the window rect, the password hash and its try counter, and
/// this module's own bookkeeping. Every other value is encrypted.
const PLAIN_KV: &[&str] = &[
    "db_key",
    "db_scrub",
    // Wrapped by DPAPI itself (logins.rs); the database key must not add a layer or remove one.
    "login_key",
    "active_workspace_id",
    "active_tab_id",
    "splits",
    "window",
    "secret_auth",
    "secret_fails",
];

/// Stands in for a proxy that cannot be read: `valid_proxy` refuses it, so nothing goes out directly.
const UNREADABLE_PROXY: &str = "unreadable";

/// The form in which `value` of `column` ("table.column") in row `id` is written.
fn seal(key: Option<&Key>, column: &str, id: &dyn std::fmt::Display, value: &str) -> String {
    match key {
        Some(k) => k.seal(value, &format!("{column}:{id}")),
        None => value.to_string(),
    }
}

fn seal_opt(
    key: Option<&Key>,
    column: &str,
    id: &dyn std::fmt::Display,
    value: &Option<String>,
) -> Option<String> {
    value.as_deref().map(|v| seal(key, column, id, v))
}

/// Rewrites every encrypted column from one key to another (`None` = plain). A value that `from` cannot
/// open is left as it is.
fn rekey(c: &Connection, from: Option<&Key>, to: Option<&Key>) -> rusqlite::Result<()> {
    for (table, column, id) in SEALED {
        let rows: Vec<(i64, String, String)> = c
            .prepare(&format!(
                "SELECT rowid,CAST({id} AS TEXT),{column} FROM {table} WHERE {column} IS NOT NULL"
            ))?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<Result<_, _>>()?;
        let name = format!("{table}.{column}");
        let mut update = c.prepare(&format!("UPDATE {table} SET {column}=? WHERE rowid=?"))?;
        for (rowid, id, stored) in rows {
            if *table == "app_state" && PLAIN_KV.contains(&id.as_str()) {
                continue;
            }
            let plain = match from {
                Some(k) => match k.open(&stored, &format!("{name}:{id}")) {
                    Some(p) => p,
                    None => continue,
                },
                None => stored,
            };
            update.execute(params![seal(to, &name, &id, &plain), rowid])?;
        }
    }
    Ok(())
}

/// Removes what is left of plain text from the file: free pages and the WAL.
fn scrub(c: &Connection) -> rusqlite::Result<()> {
    let checkpoint = || {
        c.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| {
            r.get::<_, i64>(0)
        })
    };
    checkpoint()?;
    c.execute_batch("VACUUM")?;
    if checkpoint()? == 0 {
        c.execute("DELETE FROM app_state WHERE key='db_scrub'", [])?;
    }
    Ok(())
}

/// Renames a database whose key is lost (with its WAL and index) so that a new one can take its place.
/// Nothing is deleted or overwritten.
fn set_aside(path: &Path) -> std::io::Result<PathBuf> {
    let with = |p: &Path, end: &str| {
        let mut s = p.as_os_str().to_owned();
        s.push(end);
        PathBuf::from(s)
    };
    let mut secs = now_ms() / 1000;
    let aside = loop {
        let p = with(path, &format!(".locked-{secs}"));
        if !p.exists() {
            break p;
        }
        secs += 1;
    };
    std::fs::rename(path, &aside)?;
    for end in ["-wal", "-shm"] {
        let from = with(path, end);
        if !from.exists() {
            continue;
        }
        if let Err(e) = std::fs::rename(&from, with(&aside, end)) {
            // A leftover WAL must not meet a new database. -shm is only an index.
            if end == "-wal" {
                let _ = std::fs::rename(&aside, path);
                return Err(e);
            }
        }
    }
    Ok(aside)
}

const MIGRATIONS: &[&str] = &[
    // v1
    "CREATE TABLE workspaces(id TEXT PRIMARY KEY, name TEXT NOT NULL, pos INTEGER NOT NULL);
     CREATE TABLE groups(id TEXT PRIMARY KEY, workspace_id TEXT NOT NULL, name TEXT NOT NULL,
        color TEXT NOT NULL, collapsed INTEGER NOT NULL, pos INTEGER NOT NULL);
     CREATE TABLE sessions(id TEXT PRIMARY KEY, name TEXT NOT NULL, profile TEXT NOT NULL, color TEXT,
        temporary INTEGER NOT NULL, created_at INTEGER NOT NULL, last_used_at INTEGER NOT NULL, pos INTEGER NOT NULL);
     CREATE TABLE tabs(id TEXT PRIMARY KEY, workspace_id TEXT NOT NULL, group_id TEXT, session_id TEXT NOT NULL,
        url TEXT NOT NULL, title TEXT NOT NULL, custom_title TEXT, favicon TEXT, pinned INTEGER NOT NULL,
        last_active_at INTEGER NOT NULL, pos INTEGER NOT NULL);
     CREATE TABLE recently_closed(pos INTEGER PRIMARY KEY, url TEXT NOT NULL, title TEXT NOT NULL, session_id TEXT NOT NULL);
     CREATE TABLE settings(id INTEGER PRIMARY KEY CHECK (id = 1), json TEXT NOT NULL);
     CREATE TABLE app_state(key TEXT PRIMARY KEY, value TEXT NOT NULL);",
    // v2: network rules (Phase 10)
    "CREATE TABLE net_rules(id TEXT PRIMARY KEY, pos INTEGER NOT NULL, json TEXT NOT NULL);",
    // v3: per-session default User-Agent and proxy
    "ALTER TABLE sessions ADD COLUMN user_agent TEXT; ALTER TABLE sessions ADD COLUMN proxy TEXT;",
    // per-tab device emulation (JSON, NULL = off)
    "ALTER TABLE tabs ADD COLUMN emulation TEXT;",
    // per-session Shields override (NULL = follow the global switch)
    "ALTER TABLE sessions ADD COLUMN shields INTEGER;",
    // v5: bookmarks and history (history never holds temporary-session visits, SEC-03)
    "CREATE TABLE bookmarks(id TEXT PRIMARY KEY, pos INTEGER NOT NULL, url TEXT NOT NULL, title TEXT NOT NULL, created_at INTEGER NOT NULL);
     CREATE TABLE history(id TEXT PRIMARY KEY, pos INTEGER NOT NULL, url TEXT NOT NULL, title TEXT NOT NULL, at INTEGER NOT NULL);",
    // v6: bookmark favicon (small data: image, NULL when none)
    "ALTER TABLE bookmarks ADD COLUMN favicon TEXT;",
    // v7: DNS server of a session, and the session its tabs came from
    "ALTER TABLE sessions ADD COLUMN dns_server TEXT; ALTER TABLE sessions ADD COLUMN home TEXT;",
    // v8: what makes a session a profile (JSON of `ProfileSpace`, NULL = an ordinary session)
    "ALTER TABLE sessions ADD COLUMN space TEXT;",
    // tabs shown as their icon only
    "ALTER TABLE tabs ADD COLUMN icon_only INTEGER NOT NULL DEFAULT 0;",
    // v11: saved passwords (logins.rs); `meta` and `secret` are always sealed, also in a portable copy
    "CREATE TABLE logins(id TEXT PRIMARY KEY, scope TEXT NOT NULL, meta TEXT NOT NULL, secret TEXT NOT NULL);",
    // a colour behind the icon of a tab
    "ALTER TABLE tabs ADD COLUMN icon_background TEXT;",
    // the website of an isolated session
    "ALTER TABLE sessions ADD COLUMN site TEXT;",
    // what the picture of a tab shows ("show", "blur", "hide"; NULL = the default)
    "ALTER TABLE tabs ADD COLUMN picture TEXT; ALTER TABLE recently_closed ADD COLUMN picture TEXT;",
];

/// The rule for the picture of a tab. An unknown word shows less, not more.
fn picture(word: Option<String>) -> Option<TabPicture> {
    word.map(|j| serde_json::from_str(&j).unwrap_or(TabPicture::Hide))
}

/// Brings the history table in line with `new` (newest first), touching only rows that came or went.
/// Surviving rows keep their `pos`; new ones (always at the front, see `Browser::record_visit`) get
/// smaller ones, so `ORDER BY pos` stays the load order. Any other shape of change rewrites the table.
fn write_history(c: &Connection, key: Option<&Key>, new: &[HistoryEntry]) -> rusqlite::Result<()> {
    let disk: HashMap<String, i64> = c
        .prepare("SELECT id,pos FROM history")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    let fresh = new.iter().take_while(|h| !disk.contains_key(&h.id)).count();
    let kept: Vec<i64> = new[fresh..]
        .iter()
        .map_while(|h| disk.get(&h.id).copied())
        .collect();
    let incremental =
        !kept.is_empty() && kept.len() == new.len() - fresh && kept.windows(2).all(|w| w[0] < w[1]);
    let (add, first_pos) = if incremental {
        if disk.len() > kept.len() {
            let keep: HashSet<&str> = new[fresh..].iter().map(|h| h.id.as_str()).collect();
            let mut del = c.prepare("DELETE FROM history WHERE id=?")?;
            for id in disk.keys().filter(|id| !keep.contains(id.as_str())) {
                del.execute([id])?;
            }
        }
        (&new[..fresh], kept[0] - fresh as i64)
    } else {
        c.execute("DELETE FROM history", [])?;
        (new, 0)
    };
    let mut ins = c.prepare("INSERT INTO history(id,pos,url,title,at) VALUES(?,?,?,?,?)")?;
    for (i, h) in add.iter().enumerate() {
        ins.execute(params![
            h.id,
            first_pos + i as i64,
            seal(key, "history.url", &h.id, &h.url),
            seal(key, "history.title", &h.id, &h.title),
            h.at
        ])?;
    }
    Ok(())
}

/// Copies into `root` (at `path`) every stored field that still parses as part of `Settings`,
/// descending into objects so one bad value costs only itself.
fn merge_settings(root: &mut Value, path: &str, stored: &Map<String, Value>) {
    for (k, v) in stored {
        let mut next = root.clone();
        if let Some(o) = next.pointer_mut(path).and_then(Value::as_object_mut) {
            o.insert(k.clone(), v.clone());
        }
        if Settings::deserialize(&next).is_ok() {
            *root = next;
            continue;
        }
        let child = format!("{path}/{}", k.replace('~', "~0").replace('/', "~1"));
        if let Value::Object(m) = v
            && root.pointer(&child).is_some_and(Value::is_object)
        {
            merge_settings(root, &child, m);
        }
    }
}

/// Settings that no longer parse as a whole. A proxy that was set but cannot be used is kept as its raw
/// text: it fails `valid_proxy`, so `webviews.rs` refuses to load pages instead of going direct.
fn salvage_settings(raw: &str) -> Settings {
    let stored: Option<Value> = serde_json::from_str(raw).ok();
    let mut merged = serde_json::to_value(Settings::default()).unwrap_or_default();
    if let Some(Value::Object(m)) = &stored {
        merge_settings(&mut merged, "", m);
    }
    let mut out = Settings::deserialize(&merged).unwrap_or_default();
    let proxy = match &stored {
        Some(v) => v
            .get("proxy")
            .filter(|p| !p.is_null() && !p.is_string()) // strings were merged above
            .map(Value::to_string),
        // Not JSON at all (truncated or overwritten): look for the key in the text.
        None => raw.split_once("\"proxy\":").and_then(|(_, rest)| {
            match serde_json::Deserializer::from_str(rest)
                .into_iter::<Value>()
                .next()
            {
                Some(Ok(Value::Null)) => None,
                Some(Ok(Value::String(p))) => Some(p),
                _ => Some(rest.split([',', '}']).next().unwrap_or("").trim().into()),
            }
        }),
    };
    if proxy.is_some() {
        out.proxy = proxy;
    }
    out
}

pub struct Store {
    pub(crate) conn: Connection,
    /// Content digest of each table as last written, so unchanged tables are skipped.
    last: std::collections::HashMap<&'static str, u64>,
    /// None: values are stored plain (portable copy, in-memory tests).
    key: Option<Key>,
    /// Where `open` moved a database whose key Windows could not unwrap; this one started empty.
    pub set_aside: Option<PathBuf>,
}

fn digest(s: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    s.hash(&mut h);
    h.finish()
}

pub fn migrate(conn: &Connection) -> rusqlite::Result<()> {
    let v: u32 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    for (i, sql) in MIGRATIONS.iter().enumerate().skip(v as usize) {
        let tx = conn.unchecked_transaction()?;
        tx.execute_batch(sql)?;
        tx.execute_batch(&format!("PRAGMA user_version = {}", i + 1))?;
        tx.commit()?;
    }
    Ok(())
}

impl Store {
    /// `portable`: the database travels between computers, so it is kept readable.
    pub fn open(path: &Path, portable: bool) -> rusqlite::Result<Self> {
        let failed = |what: String| rusqlite::Error::ToSqlConversionFailure(what.into());
        let mut store = Self::init(Self::connect(path)?)?;
        let key = match store.kv_get("db_key")? {
            None => None,
            Some(wrapped) => match Key::unwrap(&wrapped) {
                Ok(k) => Some(k),
                Err(why) => {
                    drop(store); // Windows cannot rename an open file
                    let aside = set_aside(path).map_err(|e| {
                        failed(format!("the database cannot be decrypted or renamed: {e}"))
                    })?;
                    tracing::warn!(
                        "database key unusable ({why}); old database kept as {}",
                        aside.file_name().unwrap_or_default().to_string_lossy()
                    );
                    store = Self::init(Self::connect(path)?)?;
                    store.set_aside = Some(aside);
                    None
                }
            },
        };
        match (key, portable) {
            (Some(k), false) => store.key = Some(k),
            // Copied here from an installed Flux of this account: make it readable elsewhere.
            (Some(k), true) => {
                let tx = store.conn.unchecked_transaction()?;
                rekey(&tx, Some(&k), None)?;
                tx.execute(
                    "DELETE FROM app_state WHERE key IN ('db_key','db_scrub')",
                    [],
                )?;
                tx.commit()?;
            }
            // New, or from before encryption: one transaction, so it is wholly old or wholly new.
            (None, false) => {
                let (k, wrapped) = Key::generate().map_err(failed)?;
                let tx = store.conn.unchecked_transaction()?;
                rekey(&tx, None, Some(&k))?;
                tx.execute(
                    "INSERT INTO app_state VALUES('db_key',?),('db_scrub','1')",
                    [wrapped],
                )?;
                tx.commit()?;
                store.key = Some(k);
            }
            (None, true) => {}
        }
        // Also finishes a clean-up that a crash or a full disk cut short.
        if store.kv_get("db_scrub")?.is_some()
            && let Err(e) = scrub(&store.conn)
        {
            tracing::warn!("old data not yet removed from the database file: {e}");
        }
        Ok(store)
    }

    fn connect(path: &Path) -> rusqlite::Result<Connection> {
        let conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        // Deleted rows (cleared history, closed tabs) are overwritten, not only unlinked.
        conn.pragma_update(None, "secure_delete", "ON")?;
        Ok(conn)
    }

    #[cfg(test)]
    pub fn memory() -> rusqlite::Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> rusqlite::Result<Self> {
        migrate(&conn)?;
        Ok(Self {
            conn,
            last: Default::default(),
            key: None,
            set_aside: None,
        })
    }

    /// Writes only the tables whose content changed since the last successful save.
    pub fn save(&mut self, s: &State) -> rusqlite::Result<()> {
        // SEC-03: temporary sessions and the tabs in them never reach disk (defence in depth; the
        // browser also drops them on load). A closed temporary tab's url and title are dropped too.
        let temp: std::collections::HashSet<&str> = s
            .sessions
            .iter()
            .filter(|x| x.temporary)
            .map(|x| x.id.as_str())
            .collect();
        let sessions: Vec<&Session> = s.sessions.iter().filter(|x| !x.temporary).collect();
        let tabs: Vec<&Tab> = s
            .tabs
            .iter()
            .filter(|t| !temp.contains(t.session_id.as_str()))
            .collect();
        let closed: Vec<&Closed> = s
            .recently_closed
            .iter()
            .filter(|c| !temp.contains(c.session_id.as_str()))
            .collect();
        let ser = |v: serde_json::Result<String>| {
            v.map_err(|e| rusqlite::Error::ToSqlConversionFailure(e.into()))
        };
        let settings = ser(serde_json::to_string(&s.settings))?;
        let splits = serde_json::to_string(&s.splits).unwrap_or_default();
        let zoom = ser(serde_json::to_string(&s.site_zoom))?;
        // Tabs: persisted columns only (live fields such as state/thumb change constantly).
        let tab_rows: Vec<_> = tabs
            .iter()
            .map(|t| {
                (
                    &t.id,
                    &t.workspace_id,
                    &t.group_id,
                    &t.session_id,
                    &t.url,
                    &t.title,
                    &t.custom_title,
                    &t.favicon,
                    t.pinned,
                    t.last_active_at,
                    &t.emulation,
                    t.icon_only,
                    &t.icon_background,
                    t.picture,
                )
            })
            .collect();
        let digests: Vec<(&'static str, u64)> = vec![
            (
                "workspaces",
                digest(&ser(serde_json::to_string(&s.workspaces))?),
            ),
            ("groups", digest(&ser(serde_json::to_string(&s.groups))?)),
            ("sessions", digest(&ser(serde_json::to_string(&sessions))?)),
            ("tabs", digest(&ser(serde_json::to_string(&tab_rows))?)),
            (
                "recently_closed",
                digest(&ser(serde_json::to_string(&closed))?),
            ),
            (
                "bookmarks",
                digest(&ser(serde_json::to_string(&s.bookmarks))?),
            ),
            // Not the whole list (up to 2000 rows). The only mutations are insert at 0, truncate,
            // retain and clear, and entries are never edited, so each changes the length or an end.
            (
                "history",
                digest(&format!(
                    "{}|{:?}|{:?}",
                    s.history.len(),
                    s.history.first().map(|h| (&h.id, &h.title, h.at)),
                    s.history.last().map(|h| &h.id),
                )),
            ),
            (
                "meta",
                digest(&format!(
                    "{settings}|{zoom}|{}|{:?}|{splits}",
                    s.active_workspace_id, s.active_tab_id
                )),
            ),
        ];
        let dirty = |t: &str| {
            digests
                .iter()
                .any(|(n, d)| *n == t && self.last.get(t) != Some(d))
        };
        if !digests.iter().any(|(n, _)| dirty(n)) {
            return Ok(());
        }
        let key = self.key.as_ref();
        let tx = self.conn.transaction()?;
        let clear = |t: &str| tx.execute(&format!("DELETE FROM {t}"), []);
        if dirty("bookmarks") {
            clear("bookmarks")?;
            for (i, b) in s.bookmarks.iter().enumerate() {
                tx.execute(
                    "INSERT INTO bookmarks(id,pos,url,title,created_at,favicon) VALUES(?,?,?,?,?,?)",
                    params![
                        b.id,
                        i as i64,
                        seal(key, "bookmarks.url", &b.id, &b.url),
                        seal(key, "bookmarks.title", &b.id, &b.title),
                        b.created_at,
                        seal_opt(key, "bookmarks.favicon", &b.id, &b.favicon)
                    ],
                )?;
            }
        }
        if dirty("history") {
            write_history(&tx, key, &s.history)?;
        }
        if dirty("workspaces") {
            clear("workspaces")?;
            for (i, w) in s.workspaces.iter().enumerate() {
                tx.execute(
                    "INSERT INTO workspaces VALUES(?,?,?)",
                    params![w.id, w.name, i as i64],
                )?;
            }
        }
        if dirty("groups") {
            clear("groups")?;
            for (i, g) in s.groups.iter().enumerate() {
                tx.execute(
                    "INSERT INTO groups VALUES(?,?,?,?,?,?)",
                    params![
                        g.id,
                        g.workspace_id,
                        seal(key, "groups.name", &g.id, &g.name),
                        g.color,
                        g.collapsed,
                        i as i64
                    ],
                )?;
            }
        }
        if dirty("sessions") {
            clear("sessions")?;
            for (i, x) in sessions.iter().enumerate() {
                tx.execute(
                    "INSERT INTO sessions VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
                    params![
                        x.id,
                        // A name that comes from a website says where the user was: it goes with the website, encrypted.
                        x.site.as_ref().map_or(x.name.as_str(), |_| "Isolated tab"),
                        x.profile,
                        x.color,
                        x.temporary,
                        x.created_at,
                        x.last_used_at,
                        i as i64,
                        x.user_agent,
                        seal_opt(key, "sessions.proxy", &x.id, &x.proxy),
                        x.shields,
                        x.dns_server,
                        x.home,
                        x.space
                            .as_ref()
                            .map(|p| ser(serde_json::to_string(p)))
                            .transpose()?,
                        x.site.as_ref().map(|s| seal(
                            key,
                            "sessions.site",
                            &x.id,
                            &format!("{s}\n{}", x.name)
                        ))
                    ],
                )?;
            }
        }
        if dirty("tabs") {
            clear("tabs")?;
            for (i, t) in tabs.iter().enumerate() {
                tx.execute(
                    "INSERT INTO tabs VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
                    params![
                        t.id,
                        t.workspace_id,
                        t.group_id,
                        t.session_id,
                        seal(key, "tabs.url", &t.id, &t.url),
                        seal(key, "tabs.title", &t.id, &t.title),
                        seal_opt(key, "tabs.custom_title", &t.id, &t.custom_title),
                        seal_opt(key, "tabs.favicon", &t.id, &t.favicon),
                        t.pinned,
                        t.last_active_at,
                        i as i64,
                        t.emulation
                            .as_ref()
                            .and_then(|e| serde_json::to_string(e).ok())
                            .map(|j| seal(key, "tabs.emulation", &t.id, &j)),
                        t.icon_only,
                        t.icon_background,
                        t.picture.and_then(|p| serde_json::to_string(&p).ok())
                    ],
                )?;
            }
        }
        if dirty("recently_closed") {
            clear("recently_closed")?;
            for (i, c) in closed.iter().enumerate() {
                tx.execute(
                    "INSERT INTO recently_closed VALUES(?,?,?,?,?)",
                    params![
                        i as i64,
                        seal(key, "recently_closed.url", &i, &c.url),
                        seal(key, "recently_closed.title", &i, &c.title),
                        c.session_id,
                        c.picture.and_then(|p| serde_json::to_string(&p).ok())
                    ],
                )?;
            }
        }
        if dirty("meta") {
            tx.execute(
                "INSERT OR REPLACE INTO app_state VALUES('site_zoom', ?)",
                [seal(key, "app_state.value", &"site_zoom", &zoom)],
            )?;
            tx.execute(
                "INSERT OR REPLACE INTO settings VALUES(1, ?)",
                [seal(key, "settings.json", &1, &settings)],
            )?;
            let kv = "INSERT OR REPLACE INTO app_state VALUES(?,?)";
            tx.execute(kv, params!["active_workspace_id", s.active_workspace_id])?;
            tx.execute(kv, params!["splits", splits])?;
            match &s.active_tab_id {
                Some(id) => tx.execute(kv, params!["active_tab_id", id])?,
                None => tx.execute("DELETE FROM app_state WHERE key='active_tab_id'", [])?,
            };
        }
        tx.commit()?;
        self.last = digests.into_iter().collect();
        Ok(())
    }

    /// None on a fresh database.
    pub fn load(&self) -> rusqlite::Result<Option<State>> {
        let c = &self.conn;
        let Some(active_ws) = self.kv_get("active_workspace_id")? else {
            return Ok(None);
        };
        // Values that do not decrypt are not trusted; the originals are kept, as with other damage.
        let damaged = std::cell::RefCell::new(String::new());
        let reveal = |column: &str, id: &dyn std::fmt::Display, stored: String| match &self.key {
            None => Some(stored),
            Some(k) => {
                let plain = k.open(&stored, &format!("{column}:{id}"));
                if plain.is_none() {
                    damaged
                        .borrow_mut()
                        .push_str(&format!("{column}:{id} {stored}\n"));
                }
                plain
            }
        };
        let text = |column: &str, id: &str, stored: String| {
            reveal(column, &id, stored).unwrap_or_default()
        };
        let opt = |column: &str, id: &str, stored: Option<String>| {
            stored.and_then(|s| reveal(column, &id, s))
        };
        let workspaces = c
            .prepare("SELECT id,name FROM workspaces ORDER BY pos")?
            .query_map([], |r| {
                Ok(Workspace {
                    id: r.get(0)?,
                    name: r.get(1)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        let groups = c
            .prepare("SELECT id,workspace_id,name,color,collapsed FROM groups ORDER BY pos")?
            .query_map([], |r| {
                let id: String = r.get(0)?;
                Ok(Group {
                    name: text("groups.name", &id, r.get(2)?),
                    id,
                    workspace_id: r.get(1)?,
                    color: r.get(3)?,
                    collapsed: r.get(4)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        let sessions = c
            .prepare("SELECT id,name,profile,color,temporary,created_at,last_used_at,user_agent,proxy,shields,dns_server,home,space,site FROM sessions ORDER BY pos")?
            .query_map([], |r| {
                let id: String = r.get(0)?;
                let proxy = r.get::<_, Option<String>>(8)?.map(|p| {
                    reveal("sessions.proxy", &id, p).unwrap_or_else(|| UNREADABLE_PROXY.into())
                });
                let stored: Option<String> = r.get(13)?;
                let had = stored.is_some();
                let site = opt("sessions.site", &id, stored);
                let site = site.as_deref().and_then(|s| s.split_once('\n'));
                let name = match site {
                    Some(s) => s.1.to_string(),
                    // Not a name Flux gives: as an unused isolated tab it would be deleted, with its sign-ins.
                    None if had => "Isolated tab (website unknown)".into(),
                    None => r.get(1)?,
                };
                let site = site.map(|s| s.0.to_string());
                Ok(Session { site, id, name, profile: r.get(2)?, color: r.get(3)?, temporary: r.get(4)?, created_at: r.get(5)?, last_used_at: r.get(6)?, user_agent: r.get(7)?, proxy, shields: r.get(9)?, dns_server: r.get(10)?, home: r.get(11)?,
                    space: r.get::<_, Option<String>>(12)?.map(|j| {
                        serde_json::from_str(&j).unwrap_or_else(|_| ProfileSpace::unreadable())
                    }) })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        // Unreadable per-tab emulation is dropped by the next save: keep the originals.
        let mut bad_emulation = String::new();
        let tabs = c
            .prepare("SELECT id,workspace_id,group_id,session_id,url,title,custom_title,favicon,pinned,last_active_at,emulation,icon_only,icon_background,picture FROM tabs ORDER BY pos")?
            .query_map([], |r| {
                let id: String = r.get(0)?;
                let emulation = opt("tabs.emulation", &id, r.get(10)?);
                Ok(Tab {
                    url: text("tabs.url", &id, r.get(4)?),
                    title: text("tabs.title", &id, r.get(5)?),
                    custom_title: opt("tabs.custom_title", &id, r.get(6)?),
                    favicon: opt("tabs.favicon", &id, r.get(7)?),
                    id,
                    workspace_id: r.get(1)?,
                    group_id: r.get(2)?,
                    session_id: r.get(3)?,
                    pinned: r.get(8)?,
                    icon_only: r.get(11)?,
                    icon_background: r.get(12)?,
                    picture: picture(r.get(13)?),
                    last_active_at: r.get(9)?,
                    state: TabState::Unloaded,
                    keep_awake: false,
                    sleep_after: None,
                    thumb: None,
                    audible: false,
                    muted: false,
                    news: false,
                    error: None,
                    locked: false,
                    can_go_back: false,
                    can_go_forward: false,
                    net_capture: false,
                    user_agent: None,
                    net_held: None,
                    zoom: None,
                    net_conditions_active: false,
                    net_conditions: None,
                    shield_blocked: 0,
                    emulation: emulation.and_then(|j| {
                        serde_json::from_str(&j)
                            .map_err(|_| bad_emulation.push_str(&format!("{j}\n")))
                            .ok()
                    }),
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        if !bad_emulation.is_empty() {
            self.back_up("emulation_backup", &bad_emulation)?;
        }
        // A list entry whose address cannot be read is left out: there is nothing to go back to.
        let recently_closed = c
            .prepare("SELECT url,title,session_id,pos,picture FROM recently_closed ORDER BY pos")?
            .query_map([], |r| {
                let pos: i64 = r.get(3)?;
                let url = reveal("recently_closed.url", &pos, r.get(0)?);
                let title = reveal("recently_closed.title", &pos, r.get(1)?);
                let (session_id, picture) = (r.get(2)?, picture(r.get(4)?));
                Ok(url.map(|url| Closed {
                    url,
                    title: title.unwrap_or_default(),
                    session_id,
                    picture,
                }))
            })?
            .filter_map(Result::transpose)
            .collect::<Result<Vec<_>, _>>()?;
        let bookmarks = c
            .prepare("SELECT id,url,title,created_at,favicon FROM bookmarks ORDER BY pos")?
            .query_map([], |r| {
                let id: String = r.get(0)?;
                let url = reveal("bookmarks.url", &id, r.get(1)?);
                let title = text("bookmarks.title", &id, r.get(2)?);
                let created_at = r.get(3)?;
                let favicon = opt("bookmarks.favicon", &id, r.get(4)?);
                Ok(url.map(|url| crate::model::Bookmark {
                    id,
                    url,
                    title,
                    created_at,
                    favicon,
                }))
            })?
            .filter_map(Result::transpose)
            .collect::<Result<Vec<_>, _>>()?;
        let history = c
            .prepare("SELECT id,url,title,at FROM history ORDER BY pos")?
            .query_map([], |r| {
                let id: String = r.get(0)?;
                let url = reveal("history.url", &id, r.get(1)?);
                let title = text("history.title", &id, r.get(2)?);
                let at = r.get(3)?;
                Ok(url.map(|url| crate::model::HistoryEntry { id, url, title, at }))
            })?
            .filter_map(Result::transpose)
            .collect::<Result<Vec<_>, _>>()?;
        // Values from disk are checked: only finite levels inside the zoom range survive.
        let mut site_zoom = BTreeMap::new();
        if let Some(j) = self.kv_get("site_zoom")? {
            let map: Option<Map<String, Value>> = serde_json::from_str(&j).ok();
            if !map
                .as_ref()
                .is_some_and(|m| m.values().all(Value::is_number))
            {
                self.back_up("site_zoom_backup", &j)?;
            }
            site_zoom.extend(
                map.into_iter()
                    .flatten()
                    .filter_map(|(k, v)| Some((k, v.as_f64()?)))
                    .filter(|(_, v)| v.is_finite() && (0.25..=3.0).contains(v)),
            );
        }
        let stored: Option<String> = c
            .query_row("SELECT json FROM settings WHERE id=1", [], |r| r.get(0))
            .optional()?;
        let settings = match stored.map(|j| reveal("settings.json", &1, j)) {
            None => Settings::default(),
            // It may have held a proxy: do not go out directly.
            Some(None) => Settings {
                proxy: Some(UNREADABLE_PROXY.into()),
                ..Default::default()
            },
            Some(Some(j)) => match serde_json::from_str(&j) {
                Ok(x) => x,
                Err(_) => {
                    self.back_up("settings_backup", &j)?;
                    salvage_settings(&j)
                }
            },
        };
        let damaged = damaged.take();
        if !damaged.is_empty() {
            self.back_up("damaged_backup", &damaged)?;
        }
        Ok(Some(State {
            workspaces,
            active_workspace_id: active_ws,
            groups,
            tabs,
            sessions,
            active_tab_id: self.kv_get("active_tab_id")?,
            splits: self
                .kv_get("splits")?
                .and_then(|j| serde_json::from_str(&j).ok())
                .unwrap_or_default(),
            recently_closed,
            bookmarks,
            history,
            site_zoom,
            settings,
            metrics: Metrics::default(),
            window: WindowState::default(),
            net_rules: vec![],
            shield_stats: Default::default(),
            shield_sites_disabled: vec![],
            extensions: vec![],
            ext_prompt: None,
            ext_panel: None,
            background_rev: 0,
            glass_on: false,
            agent: None,
            debug_port: None,
            restart: false,
            update: None,
            default_browser: None,
            devtools: vec![],
            ua_firefox: 0,
        }))
    }

    /// Keeps the original of a value that could not be read before a save replaces it. The value is
    /// never logged.
    fn back_up(&self, key: &str, raw: &str) -> rusqlite::Result<()> {
        tracing::warn!("stored data partly unreadable; original kept in app_state '{key}'");
        self.kv_set(key, raw)
    }

    pub fn rules_load(&self) -> rusqlite::Result<Vec<crate::net::NetRule>> {
        let rows = self
            .conn
            .prepare("SELECT id,json FROM net_rules ORDER BY pos")?
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows
            .into_iter()
            .filter_map(|(id, j)| match &self.key {
                Some(k) => k.open(&j, &format!("net_rules.json:{id}")),
                None => Some(j),
            })
            .filter_map(|j| serde_json::from_str(&j).ok())
            .collect())
    }

    /// Insert at the end, or replace in place (keeps the rule's order).
    pub fn rule_upsert(&self, r: &crate::net::NetRule) -> rusqlite::Result<()> {
        let j = serde_json::to_string(r)
            .map_err(|e| rusqlite::Error::ToSqlConversionFailure(e.into()))?;
        let j = seal(self.key.as_ref(), "net_rules.json", &r.id, &j);
        let n = self
            .conn
            .execute("UPDATE net_rules SET json=? WHERE id=?", params![j, r.id])?;
        if n == 0 {
            self.conn.execute(
                "INSERT INTO net_rules VALUES(?, (SELECT COALESCE(MAX(pos),0)+1 FROM net_rules), ?)",
                params![r.id, j],
            )?;
        }
        Ok(())
    }

    pub fn rules_reorder(&self, ids: &[String]) -> rusqlite::Result<()> {
        for (i, id) in ids.iter().enumerate() {
            self.conn.execute(
                "UPDATE net_rules SET pos=? WHERE id=?",
                params![i as i64, id],
            )?;
        }
        Ok(())
    }

    pub fn rule_delete(&self, id: &str) -> rusqlite::Result<()> {
        self.conn
            .execute("DELETE FROM net_rules WHERE id=?", [id])
            .map(|_| ())
    }

    /// The key of an app_state value that is stored encrypted.
    fn kv_key(&self, name: &str) -> Option<&Key> {
        self.key.as_ref().filter(|_| !PLAIN_KV.contains(&name))
    }

    /// An encrypted value that does not decrypt reads as absent.
    pub fn kv_get(&self, key: &str) -> rusqlite::Result<Option<String>> {
        let stored = self
            .conn
            .query_row("SELECT value FROM app_state WHERE key=?", [key], |r| {
                r.get::<_, String>(0)
            })
            .optional()?;
        Ok(match (self.kv_key(key), stored) {
            (Some(k), Some(v)) => {
                let plain = k.open(&v, &format!("app_state.value:{key}"));
                if plain.is_none() {
                    tracing::warn!("a stored value cannot be decrypted; ignored");
                }
                plain
            }
            (_, stored) => stored,
        })
    }

    pub fn kv_del(&self, key: &str) {
        let _ = self
            .conn
            .execute("DELETE FROM app_state WHERE key=?", [key]);
    }

    pub fn kv_set(&self, key: &str, value: &str) -> rusqlite::Result<()> {
        let value = &seal(self.kv_key(key), "app_state.value", &key, value);
        self.conn
            .execute("INSERT OR REPLACE INTO app_state VALUES(?,?)", [key, value])
            .map(|_| ())
    }
}

/// Window rect persisted in app_state under "window".
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq)]
pub struct WindowRect {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    pub maximized: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browser::Browser;

    #[test]
    fn migrations_set_version_and_are_idempotent() {
        let s = Store::memory().unwrap();
        let v: u32 = s
            .conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(v as usize, MIGRATIONS.len());
        migrate(&s.conn).unwrap();
        assert!(s.load().unwrap().is_none());
    }

    #[test]
    fn unchanged_save_writes_no_table_and_timing() {
        let mut b = Browser::default();
        for i in 0..200 {
            b.new_tab(Some(&format!("a{i}.com")), None, None, None, i)
                .unwrap();
        }
        let st = b.state(Metrics::default());
        let mut s = Store::memory().unwrap();
        let t0 = std::time::Instant::now();
        s.save(&st).unwrap();
        let full = t0.elapsed();
        s.conn
            .execute_batch("CREATE TABLE probe(x); CREATE TRIGGER w1 AFTER INSERT ON tabs BEGIN INSERT INTO probe VALUES(1); END; CREATE TRIGGER w2 AFTER DELETE ON tabs BEGIN INSERT INTO probe VALUES(2); END;")
            .unwrap();
        let t1 = std::time::Instant::now();
        s.save(&st).unwrap();
        let noop = t1.elapsed();
        let n: i64 = s
            .conn
            .query_row("SELECT COUNT(*) FROM probe", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 0, "no-change save must not touch tabs");
        eprintln!("save 200 tabs: first {full:?}, unchanged {noop:?}");
        let mut st2 = st.clone();
        st2.bookmarks.clear();
        s.save(&st2).unwrap();
        let n: i64 = s
            .conn
            .query_row("SELECT COUNT(*) FROM probe", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 0, "bookmark change must not rewrite tabs");
        assert_eq!(s.load().unwrap().unwrap().tabs.len(), 200);
    }

    /// `cargo test -p flux --bins -- --ignored --nocapture save_bench`
    #[test]
    #[ignore]
    fn save_bench_2000_history_rows() {
        let dir = std::env::temp_dir().join(format!("flux-bench-{}", crate::model::now_ms()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut st = Browser::default().state(Metrics::default());
        let entry = |i: i64| crate::model::HistoryEntry {
            id: format!("id-{i:032}"),
            url: format!("https://example.com/some/fairly/long/path/{i}"),
            title: format!("A page title of ordinary length number {i}"),
            at: i,
        };
        st.history = (0..2000).rev().map(entry).collect();
        let mut s = Store::open(&dir.join("b.db"), false).unwrap();
        s.save(&st).unwrap();
        let (mut visit, mut idle) = (std::time::Duration::ZERO, std::time::Duration::ZERO);
        const N: u32 = 50;
        for i in 0..N {
            st.history.insert(0, entry(2000 + i64::from(i)));
            st.history.truncate(2000);
            let t = std::time::Instant::now();
            s.save(&st).unwrap();
            visit += t.elapsed();
            let t = std::time::Instant::now();
            s.save(&st).unwrap();
            idle += t.elapsed();
        }
        eprintln!(
            "2000 history rows: visit save {:?}, unchanged save {:?}",
            visit / N,
            idle / N
        );
        assert_eq!(s.load().unwrap().unwrap().history, st.history);
        drop(s);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn entry(i: i64) -> HistoryEntry {
        HistoryEntry {
            id: format!("h{i}"),
            url: format!("https://e.test/{i}"),
            title: format!("t{i}"),
            at: i,
        }
    }

    #[test]
    fn history_is_written_row_by_row_and_keeps_order() {
        let mut st = Browser::default().state(Metrics::default());
        st.history = (0..10).rev().map(entry).collect();
        let mut s = Store::memory().unwrap();
        s.save(&st).unwrap();
        s.conn
            .execute_batch(
                "CREATE TABLE probe(x);
                 CREATE TRIGGER i AFTER INSERT ON history BEGIN INSERT INTO probe VALUES('i'); END;
                 CREATE TRIGGER d AFTER DELETE ON history BEGIN INSERT INTO probe VALUES('d'); END;",
            )
            .unwrap();
        // (inserted, deleted) rows of one save; the reload must match the list exactly.
        let mut step = |st: &State| {
            s.save(st).unwrap();
            assert_eq!(s.load().unwrap().unwrap().history, st.history);
            let n = |x: &str| -> i64 {
                s.conn
                    .query_row("SELECT COUNT(*) FROM probe WHERE x=?", [x], |r| r.get(0))
                    .unwrap()
            };
            let out = (n("i"), n("d"));
            s.conn.execute("DELETE FROM probe", []).unwrap();
            // a later session starts with no cached digest
            s.last.clear();
            out
        };
        assert_eq!(step(&st), (0, 0));
        st.history.insert(0, entry(10));
        st.history.truncate(10);
        assert_eq!(step(&st), (1, 1));
        st.history.insert(0, entry(11));
        st.history.insert(0, entry(12));
        assert_eq!(step(&st), (2, 0));
        st.history.retain(|h| h.at != 5 && h.at != 12);
        assert_eq!(step(&st), (0, 2));
        st.history.reverse(); // not a browser.rs mutation: full rewrite
        let n = st.history.len() as i64;
        assert_eq!(step(&st), (n, n));
        st.history.clear();
        assert_eq!(step(&st), (0, n));
        st.history.push(entry(20));
        assert_eq!(step(&st), (1, 0));
    }

    /// A store holding one saved state, with `sql` then run against it.
    fn damaged(sql: &str, value: &str) -> Store {
        let mut s = Store::memory().unwrap();
        s.save(&Browser::default().state(Metrics::default()))
            .unwrap();
        s.conn.execute(sql, [value]).unwrap();
        s
    }

    const SET_SETTINGS: &str = "UPDATE settings SET json=? WHERE id=1";

    #[test]
    fn unreadable_settings_fields_are_salvaged_and_backed_up() {
        let mut want = Settings {
            theme: "dark".into(),
            proxy: Some("http://127.0.0.1:3128".into()),
            ..Default::default()
        };
        want.developer.cookie_tools = true;
        want.privacy.gpc = !want.privacy.gpc;
        let mut j = serde_json::to_value(&want).unwrap();
        j["max_live_webviews"] = "lots".into();
        j["perf_mode"] = "ludicrous".into();
        j["developer"]["dock"] = 7.into();
        j["shields"] = serde_json::json!({ "enabled": false });
        j["from_a_newer_version"] = true.into();
        let raw = j.to_string();
        let s = damaged(SET_SETTINGS, &raw);
        let got = s.load().unwrap().unwrap().settings;
        want.shields.enabled = false;
        assert_eq!(got, want);
        assert_eq!(s.kv_get("settings_backup").unwrap(), Some(raw));
    }

    #[test]
    fn unusable_proxy_fails_closed() {
        for (raw, kept) in [
            (r#"{"proxy":8080,"theme":"dark"}"#, "8080"),
            (r#"{"proxy":{"host":"h"}}"#, r#"{"host":"h"}"#),
            (r#"{"theme":"dark","proxy":"http://h:1","dot"#, "http://h:1"),
            (r#"{"proxy":"http://h"#, r#""http://h"#),
        ] {
            let s = damaged(SET_SETTINGS, raw);
            let p = s.load().unwrap().unwrap().settings.proxy;
            assert_eq!(p.as_deref(), Some(kept), "{raw}");
        }
        for raw in [r#"{"proxy":null,"dot_size":"x"}"#, "garbage"] {
            let s = damaged(SET_SETTINGS, raw);
            assert_eq!(s.load().unwrap().unwrap().settings.proxy, None, "{raw}");
            assert_eq!(s.kv_get("settings_backup").unwrap().as_deref(), Some(raw));
        }
    }

    #[test]
    fn unreadable_site_zoom_and_emulation_are_backed_up() {
        let raw = r#"{"a.example":1.5,"b.example":"big"}"#;
        let s = damaged(
            "INSERT OR REPLACE INTO app_state VALUES('site_zoom', ?)",
            raw,
        );
        let z = s.load().unwrap().unwrap().site_zoom;
        assert_eq!(z.get("a.example"), Some(&1.5));
        assert_eq!(z.len(), 1);
        assert_eq!(s.kv_get("site_zoom_backup").unwrap().as_deref(), Some(raw));

        let mut b = Browser::default();
        b.new_tab(Some("a.com"), None, None, None, 1).unwrap();
        let mut s = Store::memory().unwrap();
        s.save(&b.state(Metrics::default())).unwrap();
        s.conn.execute("UPDATE tabs SET emulation='{'", []).unwrap();
        assert_eq!(s.load().unwrap().unwrap().tabs[0].emulation, None);
        assert_eq!(
            s.kv_get("emulation_backup").unwrap().as_deref(),
            Some("{\n")
        );
    }

    #[test]
    fn roundtrip() {
        let mut b = Browser::default();
        let t1 = b.new_tab(Some("a.com"), None, None, None, 1).unwrap();
        let t2 = b
            .new_tab(
                Some("b.com"),
                Some(crate::model::SessionMode::Temporary),
                None,
                None,
                2,
            )
            .unwrap();
        b.create_group("G", "#112233", std::slice::from_ref(&t1));
        b.rename_tab(&t1, Some("mine".into()));
        b.pin_tabs(std::slice::from_ref(&t1), true);
        b.tabs.iter_mut().find(|t| t.id == t1).unwrap().icon_only = true;
        let one = std::slice::from_ref(&t1);
        assert!(b.icon_background(one, Some("white")).is_err());
        b.icon_background(one, Some("#ffffff")).unwrap();
        b.set_picture(one, Some(TabPicture::Blur));
        b.close_tabs(&[t2], 3);
        let t3 = b.new_tab(Some("c.com"), None, None, None, 3).unwrap();
        b.set_picture(std::slice::from_ref(&t3), Some(TabPicture::Hide));
        b.close_tabs(&[t3], 3);
        assert_eq!(b.recently_closed[0].picture, Some(TabPicture::Hide));
        b.settings.search_url = "https://x.test/?q=%s".into();
        b.settings.proxy = Some("http://127.0.0.1:3128".into());
        let sid = b.tab(&t1).unwrap().session_id.clone();
        b.update_session(
            &sid,
            None,
            None,
            Some(Some("UA/1".into())),
            Some(Some("socks5://h:1".into())),
        )
        .unwrap();
        let st = b.state(Metrics::default());
        let mut s = Store::memory().unwrap();
        s.save(&st).unwrap();
        s.save(&st).unwrap(); // re-save replaces, no duplicates
        let l = s.load().unwrap().unwrap();
        assert_eq!(l.tabs.len(), 1);
        assert_eq!(l.tabs[0].custom_title.as_deref(), Some("mine"));
        assert!(l.tabs[0].pinned && l.tabs[0].icon_only);
        assert_eq!(l.tabs[0].icon_background.as_deref(), Some("#ffffff"));
        assert_eq!(l.tabs[0].picture, Some(TabPicture::Blur));
        assert_eq!(l.tabs[0].group_id, st.tabs[0].group_id);
        assert_eq!(l.groups, st.groups);
        assert_eq!(l.sessions, st.sessions);
        assert_eq!(l.sessions[0].user_agent.as_deref(), Some("UA/1"));
        assert_eq!(l.sessions[0].proxy.as_deref(), Some("socks5://h:1"));
        assert_eq!(l.recently_closed, st.recently_closed);
        assert_eq!(l.settings, st.settings);
        assert_eq!(l.active_tab_id, st.active_tab_id);
        assert_eq!(l.active_workspace_id, st.active_workspace_id);
        {
            let r = |id: &str| crate::net::NetRule {
                id: id.into(),
                scope: crate::net::Scope::Global,
                enabled: true,
                pattern: "*".into(),
                action: crate::net::Action::Block,
                by_agent: false,
            };
            s.rule_upsert(&r("a")).unwrap();
            s.rule_upsert(&r("b")).unwrap();
            let mut a2 = r("a");
            a2.enabled = false;
            s.rule_upsert(&a2).unwrap();
            let rules = s.rules_load().unwrap();
            assert_eq!(
                rules.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(),
                ["a", "b"]
            );
            assert!(!rules[0].enabled);
            s.rule_delete("a").unwrap();
            assert_eq!(s.rules_load().unwrap().len(), 1);
        }
        s.kv_set("window", "{}").unwrap();
        assert_eq!(s.kv_get("window").unwrap().as_deref(), Some("{}"));
    }

    #[test]
    fn tabs_restore_in_order_with_active_pinned_and_session() {
        let mut b = Browser::default();
        let t1 = b.new_tab(Some("a.com"), None, None, None, 1).unwrap();
        let t2 = b.new_tab(Some("b.com"), None, None, None, 2).unwrap();
        let t3 = b.new_tab(Some("c.com"), None, None, None, 3).unwrap();
        b.move_tab(&t3, 0, None).unwrap();
        b.pin_tabs(std::slice::from_ref(&t2), true);
        b.activate(&t1, 4);
        let sessions: Vec<String> = [&t1, &t2, &t3]
            .iter()
            .map(|t| b.tab(t).unwrap().session_id.clone())
            .collect();
        let mut s = Store::memory().unwrap();
        s.save(&b.state(Metrics::default())).unwrap();
        // simulated restart: load the rows into a new Browser
        let nb = Browser::from_state(s.load().unwrap().unwrap());
        let order: Vec<&str> = nb.tabs.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(order, [t3.as_str(), t1.as_str(), t2.as_str()]);
        assert_eq!(nb.active_tab_id.as_deref(), Some(t1.as_str()));
        assert!(nb.tab(&t2).unwrap().pinned && !nb.tab(&t1).unwrap().pinned);
        for (t, sid) in [&t1, &t2, &t3].iter().zip(&sessions) {
            assert_eq!(&nb.tab(t).unwrap().session_id, sid);
            assert!(nb.session(sid).is_some());
        }
        assert_eq!(nb.tab(&t3).unwrap().url, "https://c.com");
        // views are not restored eagerly
        assert!(nb.tabs.iter().all(|t| t.state == TabState::Unloaded));
        // a save without an active tab clears the stored one
        let mut st = b.state(Metrics::default());
        st.active_tab_id = None;
        s.save(&st).unwrap();
        assert_eq!(s.load().unwrap().unwrap().active_tab_id, None);
    }

    /// SEC-03 (docs/audit/SECURITY_AUDIT.md): a temporary-session tab must leave no row in SQLite.
    #[test]
    fn temporary_session_tab_is_not_persisted() {
        let mut b = Browser::default();
        let keep = b.new_tab(Some("keep.com"), None, None, None, 1).unwrap();
        let tmp = b
            .new_tab(
                Some("secret.example"),
                Some(crate::model::SessionMode::Temporary),
                None,
                None,
                2,
            )
            .unwrap();
        let tsid = b.tab(&tmp).unwrap().session_id.clone();
        let mut s = Store::memory().unwrap();
        s.save(&b.state(Metrics::default())).unwrap();
        let l = s.load().unwrap().unwrap();
        assert!(
            l.tabs.iter().all(|t| t.id != tmp && t.session_id != tsid),
            "temporary tab row written to SQLite"
        );
        assert!(l.sessions.iter().all(|x| !x.temporary && x.id != tsid));
        assert!(l.tabs.iter().any(|t| t.id == keep));
        // closing it must not leave it in the recently-closed table either
        b.close_tabs(&[tmp], 3);
        s.save(&b.state(Metrics::default())).unwrap();
        let l = s.load().unwrap().unwrap();
        assert!(l.recently_closed.iter().all(|c| c.session_id != tsid));
        assert!(l.tabs.iter().all(|t| t.session_id != tsid));
    }

    #[test]
    fn temporary_session_recently_closed_is_not_persisted() {
        // Two tabs in one temporary session, one closed: the session survives, so its
        // recently-closed entry must still stay out of SQLite (SEC-03).
        let mut b = Browser::default();
        let tmp = b
            .new_tab(
                Some("secret.example"),
                Some(crate::model::SessionMode::Temporary),
                None,
                None,
                1,
            )
            .unwrap();
        let tsid = b.tab(&tmp).unwrap().session_id.clone();
        let mut st = b.state(Metrics::default());
        st.recently_closed.push(crate::model::Closed {
            url: "https://secret.example/private".into(),
            title: "private".into(),
            session_id: tsid.clone(),
            picture: None,
        });
        let mut s = Store::memory().unwrap();
        s.save(&st).unwrap();
        let l = s.load().unwrap().unwrap();
        assert!(
            l.recently_closed.iter().all(|c| c.session_id != tsid),
            "temporary recently-closed row written to SQLite"
        );
    }

    #[test]
    fn tab_emulation_persists() {
        let mut b = Browser::default();
        let t = b.new_tab(Some("a.com"), None, None, None, 1).unwrap();
        let req = crate::net::EmuReq {
            preset: Some("pixel-8".into()),
            ..Default::default()
        };
        let e = crate::net::resolve_emulation(&req, None).unwrap();
        b.set_emulation(&t, Some(e.clone()));
        let mut s = Store::memory().unwrap();
        s.save(&b.state(Metrics::default())).unwrap();
        assert_eq!(s.load().unwrap().unwrap().tabs[0].emulation, Some(e));
        b.set_emulation(&t, None);
        s.save(&b.state(Metrics::default())).unwrap();
        assert_eq!(s.load().unwrap().unwrap().tabs[0].emulation, None);
    }

    #[test]
    fn v2_database_migrates_to_v3() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(MIGRATIONS[0]).unwrap();
        c.execute_batch(MIGRATIONS[1]).unwrap();
        c.execute_batch("PRAGMA user_version = 2").unwrap();
        c.execute(
            "INSERT INTO sessions VALUES('a','A','s-a',NULL,0,1,1,0)",
            [],
        )
        .unwrap();
        migrate(&c).unwrap();
        let (ua, px): (Option<String>, Option<String>) = c
            .query_row("SELECT user_agent,proxy FROM sessions", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .unwrap();
        assert_eq!((ua, px), (None, None));
    }
}

#[cfg(test)]
mod bookmark_store_tests {
    use crate::browser::Browser;
    use crate::model::Metrics;

    #[test]
    fn bookmarks_history_and_site_zoom_roundtrip() {
        let mut b = Browser::default();
        b.bookmarks.push(crate::model::Bookmark {
            id: "b1".into(),
            url: "https://a.example/".into(),
            title: "A".into(),
            created_at: 5,
            favicon: None,
        });
        b.history.push(crate::model::HistoryEntry {
            id: "h1".into(),
            url: "https://a.example/".into(),
            title: "A".into(),
            at: 7,
        });
        b.set_site_zoom("a.example", Some(1.5));
        let st = b.state(Metrics::default());
        let mut s = super::Store::memory().unwrap();
        s.save(&st).unwrap();
        let l = s.load().unwrap().unwrap();
        assert_eq!(l.bookmarks, st.bookmarks);
        assert_eq!(l.history, st.history);
        assert_eq!(l.site_zoom, st.site_zoom);
        assert_eq!(l.site_zoom.get("a.example"), Some(&1.5));
    }
}

#[cfg(test)]
mod encryption_tests {
    use super::*;
    use crate::browser::Browser;

    /// Every one of these has to be gone from the files of an encrypted database.
    const SECRETS: &[&str] = &[
        "tab-url.example",
        "TAB-TITLE",
        "TAB-CUSTOM",
        "TAB-ICON",
        "EMU-UA",
        "history-url.example",
        "HISTORY-TITLE",
        "bookmark-url.example",
        "BOOKMARK-TITLE",
        "BOOKMARK-ICON",
        "closed-url.example",
        "CLOSED-TITLE",
        "GROUP-NAME",
        "session-proxy.example",
        "settings-search.example",
        "zoom-site.example",
        "rule-pattern.example",
        "snap-url.example",
    ];

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("flux-enc-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn sample() -> State {
        let mut b = Browser::default();
        let t = b
            .new_tab(Some("tab-url.example"), None, None, None, 1)
            .unwrap();
        b.create_group("GROUP-NAME", "#112233", std::slice::from_ref(&t));
        b.rename_tab(&t, Some("TAB-CUSTOM".into()));
        let sid = b.tab(&t).unwrap().session_id.clone();
        b.update_session(
            &sid,
            None,
            None,
            None,
            Some(Some("http://session-proxy.example:1".into())),
        )
        .unwrap();
        b.set_site_zoom("zoom-site.example", Some(1.5));
        b.settings.search_url = "https://settings-search.example/?q=%s".into();
        let mut st = b.state(Metrics::default());
        st.tabs[0].title = "TAB-TITLE".into();
        st.tabs[0].favicon = Some("data:image/png,TAB-ICON".into());
        let req = crate::net::EmuReq {
            preset: Some("pixel-8".into()),
            ..Default::default()
        };
        let mut emu = crate::net::resolve_emulation(&req, None).unwrap();
        emu.user_agent = Some("EMU-UA".into());
        st.tabs[0].emulation = Some(emu);
        st.history = vec![HistoryEntry {
            id: "h1".into(),
            url: "https://history-url.example/".into(),
            title: "HISTORY-TITLE".into(),
            at: 1,
        }];
        st.bookmarks = vec![Bookmark {
            id: "b1".into(),
            url: "https://bookmark-url.example/".into(),
            title: "BOOKMARK-TITLE".into(),
            created_at: 1,
            favicon: Some("data:image/png,BOOKMARK-ICON".into()),
        }];
        st.recently_closed = vec![Closed {
            url: "https://closed-url.example/".into(),
            title: "CLOSED-TITLE".into(),
            session_id: sid,
            picture: None,
        }];
        st
    }

    fn rule() -> crate::net::NetRule {
        crate::net::NetRule {
            id: "r1".into(),
            scope: crate::net::Scope::Global,
            enabled: true,
            pattern: "*rule-pattern.example*".into(),
            action: crate::net::Action::Block,
            by_agent: false,
        }
    }

    fn fill(s: &mut Store) -> State {
        let st = sample();
        s.save(&st).unwrap();
        s.rule_upsert(&rule()).unwrap();
        s.kv_set("snap:x", "https://snap-url.example/").unwrap();
        st
    }

    fn check(s: &Store, st: &State) {
        let l = s.load().unwrap().unwrap();
        let (a, b) = (&l.tabs[0], &st.tabs[0]);
        assert_eq!(
            (&a.url, &a.title, &a.custom_title, &a.favicon, &a.emulation),
            (&b.url, &b.title, &b.custom_title, &b.favicon, &b.emulation)
        );
        assert_eq!(l.history, st.history);
        assert_eq!(l.bookmarks, st.bookmarks);
        assert_eq!(l.recently_closed, st.recently_closed);
        assert_eq!(l.groups, st.groups);
        assert_eq!(l.sessions, st.sessions);
        assert_eq!(l.settings, st.settings);
        assert_eq!(l.site_zoom, st.site_zoom);
        assert_eq!(s.rules_load().unwrap().len(), 1);
        assert_eq!(s.rules_load().unwrap()[0].pattern, rule().pattern);
        assert_eq!(
            s.kv_get("snap:x").unwrap().as_deref(),
            Some("https://snap-url.example/")
        );
    }

    /// The secrets found in any file of `dir`.
    fn found(dir: &Path) -> Vec<&'static str> {
        let mut bytes = Vec::new();
        for f in std::fs::read_dir(dir).unwrap() {
            bytes.extend(std::fs::read(f.unwrap().path()).unwrap());
        }
        SECRETS
            .iter()
            .copied()
            .filter(|s| bytes.windows(s.len()).any(|w| w == s.as_bytes()))
            .collect()
    }

    #[test]
    fn round_trip_and_nothing_readable_on_disk() {
        let d = dir("new");
        let mut s = Store::open(&d.join("flux.db"), false).unwrap();
        let st = fill(&mut s);
        check(&s, &st);
        assert!(d.join("flux.db-wal").exists());
        assert_eq!(found(&d), [""; 0]);
        drop(s);
        assert_eq!(found(&d), [""; 0]);
        let s = Store::open(&d.join("flux.db"), false).unwrap();
        check(&s, &st);
        drop(s);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn plain_v7_and_v8_databases_are_encrypted_and_scrubbed() {
        for version in [7, 8] {
            let d = dir(&format!("old{version}"));
            let db = d.join("flux.db");
            let mut s = Store::open(&db, true).unwrap();
            let st = fill(&mut s);
            // Deleted rows leave plain text in free pages.
            s.conn.pragma_update(None, "secure_delete", "OFF").unwrap();
            let mut more = st.clone();
            more.history = (0..300)
                .map(|i| HistoryEntry {
                    id: format!("old{i}"),
                    ..st.history[0].clone()
                })
                .collect();
            s.save(&more).unwrap();
            s.save(&st).unwrap();
            // Back to the schema of an older release (user_version counts the migrations).
            let mut old = String::from(
                "DROP TABLE logins; ALTER TABLE tabs DROP COLUMN picture; ALTER TABLE recently_closed DROP COLUMN picture; ALTER TABLE tabs DROP COLUMN icon_background; ALTER TABLE tabs DROP COLUMN icon_only; ALTER TABLE sessions DROP COLUMN space; ALTER TABLE sessions DROP COLUMN site;",
            );
            if version == 7 {
                old += "ALTER TABLE sessions DROP COLUMN dns_server; ALTER TABLE sessions DROP COLUMN home;";
            }
            s.conn
                .execute_batch(&format!("{old} PRAGMA user_version={version}"))
                .unwrap();
            drop(s);
            assert_eq!(found(&d).len(), SECRETS.len());
            let s = Store::open(&db, false).unwrap();
            check(&s, &st);
            assert_eq!(s.kv_get("db_scrub").unwrap(), None);
            assert_eq!(found(&d), [""; 0], "v{version}");
            drop(s);
            check(&Store::open(&db, false).unwrap(), &st);
            let _ = std::fs::remove_dir_all(d);
        }
    }

    #[test]
    fn swapped_and_planted_values_are_refused() {
        let d = dir("swap");
        let mut s = Store::open(&d.join("flux.db"), false).unwrap();
        let mut st = sample();
        st.history = (1..=3)
            .map(|i| HistoryEntry {
                id: format!("h{i}"),
                url: format!("https://e.test/{i}"),
                title: "t".into(),
                at: i,
            })
            .collect();
        s.save(&st).unwrap();
        s.conn
            .execute_batch(
                "CREATE TABLE swap AS SELECT id,url FROM history;
                 UPDATE history SET url=(SELECT url FROM swap WHERE swap.id='h2') WHERE id='h1';
                 UPDATE history SET url=(SELECT url FROM swap WHERE swap.id='h1') WHERE id='h2';
                 UPDATE tabs SET url='enc1:planted', title=url;
                 UPDATE sessions SET proxy='http://planted.example:1';
                 UPDATE settings SET json='{}';",
            )
            .unwrap();
        let l = s.load().unwrap().unwrap();
        assert_eq!(l.history.len(), 1);
        assert_eq!(l.history[0].id, "h3");
        assert_eq!((l.tabs[0].url.as_str(), l.tabs[0].title.as_str()), ("", ""));
        assert!(l
            .sessions
            .iter()
            .all(|x| x.proxy.as_deref() == Some(UNREADABLE_PROXY)));
        assert_eq!(l.settings.proxy.as_deref(), Some(UNREADABLE_PROXY));
        assert!(crate::model::valid_proxy(UNREADABLE_PROXY).is_err());
        let kept = s.kv_get("damaged_backup").unwrap().unwrap();
        assert!(kept.contains("history.url:h1") && kept.contains("enc1:planted"));
        drop(s);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn lost_key_keeps_the_file_and_starts_fresh() {
        let d = dir("lost");
        let db = d.join("flux.db");
        let mut s = Store::open(&db, false).unwrap();
        fill(&mut s);
        // What a blob of another account or computer looks like to DPAPI: one it cannot open.
        s.conn
            .execute("UPDATE app_state SET value='AAAA' WHERE key='db_key'", [])
            .unwrap();
        let sql = "SELECT url FROM history";
        let before: String = s.conn.query_row(sql, [], |r| r.get(0)).unwrap();
        drop(s);
        let s = Store::open(&db, false).unwrap();
        assert!(s.load().unwrap().is_none());
        let aside = s.set_aside.clone().unwrap();
        assert!(aside
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("flux.db.locked-"));
        let old = Connection::open(&aside).unwrap();
        let after: String = old.query_row(sql, [], |r| r.get(0)).unwrap();
        assert_eq!(before, after);
        drop((old, s));
        assert!(Store::open(&db, false).unwrap().set_aside.is_none());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn portable_stays_plain_and_an_encrypted_copy_becomes_plain() {
        let d = dir("portable");
        let db = d.join("flux.db");
        let mut s = Store::open(&db, true).unwrap();
        let st = fill(&mut s);
        check(&s, &st);
        assert_eq!(s.kv_get("db_key").unwrap(), None);
        assert_eq!(found(&d).len(), SECRETS.len());
        drop(s);
        drop(Store::open(&db, false).unwrap());
        assert_eq!(found(&d), [""; 0]);
        let s = Store::open(&db, true).unwrap();
        assert_eq!(s.kv_get("db_key").unwrap(), None);
        check(&s, &st);
        drop(s);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn loading_2000_encrypted_history_rows() {
        let d = dir("speed");
        let mut st = Browser::default().state(Metrics::default());
        st.history = (0..2000)
            .map(|i| HistoryEntry {
                id: format!("id-{i:032}"),
                url: format!("https://example.com/some/fairly/long/path/{i}"),
                title: format!("A page title of ordinary length number {i}"),
                at: i,
            })
            .collect();
        for portable in [true, false] {
            let mut s = Store::open(&d.join(format!("{portable}.db")), portable).unwrap();
            s.save(&st).unwrap();
            let t = std::time::Instant::now();
            let l = s.load().unwrap().unwrap();
            eprintln!(
                "load 2000 history rows, encrypted={}: {:?}",
                !portable,
                t.elapsed()
            );
            assert_eq!(l.history, st.history);
        }
        let _ = std::fs::remove_dir_all(d);
    }
}
