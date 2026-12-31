use crate::config::Resolved;
use rusqlite::{Connection, TransactionBehavior, params};
use std::{io, os::unix::fs::DirBuilderExt, path::Path};

/// A maintenance preview must never allocate or retire workspace identities.
pub fn existing(root: &Path, file: &Path, s: &Resolved) -> io::Result<String> {
    if let Some(id) = &s.workspace.id {
        return Ok(id.clone());
    }
    if s.settings.workspaces.is_empty() {
        return Ok("default".into());
    }
    let source = std::path::absolute(file)?.to_string_lossy().into_owned();
    let db = Connection::open_with_flags(
        root.join("workspaces.sqlite"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .map_err(io::Error::other)?;
    let id: String = db
        .query_row(
            "SELECT id FROM names WHERE source=? AND label=?",
            params![source, s.label],
            |r| r.get(0),
        )
        .map_err(|_| io::Error::other("No retained workspace identity"))?;
    if !crate::github::name(&id) {
        return Err(io::Error::other("Invalid workspace identity"));
    }
    Ok(id)
}

/// Names are unique only within a settings file. Retire missing names
/// without touching the corresponding workspace directories.
pub fn storage(root: &Path, file: &Path, resolved: &Resolved) -> io::Result<String> {
    if resolved.settings.workspaces.is_empty() && !root.join("workspaces.sqlite").exists() {
        return Ok(resolved
            .workspace
            .id
            .clone()
            .unwrap_or_else(|| "default".into()));
    }
    std::fs::DirBuilder::new()
        .mode(0o700)
        .recursive(true)
        .create(root)?;
    let mut db = Connection::open(root.join("workspaces.sqlite")).map_err(io::Error::other)?;
    let source = std::path::absolute(file)?.to_string_lossy().into_owned();
    reconcile(&mut db, &source, resolved).map_err(io::Error::other)
}

fn reconcile(db: &mut Connection, source: &str, s: &Resolved) -> rusqlite::Result<String> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.execute_batch("CREATE TABLE IF NOT EXISTS names(source TEXT,label TEXT,id TEXT,PRIMARY KEY(source,label));")?;
    let labels = tx
        .prepare("SELECT label FROM names WHERE source=?")?
        .query_map([source], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for label in labels {
        if s.settings
            .workspaces
            .get(&label)
            .is_none_or(|w| w.id.is_some())
        {
            tx.execute(
                "DELETE FROM names WHERE source=? AND label=?",
                params![source, label],
            )?;
        }
    }
    let id = if let Some(id) = &s.workspace.id {
        id.clone()
    } else if s.settings.workspaces.is_empty() {
        "default".into()
    } else {
        tx.execute(
            "INSERT OR IGNORE INTO names VALUES(?,?,lower(hex(randomblob(16))))",
            params![source, s.label],
        )?;
        tx.query_row(
            "SELECT id FROM names WHERE source=? AND label=?",
            params![source, s.label],
            |r| r.get(0),
        )?
    };
    tx.commit()?;
    Ok(id)
}
#[test]
fn a_reused_label_gets_a_new_directory() {
    let home = tempfile::tempdir().unwrap();
    let file = home.path().join("config.toml");
    let choose = |name: &str| {
        std::fs::write(&file, format!("[workspaces.{name}]\ngithub='sam'")).unwrap();
        storage(
            home.path(),
            &file,
            &crate::config::resolve(&file, None, None).unwrap(),
        )
        .unwrap()
    };
    let initial = choose("work");
    assert_eq!(initial, choose("work"));
    choose("home");
    assert_ne!(initial, choose("work"));
    std::fs::write(&file, format!("[workspaces.old]\nid='{initial}'")).unwrap();
    assert_eq!(
        initial,
        storage(
            home.path(),
            &file,
            &crate::config::resolve(&file, None, None).unwrap()
        )
        .unwrap()
    );
}
