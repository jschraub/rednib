use super::*;
use crate::{
    gitlab::{self, authenticated},
    sessions::Journal,
};
use rednib_core::{
    inbox::Pull,
    publication::{Action, Inline, Operation, Outcome, Record},
};
use std::{
    io::Write,
    process::{Command, Stdio},
    sync::atomic::AtomicBool,
};

#[test]
fn malformed_or_missing_receipts_require_verification() {
    let (mut s, mut d) = super::tests::example();
    s.work.selection.verdict = Some(Verdict::Approve);
    let plan = Plan::prepare(&s, &d, &Intent::Review);
    let inline = &plan.requests[0];
    assert_eq!(inline.receipt(&json!({"notes":[{"author":{"id":7},"noteable_id":418,"noteable_type":"MergeRequest","body":"Cover this branch","id":5}]}),&d),Outcome::Published("5".into()));
    assert_eq!(inline.receipt(&json!({}), &d), Outcome::Uncertain);
    let approve = &plan.requests[3];
    assert_eq!(
        approve.receipt(&json!({"id":418,"approved_by":[{"user":{"id":7}}]}), &d),
        Outcome::Published(format!("approval:7:{}", d.head))
    );
    assert_eq!(
        approve.receipt(&json!({"id":418,"approved_by":[]}), &d),
        Outcome::Uncertain
    );
    assert!(matches!(
        inline.dispatch(&d, Some("REDNIB_TEST_MISSING_TOKEN_INVALID=")),
        Outcome::Failed(_)
    ));
    assert!(matches!(
        inline.post(Command::new("/missing/glab"), &d),
        Outcome::Failed(_)
    ));
    for status in ["0", "1"] {
        let mut cli = Command::new("/bin/sh");
        cli.args(["-c", "/bin/cat >/dev/null; exit \"$0\"", status]);
        assert_eq!(inline.post(cli, &d), Outcome::Uncertain);
    }
    d.general.push(rednib_core::discussion::Message {
        viewer_did_author: true,
        body: s.work.selection.summary.clone(),
        id: "5".into(),
        ..Default::default()
    });
    let mut record = plan.requests[2].record(&s, &d).unwrap();
    assert_eq!(record.prior, ["5"]);
    let reply = plan.requests[1].record(&s, &d).unwrap();
    s.work.final_batch = Some(0);
    s.work.records.push(Record {
        outcome: Outcome::Published("9".into()),
        ..reply
    });
    assert_eq!(s.work.confirmed_review(), Some((Verdict::Comment, 1)));
    s.work.records[0].node = "other".into();
    assert!(s.work.confirmed_review().is_none());
    record.action.op = Operation::Review {
        verdict: Some(Verdict::Comment),
        summary: String::new(),
        comments: vec![
            Inline::map(
                s.source.comparison.as_ref().unwrap(),
                &s.work.items[0],
                false,
            )
            .unwrap();
            2
        ],
    };
    assert!(record.action.op.matches(&d, &d.head).is_empty());
    let root = tempfile::tempdir().unwrap();
    let mut db = Journal::shared(root.path()).unwrap();
    let bad = Client {
        login: "ren",
        uid: 7,
        pull: &Pull::default(),
        token: None,
    };
    assert!(
        bad.submit(&mut db, &mut s, &plan, &AtomicBool::default())
            .is_err()
    );
}

pub struct Client<'a> {
    pub login: &'a str,
    pub uid: u64,
    pub pull: &'a Pull,
    pub token: Option<&'a str>,
}

impl Client<'_> {
    pub fn submit(
        &self,
        db: &mut Journal,
        s: &mut Session,
        plan: &Plan,
        stop: &AtomicBool,
    ) -> Result<(), String> {
        let d = &plan.snapshot;
        if d.login != self.login
            || d.reviewer != self.uid
            || d.proposal != self.pull.id
            || self.pull.repo != s.source.project
            || s.source.number != Some(self.pull.number)
        {
            return Err("GitLab account or project changed".into());
        }
        plan.submit(
            db,
            s,
            stop,
            |s| {
                let diff = gitlab::comparison(self.login, self.uid, self.pull, self.token, stop)
                    .map_err(|e| e.advice())?;
                if Some(&diff) != s.source.comparison.as_ref() {
                    return Err("Comparison changed / review again".into());
                }
                gitlab::discussion(self.login, self.uid, self.pull, self.token, stop)
                    .map_err(|e| e.advice().into())
            },
            |request| request.dispatch(d, self.token),
        )
    }
}

impl Request {
    fn dispatch(&self, d: &Discussion, token: Option<&str>) -> Outcome {
        let Ok(cli) = authenticated(Command::new("glab"), token) else {
            return Outcome::Failed("Check GitLab credentials".into());
        };
        self.post(cli, d)
    }
    fn post(&self, mut cli: Command, d: &Discussion) -> Outcome {
        let Ok(mut child) = cli
            .current_dir("/")
            .args([
                "api",
                "--hostname",
                "gitlab.com",
                "--method",
                "POST",
                "--input",
                "-",
                &self.endpoint,
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
        else {
            return Outcome::Failed("Could not start glab".into());
        };
        let sent = child
            .stdin
            .take()
            .unwrap()
            .write_all(self.body.to_string().as_bytes());
        let output = child.wait_with_output();
        let Some(output) = output
            .ok()
            .filter(|out| sent.is_ok() && out.status.success())
        else {
            return Outcome::Uncertain;
        };
        let Ok(value) = serde_json::from_slice::<Value>(&output.stdout) else {
            return Outcome::Uncertain;
        };
        self.receipt(&value, d)
    }
    fn receipt(&self, value: &Value, d: &Discussion) -> Outcome {
        if self.endpoint.ends_with("/approve") {
            if value["id"] == d.proposal
                && value["approved_by"]
                    .as_array()
                    .is_some_and(|rows| rows.iter().any(|r| r["user"]["id"] == d.reviewer))
            {
                return Outcome::Published(format!("approval:{}:{}", d.reviewer, d.head));
            }
            return Outcome::Uncertain;
        }
        let note = if self.endpoint.ends_with("/discussions") {
            &value["notes"][0]
        } else {
            value
        };
        if note["author"]["id"] == d.reviewer
            && note["noteable_id"] == d.proposal
            && note["noteable_type"] == "MergeRequest"
            && note["body"] == self.body["body"]
            && let Some(id) = note["id"].as_u64().filter(|id| *id != 0)
        {
            return Outcome::Published(id.to_string());
        }
        Outcome::Uncertain
    }
    fn record(&self, s: &Session, d: &Discussion) -> Result<Record, &'static str> {
        let body = self.body["body"].as_str().unwrap_or_default().to_string();
        let op = if self.endpoint.ends_with("/approve") {
            Operation::Review {
                summary: String::new(),
                comments: vec![],
                verdict: Some(Verdict::Approve),
            }
        } else if let Some(n) = self.item
            && let Some(Link::Reply(thread)) = &s.work.items[n - 1].link
        {
            Operation::Reply {
                thread: thread.clone(),
                body,
            }
        } else {
            let mut comments = vec![];
            let summary = if self.body.get("position").is_some() {
                let n = self.item.unwrap();
                let mut row = Inline::map(
                    s.source.comparison.as_ref().unwrap(),
                    &s.work.items[n - 1],
                    s.work.selection.fallback.contains(&n),
                )?;
                row.body = body;
                comments.push(row);
                String::new()
            } else {
                body
            };
            Operation::Review {
                summary,
                comments,
                verdict: Some(Verdict::Comment),
            }
        };
        let prior = op
            .matches(d, &d.head)
            .iter()
            .map(|m| m.id.clone())
            .collect();
        Ok(Record {
            prior,
            action: Action {
                items: self.item.into_iter().collect(),
                op,
            },
            outcome: Outcome::Prepared,
            started: 0,
            head: d.head.clone(),
            reviewer: d.reviewer,
            node: d.node.clone(),
        })
    }
}

impl Plan {
    pub(super) fn submit(
        &self,
        db: &mut Journal,
        s: &mut Session,
        stop: &AtomicBool,
        read: impl Fn(&Session) -> Result<Discussion, String>,
        send: impl Fn(&Request) -> Outcome,
    ) -> Result<(), String> {
        let d = &self.snapshot;
        let requests = self.confirm(s, d)?;
        let mut work = s.work.clone();
        let start = work.records.len();
        work.final_batch = (self.intent == Intent::Review).then_some(start);
        for request in requests {
            work.records.push(request.record(s, d)?);
        }
        let _guard = db
            .reserve_for(s, &format!("gitlab:{}", d.reviewer), work)
            .map_err(|e| e.to_string())?;
        db.send_reserved(
            s,
            start,
            stop,
            |s, index| {
                let mut current = read(s)?;
                for record in &s.work.records[start..index] {
                    let id = record.outcome.published_id();
                    let Some(id) = id.filter(|id| {
                        record
                            .action
                            .op
                            .matches(&current, &record.head)
                            .iter()
                            .any(|m| &m.id == *id)
                    }) else {
                        return Err("Published feedback changed / refresh GitLab".into());
                    };
                    current.general.retain(|m| &m.id != id);
                    for t in &mut current.threads {
                        t.messages.retain(|m| &m.id != id);
                    }
                    current.threads.retain(|t| !t.messages.is_empty());
                }
                if &current != d {
                    return Err("GitLab state changed / refresh preview".into());
                }
                Ok(())
            },
            |i, _| send(&requests[i]),
        )
    }
}
