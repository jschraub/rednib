use crate::github;
use rusqlite::{Connection, OpenFlags, params};
use std::{
    collections::BTreeSet,
    fs::{self, File},
    io::{self, Error},
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};
const DAY: i64 = 86400;
#[derive(Default)]
pub struct Plan {
    pub sessions: usize,
    pub items: usize,
    pub review_bytes: u64,
    pub offline: u64,
    pub git: u64,
    pub reclaim: u64,
    pub blocked: Vec<String>,
    ids: Vec<i64>,
    paths: Vec<PathBuf>,
}
impl Plan {
    pub fn summary(&self) -> String {
        format!(
            "{} reviews / {} local items / {} review bytes / {} offline bytes / {} Git bytes / {} eligible bytes / {}",
            self.sessions,
            self.items,
            self.review_bytes,
            self.offline,
            self.git,
            self.reclaim,
            self.blocked.join(", ")
        )
    }
}
pub fn guard(dir: &Path, exclusive: bool) -> io::Result<File> {
    if dir.is_symlink() {
        return Err(Error::other("Symlink workspace refused"));
    }
    let file = File::open(dir)?;
    if exclusive {
        file.try_lock()
    } else {
        file.try_lock_shared()
    }
    .map_err(|_| Error::other("Workspace in use"))?;
    Ok(file)
}
fn children(path: &Path) -> io::Result<Vec<PathBuf>> {
    if path.is_symlink() {
        return Err(Error::other("Storage symlink refused"));
    }
    if !path.try_exists()? {
        return Ok(vec![]);
    }
    fs::read_dir(path)?
        .map(|entry| {
            let e = entry?;
            if e.file_type()?.is_symlink() {
                return Err(Error::other("Storage symlink refused"));
            }
            Ok(e.path())
        })
        .collect()
}
fn size(path: &Path) -> io::Result<u64> {
    if path.is_file() {
        return Ok(path.metadata()?.len());
    }
    children(path)?
        .iter()
        .try_fold(0, |sum, p| Ok(sum + size(p)?))
}
fn age(path: &Path, now: i64) -> io::Result<i64> {
    Ok(now
        - path
            .metadata()?
            .modified()?
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64)
}
fn inventory(dir: &Path, repo: Option<&str>, now: i64) -> io::Result<Plan> {
    let mut plan = Plan::default();
    let mut protected = BTreeSet::new();
    let db_path = dir.join("reviews.sqlite");
    if db_path.is_symlink() {
        return Err(Error::other("Unsafe database path"));
    }
    if db_path.exists() {
        let db = Connection::open_with_flags(&db_path, OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map_err(Error::other)?;
        let mut q=db.prepare("SELECT r.id,repo,state,updated,length(cast(source AS blob))+length(cast(work AS blob)),coalesce(json_array_length(work,'$.items'),0)+coalesce(json_array_length(work,'$.unfinished'),0),coalesce(expires>?2 OR submitting=1,0) FROM reviews r LEFT JOIN writers w ON w.id=r.id WHERE ?1 IS NULL OR repo=?1 COLLATE NOCASE").map_err(Error::other)?;
        let rows = q
            .query_map(params![repo, now], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, i64>(4)? as u64,
                    r.get::<_, i64>(5)? as usize,
                    r.get::<_, bool>(6)?,
                ))
            })
            .map_err(Error::other)?;
        for row in rows {
            let (id, name, state, updated, bytes, items, busy) = row.map_err(Error::other)?;
            plan.sessions += 1;
            plan.items += items;
            plan.review_bytes += bytes;
            if busy {
                plan.blocked.push(format!("active review {id}"))
            }
            if !busy && state == "discarded" && now - updated >= 30 * DAY {
                plan.ids.push(id);
                plan.reclaim += bytes
            } else {
                protected.insert(name.to_lowercase());
            }
        }
    }
    for kind in ["offline", "git"] {
        for login in children(&dir.join(kind))? {
            for owner in children(&login)? {
                for project in children(&owner)? {
                    let name = format!(
                        "{}/{}",
                        owner.file_name().unwrap().to_string_lossy(),
                        project.file_name().unwrap().to_string_lossy()
                    );
                    if !github::repository(&name)
                        || repo.is_some_and(|r| !r.eq_ignore_ascii_case(&name))
                    {
                        continue;
                    }
                    let bytes = size(&project)?;
                    if kind == "offline" {
                        plan.offline += bytes;
                        protected.insert(name.to_lowercase());
                        continue;
                    }
                    plan.git += bytes;
                    if !children(&project.join("checkouts"))?.is_empty() {
                        plan.blocked.push(format!("{name} worktrees retained"));
                        continue;
                    }
                    if protected.contains(&name.to_lowercase()) {
                        plan.blocked.push(format!("{name} pinned"));
                        continue;
                    }
                    if age(&project, now)? >= 30 * DAY
                        && project.join("current").is_file()
                        && project.join("mutation.lock").is_file()
                    {
                        plan.reclaim += bytes;
                        plan.paths.push(project)
                    }
                }
            }
        }
    }
    Ok(plan)
}
pub fn maintain(dir: &Path, repo: Option<&str>, now: i64, apply: bool) -> io::Result<Plan> {
    if !dir.try_exists()? {
        return Ok(Plan::default());
    }
    let _guard = guard(dir, apply)?;
    let plan = inventory(dir, repo, now)?;
    if apply {
        if !plan.ids.is_empty() {
            let mut db = Connection::open(dir.join("reviews.sqlite")).map_err(Error::other)?;
            let tx = db.transaction().map_err(Error::other)?;
            for id in &plan.ids {
                let n=tx.execute("DELETE FROM reviews WHERE id=?1 AND state='discarded' AND updated<=?2 AND NOT EXISTS(SELECT 1 FROM writers WHERE id=?1 AND (submitting OR expires>?3))",params![id,now-30*DAY,now]).map_err(Error::other)?;
                if n != 1 {
                    return Err(Error::other("Review retention changed"));
                }
                tx.execute("DELETE FROM writers WHERE id=?", [id])
                    .map_err(Error::other)?;
            }
            tx.commit().map_err(Error::other)?;
        }
        for path in &plan.paths {
            let lock = File::open(path.join("mutation.lock"))?;
            lock.try_lock()
                .map_err(|_| Error::other("Git transfer active"))?;
            fs::remove_dir_all(path)?;
        }
    }
    Ok(plan)
}
#[test]
fn discard_retention_and_isolation() {
    use crate::sessions::Journal;
    use rednib_core::{Change, Diff};
    let home = tempfile::tempdir().unwrap();
    let now = std::time::SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    for id in ["a", "b"] {
        let mut db = Journal::open(&home.path().join(id)).unwrap();
        let mut s = db
            .start(
                "sam",
                &Change {
                    project: "org/ui".into(),
                    number: Some(1),
                    files: vec![Diff::parse("a".into(), "")],
                    ..Default::default()
                },
                &Default::default(),
            )
            .unwrap();
        db.finish(&mut s, true).unwrap()
    }
    let a = home.path().join("a");
    assert_eq!(maintain(&a, None, now, false).unwrap().reclaim, 0);
    let later = now + 31 * DAY;
    let plan = maintain(&a, None, later, false).unwrap();
    assert!(plan.reclaim > 0);
    assert_eq!(
        maintain(&a, None, later, true).unwrap().reclaim,
        plan.reclaim
    );
    assert_eq!(maintain(&a, None, later, false).unwrap().sessions, 0);
    assert_eq!(
        maintain(&home.path().join("b"), None, later, false)
            .unwrap()
            .sessions,
        1
    );
}
