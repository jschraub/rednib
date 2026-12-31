use crate::{
    github::Listing,
    repository::{Stop, Store},
};
use rednib_core::{
    comparison::{Commit, Comparison},
    inbox::Pull,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
    sync::atomic::Ordering,
};
#[derive(Serialize, Deserialize)]
pub struct Archive {
    #[serde(default)]
    pub discussion: Option<rednib_core::discussion::Discussion>,
    #[serde(default)]
    pub reviewer_id: u64,
    pub pull: Pull,
    pub diff: Comparison,
    pub trees: BTreeMap<String, Listing>,
    pub files: BTreeMap<String, BTreeMap<String, String>>,
    pub history: Option<String>,
    pub missing: Vec<String>,
}
impl Archive {
    pub fn search(
        &self,
        rev: &Commit,
        query: &str,
        stop: &Stop,
    ) -> io::Result<Vec<rednib_core::Diff>> {
        let paths = self
            .files
            .get(rev.id())
            .ok_or(io::Error::other("Head files unavailable offline"))?;
        let mut results = Vec::new();
        let mut remaining = 10000;
        for (path, text) in paths {
            if stop.load(Ordering::Relaxed) {
                return Err(io::Error::other("Cancelled"));
            }
            let mut lines = vec![];
            for (i, line) in text
                .lines()
                .enumerate()
                .filter(|(_, s)| s.contains(query))
                .take(remaining)
            {
                lines.push(rednib_core::source::SourceLine {
                    before: None,
                    after: Some(i + 1),
                    hunk: i + 1,
                    text: line.into(),
                    aligned: lines.len(),
                    peer: None,
                });
            }
            if !lines.is_empty() {
                remaining -= lines.len();
                results.push(rednib_core::Diff {
                    path: path.clone(),
                    lines,
                });
                if remaining == 0 {
                    break;
                }
            }
        }
        Ok(results)
    }
    pub fn new(pull: Pull, diff: Comparison) -> Self {
        Self {
            reviewer_id: 0,
            discussion: None,
            pull,
            diff,
            trees: Default::default(),
            files: Default::default(),
            history: None,
            missing: vec![],
        }
    }
    pub fn source(&self, rev: &Commit, path: &str) -> io::Result<Vec<u8>> {
        self.files
            .get(rev.id())
            .and_then(|m| m.get(path))
            .map(|text| text.as_bytes().to_vec())
            .ok_or(io::Error::other("File unavailable offline"))
    }
    pub fn coverage(&self) -> String {
        let count: usize = self.files.values().map(|t| t.len()).sum();
        format!(
            "{} / {count} files, {} trees, {} omissions / history {} / discussions, results, LFS and submodules unavailable",
            self.diff.coverage(),
            self.trees.len(),
            self.missing.len(),
            if self.history.is_some() {
                "retained"
            } else {
                "excluded"
            }
        )
    }
    pub fn retain(&self, store: &Store, stop: &Stop) -> io::Result<usize> {
        if self.pull.repo != store.repo || self.pull.revision != self.diff.pins.head.id() {
            return Err(io::Error::other("Offline repository or revision mismatch"));
        }
        let dir = store.archive_dir(self.pull.number);
        fs::create_dir_all(&dir)?;
        let lock = fs::File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(dir.join("save.lock"))?;
        lock.try_lock()
            .map_err(|_| io::Error::other("Offline save already running"))?;
        let bytes = serde_json::to_vec(self)?;
        let file = dir.join(format!("{}.json", self.diff.pins.head.id()));
        let temp = dir.join(format!("{}.tmp", crate::repository::nonce()));
        let result = (|| {
            fs::write(&temp, &bytes)?;
            if fs::read(&temp)? != bytes || stop.load(Ordering::Relaxed) {
                return Err(io::Error::other("Offline preparation interrupted"));
            }
            if file.exists() {
                let old = Self::load(&file)?;
                if old.discussion.is_some() && self.discussion.is_none()
                    || old.diff != self.diff
                    || old.reviewer_id != self.reviewer_id
                    || old.pull.id != self.pull.id
                    || old.pull.repo != self.pull.repo
                    || old.pull.number != self.pull.number
                    || old.files.iter().any(|(rev, paths)| {
                        paths.iter().any(|(path, text)| {
                            self.files.get(rev).and_then(|m| m.get(path)) != Some(text)
                        })
                    })
                    || old
                        .trees
                        .iter()
                        .any(|(k, tree)| self.trees.get(k) != Some(tree))
                    || old.history.is_some() && old.history != self.history
                {
                    return Err(io::Error::other(
                        "Earlier offline coverage protected; select all previously saved components",
                    ));
                }
            }
            fs::rename(&temp, &file)?;
            Ok(bytes.len())
        })();
        let _ = fs::remove_file(temp);
        result
    }
    fn load(file: &Path) -> io::Result<Self> {
        let archive: Self = serde_json::from_slice(&fs::read(file)?)?;
        if archive.pull.revision != archive.diff.pins.head.id() {
            return Err(io::Error::other("Offline revision mismatch"));
        }
        Ok(archive)
    }
    pub fn reopen(store: &Store, number: u64, head: &Commit) -> io::Result<Self> {
        let archive = Self::load(
            &store
                .archive_dir(number)
                .join(format!("{}.json", head.id())),
        )?;
        if archive.pull.number != number
            || archive.pull.repo != store.repo
            || archive.diff.pins.head != *head
        {
            return Err(io::Error::other("Offline identity mismatch"));
        }
        Ok(archive)
    }
}
impl Store {
    pub fn archive_dir(&self, number: u64) -> PathBuf {
        self.offline.join(number.to_string())
    }
}
#[test]
fn offline_reads_survive_cache_removal() {
    use rednib_core::comparison::Pins;
    let home = tempfile::tempdir().unwrap();
    let store = Store::new(home.path(), "w", "sam", "org/ui").unwrap();
    let head: Commit = "a".repeat(40).try_into().unwrap();
    let pins = Pins {
        head: head.clone(),
        base: head.clone(),
        target: head.clone(),
    };
    let mut archive = Archive::new(
        Pull {
            repo: "org/ui".into(),
            revision: head.id().into(),
            number: 4,
            ..Default::default()
        },
        Comparison {
            pins,
            files: vec![],
            truncated: false,
        },
    );
    archive
        .files
        .entry(head.id().into())
        .or_default()
        .insert("src/a".into(), "pinned".into());
    store.remember(&archive.diff.pins).unwrap();
    archive.retain(&store, &Stop::default()).unwrap();
    archive
        .files
        .get_mut(head.id())
        .unwrap()
        .insert("src/a".into(), String::new());
    assert!(archive.retain(&store, &Stop::default()).is_err());
    archive
        .files
        .get_mut(head.id())
        .unwrap()
        .insert("src/a".into(), "pinned".into());
    archive.reviewer_id = 7;
    assert!(archive.retain(&store, &Stop::default()).is_err());
    fs::remove_dir_all(home.path().join("w/git")).unwrap();
    let saved = Archive::reopen(&store, 4, &head).unwrap();
    assert_eq!(saved.source(&head, "src/a").unwrap(), b"pinned");
    assert_eq!(
        saved.search(&head, "pinned", &Stop::default()).unwrap()[0].path,
        "src/a"
    );
    assert!(saved.source(&head, "src/b").is_err());
}
