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
    project: String,
    id: u64,
    pins: Pins,
    queued: bool,
    findings: Vec<Finding>,
    covered: Vec<String>,
}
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
            if matches!(feed.report.status, Status::Running | Status::Incomplete)
                && !entries
                    .iter()
                    .any(|e| e.project == feed.project && e.id == feed.id)
            {
                entries.push(Entry {
                    project: feed.project.clone(),
                    id: feed.id,
                    pins: feed.report.pins.clone(),
                    queued: false,
                    findings: feed.report.findings.clone(),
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
        let entries: Vec<Entry> = serde_json::from_str(&json)?;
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
                if &entry.pins != approval.pins()
                    || entry
                        .findings
                        .iter()
                        .any(|f| f.validate(&approval).is_err())
                    || entry.covered.iter().any(|p| approval.patch(p).is_none())
                {
                    return Err(Error::other("Cannot verify interrupted demo evidence"));
                }
                let mut feed = Feed::channel(&approval).0;
                feed.report.findings = entry.findings;
                feed.report.covered = entry.covered;
                feed.report.status = Status::Incomplete;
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
    assert_eq!(queued.len(), 1);
    assert!(queued[0].report.limitations[0].contains("before launch"));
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
    feed.report.findings[0].last = usize::MAX;
    db.save(&[feed], std::iter::empty()).unwrap();
    assert!(db.restore(&changes).is_err());
}
