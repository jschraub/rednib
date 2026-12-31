use rusqlite::{Connection, OpenFlags};
use std::{
    fs::{self, File},
    io::{self, Error},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
};
pub(crate) fn compatible(db: &Connection) -> io::Result<i64> {
    let version: i64 = db
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .map_err(|_| Error::other("Unreadable reviews.sqlite / run database doctor"))?;
    if !(0..=1).contains(&version) {
        return Err(Error::other("Newer review database / upgrade RedNib"));
    }
    Ok(version)
}
fn inspect(path: &Path) -> io::Result<Connection> {
    if path.is_symlink() || !path.is_file() {
        return Err(Error::other("Expected a regular review database"));
    }
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(Error::other)?;
    compatible(&db)?;
    let ok: String = db
        .query_row("PRAGMA integrity_check", [], |r| r.get(0))
        .map_err(Error::other)?;
    if ok != "ok" {
        return Err(Error::other(
            "Integrity check failed / preserve original and restore a backup",
        ));
    }
    db.prepare("SELECT id,reviewer,repo,proposal,source,work,version,state,updated FROM reviews")
        .map_err(|_| Error::other("Unexpected review schema"))?;
    let mut stmt = db
        .prepare("SELECT source,work FROM reviews")
        .map_err(Error::other)?;
    for row in stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
        .map_err(Error::other)?
    {
        let (source, work) = row.map_err(Error::other)?;
        serde_json::from_str::<rednib_core::Change>(&source)?;
        serde_json::from_str::<rednib_core::session::Work>(&work)?;
    }
    drop(stmt);
    Ok(db)
}
pub fn doctor(path: &Path) -> io::Result<String> {
    let db = inspect(path)?;
    let n: i64 = db
        .query_row("SELECT count(*) FROM reviews", [], |r| r.get(0))
        .map_err(Error::other)?;
    Ok(format!(
        "Integrity OK / schema {} / {n} reviews",
        compatible(&db)?
    ))
}
pub fn backup(from: &Path, to: &Path) -> io::Result<()> {
    let db = inspect(from)?;
    let name = to
        .to_str()
        .ok_or(Error::other("Expected UTF-8 backup path"))?;
    let out = File::options()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(to)?;
    let result = (|| {
        db.execute("VACUUM INTO ?", [name]).map_err(Error::other)?;
        out.sync_all()?;
        doctor(to)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(to);
    }
    result
}
pub fn restore(dir: &Path, from: &Path) -> io::Result<PathBuf> {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)?;
    let _guard = crate::storage::guard(dir, true)?;
    let original = dir.join("reviews.sqlite");
    if original.is_symlink() {
        return Err(Error::other("Unexpected database symlink"));
    }
    let recovery = dir.join(format!("recovery-{}", crate::repository::nonce()));
    fs::DirBuilder::new().mode(0o700).create(&recovery)?;
    let staged = recovery.join("verified.sqlite");
    backup(from, &staged)?;
    let db = Connection::open(&staged).map_err(Error::other)?;
    db.execute(
        "UPDATE writers SET expires=0, generation=generation+1 WHERE submitting=0",
        [],
    )
    .map_err(Error::other)?;
    drop(db);
    let mut moved = vec![];
    let result = (|| {
        for name in [
            "reviews.sqlite-wal",
            "reviews.sqlite-shm",
            "reviews.sqlite-journal",
            "reviews.sqlite",
        ] {
            let path = dir.join(name);
            if path.try_exists()? {
                if path.is_symlink() || !path.is_file() {
                    return Err(Error::other("Unexpected database sidecar"));
                }
                fs::rename(path, recovery.join(name))?;
                moved.push(name)
            }
        }
        fs::rename(staged, original)
    })();
    if let Err(e) = result {
        for name in moved.into_iter().rev() {
            fs::rename(recovery.join(name), dir.join(name))?
        }
        return Err(e);
    }
    Ok(recovery)
}
#[test]
fn backup_includes_committed_wal_and_preserves_damaged_original() {
    use crate::sessions::Journal;
    use rednib_core::{Change, Diff};
    let home = tempfile::tempdir().unwrap();
    let dir = home.path();
    let path = dir.join("reviews.sqlite");
    let copy = dir.join("snapshot");
    let mut db = Journal::open(dir).unwrap();
    let mut s = db
        .start(
            "sam",
            &Change {
                number: Some(1),
                files: vec![Diff::parse("a".into(), "")],
                ..Default::default()
            },
            &Default::default(),
        )
        .unwrap();
    s.work.paused = true;
    db.save(&mut s).unwrap();
    backup(&path, &copy).unwrap();
    drop(db);
    fs::write(&path, b"broken").unwrap();
    assert!(Journal::open(dir).is_err());
    assert!(doctor(&path).is_err());
    let recovery = restore(dir, &copy).unwrap();
    assert_eq!(
        fs::read(recovery.join("reviews.sqlite")).unwrap(),
        b"broken"
    );
    assert!(Journal::open(dir).unwrap().load(s.id).unwrap().work.paused);
}
