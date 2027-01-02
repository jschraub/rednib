use rednib_core::{
    Change, Review,
    session::{Session, Work},
};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
mod skills;
pub mod stacks;
use std::{
    io::{self, Error},
    os::unix::fs::DirBuilderExt,
    path::Path,
    time::Duration,
};
pub struct Journal {
    suspended: bool,
    submitter: String,
    shared: bool,
    dir: std::path::PathBuf,
    db: Connection,
    _usage: crate::storage::Guard,
    owner: String,
    lease: Option<(i64, i64)>,
}
fn encode<T: serde::Serialize>(v: &T) -> io::Result<String> {
    Ok(serde_json::to_string(v)?)
}
impl Journal {
    pub fn shared(dir: &Path) -> io::Result<Self> {
        let mut db = Self::open(dir)?;
        db.shared = true;
        Ok(db)
    }
    pub fn revision(&self, id: i64) -> io::Result<i64> {
        self.db
            .query_row("SELECT version FROM reviews WHERE id=?", [id], |r| r.get(0))
            .map_err(Error::other)
    }
    pub fn closed_label(&self, id: i64) -> io::Result<Option<&'static str>> {
        self.db
            .query_row("SELECT state FROM reviews WHERE id=?", [id], |r| {
                Ok(match r.get::<_, String>(0)?.as_str() {
                    "completed" => Some("Completed"),
                    "discarded" => Some("Discarded"),
                    _ => None,
                })
            })
            .map_err(Error::other)
    }
    pub fn observe(&mut self, id: i64) -> io::Result<(i64, Option<&'static str>)> {
        let (version,state,generation,submitting):(i64,String,i64,bool)=self.db.query_row(
            "SELECT version,state,generation,submitting FROM reviews JOIN writers USING(id) WHERE id=?",
            [id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).map_err(Error::other)?;
        let status = match state.as_str() {
            "completed" => Some("Review completed / read-only"),
            "discarded" => Some("Review discarded / read-only"),
            _ if submitting => Some("Submission in progress / read-only"),
            _ if self.lease.is_some_and(|lease| lease != (id, generation)) => {
                Some("Ownership transferred / read-only")
            }
            _ => None,
        };
        self.suspended = submitting;
        if status.is_some() && !submitting {
            self.lease = None
        }
        Ok((version, status))
    }
    pub fn latest_open(&self) -> io::Result<Option<i64>> {
        self.last_review(None)
    }
    pub fn remember_open(&self, id: i64) -> io::Result<()> {
        self.db
            .execute(
                "INSERT OR REPLACE INTO review_visits(review_id) VALUES(?)",
                [id],
            )
            .map_err(Error::other)?;
        Ok(())
    }
    pub fn last_review(&self, reviewer: Option<&str>) -> io::Result<Option<i64>> {
        self.db
            .query_row(
                "SELECT id FROM reviews LEFT JOIN review_visits ON reviews.id=review_visits.review_id
                 WHERE state='open' AND (?1 IS NULL OR reviewer=?1)
                 ORDER BY visit DESC, updated DESC,id DESC LIMIT 1",
                [reviewer],
                |r| r.get(0),
            )
            .optional()
            .map_err(Error::other)
    }
    pub fn finish(&mut self, s: &mut Session, discard: bool) -> io::Result<()> {
        crate::backup::compatible(&self.db)?;
        let (_, g) = self
            .lease
            .filter(|(id, _)| *id == s.id)
            .ok_or(Error::other("Read-only"))?;
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(Error::other)?;
        let n=tx.execute("UPDATE reviews SET state=?,work=?,version=version+1,updated=unixepoch() WHERE id=? AND version=? AND state IN ('open','paused') AND EXISTS(SELECT 1 FROM writers WHERE id=reviews.id AND owner=? AND generation=? AND expires>unixepoch() AND submitting=0)",params![if discard{"discarded"}else{"completed"},encode(&s.work)?,s.id,s.version,self.owner,g]).map_err(Error::other)?;
        if n != 1 {
            return Err(Error::other("Ownership or session changed"));
        }
        tx.execute("UPDATE writers SET expires=0 WHERE id=?", [s.id])
            .map_err(Error::other)?;
        tx.commit().map_err(Error::other)?;
        s.version += 1;
        self.lease = None;
        Ok(())
    }
    pub fn recover(&mut self, id: i64) -> io::Result<()> {
        crate::backup::compatible(&self.db)?;
        let n=self.db.execute("UPDATE reviews SET state='paused',version=version+1,updated=unixepoch() WHERE id=? AND state='discarded' AND NOT EXISTS(SELECT 1 FROM writers WHERE id=reviews.id AND (submitting=1 OR expires>unixepoch()))",[id]).map_err(|_|Error::other("An unfinished review already exists or storage is busy"))?;
        if n != 1 {
            return Err(Error::other("No recoverable discarded review"));
        }
        Ok(())
    }
    pub fn unfinished(&self, reviewer: &str, c: &Change) -> io::Result<Option<i64>> {
        self.db.query_row("SELECT id FROM reviews WHERE reviewer=? AND repo=? AND proposal=? AND state IN ('open','paused')",params![reviewer,c.project,c.id.to_string()],|r|r.get(0)).optional().map_err(Error::other)
    }
    pub fn stack_note(
        &self,
        reviewer: &str,
        repo: &str,
        stack: u64,
        id: i64,
        index: usize,
    ) -> io::Result<String> {
        use rednib_core::{annotation::Destination, reconcile::Placement};
        let work: Option<String> = self.db.query_row(
            "SELECT work FROM reviews WHERE id=? AND reviewer=? AND repo=? AND state IN ('open','paused')",
            params![id,reviewer,repo], |r| r.get(0)).optional().map_err(Error::other)?;
        let missing =
            || Error::other("Choose a saved stack note from an open review in this stack");
        let work: Work = serde_json::from_str(&work.ok_or_else(missing)?).map_err(Error::other)?;
        let item = work
            .items
            .get(index)
            .filter(|item| {
                item.destination == Destination::Note
                    && item.placement == Some(Placement::Stack(stack))
                    && !work.unfinished.iter().any(|(slot, _)| *slot == Some(index))
            })
            .ok_or_else(missing)?;
        Ok(item.text.clone())
    }
    pub fn gitlab_review(&self, id: i64) -> io::Result<bool> {
        self.db
            .query_row(
                "SELECT reviewer GLOB 'gitlab:*' FROM reviews WHERE id=?",
                [id],
                |row| row.get(0),
            )
            .map_err(Error::other)
    }
    pub fn tabs(
        &self,
        active: Option<i64>,
        reviewer: Option<&str>,
    ) -> io::Result<Vec<(i64, String)>> {
        let mut q=self.db.prepare("SELECT id, repo || CASE WHEN reviewer GLOB 'gitlab:*' THEN ' !' ELSE ' #' END || json_extract(source,'$.number')
            || CASE WHEN json_type(work,'$.conflicts')='object' THEN '  (conflict)'
                    WHEN json_array_length(work,'$.unfinished')>0 THEN '  (unfinished)'
                    WHEN json_array_length(work,'$.items')>0 THEN '  (saved)' ELSE '' END
            || CASE WHEN state='paused' THEN '  (paused)' ELSE '' END
            ,coalesce(json_extract(source,'$.title'),''),
            CASE WHEN json_type(work,'$.agent_report')='object' THEN
              json_object('agent_report',json_extract(work,'$.agent_report'),
                          'assessments',json_extract(work,'$.assessments')) END
            FROM reviews WHERE state IN ('open','paused')
            AND reviewer=CASE WHEN ?1 IS NULL THEN ?2 ELSE (SELECT reviewer FROM reviews WHERE id=?1) END
            ORDER BY coalesce(json_extract(work,'$.tab'),0),id").map_err(Error::other)?;
        let mut rows = q.query(params![active, reviewer]).map_err(Error::other)?;
        let mut tabs = vec![];
        while let Some(r) = rows.next().map_err(Error::other)? {
            let mut label: String = r.get(1).map_err(Error::other)?;
            if let Some(json) = r.get::<_, Option<String>>(3).map_err(Error::other)? {
                let work: Work = serde_json::from_str(&json)?;
                let report = work.agent_report.unwrap();
                let decisions = work.assessments.at(&report.pins);
                let count = report
                    .findings
                    .iter()
                    .filter(|f| decisions.is_none_or(|d| d.get(f).outstanding()))
                    .count();
                if count > 0 {
                    label.push_str(&format!("  {count} to assess"));
                }
            }
            let title: String = r.get(2).map_err(Error::other)?;
            tabs.push((r.get(0).map_err(Error::other)?, format!("{label}  {title}")));
        }
        Ok(tabs)
    }
    pub fn open(dir: &Path) -> io::Result<Self> {
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)?;
        let usage = crate::storage::guard(dir, false)?;
        crate::backup::ready(dir)?;
        let path = dir.join("reviews.sqlite");
        if path.is_symlink() {
            return Err(Error::other("Unsafe review database path"));
        }
        let mut db = Connection::open(path).map_err(Error::other)?;
        db.busy_timeout(Duration::from_millis(40))
            .map_err(Error::other)?;
        crate::backup::compatible(&db)?;
        db.execute_batch(
            "PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL; PRAGMA trusted_schema=OFF;",
        )
        .map_err(Error::other)?;
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(Error::other)?;
        if crate::backup::compatible(&tx)? == 0 {
            tx.execute_batch("
    CREATE TABLE IF NOT EXISTS reviews(id INTEGER PRIMARY KEY AUTOINCREMENT, reviewer TEXT NOT NULL, repo TEXT NOT NULL, proposal TEXT NOT NULL, source TEXT NOT NULL, work TEXT NOT NULL, version INTEGER NOT NULL DEFAULT 1, state TEXT NOT NULL DEFAULT 'open', updated INTEGER NOT NULL DEFAULT(unixepoch()));
    CREATE UNIQUE INDEX IF NOT EXISTS unfinished ON reviews(reviewer,repo,proposal) WHERE state IN ('open','paused');").map_err(Error::other)?;
            tx.execute_batch("CREATE TABLE IF NOT EXISTS writers(id INTEGER PRIMARY KEY, owner TEXT, generation INTEGER NOT NULL, expires INTEGER, submitting INTEGER NOT NULL DEFAULT 0); PRAGMA user_version=1;").map_err(Error::other)?;
        }
        tx.execute_batch("CREATE TABLE IF NOT EXISTS review_visits(visit INTEGER PRIMARY KEY,review_id INTEGER UNIQUE NOT NULL REFERENCES reviews(id) ON DELETE CASCADE);").map_err(Error::other)?;
        tx.execute_batch("CREATE TABLE IF NOT EXISTS skill_recommendations(reviewer TEXT PRIMARY KEY, version INTEGER NOT NULL, items TEXT NOT NULL);").map_err(Error::other)?;
        tx.prepare(
            "SELECT id,reviewer,repo,proposal,source,work,version,state,updated FROM reviews",
        )
        .map_err(Error::other)?;
        tx.commit().map_err(Error::other)?;
        Ok(Self {
            suspended: false,
            submitter: crate::repository::nonce(),
            shared: false,
            db,
            _usage: usage,
            dir: dir.into(),
            owner: crate::repository::nonce(),
            lease: None,
        })
    }
    fn submission_lock(&self, id: i64) -> io::Result<SubmissionLock> {
        use std::os::unix::fs::OpenOptionsExt;
        let file = std::fs::File::options()
            .create(true)
            .truncate(false)
            .mode(0o600)
            .write(true)
            .open(self.dir.join(format!("submit-{id}.lock")))?;
        file.try_lock()
            .map_err(|_| Error::other("Submission in progress"))?;
        Ok(SubmissionLock(file))
    }
    pub(crate) fn reserve(
        &mut self,
        s: &mut Session,
        uid: u64,
        next: Work,
    ) -> io::Result<SubmissionLock> {
        self.reserve_for(s, &format!("github:{uid}"), next)
    }
    pub(crate) fn reserve_for(
        &mut self,
        s: &mut Session,
        reviewer: &str,
        next: Work,
    ) -> io::Result<SubmissionLock> {
        let lock = self.submission_lock(s.id)?;
        let (_, g) = self
            .lease
            .filter(|(id, _)| *id == s.id)
            .ok_or(Error::other("Read-only review"))?;
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(Error::other)?;
        crate::backup::compatible(&tx)?;
        if tx.execute("UPDATE writers SET submitting=1,owner=? WHERE id=? AND owner=? AND generation=? AND expires>unixepoch() AND submitting=0",params![self.submitter,s.id,self.owner,g]).map_err(Error::other)?!=1 ||tx.execute("UPDATE reviews SET work=?,version=version+1 WHERE id=? AND version=? AND reviewer=? AND state='open'",params![encode(&next)?,s.id,s.version,reviewer]).map_err(Error::other)?!=1{return Err(Error::other("Account or review changed"))}
        tx.commit().map_err(Error::other)?;
        s.work = next;
        s.version += 1;
        Ok(lock)
    }
    pub(crate) fn checkpoint(&mut self, s: &mut Session, next: Work) -> io::Result<()> {
        if self.db.execute("UPDATE reviews SET work=?,version=version+1,updated=unixepoch() WHERE id=? AND version=? AND EXISTS(SELECT 1 FROM writers WHERE id=reviews.id AND submitting=1 AND owner=?)",params![encode(&next)?,s.id,s.version,self.submitter]).map_err(Error::other)?!=1{return Err(Error::other("Receipt save failed / verify before retry"))}
        s.work = next;
        s.version += 1;
        Ok(())
    }
    pub(crate) fn release_submission(&mut self, s: &mut Session, complete: bool) -> io::Result<()> {
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(Error::other)?;
        if tx.execute("UPDATE writers SET submitting=0,owner=?,expires=CASE WHEN ? THEN 0 ELSE unixepoch()+12 END WHERE id=? AND owner=? AND submitting=1",
                params![self.owner,complete,s.id,self.submitter]).map_err(Error::other)?!=1 {
            return Err(Error::other("Submission ownership changed"))
        }
        if complete && tx.execute("UPDATE reviews SET state='completed',version=version+1,updated=unixepoch() WHERE id=? AND version=? AND state='open'",params![s.id,s.version]).map_err(Error::other)?!=1 {
            return Err(Error::other("Published / local completion failed / inspect receipts"))
        }
        tx.commit().map_err(Error::other)?;
        if complete {
            self.lease = None;
            s.version += 1
        }
        Ok(())
    }
    pub fn writable(&self, id: i64) -> bool {
        !self.suspended && self.lease.is_some_and(|(i, _)| id == i)
    }
    pub fn detach(&mut self) {
        self.lease = None;
    }
    pub fn claim(&mut self, id: i64, takeover: bool) -> io::Result<Session> {
        crate::backup::compatible(&self.db)?;
        let lock = self.submission_lock(id);
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(Error::other)?;
        // A kernel lock dies with the submitting process. Only reclaim a recorded
        // submission after acquiring that same lock under this transaction.
        if tx
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM writers WHERE id=? AND submitting=1)",
                [id],
                |r| r.get::<_, bool>(0),
            )
            .map_err(Error::other)?
            && lock.is_ok()
        {
            tx.execute("UPDATE writers SET submitting=0,expires=0 WHERE id=? AND EXISTS(SELECT 1 FROM reviews WHERE id=writers.id AND json_array_length(work,'$.records')>0)",[id]).map_err(Error::other)?;
        }
        if self.shared {
            self.owner = if takeover {
                crate::repository::nonce()
            } else {
                "shared".into()
            };
        }
        let generation=tx.query_row("INSERT INTO writers(id,owner,generation,expires) SELECT ?1,?2,1,unixepoch()+12 WHERE EXISTS(SELECT 1 FROM reviews WHERE id=?1 AND state IN ('open','paused'))
        ON CONFLICT(id) DO UPDATE SET owner=?2,
        generation=CASE WHEN owner='shared' AND ?2='shared' AND expires>unixepoch() THEN generation ELSE generation+1 END,
        expires=unixepoch()+12
        WHERE submitting=0 AND (owner=?2 OR expires<=unixepoch() OR ?3) RETURNING generation",params![id,self.owner,takeover],|r|r.get(0)).optional().map_err(Error::other)?;
        tx.commit().map_err(Error::other)?;
        self.lease = generation.map(|g| (id, g));
        self.suspended = false;
        self.load(id)
    }
    pub fn renew(&mut self) -> io::Result<()> {
        if self.suspended {
            return Ok(());
        }
        let Some((id, g)) = self.lease else {
            return Ok(());
        };
        crate::backup::compatible(&self.db)?;
        if self.db.execute("UPDATE writers SET expires=unixepoch()+12 WHERE id=? AND owner=? AND generation=? AND submitting=0 AND expires>unixepoch()",params![id,self.owner,g]).map_err(Error::other)?==0{
            if self.observe(id)?.1.is_some() && self.suspended{return Ok(())}
            self.lease=None;return Err(Error::other("Ownership transferred / read-only"))
        }
        Ok(())
    }
    pub fn list(&self) -> io::Result<Vec<(i64, String)>> {
        let mut query=self.db.prepare("SELECT id, reviewer || ' ' || repo || CASE WHEN reviewer GLOB 'gitlab:*' THEN ' !' ELSE ' #' END || json_extract(source,'$.number') || ' ' || state FROM reviews ORDER BY updated DESC,id DESC").map_err(Error::other)?;
        query
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(Error::other)?
            .collect::<Result<_, _>>()
            .map_err(Error::other)
    }
    pub fn load(&self, id: i64) -> io::Result<Session> {
        let (version, source, work): (i64, String, String) = self
            .db
            .query_row(
                "SELECT version,source,work FROM reviews WHERE id=?",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .map_err(Error::other)?;
        Ok(Session {
            id,
            version,
            source: serde_json::from_str(&source)?,
            work: serde_json::from_str(&work)?,
        })
    }
    pub fn start(&mut self, reviewer: &str, source: &Change, view: &Review) -> io::Result<Session> {
        crate::backup::compatible(&self.db)?;
        if source.tree_revision.is_some() || source.files.is_empty() || source.number.is_none() {
            return Err(Error::other("Start from the pinned comparison"));
        }
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(Error::other)?;
        let key = params![reviewer, source.project, source.id.to_string()];
        let existing=tx.query_row("SELECT id FROM reviews WHERE reviewer=? AND repo=? AND proposal=? AND state IN ('open','paused')",key,|r|r.get(0)).optional().map_err(Error::other)?;
        let id = if let Some(id) = existing {
            id
        } else {
            let previous=tx.query_row("SELECT id,json_extract(work,'$.assessments') FROM reviews WHERE reviewer=? AND repo=? AND proposal=? AND state='completed' ORDER BY id DESC LIMIT 1",key,|r|Ok((r.get::<_,i64>(0)?,r.get::<_,Option<String>>(1)?))).optional().map_err(Error::other)?;
            let assessments = previous
                .as_ref()
                .and_then(|(_, json)| json.as_deref())
                .map(serde_json::from_str::<rednib_core::assessment::History>)
                .transpose()?
                .unwrap_or_default()
                .for_next_session();
            let work = Work {
                previous: previous.map(|(id, _)| id),
                assessments,
                view: view.clone(),
                ..Default::default()
            };
            tx.execute(
                "INSERT INTO reviews(reviewer,repo,proposal,source,work) VALUES(?,?,?,?,?)",
                params![
                    reviewer,
                    source.project,
                    source.id.to_string(),
                    encode(source)?,
                    encode(&work)?
                ],
            )
            .map_err(Error::other)?;
            tx.last_insert_rowid()
        };
        tx.commit().map_err(Error::other)?;
        self.claim(id, false)
    }
    pub fn save(&mut self, s: &mut Session) -> io::Result<()> {
        self.persist(s, None, &s.work).map(|()| s.version += 1)
    }
    /// Reapply a single local operation to the latest work under SQLite's writer lock.
    /// Full replacements and publication still require the exact observed version.
    pub fn update<T>(
        &mut self,
        s: &mut Session,
        apply: impl FnOnce(&mut Work, &Work, i64) -> Result<T, &'static str>,
    ) -> io::Result<T> {
        let tx = rusqlite::Transaction::new_unchecked(&self.db, TransactionBehavior::Immediate)
            .map_err(Error::other)?;
        let mut latest = if self.revision(s.id)? == s.version {
            s.clone()
        } else {
            self.load(s.id)?
        };
        if latest.source != s.source
            || latest.work.history.len() != s.work.history.len()
            || latest.work.records != s.work.records
        {
            return Err(Error::other(
                "Revision or publication changed / reopen review",
            ));
        }
        latest.work.view = s.work.view.clone();
        latest.work.context = s.work.context.clone();
        let result = apply(&mut latest.work, &s.work, latest.version + 1).map_err(Error::other)?;
        self.persist(&latest, None, &latest.work)?;
        tx.commit().map_err(Error::other)?;
        latest.version += 1;
        *s = latest;
        Ok(result)
    }
    pub fn save_work(&mut self, s: &mut Session, next: Work) -> io::Result<()> {
        self.persist(s, None, &next)?;
        s.version += 1;
        s.work = next;
        Ok(())
    }
    pub fn replace_comparison(&mut self, s: &mut Session) -> io::Result<()> {
        self.persist(s, Some(&s.source), &s.work)?;
        s.version += 1;
        Ok(())
    }
    fn persist(&self, s: &Session, source: Option<&Change>, work: &Work) -> io::Result<()> {
        crate::backup::compatible(&self.db)?;
        let (_, generation) = self
            .lease
            .filter(|(id, _)| *id == s.id)
            .ok_or(Error::other("Read-only / use :takeover"))?;
        let source = source.map(encode).transpose()?;
        let n=self.db.execute("UPDATE reviews SET source=coalesce(?,source),work=?,state=?,version=version+1,updated=unixepoch() WHERE id=? AND version=? AND state IN ('open','paused') AND EXISTS(SELECT 1 FROM writers WHERE id=reviews.id AND generation=? AND owner=? AND submitting=0 AND expires>unixepoch())",params![source,encode(work)?,if work.paused{"paused"}else{"open"},s.id,s.version,generation,self.owner]).map_err(Error::other)?;
        if n != 1 {
            return Err(Error::other("Review changed in another terminal"));
        }
        Ok(())
    }
}
impl Drop for Journal {
    fn drop(&mut self) {
        if self.owner == "shared" {
            return;
        }
        let _ = self.db.execute(
            "UPDATE writers SET expires=0 WHERE owner=? AND submitting=0",
            [&self.owner],
        );
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    pub(super) fn fixture() -> Change {
        Change {
            id: 9,
            number: Some(42),
            project: "org/ui".into(),
            files: vec![rednib_core::Diff::parse(
                "file".into(),
                "@@ -1 +1 @@\n-old\n+new",
            )],
            ..Default::default()
        }
    }
    #[test]
    fn review_tabs_follow_the_current_reviewer_even_after_resume() {
        let dir = tempfile::tempdir().unwrap();
        let mut db = Journal::shared(dir.path()).unwrap();
        let a = db
            .start("github:7", &fixture(), &Review::default())
            .unwrap();
        let b = db
            .start("github:8", &fixture(), &Review::default())
            .unwrap();
        let gl = db
            .start("gitlab:7", &fixture(), &Review::default())
            .unwrap();
        assert!(db.gitlab_review(gl.id).unwrap());
        assert!(!db.gitlab_review(a.id).unwrap());
        assert!(
            db.tabs(Some(gl.id), None).unwrap()[0]
                .1
                .contains("org/ui !42")
        );
        assert!(
            db.list()
                .unwrap()
                .iter()
                .any(|(_, label)| label.contains("gitlab:7 org/ui !42"))
        );
        let ids = |active, reviewer| {
            db.tabs(active, reviewer)
                .unwrap()
                .into_iter()
                .map(|(id, _)| id)
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(Some(a.id), None), vec![a.id]);
        assert_eq!(ids(None, Some("github:8")), vec![b.id]);
        assert!(ids(None, None).is_empty());
        let mut other = fixture();
        other.project = "org/api".into();
        other.id += 1;
        other.title = "Validate inputs".into();
        db.start("github:7", &other, &Review::default()).unwrap();
        let tabs = db.tabs(Some(a.id), None).unwrap();
        assert!(tabs[0].1.contains("org/ui #42"));
        assert!(tabs[1].1.contains("org/api #42  Validate inputs"));
    }
    #[test]
    fn startup_prefers_open_order_within_the_current_account() {
        let dir = tempfile::tempdir().unwrap();
        let mut db = Journal::shared(dir.path()).unwrap();
        let a = db
            .start("github:7", &fixture(), &Review::default())
            .unwrap();
        let other = Change {
            id: 10,
            ..fixture()
        };
        let b = db.start("github:7", &other, &Review::default()).unwrap();
        let c = db
            .start("github:8", &fixture(), &Review::default())
            .unwrap();
        for id in [b.id, a.id, c.id] {
            db.remember_open(id).unwrap();
        }
        assert_eq!(db.last_review(Some("github:7")).unwrap(), Some(a.id));
        assert_eq!(db.last_review(Some("github:9")).unwrap(), None);
        let mut a = db.claim(a.id, false).unwrap();
        a.work.paused = true;
        db.save(&mut a).unwrap();
        assert_eq!(db.last_review(Some("github:7")).unwrap(), Some(b.id));
    }
    #[test]
    fn shared_editors_fence_submission_reconciliation_and_completion() {
        let home = tempfile::tempdir().unwrap();
        let mut a = Journal::shared(home.path()).unwrap();
        let mut b = Journal::shared(home.path()).unwrap();
        let mut s = a.start("github:7", &fixture(), &Review::default()).unwrap();
        let mut other = b.claim(s.id, false).unwrap();
        let work = s.work.clone();
        b.save(&mut other).unwrap();
        assert!(a.reserve(&mut s, 7, work.clone()).is_err());
        assert!(a.replace_comparison(&mut s).is_err());
        assert!(a.finish(&mut s, true).is_err());
        s = a.load(s.id).unwrap();
        {
            let _guard = a.reserve(&mut s, 7, work.clone()).unwrap();
            other = b.load(s.id).unwrap();
            assert!(b.reserve(&mut other, 7, work.clone()).is_err());
            assert!(b.checkpoint(&mut other, work.clone()).is_err());
            assert!(b.release_submission(&mut other, false).is_err());
            assert!(b.finish(&mut other, false).is_err());
            assert!(b.replace_comparison(&mut other).is_err());
            assert!(b.update(&mut other, |_, _, _| Ok(())).is_err());
            assert!(b.observe(s.id).unwrap().1.is_some());
            assert!(!b.writable(s.id));
            a.release_submission(&mut s, false).unwrap();
        }
        assert!(b.observe(s.id).unwrap().1.is_none());
        assert!(b.writable(s.id));
        s.source.target = "stable".into();
        a.replace_comparison(&mut s).unwrap();
        assert!(b.update(&mut other, |_, _, _| Ok(())).is_err());
        other = b.load(s.id).unwrap();
        a.finish(&mut s, false).unwrap();
        assert!(b.finish(&mut other, true).is_err());
        assert!(b.update(&mut other, |_, _, _| Ok(())).is_err());
        assert!(b.observe(s.id).unwrap().1.unwrap().contains("completed"));
        assert!(!b.writable(s.id));
    }
    #[test]
    fn expired_writer_cannot_renew_after_suspension() {
        let home = tempfile::tempdir().unwrap();
        let mut db = Journal::open(home.path()).unwrap();
        let mut s = db.start("sam", &fixture(), &Review::default()).unwrap();
        assert_eq!(db.latest_open().unwrap(), Some(s.id));
        db.db.execute("UPDATE writers SET expires=0", []).unwrap();
        assert!(db.renew().is_err());
        assert!(db.save(&mut s).is_err());
        let mut s = db.claim(s.id, false).unwrap();
        s.work.paused = true;
        db.save(&mut s).unwrap();
        assert_eq!(db.latest_open().unwrap(), None);
    }
    #[test]
    fn takeover_fences_even_an_unmodified_version() {
        let home = tempfile::tempdir().unwrap();
        let mut a = Journal::open(home.path()).unwrap();
        let mut b = Journal::open(home.path()).unwrap();
        let mut old = a.start("user", &fixture(), &Review::default()).unwrap();
        let mut viewer = b.start("user", &fixture(), &Review::default()).unwrap();
        assert!(!b.writable(viewer.id));
        assert!(b.save(&mut viewer).is_err());
        let mut new = b.claim(old.id, true).unwrap();
        old.work.view.line = 1;
        assert!(a.save(&mut old).is_err());
        assert_eq!(old.work.view.line, 1);
        assert!(a.renew().is_err());
        b.save(&mut new).unwrap();
        b.db.execute("UPDATE writers SET submitting=1", []).unwrap();
        a.claim(old.id, true).unwrap();
        assert!(!a.writable(old.id));
    }
    #[test]
    fn later_round_and_discard_recovery() {
        let home = tempfile::tempdir().unwrap();
        let mut db = Journal::open(home.path()).unwrap();
        let mut first = db.start("sam", &fixture(), &Review::default()).unwrap();
        db.finish(&mut first, false).unwrap();
        assert!(db.save(&mut first).is_err());
        db.db
            .execute(
                "UPDATE reviews SET work=json_set(work,'$.assessments',json('{}')) WHERE id=?",
                [first.id],
            )
            .unwrap();
        assert!(db.start("sam", &fixture(), &Review::default()).is_err());
        assert!(db.unfinished("sam", &fixture()).unwrap().is_none());
        db.db
            .execute(
                "UPDATE reviews SET work=json_remove(work,'$.assessments') WHERE id=?",
                [first.id],
            )
            .unwrap();
        let mut later = db.start("sam", &fixture(), &Review::default()).unwrap();
        assert_eq!(later.work.previous, Some(first.id));
        db.finish(&mut later, true).unwrap();
        assert_eq!(db.closed_label(later.id).unwrap(), Some("Discarded"));
        db.recover(later.id).unwrap();
        assert_eq!(
            db.start("sam", &fixture(), &Review::default()).unwrap().id,
            later.id
        );
    }
    #[test]
    fn failed_migration_rolls_back_and_future_clients_are_fenced() {
        let home = tempfile::tempdir().unwrap();
        let path = home.path().join("reviews.sqlite");
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch("CREATE TABLE reviews(unknown TEXT);")
            .unwrap();
        assert!(Journal::open(home.path()).is_err());
        assert_eq!(crate::backup::compatible(&conn).unwrap(), 0);
        conn.execute_batch("DROP TABLE reviews;").unwrap();
        let mut db = Journal::open(home.path()).unwrap();
        let mut s = db.start("a", &fixture(), &Review::default()).unwrap();
        conn.execute_batch("PRAGMA user_version=99").unwrap();
        assert!(db.save(&mut s).is_err());
        assert!(Journal::open(home.path()).is_err());
    }
    #[test]
    fn identities_and_restart() {
        let home = tempfile::tempdir().unwrap();
        let mut db = Journal::open(home.path()).unwrap();
        assert!(db.list().unwrap().is_empty());
        let mut s = db.start("a", &fixture(), &Review::default()).unwrap();
        s.work.view.line = 1;
        db.save(&mut s).unwrap();
        drop(db);
        let mut db = Journal::open(home.path()).unwrap();
        assert_eq!(
            db.start("a", &fixture(), &Review::default()).unwrap().work,
            s.work
        );
        assert_ne!(
            db.start("b", &fixture(), &Review::default()).unwrap().id,
            s.id
        );
        assert_eq!(db.list().unwrap().len(), 2);
    }
}
pub(crate) struct SubmissionLock(std::fs::File);
impl Drop for SubmissionLock {
    fn drop(&mut self) {
        // A concurrently forked child can retain the descriptor until exec.
        let _ = self.0.unlock();
    }
}

#[test]
fn submission_is_exclusive_and_exact() {
    let home = tempfile::tempdir().unwrap();
    let mut a = Journal::open(home.path()).unwrap();
    let mut b = Journal::open(home.path()).unwrap();
    let row = Change {
        number: Some(2),
        files: vec![rednib_core::Diff::parse("a".into(), "")],
        ..Default::default()
    };
    let mut s = a.start("github:7", &row, &Review::default()).unwrap();
    let w = s.work.clone();
    assert!(a.reserve(&mut s, 8, w.clone()).is_err());
    let _guard = a.reserve(&mut s, 7, w).unwrap();
    b.claim(s.id, true).unwrap();
    assert!(!b.writable(s.id));
    assert!(a.save(&mut s).is_err());
    a.release_submission(&mut s, false).unwrap();
}
