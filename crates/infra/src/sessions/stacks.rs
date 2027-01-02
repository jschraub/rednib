//! Read only the latest local round for each visible member without claiming a review.
use super::*;
use std::collections::BTreeMap;

impl Journal {
    /// A local snapshot for display. Never build a dispatch plan from peer data.
    pub fn submission_status(
        &self,
        reviewer: &str,
        p: &rednib_core::inbox::Pull,
    ) -> io::Result<String> {
        let snapshot = self.db.unchecked_transaction().map_err(Error::other)?;
        let row: Option<(i64,String)> = snapshot.query_row(
            "SELECT id,state FROM reviews WHERE reviewer=? AND repo=? AND proposal=? AND state IN ('open','paused','completed') ORDER BY id DESC LIMIT 1",
            params![reviewer,p.repo,p.id.to_string()], |r| Ok((r.get(0)?,r.get(1)?))).optional().map_err(Error::other)?;
        let Some((id, state)) = row else {
            return Ok("No local review".into());
        };
        let session = self.load(id)?;
        let source = &session.source;
        if source.number != Some(p.number)
            || source.target != p.target
            || p.outcome.is_some()
            || source.comparison.as_ref().is_none_or(|d| {
                d.pins.head.id() != p.revision
                    || d.pins.target.id() != p.target_revision
                    || (!p.base_revision.is_empty() && d.pins.base.id() != p.base_revision)
            })
        {
            return Ok("Changed or closed / inspect member".into());
        }
        let w = &session.work;
        let sel = &w.selection;
        let items: Vec<_> = w
            .items
            .iter()
            .enumerate()
            .filter_map(|(i, item)| sel.includes(w, i + 1, item).then_some(i + 1))
            .collect();
        let published = w
            .records
            .iter()
            .filter(|r| r.outcome.published_id().is_some())
            .count();
        let verify = w.records.iter().filter(|r| r.needs_check()).count();
        Ok(format!(
            "{state} / {} / selected {items:?} / blockers {:?}{} / {published} published / {verify} to verify",
            sel.verdict.as_ref().map_or("No verdict", |v| v.event()),
            sel.blocking,
            if sel.acknowledged {
                " acknowledged"
            } else {
                ""
            }
        ))
    }
}

pub struct Round {
    pub state: String,
    pub head: Option<String>,
    pub target: Option<String>,
    pub branch: String,
    pub threads: Option<u32>,
    pub findings: Option<u32>,
}

fn reader(dir: &Path) -> io::Result<Option<Connection>> {
    use rusqlite::OpenFlags as Flags;
    if !dir.join("reviews.sqlite").try_exists()? {
        return Ok(None);
    }
    // Resolve directory aliases such as macOS /var, never the database itself.
    let db = Connection::open_with_flags(
        dir.canonicalize()?.join("reviews.sqlite"),
        Flags::SQLITE_OPEN_READ_ONLY | Flags::SQLITE_OPEN_NOFOLLOW,
    )
    .map_err(Error::other)?;
    db.busy_timeout(Duration::ZERO).map_err(Error::other)?;
    Ok(Some(db))
}

pub fn completed_head(
    dir: &Path,
    reviewer: &str,
    pull: &rednib_core::inbox::Pull,
) -> io::Result<Option<rednib_core::comparison::Commit>> {
    let Some(db) = reader(dir)? else {
        return Ok(None);
    };
    let head: Option<String> = db
        .query_row(
            "SELECT json_extract(source,'$.comparison.pins.head') FROM reviews
         WHERE reviewer=? AND repo=? AND proposal=? AND state='completed'
         AND CAST(json_extract(source,'$.number') AS TEXT)=? ORDER BY id DESC LIMIT 1",
            params![
                reviewer,
                pull.repo,
                pull.id.to_string(),
                pull.number.to_string()
            ],
            |row| row.get(0),
        )
        .optional()
        .map_err(Error::other)?;
    head.map(|id| id.try_into().map_err(Error::other))
        .transpose()
}

pub fn rounds(
    dir: &Path,
    reviewer: &str,
    repo: &str,
    ids: &[u64],
) -> io::Result<BTreeMap<String, Round>> {
    let Some(db) = reader(dir)? else {
        return Ok(BTreeMap::new());
    };
    let mut query=db.prepare("SELECT proposal,state,json_extract(source,'$.comparison.pins.head'),
        json_extract(source,'$.comparison.pins.target'),coalesce(json_extract(source,'$.target'),''),
        json_array_length(work,'$.discussion.threads'),json_array_length(work,'$.agent_report.findings')
        FROM reviews WHERE id IN (SELECT max(id) FROM reviews
        WHERE reviewer=? AND repo=? AND state IN ('open','paused','completed')
        AND proposal IN (SELECT value FROM json_each(?)) GROUP BY proposal)").map_err(Error::other)?;
    let keys: Vec<_> = ids.iter().map(u64::to_string).collect();
    query
        .query_map(params![reviewer, repo, encode(&keys)?], |r| {
            Ok((
                r.get(0)?,
                Round {
                    state: r.get(1)?,
                    head: r.get(2)?,
                    target: r.get(3)?,
                    branch: r.get(4)?,
                    threads: r.get(5)?,
                    findings: r.get(6)?,
                },
            ))
        })
        .map_err(Error::other)?
        .collect::<Result<_, _>>()
        .map_err(Error::other)
}

#[test]
fn read_only_progress_tracks_rounds_and_accounts() {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path();
    let read = |who, ids: &[u64]| rounds(dir, who, "org/ui", ids).unwrap();
    assert!(read("github:7", &[9]).is_empty());
    assert!(
        completed_head(dir, "github:7", &Default::default())
            .unwrap()
            .is_none()
    );
    assert!(!dir.join("reviews.sqlite").exists());
    let mut db = Journal::open(dir).unwrap();
    let mut row = super::tests::fixture();
    let sha = |c: &str| c.repeat(40).try_into().unwrap();
    row.comparison = Some(rednib_core::comparison::Comparison {
        pins: rednib_core::comparison::Pins {
            head: sha("a"),
            target: sha("b"),
            base: sha("c"),
        },
        files: vec![],
        truncated: false,
    });
    let mut session = db.start("github:7", &row, &Review::default()).unwrap();
    use rednib_core::{
        annotation::{Destination, Item, Location},
        publication::{Action, Operation, Outcome, Record, Verdict},
    };
    let mut pull = rednib_core::inbox::Pull {
        id: row.id,
        repo: row.project.clone(),
        number: row.number.unwrap(),
        target: row.target.clone(),
        revision: "a".repeat(40),
        target_revision: "b".repeat(40),
        base_revision: "c".repeat(40),
        ..Default::default()
    };
    assert_eq!(
        db.submission_status("github:8", &pull).unwrap(),
        "No local review"
    );
    assert!(
        db.submission_status("github:7", &pull)
            .unwrap()
            .contains("No verdict")
    );
    let work = &mut session.work;
    work.selection.verdict = Some(Verdict::Approve);
    work.selection.blocking.insert(2);
    work.selection.acknowledged = true;
    for destination in [
        Destination::Note,
        Destination::Comment,
        Destination::Comment,
    ] {
        work.items.push(Item {
            destination,
            text: "PRIVATE".into(),
            original: Location::capture(&row, &Review::default(), "file").unwrap(),
            link: None,
            replacement: None,
            copied_from: None,
            placement: None,
        });
    }
    work.selection.excluded.insert(3);
    for outcome in [Outcome::Published("ok".into()), Outcome::Uncertain] {
        work.records.push(Record {
            outcome,
            action: Action {
                items: vec![],
                op: Operation::Review {
                    verdict: None,
                    comments: vec![],
                    summary: "PRIVATE".into(),
                },
            },
            prior: vec![],
            started: 1,
            head: pull.revision.clone(),
            reviewer: 7,
            node: "pr".into(),
        });
    }
    db.save(&mut session).unwrap();
    let summary = db.submission_status("github:7", &pull).unwrap();
    assert_eq!(
        summary,
        "open / APPROVE / selected [2] / blockers {2} acknowledged / 1 published / 1 to verify"
    );
    pull.base_revision = "e".repeat(40);
    assert!(
        db.submission_status("github:7", &pull)
            .unwrap()
            .contains("Changed")
    );
    assert!(read("github:8", &[9]).is_empty());
    assert!(read("github:7", &[42]).is_empty());
    let first = read("github:7", &[9]);
    assert_eq!(first["9"].state, "open");
    assert_eq!(first["9"].head, Some("a".repeat(40)));
    assert_eq!(first["9"].target, Some("b".repeat(40)));
    assert_eq!(first["9"].threads, None);
    db.finish(&mut session, false).unwrap();
    assert_eq!(read("github:7", &[9])["9"].state, "completed");
    let mut next = db.start("github:7", &row, &Review::default()).unwrap();
    assert_eq!(
        completed_head(dir, "github:7", &pull)
            .unwrap()
            .unwrap()
            .id(),
        pull.revision
    );
    assert!(completed_head(dir, "github:8", &pull).unwrap().is_none());
    pull.number += 1;
    assert!(completed_head(dir, "github:7", &pull).unwrap().is_none());
    assert_eq!(read("github:7", &[9])["9"].state, "open");
    db.finish(&mut next, true).unwrap();
    assert_eq!(read("github:7", &[9])["9"].state, "completed");
    drop(db);
    let other = tempfile::tempdir().unwrap();
    let alias = other.path().join("var");
    std::os::unix::fs::symlink(dir, &alias).unwrap();
    assert_eq!(
        rounds(&alias, "github:7", "org/ui", &[9]).unwrap()["9"].state,
        "completed"
    );
    std::os::unix::fs::symlink(
        dir.join("reviews.sqlite"),
        other.path().join("reviews.sqlite"),
    )
    .unwrap();
    assert!(rounds(other.path(), "github:7", "org/ui", &[9]).is_err());
}
