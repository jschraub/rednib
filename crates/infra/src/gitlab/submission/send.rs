use super::*;
use crate::{
    gitlab::{self, authenticated},
    sessions::Journal,
};
use rednib_core::{
    inbox::Pull,
    publication::{Action, Correction, Inline, Operation, Outcome, Record},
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

#[test]
fn corrections_bind_the_original_note_and_approval() {
    use rednib_core::{
        discussion::Message,
        publication::{ChangeRequest, Kind, verify},
    };
    let (s, mut d) = super::tests::example();
    let note = Message {
        id: "123".into(),
        viewer_did_author: true,
        viewer_can_update: true,
        viewer_can_delete: true,
        body: "before".into(),
        updated_at: "today".into(),
        ..Default::default()
    };
    d.general.push(note.clone());
    let change = ChangeRequest {
        kind: Kind::General,
        id: note.id.clone(),
        before: note.body.clone(),
        updated: note.updated_at.clone(),
        action: Correction::Edit("after".into()),
    };
    let edit = Plan::prepare(&s, &d, &Intent::Correct(change.clone()));
    let req = &edit.confirm(&s, &d).unwrap()[0];
    assert_eq!(req.method(), "PUT");
    assert_eq!(req.body, json!({"body":"after"}));
    assert!(req.endpoint.ends_with("/notes/123"));
    let mut response = json!({"id":123,"author":{"id":7},"noteable_type":"MergeRequest","noteable_id":418,"body":"after"});
    assert_eq!(req.receipt(&response, &d), Outcome::Published("123".into()));
    response["id"] = json!(999);
    assert_eq!(req.receipt(&response, &d), Outcome::Uncertain);
    let delete = Intent::Correct(ChangeRequest {
        action: Correction::Delete,
        ..change
    });
    let plan = Plan::prepare(&s, &d, &delete);
    let req = &plan.confirm(&s, &d).unwrap()[0];
    assert_eq!(req.method(), "DELETE");
    assert_eq!(req.receipt(&response, &d), Outcome::Uncertain);
    let mut cli = Command::new("/bin/sh");
    cli.args(["-c", "/bin/cat >/dev/null"]);
    assert_eq!(req.post(cli, &d), Outcome::Published("123".into()));
    d.general[0].updated_at = "later".into();
    assert!(edit.confirm(&s, &d).is_err() && plan.confirm(&s, &d).is_err());
    assert!(Plan::prepare(&s, &d, &delete).requests.is_empty());
    d.general[0].id = "../123".into();
    let bad = Intent::Correct(ChangeRequest {
        kind: Kind::General,
        id: "../123".into(),
        before: "before".into(),
        updated: "later".into(),
        action: Correction::Delete,
    });
    assert!(Plan::prepare(&s, &d, &bad).requests.is_empty());
    d.merge_access.as_mut().unwrap().approved_by_viewer = Some(true);
    d.reviews.push(Message {
        id: "approval:7".into(),
        state: Some("APPROVED".into()),
        viewer_did_author: true,
        ..Default::default()
    });
    let withdraw = Intent::Correct(ChangeRequest {
        kind: Kind::Summary,
        id: "approval:7".into(),
        before: String::new(),
        updated: String::new(),
        action: Correction::Withdraw("local only".into()),
    });
    let plan = Plan::prepare(&s, &d, &withdraw);
    let req = &plan.confirm(&s, &d).unwrap()[0];
    assert_eq!(req.method(), "POST");
    assert!(req.endpoint.ends_with("/unapprove"));
    assert_eq!(req.body, json!({}));
    let mut records = [req.record(&s, &d).unwrap()];
    records[0].outcome = req.receipt(&json!({"id":418,"approved_by":[{"user":{"id":7}}]}), &d);
    verify(&mut records, &d);
    assert!(records[0].needs_check());
    d.merge_access.as_mut().unwrap().approved_by_viewer = Some(false);
    d.reviews.clear();
    verify(&mut records, &d);
    assert_eq!(records[0].outcome, Outcome::Published("approval:7".into()));
    assert_eq!(
        req.receipt(&json!({"id":418,"approved_by":[{"user":{"id":8}}]}), &d),
        records[0].outcome
    );
}

#[test]
fn resolution_follows_only_a_verified_reply() {
    use rednib_core::discussion::Message;
    use std::cell::{Cell, RefCell};
    for mode in ["ambiguous", "denied", "success"] {
        let home = tempfile::tempdir().unwrap();
        let (sample, mut d) = super::tests::example();
        let mut db = Journal::shared(home.path()).unwrap();
        let mut s = db
            .start("gitlab:7", &sample.source, &Default::default())
            .unwrap();
        db.save_work(&mut s, sample.work).unwrap();
        let one = |item, resolve| Intent::One { item, resolve };
        let mut review = Plan::prepare(&s, &d, &Intent::Review);
        assert!(review.single(&s, &d, "").is_err());
        for intent in [one(1, true), one(3, true), one(2, false), one(0, false)] {
            assert!(Plan::prepare(&s, &d, &intent).confirm(&s, &d).is_err());
        }
        for item in [1, 3] {
            let plan = Plan::prepare(&s, &d, &one(item, false));
            let req = plan.confirm(&s, &d).unwrap();
            assert_eq!(req.len(), 1);
            assert_eq!(req[0].item, Some(item));
            assert!(!plan.render().contains("Please add a test"));
        }
        d.threads[0].viewer_can_resolve = true;
        let plan = Plan::prepare(&s, &d, &one(3, true));
        let remote = RefCell::new(d.clone());
        let calls = Cell::new(0);
        let result = plan.submit(
            &mut db,
            &mut s,
            &AtomicBool::default(),
            |_| Ok(remote.borrow().clone()),
            |req| {
                calls.set(calls.get() + 1);
                if calls.get() == 1 {
                    assert_eq!(req.item, Some(3));
                    remote.borrow_mut().threads[0].messages.push(Message {
                        id: "124".into(),
                        body: "Agreed".into(),
                        viewer_did_author: true,
                        ..Default::default()
                    });
                    if mode == "ambiguous" {
                        return Outcome::Uncertain;
                    }
                    return Outcome::Published("124".into());
                }
                assert_eq!(req.method(), "PUT");
                assert_eq!(req.body, json!({"resolved":true}));
                if mode == "denied" {
                    return Outcome::Failed("Denied".into());
                }
                req.receipt(&json!({"id":"abc","notes":[{"resolved":true}]}), &d)
            },
        );
        assert_eq!(result.is_ok(), mode == "success");
        assert_eq!(calls.get(), if mode == "ambiguous" { 1 } else { 2 });
        assert_eq!(s.work.published(3), mode != "ambiguous");
        assert!(!s.work.published(1) && s.work.confirmed_review().is_none());
        assert_eq!(
            db.claim(s.id, false).unwrap().work.selection.summary,
            "Please add a test"
        );
        d.threads[0].is_resolved = true;
        d.threads[0].viewer_can_unresolve = true;
        let reopen = Plan::prepare(
            &s,
            &d,
            &Intent::Resolution {
                thread: "abc".into(),
                resolve: false,
            },
        );
        assert_eq!(reopen.confirm(&s, &d).is_ok(), mode != "ambiguous");
        let req = &reopen.requests[0];
        assert_eq!(req.body, json!({"resolved":false}));
        assert_eq!(req.receipt(&json!({"id":"other"}), &d), Outcome::Uncertain);
    }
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
    fn method(&self) -> &'static str {
        match &self.operation {
            Some(Operation::Correct(change)) => match change.action {
                Correction::Edit(_) => "PUT",
                Correction::Delete => "DELETE",
                Correction::Withdraw(_) => "POST",
            },
            Some(Operation::Resolution { .. }) => "PUT",
            _ => "POST",
        }
    }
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
                self.method(),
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
        if let Some(Operation::Correct(change)) = &self.operation
            && change.action == Correction::Delete
            && output.stdout.is_empty()
        {
            return Outcome::Published(change.id.clone());
        }
        let Ok(value) = serde_json::from_slice::<Value>(&output.stdout) else {
            return Outcome::Uncertain;
        };
        self.receipt(&value, d)
    }
    fn receipt(&self, value: &Value, d: &Discussion) -> Outcome {
        if let Some(Operation::Resolution { thread, resolve }) = &self.operation {
            return if value["id"] == *thread && value["notes"][0]["resolved"] == *resolve {
                Outcome::Published(thread.clone())
            } else {
                Outcome::Uncertain
            };
        }
        if let Some(Operation::Correct(change)) = &self.operation {
            match &change.action {
                Correction::Withdraw(_) => {
                    return if value["id"] == d.proposal
                        && value["approved_by"].as_array().is_some_and(|rows| {
                            rows.iter().all(|r| {
                                r["user"]["id"].as_u64().is_some_and(|id| id != d.reviewer)
                            })
                        }) {
                        Outcome::Published(change.id.clone())
                    } else {
                        Outcome::Uncertain
                    };
                }
                Correction::Delete => return Outcome::Uncertain,
                Correction::Edit(_)
                    if value["id"].as_u64().map(|v| v.to_string()).as_ref() != Some(&change.id) =>
                {
                    return Outcome::Uncertain;
                }
                _ => (),
            }
        }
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
        let op = if let Some(op) = &self.operation {
            op.clone()
        } else if self.endpoint.ends_with("/approve") {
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
