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
    recovery: Vec<PathBuf>,
    recovery_bytes: u64,
    ids: Vec<i64>,
    paths: Vec<PathBuf>,
    checkouts: Vec<(crate::repository::Store, String)>,
}
impl Plan {
    pub fn summary(&self) -> String {
        format!(
            "{} reviews / {} local items / {} review bytes / {} offline bytes / {} Git bytes / {} recovery copies ({} bytes) / {} eligible bytes / {}",
            self.sessions,
            self.items,
            self.review_bytes,
            self.offline,
            self.git,
            self.recovery.len(),
            self.recovery_bytes,
            self.reclaim,
            self.blocked.join(", ")
        )
    }
}
pub struct Guard(File);
impl Drop for Guard {
    fn drop(&mut self) {
        // A concurrent Git child may still hold a duplicate until exec.
        let _ = self.0.unlock();
    }
}
pub fn guard(dir: &Path, exclusive: bool) -> io::Result<Guard> {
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
    Ok(Guard(file))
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
fn recovery_name(path: &Path) -> bool {
    path.file_name()
        .and_then(|s| s.to_str())
        .and_then(|s| s.strip_prefix("recovery-"))
        .and_then(|s| s.split_once('-'))
        .is_some_and(|(pid, t)| pid.parse::<u32>().is_ok() && t.parse::<u128>().is_ok())
}
fn recovery_plan(dir: &Path, repo: Option<&str>, purge: bool, plan: &mut Plan) -> io::Result<()> {
    for path in children(dir)?
        .into_iter()
        .filter(|p| p.is_dir() && recovery_name(p))
    {
        let files = children(&path)?;
        if files.is_empty() {
            continue;
        }
        if files.iter().any(|p| {
            !p.is_file()
                || !p.file_name().and_then(|s| s.to_str()).is_some_and(|s| {
                    crate::backup::ORIGINAL.contains(&s)
                        || matches!(
                            s,
                            "verified.sqlite"
                                | "verified.sqlite-wal"
                                | "verified.sqlite-shm"
                                | "verified.sqlite-journal"
                        )
                })
        }) {
            plan.blocked.push(format!(
                "Inspect unknown recovery files in {}",
                path.display()
            ));
            continue;
        }
        let bytes = size(&path)?;
        plan.recovery_bytes += bytes;
        // A retained database can belong to multiple repositories or be damaged.
        // Never infer a safe subset from an unreadable original.
        if purge && repo.is_some() {
            plan.blocked.push(format!("Recovery copy {} is workspace-wide; preserve it outside managed storage before a repository purge",path.display()));
        } else if purge {
            plan.reclaim += bytes
        }
        plan.recovery.push(path);
    }
    Ok(())
}
// A GitLab namespace can contain both projects and further subgroups.
// Only the reserved leaf belongs to the cache. Never purge a namespace.
fn projects(login: &Path, owner: &Path, gitlab: bool) -> io::Result<Vec<(String, PathBuf)>> {
    let mut found = vec![];
    let mut pending = vec![owner.to_owned()];
    while let Some(dir) = pending.pop() {
        for child in children(&dir)? {
            if gitlab && child.file_name().unwrap() != ":project" {
                if child.is_dir()
                    && child
                        .file_name()
                        .unwrap()
                        .to_str()
                        .is_some_and(github::name)
                {
                    pending.push(child);
                }
                continue;
            }
            let path = if gitlab { &dir } else { &child };
            let name = path
                .strip_prefix(login)
                .unwrap()
                .to_string_lossy()
                .into_owned();
            if crate::gitlab::project(&name) {
                found.push((name, child));
            }
        }
    }
    Ok(found)
}

fn inventory(dir: &Path, repo: Option<&str>, now: i64, purge: Option<bool>) -> io::Result<Plan> {
    crate::backup::ready(dir)?;
    let mut plan = Plan::default();
    recovery_plan(dir, repo, purge.is_some(), &mut plan)?;
    let mut protected = BTreeSet::new();
    let db_path = dir.join("reviews.sqlite");
    if db_path.is_symlink() {
        return Err(Error::other("Unsafe database path"));
    }
    if db_path.exists() {
        let db = Connection::open_with_flags(&db_path, OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map_err(Error::other)?;
        crate::backup::compatible(&db)?;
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
            if !busy && (purge.is_some() || state == "discarded" && now - updated >= 30 * DAY) {
                plan.ids.push(id);
                plan.reclaim += bytes
            } else {
                protected.insert(name.to_lowercase());
            }
        }
    }
    for kind in ["offline", "git"] {
        for login in children(&dir.join(kind))? {
            let account = login.file_name().unwrap().to_string_lossy();
            let gitlab = account.strip_prefix("gitlab:");
            let store_for = |name: &str| {
                let root = dir.parent().ok_or(Error::other("Invalid workspace"))?;
                let workspace = dir
                    .file_name()
                    .and_then(|s| s.to_str())
                    .ok_or(Error::other("Invalid workspace"))?;
                match gitlab {
                    Some(user) => crate::repository::Store::gitlab(root, workspace, user, name),
                    None => crate::repository::Store::new(root, workspace, &account, name),
                }
            };
            for owner in children(&login)? {
                for (name, project) in projects(&login, &owner, gitlab.is_some())? {
                    if repo.is_some_and(|r| !r.eq_ignore_ascii_case(&name)) {
                        continue;
                    }
                    let bytes = size(&project)?;
                    if let Some(discard) = purge {
                        if kind == "offline" {
                            plan.offline += bytes;
                            for number in children(&project)? {
                                if !number.is_dir()
                                    || number
                                        .file_name()
                                        .unwrap()
                                        .to_string_lossy()
                                        .parse::<u64>()
                                        .is_err()
                                {
                                    return Err(Error::other(
                                        "Unknown offline data; inspect manually",
                                    ));
                                }
                                for file in children(&number)? {
                                    if file.file_name().unwrap() == "save.lock" {
                                        continue;
                                    }
                                    let archive: crate::offline::Archive =
                                        serde_json::from_slice(&fs::read(&file)?)?;
                                    if archive.pull.repo != name {
                                        return Err(Error::other("Offline scope mismatch"));
                                    }
                                }
                            }
                        } else {
                            plan.git += bytes;
                            let store = store_for(&name)?;
                            if !project.join("mutation.lock").is_file()
                                && !project.join("last.json").is_file()
                            {
                                return Err(Error::other("Unknown Git data; inspect manually"));
                            }
                            if let Err(e) = store.check_removal(discard) {
                                plan.blocked.push(format!("{name}: {e}"));
                                continue;
                            }
                        }
                        plan.reclaim += bytes;
                        plan.paths.push(project);
                        continue;
                    }
                    if kind == "offline" {
                        plan.offline += bytes;
                        protected.insert(name.to_lowercase());
                        continue;
                    }
                    plan.git += bytes;
                    let checkouts = children(&project.join("checkouts"))?;
                    if !checkouts.is_empty() {
                        let store = store_for(&name)?;
                        for path in checkouts.into_iter().filter(|p| p.is_dir()) {
                            let id = path.file_name().unwrap().to_string_lossy();
                            let meta = path.with_extension("json");
                            if !meta.is_file()
                                || age(&meta, now)? < DAY
                                || store.check_checkout(&id, false).is_err()
                            {
                                plan.blocked.push(format!("{name} checkout {id} retained"));
                                continue;
                            }
                            plan.reclaim += size(&path)? + size(&meta)?;
                            plan.checkouts.push((store.clone(), id.into_owned()));
                        }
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
    let plan = inventory(dir, repo, now, None)?;
    if apply {
        for (store, id) in &plan.checkouts {
            store.worktree(&Default::default(), &format!("remove {id}"), None)?;
        }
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
fn nested_gitlab_inventory_preserves_sibling_namespaces() {
    use crate::repository::Store;
    let home = tempfile::tempdir().unwrap();
    let dir = home.path().join("work");
    let gl = Store::gitlab(home.path(), "work", "sam", "org/team/app").unwrap();
    let gh = Store::new(home.path(), "work", "sam", "org/team").unwrap();
    for store in [&gl, &gh] {
        fs::create_dir_all(&store.root).unwrap();
        fs::write(store.root.join("mutation.lock"), "x").unwrap();
    }
    let foreign = gl.root.parent().unwrap().join("notes");
    fs::write(&foreign, "personal").unwrap();
    let plan = inventory(&dir, Some("org/team"), 0, Some(false)).unwrap();
    assert_eq!(plan.paths, std::slice::from_ref(&gh.root));
    let unrelated = gh.root.with_file_name("other project");
    fs::create_dir(&unrelated).unwrap();
    let plan = inventory(&dir, None, 0, Some(false)).unwrap();
    assert_eq!(plan.git, 2);
    assert!(plan.paths.contains(&gl.root));
    fs::create_dir_all(gl.root.join("checkouts/dirty")).unwrap();
    assert!(!inventory(&dir, None, 0, None).unwrap().blocked.is_empty());
    fs::remove_dir_all(gl.root.join("checkouts")).unwrap();
    purge(home.path(), Some("work"), None, 0, false, true).unwrap();
    assert!(!gl.root.exists() && !gh.root.exists() && foreign.exists() && unrelated.exists());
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
pub fn purge(
    root: &Path,
    workspace: Option<&str>,
    repo: Option<&str>,
    now: i64,
    discard: bool,
    apply: bool,
) -> io::Result<Vec<String>> {
    if workspace.is_none() && repo.is_some()
        || workspace.is_some_and(|s| !github::name(s))
        || repo.is_some_and(|s| !github::repository(s))
    {
        return Err(Error::other("Ambiguous scope"));
    }
    let dirs = if let Some(id) = workspace {
        vec![root.join(id)]
    } else {
        let mut dirs = vec![];
        for d in children(root)? {
            if d.is_dir()
                && d.file_name().unwrap().to_str().is_some_and(github::name)
                && ([
                    "reviews.sqlite",
                    "inbox.sqlite",
                    "git",
                    "offline",
                    ".restore-pending",
                ]
                .iter()
                .any(|s| d.join(s).exists())
                    || children(&d)?.iter().any(|p| recovery_name(p)))
            {
                dirs.push(d)
            }
        }
        dirs
    };
    let mut guards = vec![];
    let mut plans = vec![];
    let mut reports = vec![];
    for dir in dirs {
        if !dir.try_exists()? {
            continue;
        }
        guards.push(guard(&dir, apply)?);
        let plan = inventory(&dir, repo, now, Some(discard))?;
        if dir.join("inbox.sqlite").is_symlink() {
            return Err(Error::other("Unsafe inbox path"));
        }
        if apply {
            if !plan.blocked.is_empty() {
                return Err(Error::other(plan.blocked.join(", ")));
            }
            for path in &plan.paths {
                let p = path.join("mutation.lock");
                if p.exists() {
                    let f = File::open(p)?;
                    f.try_lock()
                        .map_err(|_| Error::other("Repository active"))?;
                    guards.push(Guard(f))
                }
            }
        }
        reports.push(format!(
            "{} / {} / {}",
            dir.file_name().unwrap().to_string_lossy(),
            repo.unwrap_or("all repositories"),
            plan.summary()
        ));
        plans.push((dir, plan));
    }
    if !apply {
        return Ok(reports);
    }
    for (dir, plan) in plans {
        if !plan.ids.is_empty() {
            let mut db = Connection::open(dir.join("reviews.sqlite")).map_err(Error::other)?;
            let tx = db.transaction().map_err(Error::other)?;
            for id in plan.ids {
                if tx.execute("DELETE FROM reviews WHERE id=? AND NOT EXISTS(SELECT 1 FROM writers WHERE id=reviews.id AND (submitting OR expires>?))",params![id,now]).map_err(Error::other)?!=1{return Err(Error::other("Session in use; check partial purge"))}
                tx.execute("DELETE FROM writers WHERE id=?", [id])
                    .map_err(Error::other)?;
            }
            tx.commit().map_err(Error::other)?;
        }
        if dir.join("inbox.sqlite").is_file() {
            let db = Connection::open(dir.join("inbox.sqlite")).map_err(Error::other)?;
            db.execute(
                "DELETE FROM snapshots WHERE ?1 IS NULL OR repo=?1 COLLATE NOCASE",
                [repo],
            )
            .map_err(Error::other)?;
            if repo.is_none() {
                db.execute_batch("DELETE FROM local; DELETE FROM delivered; DELETE FROM sync;")
                    .map_err(Error::other)?;
            }
        }
        for path in plan.paths.into_iter().chain(plan.recovery) {
            fs::remove_dir_all(path).map_err(|e| {
                Error::other(format!("Partial purge; inspect remaining storage: {e}"))
            })?;
        }
    }
    Ok(reports)
}
#[test]
fn explicit_purge_blocks_writers_and_preserves_settings() {
    use crate::sessions::Journal;
    use rednib_core::{Change, Diff};
    let home = tempfile::tempdir().unwrap();
    let dir = home.path().join("one");
    let mut db = Journal::open(&dir).unwrap();
    fs::write(dir.join("interface.toml"), "keep").unwrap();
    let c = Change {
        project: "org/ui".into(),
        number: Some(1),
        files: vec![Diff::parse("a".into(), "")],
        ..Default::default()
    };
    db.start("a", &c, &Default::default()).unwrap();
    let run = |apply| purge(home.path(), Some("one"), Some("org/ui"), 1, false, apply);
    assert!(run(true).is_err());
    drop(db);
    run(false).unwrap();
    assert_eq!(Journal::open(&dir).unwrap().list().unwrap().len(), 1);
    run(true).unwrap();
    assert!(Journal::open(&dir).unwrap().list().unwrap().is_empty());
    assert!(dir.join("interface.toml").exists());
}
