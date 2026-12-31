use rednib_core::inbox::Pull;
use rusqlite::{Connection, OptionalExtension, params};
use std::{io, os::unix::fs::DirBuilderExt, path::Path, time::Duration};

pub struct Cache {
    db: Connection,
    login: String,
}
#[derive(Debug)]
pub struct Snapshot {
    pub pulls: Vec<Pull>,
    pub updated: i64,
}

impl Cache {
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
          CREATE TABLE IF NOT EXISTS local(login TEXT,key TEXT,value TEXT NOT NULL,PRIMARY KEY(login,key));
          CREATE TABLE IF NOT EXISTS snapshots(login TEXT,repo TEXT,updated INTEGER,payload TEXT NOT NULL,PRIMARY KEY(login,repo));").map_err(io::Error::other)?;
        Ok(Self {
            db,
            login: login.to_ascii_lowercase(),
        })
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
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restart_and_rollback() {
        let home = tempfile::tempdir().unwrap();
        let mut cache = Cache::open(home.path(), "sam").unwrap();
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
        assert!(cache.commit(7, "sam/web", &[], 124).is_err());
        drop(cache);
        let mut cache = Cache::open(home.path(), "Sam").unwrap();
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
