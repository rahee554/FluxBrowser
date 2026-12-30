//! The browser was called Dotlane. Data from that time moves, once, to where Flux keeps its data today:
//! `%LOCALAPPDATA%\Dotlane` becomes `FluxBrowser` and `dotlane.db` becomes `flux.db`. Everything is renamed in place,
//! never copied or deleted. If something is in the way, all stays as it was and in use, and the next start tries again.
use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

/// Processes of the engine from a run that just ended may hold files for a moment.
const WAIT: Duration = Duration::from_secs(3);

/// Call with the lock of `root` held. The folder the data is in afterwards.
pub fn move_folder(root: &Path) -> PathBuf {
    let Some(new) = flux_mcp::new_name(root) else {
        return root.to_path_buf();
    };
    // Only an empty folder goes away here; anything in it, and the rename below fails.
    let _ = std::fs::remove_dir(&new);
    let end = Instant::now() + WAIT;
    while std::fs::rename(root, &new).is_err() {
        if new.exists() || Instant::now() >= end {
            return root.to_path_buf();
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    new
}

/// Call with the lock of `root` held, before the database is opened.
pub fn move_database(root: &Path) {
    let old = root.join(flux_mcp::OLD_DB);
    let new = root.join(flux_mcp::DB);
    if !old.is_file() || new.exists() {
        return;
    }
    // Three files cannot be renamed as one, so first everything goes into the main file. A damaged or busy database
    // stays as it is: `open_store` knows what to do with it.
    let one_file = || -> rusqlite::Result<bool> {
        let c = rusqlite::Connection::open(&old)?;
        let busy: i64 = c.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| r.get(0))?;
        c.close().map_err(|(_, e)| e)?;
        Ok(busy == 0)
    };
    let wal = root.join(format!("{}-wal", flux_mcp::OLD_DB));
    match one_file() {
        Ok(true) if std::fs::metadata(&wal).map_or(0, |m| m.len()) == 0 => {}
        r => return tracing::warn!("the database keeps its old name for now: {r:?}"),
    }
    if let Err(e) = std::fs::rename(&old, &new) {
        return tracing::warn!("the database keeps its old name for now: {e}");
    }
    let _ = std::fs::remove_file(wal);
    let _ = std::fs::remove_file(root.join(format!("{}-shm", flux_mcp::OLD_DB)));
    // Copies set aside earlier (`.locked-…`, `.corrupt-…`).
    let prefix = format!("{}.", flux_mcp::OLD_DB);
    for f in std::fs::read_dir(root).into_iter().flatten().flatten() {
        let name = f.file_name().to_string_lossy().into_owned();
        if let Some(rest) = name.strip_prefix(&prefix) {
            let to = root.join(format!("{}.{rest}", flux_mcp::DB));
            if !to.exists() {
                let _ = std::fs::rename(f.path(), to);
            }
        }
    }
    tracing::info!("the data has its new name");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn local(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("flux-oldname-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("Dotlane/WebView2")).unwrap();
        d
    }

    #[test]
    fn data_moves_to_the_new_name_with_all_that_is_in_it() {
        let l = local("move");
        let old = l.join("Dotlane");
        // As after a crash: the last change is in the `-wal` only.
        let c = rusqlite::Connection::open(old.join("dotlane.db")).unwrap();
        c.execute_batch("PRAGMA journal_mode=WAL; PRAGMA wal_autocheckpoint=0; CREATE TABLE t(a); INSERT INTO t VALUES (7);")
            .unwrap();
        for f in ["dotlane.db", "dotlane.db-wal"] {
            std::fs::copy(old.join(f), l.join(f)).unwrap();
        }
        drop(c);
        for f in ["dotlane.db", "dotlane.db-wal"] {
            std::fs::rename(l.join(f), old.join(f)).unwrap();
        }
        std::fs::write(old.join("dotlane.db.locked-5"), "x").unwrap();
        std::fs::create_dir(l.join("FluxBrowser")).unwrap(); // empty
        let root = flux_mcp::user_root(&l);
        assert_eq!(root, old);
        let new = move_folder(&root);
        assert_eq!(new, l.join("FluxBrowser"));
        assert!(!old.exists() && new.join("WebView2").is_dir());
        move_database(&new);
        assert_eq!(flux_mcp::db_file(&new), new.join("flux.db"));
        let c = rusqlite::Connection::open(new.join("flux.db")).unwrap();
        assert_eq!(c.query_row("SELECT a FROM t", [], |r| r.get(0)), Ok(7));
        assert!(new.join("flux.db.locked-5").exists() && !new.join("dotlane.db-wal").exists());
        // Again: nothing to do.
        assert_eq!(move_folder(&flux_mcp::user_root(&l)), new);
        drop(c);
        let _ = std::fs::remove_dir_all(l);
    }

    #[test]
    fn data_that_cannot_move_stays_in_use() {
        let l = local("stay");
        let old = l.join("Dotlane");
        let open = std::fs::File::create(old.join("WebView2/x")).unwrap();
        assert_eq!(move_folder(&old), old);
        drop(open);
        // Never over something that is there.
        std::fs::create_dir(l.join("FluxBrowser")).unwrap();
        std::fs::write(l.join("FluxBrowser/note"), "x").unwrap();
        assert_eq!(flux_mcp::user_root(&l), old);
        assert_eq!(move_folder(&old), old);
        // Not a database: left alone.
        std::fs::write(old.join("dotlane.db"), [b'x'; 4096]).unwrap();
        move_database(&old);
        assert!(old.join("dotlane.db").is_file() && !old.join("flux.db").exists());
        // Any other folder is no business of ours.
        assert_eq!(move_folder(&l), l);
        let _ = std::fs::remove_dir_all(l);
    }
}
