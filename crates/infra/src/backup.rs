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
const PENDING: &str = ".restore-pending";
pub(crate) const ORIGINAL: [&str; 4] = [
    "reviews.sqlite-wal",
    "reviews.sqlite-shm",
    "reviews.sqlite-journal",
    "reviews.sqlite",
];
pub fn ready(dir: &Path) -> io::Result<()> {
    let pending = dir.join(PENDING);
    if pending.is_symlink() || pending.try_exists()? {
        return Err(Error::other(
            "Interrupted database restore / run database recover-restore --confirm",
        ));
    }
    Ok(())
}
fn sync(dir: &Path) -> io::Result<()> {
    File::open(dir)?.sync_all()
}
fn finish(dir: &Path) -> io::Result<PathBuf> {
    let recovery = dir.join(format!("recovery-{}", crate::repository::nonce()));
    fs::rename(dir.join(PENDING), &recovery)?;
    sync(dir)?;
    Ok(recovery)
}
pub fn recover_restore(dir: &Path) -> io::Result<String> {
    let _guard = crate::storage::guard(dir, true)?;
    let pending = dir.join(PENDING);
    if pending.is_symlink() || !pending.is_dir() {
        return Err(Error::other("No interrupted restore"));
    }
    // The staged file leaves this directory only at the atomic install step.
    if pending.join("verified.sqlite").try_exists()? {
        for name in ORIGINAL.into_iter().rev() {
            let moved = pending.join(name);
            if moved.try_exists()? {
                let dest = dir.join(name);
                if moved.is_symlink()
                    || !moved.is_file()
                    || dest.is_symlink()
                    || dest.try_exists()?
                {
                    return Err(Error::other(
                        "Conflicting database files / preserve both for inspection",
                    ));
                }
                fs::rename(moved, dest)?;
            }
        }
        sync(dir)?;
        sync(&pending)?;
        let path = finish(dir)?;
        Ok(format!(
            "Restored original database files / staged copy retained at {}",
            path.display()
        ))
    } else {
        doctor(&dir.join("reviews.sqlite"))?;
        let path = finish(dir)?;
        Ok(format!(
            "Verified installed database / original retained at {}",
            path.display()
        ))
    }
}
pub fn restore(dir: &Path, from: &Path) -> io::Result<PathBuf> {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)?;
    let _guard = crate::storage::guard(dir, true)?;
    ready(dir)?;
    let original = dir.join("reviews.sqlite");
    for name in ORIGINAL {
        let path = dir.join(name);
        if path.is_symlink() || path.try_exists()? && !path.is_file() {
            return Err(Error::other("Unexpected database file"));
        }
    }
    if original.is_file()
        && let Ok(db) = inspect(&original)
    {
        let busy: bool = db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM writers WHERE submitting!=0)",
                [],
                |r| r.get(0),
            )
            .map_err(Error::other)?;
        if busy {
            return Err(Error::other("Resolve pending submission before restore"));
        }
    }
    let recovery = dir.join(format!("recovery-{}", crate::repository::nonce()));
    fs::DirBuilder::new().mode(0o700).create(&recovery)?;
    let staged = recovery.join("verified.sqlite");
    if let Err(e) = backup(from, &staged) {
        let _ = fs::remove_dir(&recovery);
        return Err(e);
    }
    let db = Connection::open(&staged).map_err(Error::other)?;
    db.execute(
        "UPDATE writers SET expires=0, generation=generation+1 WHERE submitting=0",
        [],
    )
    .map_err(Error::other)?;
    drop(db);
    File::open(&staged)?.sync_all()?;
    sync(&recovery)?;
    let pending = dir.join(PENDING);
    fs::rename(recovery, &pending)?;
    sync(dir)?;
    for name in ORIGINAL {
        let path = dir.join(name);
        if path.try_exists()? {
            fs::rename(path, pending.join(name))?
        }
    }
    sync(&pending)?;
    sync(dir)?;
    fs::rename(pending.join("verified.sqlite"), original)?;
    sync(dir)?;
    sync(&pending)?;
    finish(dir)
}
#[test]
fn interrupted_swap_blocks_open_and_rolls_back_each_prefix() {
    for count in 0..=ORIGINAL.len() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path();
        let pending = dir.join(PENDING);
        fs::create_dir(&pending).unwrap();
        fs::write(pending.join("verified.sqlite"), "candidate").unwrap();
        for (i, name) in ORIGINAL.iter().enumerate() {
            fs::write(if i < count { &pending } else { dir }.join(name), name).unwrap()
        }
        assert!(crate::sessions::Journal::open(dir).is_err());
        recover_restore(dir).unwrap();
        for name in ORIGINAL {
            assert_eq!(fs::read_to_string(dir.join(name)).unwrap(), name)
        }
    }
}
#[test]
fn installed_restore_can_finish_and_submission_blocks_replacement() {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path();
    drop(crate::sessions::Journal::open(dir).unwrap());
    let path = dir.join("reviews.sqlite");
    let snapshot = dir.join("snapshot");
    backup(&path, &snapshot).unwrap();
    let pending = dir.join(PENDING);
    fs::create_dir(&pending).unwrap();
    fs::write(pending.join("reviews.sqlite"), "old").unwrap();
    assert!(
        recover_restore(dir)
            .unwrap()
            .starts_with("Verified installed")
    );
    let db = Connection::open(&path).unwrap();
    db.execute("INSERT INTO writers VALUES(1,'owner',1,0,1)", [])
        .unwrap();
    drop(db);
    assert!(
        restore(dir, &snapshot)
            .unwrap_err()
            .to_string()
            .contains("submission")
    );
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
    assert!(
        restore(dir, &copy).is_err(),
        "restore raced an open journal"
    );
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
    assert!(
        crate::storage::maintain(dir, None, 1, false)
            .unwrap()
            .summary()
            .contains("1 recovery")
    );
}
#[test]
fn purge_includes_managed_recovery_only() {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path().join("one");
    let copy = home.path().join("backup");
    let mut j = crate::sessions::Journal::open(&dir).unwrap();
    for repo in ["org/a", "org/b"] {
        j.start(
            "sam",
            &rednib_core::Change {
                project: repo.into(),
                number: Some(1),
                files: vec![rednib_core::Diff::parse("file".into(), "")],
                ..Default::default()
            },
            &Default::default(),
        )
        .unwrap();
    }
    drop(j);
    backup(&dir.join("reviews.sqlite"), &copy).unwrap();
    let retained = restore(&dir, &copy).unwrap().join("reviews.sqlite");
    let run = |repo: Option<&str>, apply| {
        crate::storage::purge(
            home.path(),
            repo.map(|_| "one"),
            repo,
            i64::MAX,
            false,
            apply,
        )
    };
    assert!(run(None, false).unwrap()[0].contains("1 recovery"));
    assert!(run(Some("org/a"), true).is_err());
    assert!(retained.exists());
    run(None, true).unwrap();
    assert!(!retained.exists());
    assert!(doctor(&copy).unwrap().contains("2 reviews"));
}
