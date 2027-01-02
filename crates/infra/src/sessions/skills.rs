use super::*;
use rednib_core::skills::{Action, List};

fn load(db: &Connection, reviewer: &str) -> io::Result<(i64, List)> {
    if reviewer.trim().is_empty() {
        return Err(Error::other("Select a reviewer"));
    }
    let row: Option<(i64, String)> = db
        .query_row(
            "SELECT version,items FROM skill_recommendations WHERE reviewer=?",
            [reviewer],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(Error::other)?;
    match row {
        Some((version, text)) => Ok((version, serde_json::from_str(&text)?)),
        None => Ok(Default::default()),
    }
}
impl Journal {
    pub fn personal_guidance(
        &self,
        owner: &str,
        project: &str,
        settings: &rednib_core::criteria::Review,
    ) -> Result<Vec<String>, String> {
        let (_, list) = self.recommendations(owner).map_err(|e| e.to_string())?;
        Ok(list
            .guidance(project, settings.skills.as_deref().unwrap_or_default())
            .into_iter()
            .map(str::to_owned)
            .collect())
    }
    pub fn skill_reviews(&self, reviewer: &str, project: &str) -> io::Result<Vec<(i64, i64)>> {
        self.db.prepare("SELECT id,version FROM reviews WHERE reviewer=? AND repo=? AND state IN ('open','paused','completed') ORDER BY id DESC")
            .and_then(|mut query|query.query_map(params![reviewer,project],|r|Ok((r.get(0)?,r.get(1)?)))?.collect())
            .map_err(Error::other)
    }
    pub fn recommendation_owners(&self) -> io::Result<Vec<String>> {
        self.db
            .prepare("SELECT reviewer FROM skill_recommendations ORDER BY reviewer")
            .and_then(|mut query| query.query_map([], |r| r.get(0))?.collect())
            .map_err(Error::other)
    }
    pub fn recommendations(&self, reviewer: &str) -> io::Result<(i64, List)> {
        load(&self.db, reviewer)
    }
    pub fn change_recommendations(
        &mut self,
        reviewer: &str,
        shown: i64,
        action: Action,
    ) -> io::Result<(i64, List)> {
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(Error::other)?;
        let (version, mut list) = load(&tx, reviewer)?;
        if version != shown {
            return Err(Error::other(
                "Recommendations changed / refresh before applying your edit",
            ));
        }
        if let Action::Suggest {
            reviews,
            repository,
            ..
        } = &action
        {
            for review in reviews {
                let valid: bool = tx
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM reviews
                     WHERE id=?1 AND reviewer=?2 AND (?3 IS NULL OR repo=?3) AND state IN ('open','paused','completed'))",
                    params![review, reviewer, repository],
                    |r| r.get(0),
                )
                .map_err(Error::other)?;
                if !valid {
                    return Err(Error::other("Review outside selected scope"));
                }
            }
        }
        list.apply(action).map_err(Error::other)?;
        let next = version
            .checked_add(1)
            .ok_or_else(|| Error::other("Recommendation version exhausted"))?;
        tx.execute(
            "INSERT INTO skill_recommendations(reviewer,version,items) VALUES(?,?,?)
             ON CONFLICT(reviewer) DO UPDATE SET version=excluded.version,items=excluded.items",
            params![reviewer, next, encode(&list)?],
        )
        .map_err(Error::other)?;
        tx.commit().map_err(Error::other)?;
        Ok((next, list))
    }
}

#[test]
fn decisions_survive_reopen_and_stale_edits_do_not_overwrite_them() {
    use rednib_core::skills::Decision;
    let dir = tempfile::tempdir().unwrap();
    let mut a = Journal::shared(dir.path()).unwrap();
    let mut b = Journal::shared(dir.path()).unwrap();
    let owner = "github:7";
    assert!(a.recommendations("").is_err());
    use rednib_app::Inbox;
    let source = crate::Demo::pinned(&crate::Demo.changes()[0]).unwrap();
    let review = a.start(owner, &source, &Default::default()).unwrap().id;
    let suggest = || Action::Suggest {
        reviews: vec![review],
        repository: Some(source.project.clone()),
        wording: "Test truncated records".into(),
        reason: "Parser review".into(),
    };
    assert!(b.change_recommendations("gitlab:7", 0, suggest()).is_err());
    let (v, _) = a.change_recommendations(owner, 0, suggest()).unwrap();
    assert!(
        a.change_recommendations(owner, v, Action::Edit(0, "".into()))
            .is_err()
    );
    let expected = a
        .change_recommendations(owner, v, Action::Decide(0, Decision::Approved))
        .unwrap();
    assert!(
        b.change_recommendations(owner, v, Action::Edit(0, "Stale".into()))
            .is_err()
    );
    b.db.execute_batch(
        "CREATE TEMP TRIGGER interrupt_apply AFTER UPDATE ON skill_recommendations
        BEGIN SELECT RAISE(ABORT, 'interrupted'); END;",
    )
    .unwrap();
    assert!(
        b.change_recommendations(owner, expected.0, Action::Apply(0, None))
            .is_err()
    );
    assert_eq!(a.recommendations(owner).unwrap(), expected);
    drop(a);
    drop(b);
    let mut db = Journal::open(dir.path()).unwrap();
    assert_eq!(db.recommendations(owner).unwrap(), expected);
    assert!(db.recommendations("gitlab:7").unwrap().1.items().is_empty());
    db.db
        .execute("UPDATE skill_recommendations SET version=?", [i64::MAX])
        .unwrap();
    assert!(
        db.change_recommendations(owner, i64::MAX, suggest())
            .is_err()
    );
}
