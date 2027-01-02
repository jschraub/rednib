//! Read only the latest local round for each visible member without claiming a review.
use super::*;
use std::collections::BTreeMap;

pub struct Round {
    pub state: String,
    pub head: Option<String>,
    pub target: Option<String>,
    pub branch: String,
    pub threads: Option<u32>,
    pub findings: Option<u32>,
}

pub fn rounds(
    dir: &Path,
    reviewer: &str,
    repo: &str,
    ids: &[u64],
) -> io::Result<BTreeMap<String, Round>> {
    use rusqlite::OpenFlags as Flags;
    let path = dir.join("reviews.sqlite");
    if !path.try_exists()? {
        return Ok(BTreeMap::new());
    }
    // SQLite NOFOLLOW checks every path component. Resolve directory aliases
    // such as macOS /var, while leaving the database itself unresolved.
    let db = Connection::open_with_flags(
        dir.canonicalize()?.join("reviews.sqlite"),
        Flags::SQLITE_OPEN_READ_ONLY | Flags::SQLITE_OPEN_NOFOLLOW,
    )
    .map_err(Error::other)?;
    db.busy_timeout(Duration::ZERO).map_err(Error::other)?;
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
