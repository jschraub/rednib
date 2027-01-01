//! Disposable demo queue. Store targets and validated results, never a
//! reusable approval, private context, credential or executable command.
use super::results::Feed;
use rednib_core::{
    Change,
    comparison::Pins,
    context::Approval,
    findings::{Finding, Status},
};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Error},
    os::unix::fs::DirBuilderExt,
    path::Path,
};

#[derive(Serialize, Deserialize)]
struct Entry {
    #[serde(default)]
    completed_run: Option<u64>,
    #[serde(default)]
    patches: Option<Vec<String>>,
    project: String,
    id: u64,
    pins: Pins,
    queued: bool,
    findings: Vec<Finding>,
    covered: Vec<String>,
}
pub(super) fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
const RETENTION: u64 = 90 * 86400;
pub struct Recovery {
    _guard: crate::storage::Guard,
    db: rusqlite::Connection,
}
impl Recovery {
    pub fn open(root: &Path, label: &str) -> io::Result<Self> {
        let dir = root.join(format!(
            "demo-queue-{}",
            label
                .as_bytes()
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>()
        ));
        fs::DirBuilder::new()
            .mode(0o700)
            .recursive(true)
            .create(&dir)?;
        let guard = crate::storage::guard(&dir, true)?;
        let db = rusqlite::Connection::open(dir.join("queue.sqlite")).map_err(Error::other)?;
        db.busy_timeout(std::time::Duration::ZERO)
            .map_err(Error::other)?;
        db.execute_batch("CREATE TABLE IF NOT EXISTS pending(id INTEGER PRIMARY KEY CHECK(id=1),data TEXT NOT NULL)").map_err(Error::other)?;
        Ok(Self { _guard: guard, db })
    }
    pub fn save<'a>(
        &self,
        runs: &[Feed],
        queued: impl Iterator<Item = &'a Approval>,
    ) -> io::Result<()> {
        let mut entries: Vec<_> = queued
            .map(|a| {
                let (_, project, id) = a.target();
                Entry {
                    completed_run: None,
                    patches: Some(a.patch_paths().map(str::to_owned).collect()),
                    project: project.into(),
                    id,
                    pins: a.pins().clone(),
                    queued: true,
                    findings: vec![],
                    covered: vec![],
                }
            })
            .collect();
        for feed in runs {
            // A waiting replacement supersedes only another waiting intent.
            // Keep the last launched report behind it until launch or expiry.
            if !feed.interrupted_before_launch
                || !entries
                    .iter()
                    .any(|e| e.queued && e.project == feed.project && e.id == feed.id)
            {
                entries.push(Entry {
                    completed_run: matches!(feed.report.status, Status::Complete | Status::Empty)
                        .then_some(feed.started),
                    patches: Some(feed.patches.clone()),
                    project: feed.project.clone(),
                    id: feed.id,
                    pins: feed.report.pins.clone(),
                    queued: feed.interrupted_before_launch,
                    // Reviewer-promoted answers belong only in reviews.sqlite.
                    findings: feed
                        .report
                        .findings
                        .iter()
                        .filter(|f| f.category != "Saved answer")
                        .cloned()
                        .collect(),
                    covered: feed.report.covered.clone(),
                });
            }
        }
        self.db
            .execute(
                "INSERT OR REPLACE INTO pending VALUES(1,?)",
                [serde_json::to_string(&entries)?],
            )
            .map_err(Error::other)?;
        Ok(())
    }
    pub fn restore(&self, changes: &[Change]) -> io::Result<Vec<Feed>> {
        let json: String = self
            .db
            .query_row(
                "SELECT coalesce((SELECT data FROM pending WHERE id=1),'[]')",
                [],
                |row| row.get(0),
            )
            .map_err(Error::other)?;
        let mut entries: Vec<Entry> = serde_json::from_str(&json)?;
        let count = entries.len();
        let time = now();
        entries.retain(|e| {
            e.completed_run
                .is_none_or(|start| time.saturating_sub(start) < RETENTION)
        });
        if entries.len() != count {
            self.db
                .execute(
                    "UPDATE pending SET data=? WHERE id=1",
                    [serde_json::to_string(&entries)?],
                )
                .map_err(Error::other)?;
        }
        entries
            .into_iter()
            .map(|entry| {
                let change = changes
                    .iter()
                    .find(|c| c.project == entry.project && c.id == entry.id)
                    .and_then(crate::Demo::pinned)
                    .ok_or(Error::other("Missing demo target"))?;
                let preview = rednib_core::context::Preview::new(
                    "default",
                    &change,
                    &Default::default(),
                    &Default::default(),
                );
                let approval = preview.approve().map_err(Error::other)?;
                let mut feed = Feed::channel(&approval).0;
                if let Some(paths) = entry.patches {
                    feed.patches = paths;
                }
                if &entry.pins != approval.pins()
                    || feed.patches.iter().any(|p| approval.patch(p).is_none())
                    || feed
                        .patches
                        .iter()
                        .collect::<std::collections::HashSet<_>>()
                        .len()
                        != feed.patches.len()
                    || entry
                        .findings
                        .iter()
                        .any(|f| !feed.patches.contains(&f.path) || f.validate(&approval).is_err())
                    || entry.covered.iter().any(|p| !feed.patches.contains(p))
                {
                    return Err(Error::other("Cannot verify interrupted demo evidence"));
                }
                feed.report.findings = entry.findings;
                feed.report.covered = entry.covered;
                if let Some(start) = entry.completed_run {
                    if entry.queued || start > time {
                        return Err(Error::other("Invalid completion record"));
                    }
                    feed.started = start;
                    feed.report.status = if feed.report.findings.is_empty() {
                        Status::Empty
                    } else {
                        Status::Complete
                    };
                    return Ok(feed);
                }
                feed.report.status = Status::Incomplete;
                feed.interrupted_before_launch = entry.queued;
                let reason = if entry.queued {
                    "Interrupted before launch"
                } else {
                    "Interrupted review"
                };
                feed.report.limitations.push(format!(
                    "{reason} / A to review fresh context or discard interrupted review"
                ));
                Ok(feed)
            })
            .collect()
    }
}

#[test]
fn queued_intent_and_untrusted_evidence_are_never_replayed() {
    use rednib_app::Inbox;
    let root = tempfile::tempdir().unwrap();
    let changes = crate::Demo.changes();
    let source = crate::Demo::pinned(&changes[0]).unwrap();
    let preview = rednib_core::context::Preview::new(
        "default",
        &source,
        &Default::default(),
        &Default::default(),
    );
    let approval = preview.approve().unwrap();
    let mut feed = super::results::simulate(preview.approve().unwrap());
    feed.report = feed
        .updates
        .recv_timeout(std::time::Duration::from_secs(4))
        .unwrap();
    let db = Recovery::open(root.path(), "one").unwrap();
    db.save(std::slice::from_ref(&feed), std::iter::once(&approval))
        .unwrap();
    let queued = db.restore(&changes).unwrap();
    assert_eq!(queued.len(), 2);
    assert!(queued[0].report.limitations[0].contains("before launch"));
    assert!(queued[0].report.findings.is_empty());
    assert_eq!(queued[1].report.findings, feed.report.findings);
    db.save(&queued, std::iter::once(&approval)).unwrap();
    let again = db.restore(&changes).unwrap();
    assert_eq!(again.len(), 2);
    assert!(again[0].interrupted_before_launch);
    assert!(!again[1].interrupted_before_launch);
    assert_eq!(again[1].report.covered, feed.report.covered);
    assert!(
        Recovery::open(root.path(), "two")
            .unwrap()
            .restore(&changes)
            .unwrap()
            .is_empty()
    );
    db.save(std::slice::from_ref(&feed), std::iter::empty())
        .unwrap();
    let restored = db.restore(&changes).unwrap();
    assert!(restored[0].report.findings == feed.report.findings);
    assert_eq!(restored[0].report.status, Status::Incomplete);
    assert!(restored[0].updates.recv().is_err());
    db.db
        .execute(
            "UPDATE pending SET data=json_remove(data,'$[0].patches','$[0].completed_run')",
            [],
        )
        .unwrap();
    let legacy = db.restore(&changes).unwrap();
    assert_eq!(legacy[0].report.status, Status::Incomplete);
    assert_eq!(legacy[0].patches, feed.patches);
    feed.patches = feed.report.covered.clone();
    feed.report.status = Status::Complete;
    let save = |f: &Feed| {
        db.save(std::slice::from_ref(f), std::iter::empty())
            .unwrap()
    };
    save(&feed);
    let saved = db.restore(&changes).unwrap().remove(0);
    assert_eq!(saved.report.status, Status::Complete);
    assert_eq!(saved.report.findings, feed.report.findings);
    assert_eq!(saved.patches, feed.report.covered);
    assert_eq!(saved.started, feed.started);
    assert!(saved.updates.recv().is_err());
    db.save(std::slice::from_ref(&feed), std::iter::once(&approval))
        .unwrap();
    let both = db.restore(&changes).unwrap();
    db.save(&both, std::iter::empty()).unwrap();
    let both = db.restore(&changes).unwrap();
    assert_eq!(both.len(), 2);
    assert!(both[0].interrupted_before_launch);
    assert_eq!(both[1].report.status, Status::Complete);
    assert_eq!(both[1].started, feed.started);
    assert_eq!(both[1].patches, feed.patches);
    let mut answer = feed.report.findings[0].clone();
    answer.category = "Saved answer".into();
    answer.evidence = "Private answer".into();
    feed.report.findings.push(answer);
    save(&feed);
    assert_eq!(db.restore(&changes).unwrap()[0].report.findings.len(), 1);
    feed.report.findings.pop();
    feed.patches.clear();
    save(&feed);
    assert!(db.restore(&changes).is_err());
    feed.patches = feed.report.covered.clone();
    feed.started = u64::MAX;
    save(&feed);
    assert!(db.restore(&changes).is_err());
    feed.started = now();
    feed.report.findings[0].last = usize::MAX;
    save(&feed);
    assert!(db.restore(&changes).is_err());
    feed.report.findings.clear();
    feed.report.status = Status::Empty;
    save(&feed);
    assert_eq!(
        db.restore(&changes).unwrap()[0].report.status,
        Status::Empty
    );
    feed.started = now() - RETENTION;
    db.save(std::slice::from_ref(&feed), std::iter::once(&approval))
        .unwrap();
    let expired = db.restore(&changes).unwrap();
    assert_eq!(expired.len(), 1);
    assert!(expired[0].interrupted_before_launch);
    save(&feed);
    assert!(db.restore(&changes).unwrap().is_empty());
    let json: String = db
        .db
        .query_row("SELECT data FROM pending", [], |row| row.get(0))
        .unwrap();
    assert_eq!(json, "[]");
}
