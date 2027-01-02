use rednib_core::inbox::Pull;
use rednib_core::queue::Decisions;
use rusqlite::{Connection, OptionalExtension, params};
use std::{io, os::unix::fs::DirBuilderExt, path::Path, time::Duration};

pub struct Cache {
    db: Connection,
    login: String,
    lease: Option<(String, i64)>,
}
#[derive(Debug)]
pub struct Snapshot {
    pub pulls: Vec<Pull>,
    pub updated: i64,
}

impl Cache {
    /// Refuse a stale read-modify-write even if the other process committed
    /// after this instance's most recent change notification.
    pub fn update_queue(&mut self, expected: &Decisions, next: &Decisions) -> rusqlite::Result<()> {
        let tx = self
            .db
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let current: Option<String> = tx
            .query_row(
                "SELECT value FROM local WHERE login=? AND key='queue'",
                [&self.login],
                |r| r.get(0),
            )
            .optional()?;
        let encode = |value: &Decisions| {
            serde_json::to_string(value).map_err(|_| rusqlite::Error::InvalidQuery)
        };
        if current.as_deref().unwrap_or("{}") != encode(expected)? {
            return Err(rusqlite::Error::InvalidQuery);
        }
        tx.execute(
            "INSERT OR REPLACE INTO local VALUES(?,'queue',?)",
            params![self.login, encode(next)?],
        )?;
        tx.commit()
    }
    pub fn open(dir: &Path, login: &str) -> io::Result<Self> {
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)?;
        let db = Connection::open(dir.join("inbox.sqlite")).map_err(io::Error::other)?;
        db.busy_timeout(Duration::from_millis(40))
            .map_err(io::Error::other)?;
        db.execute_batch("PRAGMA journal_mode=WAL;
          CREATE TABLE IF NOT EXISTS accounts(login TEXT PRIMARY KEY, uid INTEGER NOT NULL, selected TEXT);
          CREATE TABLE IF NOT EXISTS repository_pins(login TEXT, repo_id INTEGER, PRIMARY KEY(login,repo_id));
          CREATE TABLE IF NOT EXISTS delivered(login TEXT,event TEXT,PRIMARY KEY(login,event));
          CREATE TABLE IF NOT EXISTS sync(login TEXT,scope TEXT,generation INTEGER,expires INTEGER,requested INTEGER,PRIMARY KEY(login,scope));
          CREATE TABLE IF NOT EXISTS local(login TEXT,key TEXT,value TEXT NOT NULL,PRIMARY KEY(login,key));
          CREATE TABLE IF NOT EXISTS snapshots(login TEXT,repo TEXT,updated INTEGER,payload TEXT NOT NULL,PRIMARY KEY(login,repo));").map_err(io::Error::other)?;
        Ok(Self {
            lease: None,
            db,
            login: login.to_ascii_lowercase(),
        })
    }
    pub fn open_counts(&self) -> rusqlite::Result<std::collections::HashMap<u64, usize>> {
        self.db
            .prepare(
                "SELECT json_extract(p.value,'$.repo_id'), count(*)
            FROM snapshots s, json_each(s.payload) p
            WHERE s.login=? AND s.repo=json_extract(p.value,'$.repo')
              AND json_extract(p.value,'$.outcome') IS NULL
            GROUP BY s.repo",
            )?
            .query_map([&self.login], |r| {
                Ok((r.get::<_, i64>(0)? as u64, r.get::<_, i64>(1)? as usize))
            })?
            .collect()
    }
    pub fn collapsed_groups(&self) -> rusqlite::Result<Vec<String>> {
        self.db
            .prepare("SELECT key FROM local WHERE login=? AND key GLOB 'collapsed-group:*'")?
            .query_map([&self.login], |row| row.get::<_, String>(0))?
            .map(|key| key.map(|s| s.trim_start_matches("collapsed-group:").to_owned()))
            .collect()
    }
    pub fn set_group_collapsed(&self, group: &str, collapsed: bool) -> rusqlite::Result<()> {
        self.set_flag(format!("collapsed-group:{group}"), collapsed)
    }
    pub fn stack_pins(&self) -> rusqlite::Result<std::collections::BTreeSet<String>> {
        self.db
            .prepare("SELECT substr(key, 5) FROM local WHERE login=? AND key GLOB 'pin:stack:*'")?
            .query_map([&self.login], |row| row.get(0))?
            .collect()
    }
    pub fn set_stack_pin(&self, group: &str, pinned: bool) -> rusqlite::Result<()> {
        self.set_flag(format!("pin:{group}"), pinned)
    }
    fn set_flag(&self, key: String, enabled: bool) -> rusqlite::Result<()> {
        if enabled {
            self.save(&key, &true)
        } else {
            self.db.execute(
                "DELETE FROM local WHERE login=? AND key=?",
                params![self.login, key],
            )?;
            Ok(())
        }
    }
    pub fn repository_pins(&self) -> rusqlite::Result<std::collections::BTreeSet<u64>> {
        self.db
            .prepare("SELECT repo_id FROM repository_pins WHERE login=?")?
            .query_map([&self.login], |row| {
                let id: i64 = row.get(0)?;
                u64::try_from(id).map_err(|_| rusqlite::Error::IntegralValueOutOfRange(0, id))
            })?
            .collect()
    }

    pub fn set_repository_pin(&self, id: u64, pinned: bool) -> rusqlite::Result<()> {
        let sql = if pinned {
            "INSERT OR IGNORE INTO repository_pins(login,repo_id) VALUES(?,?)"
        } else {
            "DELETE FROM repository_pins WHERE login=? AND repo_id=?"
        };
        let id = i64::try_from(id).map_err(|_| rusqlite::Error::InvalidQuery)?;
        self.db.execute(sql, params![self.login, id])?;
        Ok(())
    }
    pub fn version(&self) -> rusqlite::Result<i64> {
        self.db.query_row("PRAGMA data_version", [], |r| r.get(0))
    }
    pub fn request(&self, scope: &str) -> rusqlite::Result<()> {
        self.db.execute(
            "UPDATE sync SET requested=1 WHERE login=? AND scope=?",
            params![self.login, scope],
        )?;
        Ok(())
    }
    pub fn coordinate(&mut self, scope: &str, now: i64) -> rusqlite::Result<Option<bool>> {
        let tx = self
            .db
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let generation = self
            .lease
            .as_ref()
            .filter(|(key, _)| key == scope)
            .map(|(_, g)| *g);
        let row = tx
            .query_row(
                "INSERT INTO sync VALUES(?1,?2,1,?3+6,0)
            ON CONFLICT(login,scope) DO UPDATE SET expires=?3+6,
            generation=CASE WHEN expires<=?3 THEN generation+1 ELSE generation END
            WHERE expires<=?3 OR generation=?4 RETURNING generation,requested",
                params![self.login, scope, now, generation],
                |r| Ok((r.get::<_, i64>(0)?, r.get::<_, bool>(1)?)),
            )
            .optional()?;
        if let Some((g, true)) = row {
            tx.execute(
                "UPDATE sync SET requested=0 WHERE login=? AND scope=? AND generation=?",
                params![self.login, scope, g],
            )?;
        }
        tx.commit()?;
        self.lease = row.map(|(g, _)| (scope.to_owned(), g));
        Ok(row.map(|(g, requested)| requested || Some(g) != generation))
    }
    pub fn owns(&self) -> bool {
        self.lease.is_some()
    }
    pub fn claim_alert(&self, key: &str) -> rusqlite::Result<bool> {
        Ok(self.db.execute(
            "INSERT OR IGNORE INTO delivered VALUES(?,?)",
            params![self.login, key],
        )? == 1)
    }
    // Repository discovery and direct URL opens can succeed without writing a snapshot.
    pub fn bind_identity(&self, uid: u64) -> rusqlite::Result<bool> {
        let stored = i64::try_from(uid).map_err(|_| rusqlite::Error::InvalidQuery)?;
        self.db.execute(
            "INSERT INTO accounts(login,uid) VALUES(?,?) ON CONFLICT(login) DO NOTHING",
            params![self.login, stored],
        )?;
        Ok(self.identity()?.is_some_and(|(id, _)| id == uid))
    }
    pub fn identity(&self) -> rusqlite::Result<Option<(u64, Option<String>)>> {
        self.db
            .query_row(
                "SELECT uid,selected FROM accounts WHERE login=?",
                [&self.login],
                |r| {
                    Ok((
                        r.get::<_, i64>(0)?
                            .try_into()
                            .map_err(|_| rusqlite::Error::InvalidQuery)?,
                        r.get(1)?,
                    ))
                },
            )
            .optional()
    }
    pub fn recent_repositories(&self) -> rusqlite::Result<Vec<u64>> {
        self.local("recent-repositories")
    }
    pub fn set_recent(&mut self, id: u64, opened: bool) -> rusqlite::Result<()> {
        // Serialize edits from concurrent terminals before reading the current order.
        let tx = rusqlite::Transaction::new_unchecked(
            &self.db,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        let mut recent = self.recent_repositories()?;
        recent.retain(|v| *v != id);
        if opened {
            recent.insert(0, id);
            recent.truncate(5);
        }
        self.save("recent-repositories", &recent)?;
        tx.commit()
    }
    pub fn local<T: serde::de::DeserializeOwned + Default>(
        &self,
        key: &str,
    ) -> rusqlite::Result<T> {
        let raw: Option<String> = self
            .db
            .query_row(
                "SELECT value FROM local WHERE login=? AND key=?",
                params![self.login, key],
                |r| r.get(0),
            )
            .optional()?;
        match raw {
            None => Ok(T::default()),
            Some(data) => serde_json::from_str(&data).map_err(|_| rusqlite::Error::InvalidQuery),
        }
    }
    pub fn save<T: serde::Serialize>(&self, key: &str, value: &T) -> rusqlite::Result<()> {
        let text = serde_json::to_string(value).map_err(|_| rusqlite::Error::InvalidQuery)?;
        self.db.execute(
            "INSERT OR REPLACE INTO local VALUES(?,?,?)",
            params![self.login, key, text],
        )?;
        Ok(())
    }
    pub fn load(&self, repo: &str) -> rusqlite::Result<Option<Snapshot>> {
        self.db
            .query_row(
                "SELECT updated,payload FROM snapshots WHERE login=? AND repo=?",
                params![self.login, repo],
                |r| {
                    let text: String = r.get(1)?;
                    Ok(Snapshot {
                        updated: r.get(0)?,
                        pulls: serde_json::from_str(&text)
                            .map_err(|_| rusqlite::Error::InvalidQuery)?,
                    })
                },
            )
            .optional()
    }
    pub fn commit(
        &mut self,
        uid: u64,
        repo: &str,
        pulls: &[Pull],
        updated: i64,
    ) -> rusqlite::Result<()> {
        let text = serde_json::to_string(pulls).map_err(|_| rusqlite::Error::InvalidQuery)?;
        let tx = self.db.transaction()?;
        let Some((scope, generation)) = &self.lease else {
            return Err(rusqlite::Error::InvalidQuery);
        };
        if scope!=repo||!tx.query_row("SELECT EXISTS(SELECT 1 FROM sync WHERE login=? AND scope=? AND generation=? AND expires>?)",params![self.login,repo,generation,updated],|r|r.get::<_,bool>(0))?{return Err(rusqlite::Error::InvalidQuery);}
        let uid = i64::try_from(uid).map_err(|_| rusqlite::Error::InvalidQuery)?;
        let count=tx.execute("INSERT INTO accounts VALUES(?,?,?) ON CONFLICT(login) DO UPDATE SET selected=excluded.selected WHERE uid=excluded.uid",params![self.login,uid,repo])?;
        if count == 0 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        tx.execute(
            "INSERT OR REPLACE INTO snapshots VALUES(?,?,?,?)",
            params![self.login, repo, updated, text],
        )?;
        tx.commit()
    }
    pub fn release(&mut self) {
        if let Some((scope, g)) = self.lease.take() {
            let _ = self.db.execute(
                "UPDATE sync SET expires=0 WHERE login=? AND scope=? AND generation=?",
                params![self.login, scope, g],
            );
        }
    }
}
impl Drop for Cache {
    fn drop(&mut self) {
        self.release();
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn remove_one_recent_repository_across_restarts() {
        let home = tempfile::tempdir().unwrap();
        let open = |login| Cache::open(home.path(), login).unwrap();
        let mut first = open("sam");
        for id in 1..=6 {
            first.set_recent(id, true).unwrap();
        }
        first.save("last-repository", &"org/ui").unwrap();
        open("ren").set_recent(4, true).unwrap();
        open("sam").set_recent(4, false).unwrap();
        assert_eq!(first.recent_repositories().unwrap(), [6, 5, 3, 2]);
        assert_eq!(open("ren").recent_repositories().unwrap(), [4]);
        assert_eq!(first.local::<String>("last-repository").unwrap(), "org/ui");
        first.set_recent(4, true).unwrap();
        assert_eq!(open("sam").recent_repositories().unwrap(), [4, 6, 5, 3, 2]);
    }
    #[test]
    fn stack_pins_survive_reopen_without_leaking_between_accounts() {
        let home = tempfile::tempdir().unwrap();
        let open = |login| Cache::open(home.path(), login).unwrap();
        let group = "stack:org/ui:130";
        open("sam").set_stack_pin(group, true).unwrap();
        open("sam").set_group_collapsed(group, true).unwrap();
        assert!(open("SAM").stack_pins().unwrap().contains(group));
        assert!(open("ren").stack_pins().unwrap().is_empty());
        open("sam").set_stack_pin(group, false).unwrap();
        assert!(open("sam").stack_pins().unwrap().is_empty());
        assert_eq!(open("sam").collapsed_groups().unwrap(), [group]);
    }
    #[test]
    fn identity_survives_without_snapshot() {
        let home = tempfile::tempdir().unwrap();
        assert!(
            Cache::open(home.path(), "Sam")
                .unwrap()
                .bind_identity(7)
                .unwrap()
        );
        let next = Cache::open(home.path(), "sam").unwrap();
        assert!(!next.bind_identity(8).unwrap());
        assert_eq!(next.identity().unwrap(), Some((7, None)));
    }
    #[test]
    fn takeover_fences_old_commit() {
        let home = tempfile::tempdir().unwrap();
        let mut a = Cache::open(home.path(), "sam").unwrap();
        let mut b = Cache::open(home.path(), "sam").unwrap();
        let empty = Decisions::new();
        let mut pin = empty.clone();
        pin.entry(7).or_default().pinned = true;
        a.update_queue(&empty, &pin).unwrap();
        assert!(b.update_queue(&empty, &empty).is_err());
        assert!(b.local::<Decisions>("queue").unwrap()[&7].pinned);
        assert!(a.claim_alert("7:Direct:1").unwrap());
        assert!(!b.claim_alert("7:Direct:1").unwrap());
        assert_eq!(a.coordinate("org/r", 10).unwrap(), Some(true));
        assert_eq!(b.coordinate("org/r", 11).unwrap(), None);
        b.request("org/r").unwrap();
        assert_eq!(a.coordinate("org/r", 12).unwrap(), Some(true));
        assert_eq!(a.coordinate("org/r", 13).unwrap(), Some(false));
        assert_eq!(b.coordinate("org/r", 20).unwrap(), Some(true));
        assert!(a.commit(1, "org/r", &[], 20).is_err());
        b.commit(1, "org/r", &[], 20).unwrap();
        assert_eq!(a.load("org/r").unwrap().unwrap().updated, 20);
        a.release();
        assert!(b.owns());
        assert_eq!(a.coordinate("org/r", 21).unwrap(), None);
        b.release();
        assert!(!b.owns());
        assert_eq!(a.coordinate("org/r", 21).unwrap(), Some(true));
    }
    #[test]
    fn restart_and_rollback() {
        let home = tempfile::tempdir().unwrap();
        let mut cache = Cache::open(home.path(), "sam").unwrap();
        cache.coordinate("sam/api", 122).unwrap();
        cache
            .commit(
                7,
                "sam/api",
                &[Pull {
                    id: 9,
                    ..Default::default()
                }],
                123,
            )
            .unwrap();
        cache.db.execute_batch("CREATE TRIGGER fail BEFORE INSERT ON snapshots BEGIN SELECT RAISE(ABORT,'full'); END;").unwrap();
        assert!(cache.commit(7, "sam/api", &[], 124).is_err());
        drop(cache);
        let mut cache = Cache::open(home.path(), "Sam").unwrap();
        cache.coordinate("sam/api", 125).unwrap();
        assert_eq!(cache.identity().unwrap(), Some((7, Some("sam/api".into()))));
        assert!(cache.commit(8, "sam/api", &[], 125).is_err());
        let old = cache.load("sam/api").unwrap().unwrap();
        assert_eq!((old.updated, old.pulls[0].id), (123, 9));
        assert!(
            Cache::open(home.path(), "other")
                .unwrap()
                .load("sam/api")
                .unwrap()
                .is_none()
        );
    }
}
