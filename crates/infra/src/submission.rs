use crate::{github::Github, sessions::Journal};
use rednib_core::{discussion::Discussion, publication::*, session::Session};
use std::sync::atomic::{AtomicBool, Ordering};
impl Journal {
    pub fn submit(
        &mut self,
        s: &mut Session,
        d: &Discussion,
        plan: &Preview,
        api: &Github,
        stop: &AtomicBool,
    ) -> Result<(), String> {
        let records = plan.confirm(s, d)?;
        if d.reviewer != api.account.id || d.login != api.account.login {
            return Err("Account changed".into());
        }
        let mut work = s.work.clone();
        let start = work.records.len();
        work.records.extend(records);
        let _guard = self
            .reserve(s, d.reviewer, work)
            .map_err(|e| e.to_string())?;
        let result = (|| {
            for index in start..s.work.records.len() {
                let repo = &s.source.project;
                let number = s.source.number.ok_or("Missing pull number")?;
                let pull = api.pull(repo, number).map_err(|e| e.advice())?;
                if pull.id != s.source.id
                    || pull.outcome.is_some()
                    || pull.target != s.source.target
                    || Some(&api.comparison(&pull).map_err(|e| e.advice())?)
                        != s.source.comparison.as_ref()
                {
                    return Err("Comparison changed / review again".into());
                }
                let fresh = api
                    .discussion(repo, number, s.source.id)
                    .map_err(|e| e.advice())?;
                if fresh != *d {
                    return Err("GitHub state changed / refresh preview".into());
                }
                if stop.load(Ordering::Relaxed) {
                    return Err("Stopped before next operation".into());
                }
                let mut work = s.work.clone();
                work.records[index].started = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_secs() as i64;
                work.records[index].outcome = Outcome::InFlight;
                self.checkpoint(s, work).map_err(|e| e.to_string())?;
                let outcome = api.dispatch(&s.work.records[index]);
                let success = matches!(outcome, Outcome::Published(_));
                let mut work = s.work.clone();
                work.records[index].outcome = outcome;
                self.checkpoint(s, work).map_err(|e| e.to_string())?;
                if !success {
                    return Err("Stopped / inspect receipts before continuing".into());
                }
            }
            Ok(())
        })();
        self.release_submission(s.id).map_err(|e| e.to_string())?;
        result
    }
}
