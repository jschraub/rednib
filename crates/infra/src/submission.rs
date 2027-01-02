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
        work.final_batch = (plan.intent == Intent::Review).then_some(start);
        work.records.extend(records);
        let _guard = self
            .reserve(s, d.reviewer, work)
            .map_err(|e| e.to_string())?;
        self.send_reserved(
            s,
            start,
            stop,
            |s, index| {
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
                if !unchanged(d, &fresh, &s.work.records[start..index]) {
                    return Err("GitHub state changed / refresh preview".into());
                }
                Ok(())
            },
            |_, record| api.dispatch(record),
        )
    }
    pub(crate) fn send_reserved(
        &mut self,
        s: &mut Session,
        start: usize,
        stop: &AtomicBool,
        check: impl Fn(&Session, usize) -> Result<(), String>,
        dispatch: impl Fn(usize, &Record) -> Outcome,
    ) -> Result<(), String> {
        let result = (|| {
            for index in start..s.work.records.len() {
                if stop.load(Ordering::Relaxed) {
                    return Err("Stopped before next operation".into());
                }
                check(s, index)?;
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
                let outcome = dispatch(index - start, &s.work.records[index]);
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
        let mut work = s.work.clone();
        if result.is_err() {
            for record in &mut work.records[start..] {
                if record.outcome == Outcome::Prepared {
                    record.outcome = if stop.load(Ordering::Relaxed) {
                        Outcome::Cancelled
                    } else {
                        Outcome::Failed("Not sent / refresh and confirm again".into())
                    }
                }
            }
        } else if work.final_batch == Some(start) {
            work.selection.verdict = None;
            work.selection.summary.clear();
            work.selection.acknowledged = false;
        }
        let saved = self.checkpoint(s, work);
        let complete = saved.is_ok()
            && result.is_ok()
            && s.work.final_batch == Some(start)
            && s.work.confirmed_review().is_some();
        self.release_submission(s, complete)
            .map_err(|e| e.to_string())?;
        saved.map_err(|e| e.to_string())?;
        result
    }
}
