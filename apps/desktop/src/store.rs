//! SQLite persistence (WAL, versioned migrations via `PRAGMA user_version`).
//! Write-through: the app calls `save` after every mutation; the changed tables are written in one
//! transaction (history row by row), so a crash leaves either the old or the new state, never a mix.
//! Cookies/passwords are never stored here (they live in the WebView2 profiles).
use crate::model::*;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Deserialize;
use serde_json::{Map, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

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
];

/// Brings the history table in line with `new` (newest first), touching only rows that came or went.
/// Surviving rows keep their `pos`; new ones (always at the front, see `Browser::record_visit`) get
/// smaller ones, so `ORDER BY pos` stays the load order. Any other shape of change rewrites the table.
fn write_history(c: &Connection, new: &[HistoryEntry]) -> rusqlite::Result<()> {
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
        ins.execute(params![h.id, first_pos + i as i64, h.url, h.title, h.at])?;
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
        if let Value::Object(m) = v {
            if root.pointer(&child).is_some_and(Value::is_object) {
                merge_settings(root, &child, m);
            }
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
    conn: Connection,
    /// Content digest of each table as last written, so unchanged tables are skipped.
    last: std::collections::HashMap<&'static str, u64>,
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
    pub fn open(path: &Path) -> rusqlite::Result<Self> {
        let conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        Self::init(conn)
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
                    "{settings}|{zoom}|{}|{:?}",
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
        let tx = self.conn.transaction()?;
        let clear = |t: &str| tx.execute(&format!("DELETE FROM {t}"), []);
        if dirty("bookmarks") {
            clear("bookmarks")?;
            for (i, b) in s.bookmarks.iter().enumerate() {
                tx.execute(
                    "INSERT INTO bookmarks(id,pos,url,title,created_at,favicon) VALUES(?,?,?,?,?,?)",
                    params![b.id, i as i64, b.url, b.title, b.created_at, b.favicon],
                )?;
            }
        }
        if dirty("history") {
            write_history(&tx, &s.history)?;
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
                    params![g.id, g.workspace_id, g.name, g.color, g.collapsed, i as i64],
                )?;
            }
        }
        if dirty("sessions") {
            clear("sessions")?;
            for (i, x) in sessions.iter().enumerate() {
                tx.execute(
                    "INSERT INTO sessions VALUES(?,?,?,?,?,?,?,?,?,?,?)",
                    params![
                        x.id,
                        x.name,
                        x.profile,
                        x.color,
                        x.temporary,
                        x.created_at,
                        x.last_used_at,
                        i as i64,
                        x.user_agent,
                        x.proxy,
                        x.shields
                    ],
                )?;
            }
        }
        if dirty("tabs") {
            clear("tabs")?;
            for (i, t) in tabs.iter().enumerate() {
                tx.execute(
                    "INSERT INTO tabs VALUES(?,?,?,?,?,?,?,?,?,?,?,?)",
                    params![
                        t.id,
                        t.workspace_id,
                        t.group_id,
                        t.session_id,
                        t.url,
                        t.title,
                        t.custom_title,
                        t.favicon,
                        t.pinned,
                        t.last_active_at,
                        i as i64,
                        t.emulation
                            .as_ref()
                            .and_then(|e| serde_json::to_string(e).ok())
                    ],
                )?;
            }
        }
        if dirty("recently_closed") {
            clear("recently_closed")?;
            for (i, c) in closed.iter().enumerate() {
                tx.execute(
                    "INSERT INTO recently_closed VALUES(?,?,?,?)",
                    params![i as i64, c.url, c.title, c.session_id],
                )?;
            }
        }
        if dirty("meta") {
            tx.execute(
                "INSERT OR REPLACE INTO app_state VALUES('site_zoom', ?)",
                [&zoom],
            )?;
            tx.execute("INSERT OR REPLACE INTO settings VALUES(1, ?)", [&settings])?;
            let kv = "INSERT OR REPLACE INTO app_state VALUES(?,?)";
            tx.execute(kv, params!["active_workspace_id", s.active_workspace_id])?;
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
                Ok(Group {
                    id: r.get(0)?,
                    workspace_id: r.get(1)?,
                    name: r.get(2)?,
                    color: r.get(3)?,
                    collapsed: r.get(4)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        let sessions = c
            .prepare("SELECT id,name,profile,color,temporary,created_at,last_used_at,user_agent,proxy,shields FROM sessions ORDER BY pos")?
            .query_map([], |r| {
                Ok(Session { id: r.get(0)?, name: r.get(1)?, profile: r.get(2)?, color: r.get(3)?, temporary: r.get(4)?, created_at: r.get(5)?, last_used_at: r.get(6)?, user_agent: r.get(7)?, proxy: r.get(8)?, shields: r.get(9)? })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        // Unreadable per-tab emulation is dropped by the next save: keep the originals.
        let mut bad_emulation = String::new();
        let tabs = c
            .prepare("SELECT id,workspace_id,group_id,session_id,url,title,custom_title,favicon,pinned,last_active_at,emulation FROM tabs ORDER BY pos")?
            .query_map([], |r| {
                Ok(Tab {
                    id: r.get(0)?,
                    workspace_id: r.get(1)?,
                    group_id: r.get(2)?,
                    session_id: r.get(3)?,
                    url: r.get(4)?,
                    title: r.get(5)?,
                    custom_title: r.get(6)?,
                    favicon: r.get(7)?,
                    pinned: r.get(8)?,
                    last_active_at: r.get(9)?,
                    state: TabState::Unloaded,
                    keep_awake: false,
                    sleep_after: None,
                    thumb: None,
                    audible: false,
                    muted: false,
                    error: None,
                    can_go_back: false,
                    can_go_forward: false,
                    net_capture: false,
                    net_held: None,
                    zoom: None,
                    net_conditions_active: false,
                    net_conditions: None,
                    shield_blocked: 0,
                    emulation: r.get::<_, Option<String>>(10)?.and_then(|j| {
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
        let recently_closed = c
            .prepare("SELECT url,title,session_id FROM recently_closed ORDER BY pos")?
            .query_map([], |r| {
                Ok(Closed {
                    url: r.get(0)?,
                    title: r.get(1)?,
                    session_id: r.get(2)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        let bookmarks = c
            .prepare("SELECT id,url,title,created_at,favicon FROM bookmarks ORDER BY pos")?
            .query_map([], |r| {
                Ok(crate::model::Bookmark {
                    id: r.get(0)?,
                    url: r.get(1)?,
                    title: r.get(2)?,
                    created_at: r.get(3)?,
                    favicon: r.get(4)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        let history = c
            .prepare("SELECT id,url,title,at FROM history ORDER BY pos")?
            .query_map([], |r| {
                Ok(crate::model::HistoryEntry {
                    id: r.get(0)?,
                    url: r.get(1)?,
                    title: r.get(2)?,
                    at: r.get(3)?,
                })
            })?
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
        let settings = match stored {
            None => Settings::default(),
            Some(j) => match serde_json::from_str(&j) {
                Ok(x) => x,
                Err(_) => {
                    self.back_up("settings_backup", &j)?;
                    salvage_settings(&j)
                }
            },
        };
        Ok(Some(State {
            workspaces,
            active_workspace_id: active_ws,
            groups,
            tabs,
            sessions,
            active_tab_id: self.kv_get("active_tab_id")?,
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
            background_rev: 0,
            glass_on: false,
            agent: None,
            debug_port: None,
            update: None,
            devtools: vec![],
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
            .prepare("SELECT json FROM net_rules ORDER BY pos")?
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows
            .iter()
            .filter_map(|j| serde_json::from_str(j).ok())
            .collect())
    }

    /// Insert at the end, or replace in place (keeps the rule's order).
    pub fn rule_upsert(&self, r: &crate::net::NetRule) -> rusqlite::Result<()> {
        let j = serde_json::to_string(r)
            .map_err(|e| rusqlite::Error::ToSqlConversionFailure(e.into()))?;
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

    pub fn kv_get(&self, key: &str) -> rusqlite::Result<Option<String>> {
        self.conn
            .query_row("SELECT value FROM app_state WHERE key=?", [key], |r| {
                r.get(0)
            })
            .optional()
    }

    pub fn kv_del(&self, key: &str) {
        let _ = self
            .conn
            .execute("DELETE FROM app_state WHERE key=?", [key]);
    }

    pub fn kv_set(&self, key: &str, value: &str) -> rusqlite::Result<()> {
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
        let mut s = Store::open(&dir.join("b.db")).unwrap();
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
        b.close_tabs(&[t2], 3);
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
        assert!(l.tabs[0].pinned);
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
