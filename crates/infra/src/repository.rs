use rednib_core::comparison::{Commit, Pins};
use std::{
    fs::{self, File},
    io::{self},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

pub type Stop = Arc<AtomicBool>;
fn check(stop: &Stop) -> io::Result<()> {
    if stop.load(Ordering::Relaxed) {
        Err(io::Error::other("Cancelled"))
    } else {
        Ok(())
    }
}
pub(crate) fn nonce() -> String {
    format!(
        "{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    )
}
pub(crate) fn git(dir: &Path) -> Command {
    let mut cmd = Command::new("git");
    cmd.current_dir(dir)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_LFS_SKIP_SMUDGE", "1");
    for name in [
        "GIT_DIR",
        "GIT_COMMON_DIR",
        "GIT_WORK_TREE",
        "GIT_INDEX_FILE",
        "GIT_OBJECT_DIRECTORY",
        "GIT_ALTERNATE_OBJECT_DIRECTORIES",
        "GIT_CONFIG_COUNT",
        "GIT_CONFIG_PARAMETERS",
        "GIT_NAMESPACE",
        "GIT_REPLACE_REF_BASE",
    ] {
        cmd.env_remove(name);
    }
    cmd.args([
        "--no-replace-objects",
        "-c",
        "core.hooksPath=/dev/null",
        "-c",
        "core.fsmonitor=false",
        "-c",
        "maintenance.auto=false",
        "-c",
        "gc.auto=0",
        "-c",
        "protocol.ext.allow=never",
        "-c",
        "fetch.fsckObjects=true",
    ]);
    cmd
}
fn output(dir: &Path, args: &[&str]) -> io::Result<Vec<u8>> {
    let result = git(dir).args(args).output()?;
    if !result.status.success() {
        return Err(io::Error::other(
            "Git object unavailable; inspect repository status",
        ));
    }
    Ok(result.stdout)
}
fn run(dir: &Path, args: &[&str], stop: &Stop) -> io::Result<()> {
    use std::os::unix::process::CommandExt;
    check(stop)?;
    let mut child = git(dir)
        .args(args)
        .process_group(0)
        .stdout(Stdio::null())
        .spawn()?;
    loop {
        if let Some(status) = child.try_wait()? {
            return if status.success() {
                Ok(())
            } else {
                Err(io::Error::other(
                    "Git operation failed; check transport credentials, ref availability and storage",
                ))
            };
        }
        if check(stop).is_err() {
            let _ = Command::new("/bin/kill")
                .args(["-TERM", "--", &format!("-{}", child.id())])
                .status();
            let _ = child.kill();
            child.wait()?;
            return Err(io::Error::other("Cancelled"));
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}
fn independent(dir: &Path) -> io::Result<u64> {
    let mut size = 0;
    for e in fs::read_dir(dir)? {
        let e = e?;
        let ty = e.file_type()?;
        if ty.is_symlink()
            || (!ty.is_dir() && (!ty.is_file() || e.metadata()?.nlink() != 1))
            || matches!(
                e.file_name().to_str(),
                Some("alternates" | "http-alternates")
            )
        {
            return Err(io::Error::other("External object dependency rejected"));
        }
        size += if ty.is_dir() {
            independent(&e.path())?
        } else {
            e.metadata()?.len()
        };
    }
    Ok(size)
}
#[derive(Clone, Debug)]
pub struct Store {
    host: &'static str,
    pub(crate) root: PathBuf,
    pub(crate) offline: PathBuf,
    pub repo: String,
}
pub(crate) struct Mutation(File);
impl Drop for Mutation {
    fn drop(&mut self) {
        // A concurrent fork can hold a duplicate until exec closes it.
        let _ = self.0.unlock();
    }
}
impl Store {
    pub fn repair(&self, stop: &Stop) -> io::Result<String> {
        let _lock = self.lock()?;
        let dir = self.current()?;
        let pins: Pins = serde_json::from_slice(&fs::read(dir.join("pins.json"))?)?;
        if Self::verify_at(&dir, stop).is_ok() {
            return self.status();
        }
        for entry in fs::read_dir(&self.root)? {
            check(stop)?;
            let entry = entry?;
            let name = entry.file_name();
            if !entry.file_type()?.is_dir()
                || !name.as_encoded_bytes().starts_with(b"generation-")
                || entry.path() == dir
            {
                continue;
            }
            if fs::read(entry.path().join("pins.json"))
                .ok()
                .and_then(|b| serde_json::from_slice::<Pins>(&b).ok())
                .as_ref()
                != Some(&pins)
            {
                continue;
            }
            if Self::verify_at(&entry.path(), stop).is_ok() {
                check(stop)?;
                let temp = self.root.join(nonce());
                fs::write(&temp, name.as_encoded_bytes())?;
                fs::rename(temp, self.root.join("current"))?;
                return Ok(format!("Restored verified generation / {}", pins.label()));
            }
        }
        Err(io::Error::other(
            "No intact local generation for these pins. Use repo rebuild --confirm; current data retained.",
        ))
    }
    pub fn cached_pins(&self) -> io::Result<Pins> {
        Ok(serde_json::from_slice(&fs::read(
            self.current()?.join("pins.json"),
        )?)?)
    }
    pub fn search(
        &self,
        revision: &Commit,
        query: &str,
        stop: &Stop,
    ) -> io::Result<Vec<rednib_core::Diff>> {
        use std::io::{BufRead, BufReader, Read};
        let dir = self.current()?;
        let mut child = git(&dir)
            .args([
                "grep",
                "--no-textconv",
                "--no-color",
                "-n",
                "-z",
                "-I",
                "-F",
                "-e",
                query,
                revision.id(),
                "--",
            ])
            .stdout(Stdio::piped())
            .spawn()?;
        let mut exhausted = false;
        let result = (|| {
            let mut input = BufReader::new(child.stdout.take().unwrap().take(8_000_000));
            let mut files: Vec<rednib_core::Diff> = vec![];
            for _ in 0..10000 {
                check(stop)?;
                let mut take = |sep| -> io::Result<String> {
                    let mut bytes = vec![];
                    input.read_until(sep, &mut bytes)?;
                    if bytes.pop() != Some(sep) {
                        return Ok(String::new());
                    }
                    String::from_utf8(bytes).map_err(|_| io::Error::other("Non-UTF8 search result"))
                };
                let name = take(0)?;
                let Some((_, path)) = name.split_once(':') else {
                    exhausted = input.get_ref().limit() > 0;
                    break;
                };
                let Ok(number) = take(0)?.parse::<usize>() else {
                    break;
                };
                let text = take(b'\n')?;
                if !text.contains(query) {
                    continue;
                }
                if files.last().is_none_or(|f| f.path != path) {
                    files.push(rednib_core::Diff {
                        path: path.into(),
                        lines: vec![],
                    })
                }
                let lines = &mut files.last_mut().unwrap().lines;
                lines.push(rednib_core::source::SourceLine {
                    before: None,
                    after: Some(number),
                    hunk: number,
                    text,
                    peer: None,
                    aligned: lines.len(),
                });
            }
            Ok(files)
        })();
        // A bounded read can leave Git blocked on its output pipe. Only a
        // natural EOF gives us a meaningful grep exit status (1 = no hits).
        if !exhausted {
            let _ = child.kill();
        }
        let status = child.wait()?;
        if exhausted && !matches!(status.code(), Some(0 | 1)) {
            return Err(io::Error::other("Cached Git search failed"));
        }
        result
    }
    pub fn remember(&self, pins: &Pins) -> io::Result<()> {
        fs::create_dir_all(&self.root)?;
        let path = self.root.join(nonce());
        fs::write(&path, serde_json::to_vec(pins)?)?;
        fs::rename(path, self.root.join("last.json"))
    }
    pub fn last_pins(&self) -> io::Result<Pins> {
        let raw = fs::read(self.root.join("last.json"))
            .map_err(|_| io::Error::other("Open a hosted comparison first"))?;
        Ok(serde_json::from_slice(&raw)?)
    }
    pub fn status(&self) -> io::Result<String> {
        let dir = match self.current() {
            Ok(d) => d,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok("No cache".into()),
            Err(e) => return Err(e),
        };
        let pins: Pins = serde_json::from_slice(&fs::read(dir.join("pins.json"))?)?;
        let age = dir
            .join("pins.json")
            .metadata()?
            .modified()?
            .elapsed()
            .unwrap_or_default()
            .as_secs();
        let missing = output(&dir, &["rev-list", "--objects", "--all", "--missing=print"])?;
        let count = missing
            .split(|b| *b == b'\n')
            .filter(|l| l.starts_with(b"?"))
            .count();
        Ok(format!(
            "{} bytes / fetched {age}s ago / {} / {count} missing objects",
            independent(&dir.join("objects"))?,
            pins.label()
        ))
    }
    pub fn new(root: &Path, workspace: &str, login: &str, repo: &str) -> io::Result<Self> {
        if !crate::github::repository(repo)
            || !crate::github::name(login)
            || !crate::github::name(workspace)
        {
            return Err(io::Error::other("Invalid repository scope"));
        }
        Ok(Self {
            host: "github.com",
            root: root.join(workspace).join("git").join(login).join(repo),
            offline: root.join(workspace).join("offline").join(login).join(repo),
            repo: repo.into(),
        })
    }
    pub fn gitlab(root: &Path, workspace: &str, login: &str, repo: &str) -> io::Result<Self> {
        if !crate::gitlab::project(repo)
            || !crate::github::name(login)
            || !crate::github::name(workspace)
        {
            return Err(io::Error::other("Invalid GitLab project scope"));
        }
        // Neither colon can occur in a validated account or project component.
        let scope = PathBuf::from(format!("gitlab:{login}"))
            .join(repo)
            .join(":project");
        Ok(Self {
            host: "gitlab.com",
            root: root.join(workspace).join("git").join(&scope),
            offline: root.join(workspace).join("offline").join(scope),
            repo: repo.into(),
        })
    }
    pub fn is_gitlab(&self) -> bool {
        self.host == "gitlab.com"
    }
    pub fn host(&self) -> &'static str {
        self.host
    }
    pub(crate) fn lock(&self) -> io::Result<Mutation> {
        fs::create_dir_all(&self.root)?;
        let lock = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(self.root.join("mutation.lock"))?;
        lock.try_lock()
            .map_err(|_| io::Error::other("Repository busy; retry after transfer"))?;
        Ok(Mutation(lock))
    }
    pub fn current(&self) -> io::Result<PathBuf> {
        let id = fs::read_to_string(self.root.join("current"))?;
        if !id.starts_with("generation-") || id.contains('/') {
            return Err(io::Error::other("Invalid cache generation"));
        }
        Ok(self.root.join(id))
    }
    pub fn verify(&self, stop: &Stop) -> io::Result<u64> {
        Self::verify_at(&self.current()?, stop)
    }
    fn verify_at(dir: &Path, stop: &Stop) -> io::Result<u64> {
        let size = independent(&dir.join("objects"))?;
        let pins: Pins = serde_json::from_slice(&fs::read(dir.join("pins.json"))?)?;
        for (name, id) in refs(&pins) {
            let found = output(
                dir,
                &[
                    "rev-parse",
                    "--verify",
                    &format!("refs/rednib/{name}^{{commit}}"),
                ],
            )?;
            if found.strip_suffix(b"\n") != Some(id.id().as_bytes()) {
                return Err(io::Error::other("Pinned commit mismatch"));
            }
        }
        run(dir, &["fsck", "--full", "--no-dangling"], stop)?;
        Ok(size)
    }
    pub fn fetch(
        &self,
        pins: &Pins,
        ssh: bool,
        full: bool,
        confirmed: bool,
        stop: &Stop,
    ) -> io::Result<u64> {
        if !confirmed {
            return Err(io::Error::other(
                "Unknown transfer size; confirm possible full fallback",
            ));
        }
        self.stage(pins, &self.remote(ssh), full, stop)
    }
    fn remote(&self, ssh: bool) -> String {
        if ssh {
            format!("git@{}:{}.git", self.host, self.repo)
        } else {
            format!("https://{}/{}.git", self.host, self.repo)
        }
    }
    fn matches(&self, path: &Path) -> bool {
        if !path.join(".git").exists() {
            return false;
        }
        let Ok(remotes) = output(
            path,
            &[
                "config",
                "--local",
                "--no-includes",
                "--get-regexp",
                r"^remote\..*\.url$",
            ],
        ) else {
            return false;
        };
        String::from_utf8_lossy(&remotes).lines().any(|line| {
            let Some((_, url)) = line.split_once(' ') else {
                return false;
            };
            [
                format!("https://{}/", self.host),
                format!("git@{}:", self.host),
                format!("ssh://git@{}/", self.host),
            ]
            .iter()
            .any(|prefix| {
                url.strip_prefix(prefix).is_some_and(|r| {
                    r.trim_end_matches('/')
                        .trim_end_matches(".git")
                        .eq_ignore_ascii_case(&self.repo)
                })
            })
        })
    }
    pub fn discover(&self, root: &Path, depth: u8, stop: &Stop) -> io::Result<Vec<PathBuf>> {
        let mut pending = vec![(root.to_owned(), depth.min(8))];
        let mut found = vec![];
        while let Some((dir, level)) = pending.pop() {
            check(stop)?;
            if dir.join(".git").exists() {
                if self.matches(&dir) {
                    found.push(dir)
                }
                continue;
            }
            if level > 0 {
                for entry in fs::read_dir(dir)? {
                    let e = entry?;
                    if e.file_type()?.is_dir() {
                        pending.push((e.path(), level - 1))
                    }
                }
            }
        }
        Ok(found)
    }
    pub fn seed(&self, pins: &Pins, path: &Path, stop: &Stop) -> io::Result<u64> {
        let path = path.canonicalize()?;
        if !self.matches(&path) {
            return Err(io::Error::other(
                "Local mapping does not match repository host and path",
            ));
        }
        let url = reqwest::Url::from_directory_path(path)
            .map_err(|_| io::Error::other("Invalid seed path"))?;
        self.stage(pins, url.as_str(), true, stop)
    }
    fn stage(&self, pins: &Pins, remote: &str, full: bool, stop: &Stop) -> io::Result<u64> {
        let _lock = self.lock()?;
        check(stop)?;
        let id = nonce();
        let dir = self.root.join(format!("pending-{id}"));
        fs::create_dir(&dir)?;
        let result = (|| {
            run(&dir, &["init", "--bare", "--template="], stop)?;
            run(&dir, &["remote", "add", "origin", remote], stop)?;
            let specs = refs(pins).map(|(name, id)| format!("{}:refs/rednib/{name}", id.id()));
            let mut args = vec![
                "fetch",
                "--no-tags",
                "--no-recurse-submodules",
                "--no-write-fetch-head",
            ];
            if !full {
                args.push("--filter=blob:none")
            }
            args.push("origin");
            args.extend(specs.iter().map(String::as_str));
            run(&dir, &args, stop)?;
            fs::write(dir.join("pins.json"), serde_json::to_vec(pins)?)?;
            let size = Self::verify_at(&dir, stop)?;
            check(stop)?;
            let name = format!("generation-{id}");
            fs::rename(&dir, self.root.join(&name))?;
            let pointer = self.root.join(format!("switch-{id}"));
            fs::write(&pointer, name)?;
            fs::rename(pointer, self.root.join("current"))?;
            Ok(size)
        })();
        if result.is_err() {
            let _ = fs::remove_dir_all(dir);
        }
        result
    }
    pub fn history(&self, revision: &Commit) -> io::Result<String> {
        Ok(String::from_utf8_lossy(&output(
            &self.current()?,
            &["log", "--format=%H %s", revision.id(), "--"],
        )?)
        .into_owned())
    }
    pub fn read(&self, revision: &Commit, path: &str, limit: u64) -> io::Result<Vec<u8>> {
        let dir = self.current()?;
        let spec = format!("{}:{path}", revision.id());
        let size = output(&dir, &["cat-file", "-s", &spec])?;
        if String::from_utf8_lossy(&size)
            .trim()
            .parse::<u64>()
            .unwrap_or(u64::MAX)
            > limit
        {
            return Err(io::Error::other("Blob exceeds read limit"));
        }
        output(&dir, &["cat-file", "blob", &spec])
    }
}
fn refs(pins: &Pins) -> [(&'static str, &Commit); 3] {
    [
        ("head", &pins.head),
        ("target", &pins.target),
        ("base", &pins.base),
    ]
}
#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    pub(crate) fn fixture() -> (tempfile::TempDir, PathBuf, Store, Pins) {
        let root = tempfile::tempdir().unwrap();
        let dev = root.path().join("dev");
        fs::create_dir(&dev).unwrap();
        for args in [
            &["init", "--template="][..],
            &["config", "uploadpack.allowFilter", "true"],
        ] {
            output(&dev, args).unwrap();
        }
        fs::write(dev.join("file"), "original\n").unwrap();
        output(&dev, &["add", "file"]).unwrap();
        output(
            &dev,
            &[
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.org",
                "-c",
                "commit.gpgsign=false",
                "commit",
                "-m",
                "test",
            ],
        )
        .unwrap();
        let id = Commit::try_from(
            String::from_utf8(output(&dev, &["rev-parse", "HEAD"]).unwrap())
                .unwrap()
                .trim()
                .to_owned(),
        )
        .unwrap();
        let store = Store::new(root.path(), "work", "sam", "org/ui").unwrap();
        (
            root,
            dev,
            store,
            Pins {
                head: id.clone(),
                base: id.clone(),
                target: id,
            },
        )
    }
    #[test]
    fn gitlab_cache_requires_a_matching_remote_and_survives_clone_removal() {
        let (root, dev, github, pins) = fixture();
        let store = Store::gitlab(root.path(), "work", "sam", "org/ui").unwrap();
        assert!(Store::gitlab(root.path(), "work", "sam", "org/../ui").is_err());
        assert_ne!(store.root, github.root);
        assert_ne!(store.offline, github.offline);
        assert_eq!(store.remote(false), "https://gitlab.com/org/ui.git");
        let cancelled = Arc::new(AtomicBool::new(true));
        assert!(store.fetch(&pins, false, true, true, &cancelled).is_err());
        assert_eq!(github.remote(true), "git@github.com:org/ui.git");
        output(&dev, &["remote", "add", "origin", &github.remote(false)]).unwrap();
        assert!(!store.matches(&dev));
        output(&dev, &["remote", "set-url", "origin", &store.remote(true)]).unwrap();
        assert!(!github.matches(&dev));
        store.seed(&pins, &dev, &Stop::default()).unwrap();
        fs::remove_dir_all(dev).unwrap();
        assert_eq!(store.read(&pins.head, "file", 50).unwrap(), b"original\n");
    }
    #[test]
    fn retention_preserves_the_review_pin_only_in_its_workspace() {
        let (root, dev, work, pins) = fixture();
        output(
            &dev,
            &["remote", "add", "origin", "git@github.com:org/ui.git"],
        )
        .unwrap();
        let other = Store::new(root.path(), "other", "sam", "org/ui").unwrap();
        for store in [&work, &other] {
            store.seed(&pins, &dev, &Stop::default()).unwrap();
        }
        fs::remove_dir_all(dev).unwrap();
        let dir = root.path().join("work");
        let change = rednib_core::Change {
            id: 9,
            number: Some(42),
            project: "org/ui".into(),
            files: vec![rednib_core::Diff::parse(
                "file".into(),
                "@@ -0,0 +1 @@\n+original",
            )],
            comparison: Some(rednib_core::comparison::Comparison {
                pins: pins.clone(),
                files: vec![],
                truncated: false,
            }),
            ..Default::default()
        };
        let mut db = crate::sessions::Journal::open(&dir).unwrap();
        let review = db.start("github:7", &change, &Default::default()).unwrap();
        let later = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64
            + 31 * 86400;
        assert!(crate::storage::maintain(&dir, None, later, true).is_err());
        drop(db);
        crate::storage::maintain(&root.path().join("other"), None, later, true).unwrap();
        assert!(other.read(&pins.head, "file", 50).is_err());
        crate::storage::maintain(&dir, None, later, true).unwrap();
        assert_eq!(work.read(&pins.head, "file", 50).unwrap(), b"original\n");
        let db = crate::sessions::Journal::open(&dir).unwrap();
        assert_eq!(db.unfinished("github:7", &change).unwrap(), Some(review.id));
        for who in ["github:8", "gitlab:7"] {
            assert_eq!(db.unfinished(who, &change).unwrap(), None);
        }
    }
    #[test]
    fn seed_survives_deletion_and_leaves_dirty_index_alone() {
        let (_root, dev, store, pins) = fixture();
        let stop = Stop::default();
        assert!(store.seed(&pins, &dev, &stop).is_err());
        output(
            &dev,
            &["remote", "add", "origin", "git@github.com:org/ui.git"],
        )
        .unwrap();
        fs::write(dev.join("file"), "local").unwrap();
        output(&dev, &["add", "file"]).unwrap();
        let before = fs::read(dev.join(".git/index")).unwrap();
        assert_eq!(
            store.discover(dev.parent().unwrap(), 1, &stop).unwrap(),
            std::slice::from_ref(&dev)
        );
        store.seed(&pins, &dev, &stop).unwrap();
        assert_eq!(fs::read(dev.join(".git/index")).unwrap(), before);
        assert_eq!(fs::read(dev.join("file")).unwrap(), b"local");
        fs::remove_dir_all(dev).unwrap();
        store.verify(&stop).unwrap();
        assert_eq!(store.read(&pins.head, "file", 50).unwrap(), b"original\n");
        assert_eq!(
            store.search(&pins.head, "original", &stop).unwrap()[0].lines[0].after,
            Some(1)
        );
        assert!(
            store
                .search(&pins.head, "absent", &stop)
                .unwrap()
                .is_empty()
        );
        let missing = Commit::try_from("a".repeat(40)).unwrap();
        assert!(store.search(&missing, "original", &stop).is_err());
        stop.store(true, Ordering::Relaxed);
        assert!(store.search(&pins.head, "original", &stop).is_err());
    }
    #[test]
    fn inherited_descriptor_cannot_extend_a_finished_mutation() {
        let (_root, _dev, store, _) = fixture();
        let guard = store.lock().unwrap();
        let _inherited = guard.0.try_clone().unwrap();
        assert!(store.lock().is_err());
        drop(guard);
        assert!(store.lock().is_ok());
    }
    #[test]
    fn clean_and_dirty_detached_siblings() {
        let (_root, dev, store, pins) = fixture();
        let stop = Stop::default();
        store
            .stage(&pins, &format!("file://{}", dev.display()), true, &stop)
            .unwrap();
        let policy = crate::strategy::Fetch {
            editor: ["/bin/sh", "-c", r#"test "${1%:1}" -ef ./file"#, "editor"]
                .map(str::to_owned)
                .into(),
            ..Default::default()
        };
        let run = |s: &str| store.worktree(&policy, s, Some(&pins));
        let a = run("create").unwrap();
        let b = run("create").unwrap();
        assert_ne!(a, b);
        run(&format!("editor {a} file:1")).unwrap();
        assert!(run(&format!("remove {a}")).is_err());
        run(&format!("release {a}")).unwrap();
        fs::write(
            store.root.join("checkouts").join(&a).join("file"),
            "changed",
        )
        .unwrap();
        assert!(run(&format!("remove {a}")).is_err());
        let workspace = _root.path().join("work");
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64;
        let clean = |apply| crate::storage::maintain(&workspace, None, now + 90000, apply).unwrap();
        let preview = clean(false);
        assert!(preview.reclaim > 0);
        assert!(store.root.join("checkouts").join(&b).exists());
        assert_eq!(clean(true).reclaim, preview.reclaim);
        assert!(!store.root.join("checkouts").join(&b).exists());
        assert_eq!(
            fs::read(store.root.join("checkouts").join(&a).join("file")).unwrap(),
            b"changed"
        );
        assert!(crate::storage::purge(_root.path(), Some("work"), None, now, false, true).is_err());
        crate::storage::purge(_root.path(), None, None, now, true, true).unwrap();
        assert!(!store.root.exists());
        assert_eq!(fs::read(dev.join("file")).unwrap(), b"original\n");
    }
    #[test]
    fn repair_restores_only_matching_verified_generation() {
        let (_root, dev, store, pins) = fixture();
        let stop = Stop::default();
        let remote = format!("file://{}", dev.display());
        store.stage(&pins, &remote, true, &stop).unwrap();
        let old = store.current().unwrap();
        store.stage(&pins, &remote, true, &stop).unwrap();
        let damaged = store.current().unwrap();
        fs::remove_dir_all(damaged.join("objects/pack")).unwrap();
        assert!(store.verify(&stop).is_err());
        assert!(store.repair(&Arc::new(AtomicBool::new(true))).is_err());
        assert_eq!(store.current().unwrap(), damaged);
        fs::remove_dir_all(dev).unwrap();
        store.repair(&stop).unwrap();
        assert_eq!(store.current().unwrap(), old);
        assert_eq!(store.read(&pins.head, "file", 40).unwrap(), b"original\n");
    }
    #[test]
    fn only_verified_generations_become_current() {
        let (_root, dev, store, pins) = fixture();
        let stop = Stop::default();
        let remote = format!("file://{}", dev.display());
        store.stage(&pins, &remote, true, &stop).unwrap();
        let old = store.current().unwrap();
        let mut wrong = pins.clone();
        wrong.head = "a".repeat(40).try_into().unwrap();
        assert!(store.stage(&wrong, &remote, true, &stop).is_err());
        assert_eq!(store.current().unwrap(), old);
        assert!(
            store
                .stage(&pins, &remote, true, &Arc::new(AtomicBool::new(true)))
                .is_err()
        );
        assert_eq!(store.read(&pins.head, "file", 30).unwrap(), b"original\n");
        fs::write(old.join("objects/info/alternates"), "/absent").unwrap();
        assert!(store.verify(&stop).is_err());
    }
}
