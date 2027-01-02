use super::*;
use rednib_core::publication::{Operation, Outcome, Verdict};

pub(crate) fn completion(verdict: &Verdict, count: usize, summary: bool) -> String {
    let label = match verdict {
        Verdict::Approve => "Approved",
        Verdict::Changes => "Changes requested",
        Verdict::Comment if summary => "Summary posted",
        Verdict::Comment => "Feedback posted",
    };
    if count == 0 {
        label.into()
    } else {
        format!("{label} · Comments and replies: {count}")
    }
}

impl Controls {
    pub(super) fn check_publication(&mut self) -> Result<String, String> {
        let source = self
            .local
            .active
            .as_ref()
            .ok_or("Open a local review first")?
            .source
            .clone();
        let note = self.threads(&source, false)?;
        self.board.receipts = true;
        Ok(note)
    }

    pub(super) fn receipt_text(&self) -> String {
        let host = if self.gitlab { "GitLab" } else { "GitHub" };
        let records = self
            .local
            .active
            .as_ref()
            .map_or(&[][..], |s| s.work.records.as_slice());
        let mut out = String::from("Publication receipts\n");
        if records.is_empty() {
            return out + "No publication attempts yet";
        }
        let batch = self
            .local
            .active
            .as_ref()
            .and_then(|s| s.work.final_batch)
            .and_then(|start| records.get(start..))
            .unwrap_or(records);
        let confirmed = batch
            .iter()
            .filter(|r| matches!(r.outcome, Outcome::Published(_)))
            .count();
        if confirmed > 0 && confirmed < batch.len() {
            out += &format!(
                "Partial success · {confirmed} of {} actions confirmed\n",
                batch.len()
            );
        }
        for (index, r) in records.iter().enumerate() {
            let status = match &r.outcome {
                Outcome::Published(_) => "Confirmed",
                Outcome::Prepared | Outcome::Cancelled => "Unsent",
                Outcome::Failed(_) => "Failed",
                Outcome::InFlight | Outcome::Uncertain => "Uncertain",
                Outcome::Staged(_) => "Staged draft",
            };
            let operation = match &r.action.op {
                Operation::Review {
                    summary, comments, ..
                } if !summary.is_empty() && comments.is_empty() => "Review summary",
                Operation::Review { .. } => "Review",
                Operation::Reply { .. } => "Reply",
                Operation::Resolution { resolve: true, .. } => "Resolve thread",
                Operation::Resolution { .. } => "Reopen thread",
                Operation::Correct(_) => "Correction",
            };
            out += &format!("\n{}. {status} · {operation}\n", index + 1);
            if let Outcome::Failed(reason) = &r.outcome {
                out += &format!("{reason}\n");
            }
            if r.needs_check() {
                out += &format!(
                    "{host} may have received this. Retrying carries a duplicate risk.\n[v] Check {host} · read only\n"
                );
                if self.board.fresh
                    && let Some(data) = &self.board.data
                {
                    let matches = r.candidates(data);
                    if data.head != r.head || data.node != r.node || data.reviewer != r.reviewer {
                        out += "Check the original account and revision before retrying.\n";
                    } else if matches.is_empty() {
                        out += "No match found. Use Commands → Enable retry after verification.\n";
                    } else {
                        out += &format!(
                            "Possible matches: {}. Inspect discussions before retrying.\n",
                            matches.join(", ")
                        );
                    }
                }
            }
            for n in &r.action.items {
                out += &format!("Draft {n}\n");
            }
            match &r.action.op {
                Operation::Review {
                    summary,
                    comments,
                    verdict,
                } => {
                    if let Some(v) = verdict {
                        out += match v {
                            Verdict::Approve => "Approve\n",
                            Verdict::Changes => "Request changes\n",
                            Verdict::Comment => "Comment only\n",
                        };
                    }
                    if !summary.is_empty() {
                        out += &format!("{summary}\n");
                    }
                    for row in comments {
                        out += &format!(
                            "{} {} {}-{}\n{}\n",
                            row.path,
                            if row.left { "Before" } else { "After" },
                            row.first,
                            row.last,
                            row.body
                        );
                    }
                }
                Operation::Reply { thread, body } => out += &format!("Thread {thread}\n{body}\n"),
                Operation::Resolution { thread, .. } => out += &format!("Thread {thread}\n"),
                Operation::Correct(change) => {
                    out += &format!("Feedback {}\n{}\n", change.id, change.before)
                }
            }
            out.push('\n');
        }
        out
    }
}

#[test]
fn mixed_receipts_keep_confirmed_work_and_require_verification() {
    use rednib_core::publication::{Action, ChangeRequest, Correction, Inline, Kind, Record};
    assert_eq!(completion(&Verdict::Comment, 0, true), "Summary posted");
    assert_eq!(completion(&Verdict::Comment, 0, false), "Feedback posted");
    assert_eq!(completion(&Verdict::Approve, 0, false), "Approved");
    assert!(completion(&Verdict::Changes, 2, true).contains("replies: 2"));
    let mut c = Controls::default();
    c.gitlab = true;
    let mut d = Discussion::default();
    d.threads.push(rednib_core::discussion::Thread {
        id: "thread".into(),
        is_resolved: true,
        ..Default::default()
    });
    let mut work = rednib_core::session::Work::default();
    let resolution = |resolve| Operation::Resolution {
        thread: "thread".into(),
        resolve,
    };
    let inline = |left| Inline {
        left,
        path: "lib.rs".into(),
        first: 1,
        last: 3,
        source: String::new(),
        body: "feedback".into(),
    };
    for (outcome, op) in [
        (
            Outcome::Published("id".into()),
            Operation::Reply {
                thread: "thread".into(),
                body: "sent".into(),
            },
        ),
        (Outcome::Uncertain, resolution(true)),
        (Outcome::InFlight, resolution(false)),
        (
            Outcome::Failed("permission denied".into()),
            Operation::Correct(ChangeRequest {
                kind: Kind::General,
                id: "id".into(),
                before: "original".into(),
                updated: String::new(),
                action: Correction::Delete,
            }),
        ),
        (
            Outcome::Prepared,
            Operation::Review {
                summary: String::new(),
                verdict: Some(Verdict::Changes),
                comments: vec![inline(true), inline(false)],
            },
        ),
        (
            Outcome::Staged("id".into()),
            Operation::Review {
                summary: "pending".into(),
                verdict: Some(Verdict::Approve),
                comments: vec![],
            },
        ),
    ] {
        work.records.push(Record {
            action: Action { items: vec![1], op },
            prior: vec![],
            head: String::new(),
            node: String::new(),
            started: 0,
            reviewer: 0,
            outcome,
        });
    }
    work.discussion = Some(d.clone());
    c.local.active = Some(Session {
        id: 1,
        version: 1,
        source: Change::default(),
        work,
    });
    c.board.fresh = true;
    c.board.data = Some(d);
    let text = c.receipt_text();
    for label in [
        "Partial success",
        "Confirmed · Reply",
        "sent",
        "Possible matches: thread",
        "No match found",
        "Check GitLab",
        "permission denied",
        "Unsent",
        "Before 1-3",
        "After 1-3",
        "Staged draft",
    ] {
        assert!(text.contains(label), "{text}");
    }
    assert!(c.retry_record("2 --risk-duplicate").is_err());
    let mut pending = c.local.active.as_ref().unwrap().work.records[4].clone();
    pending.action.op = Operation::Review {
        verdict: None,
        comments: vec![inline(false)],
        summary: String::new(),
    };
    c.local.active.as_mut().unwrap().work.records.push(pending);
    assert_eq!(c.receipt_text().matches("Request changes").count(), 1);
    c.board.data.as_mut().unwrap().head = "new".into();
    assert!(c.retry_record("3 --risk-duplicate").is_err());
    assert!(c.receipt_text().contains("original account"));
    let dir = tempfile::tempdir().unwrap();
    let mut db = Journal::shared(dir.path()).unwrap();
    let mut source = rednib_app::App::load(&rednib_infra::Demo).changes.remove(0);
    source.number = Some(9);
    let mut session = db.start("github:7", &source, &Review::default()).unwrap();
    let work = c.local.active.take().unwrap().work;
    c.board.data = work.discussion.clone();
    db.save_work(&mut session, work).unwrap();
    c.local.db = Some(db);
    c.local.active = Some(session);
    assert!(c.retry_record("3").is_err());
    assert!(c.retry_record("3 --risk-duplicate").is_ok());
    assert_eq!(
        c.local.active.as_ref().unwrap().work.records[2].outcome,
        Outcome::Cancelled
    );
    assert_eq!(
        c.local.active.as_ref().unwrap().work.records[0].outcome,
        Outcome::Published("id".into())
    );
}
