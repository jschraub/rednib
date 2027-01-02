//! OpenCode emits complete text parts. Never splice separate parts or attempts.
use rednib_core::{
    context::Approval,
    findings::{Finding, Fragment, Report, Status},
};
use serde::Deserialize;
use serde_json::Value;
use std::collections::HashSet;
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};

/// The destination and pins come from the approval, never from the agent
/// or the row that happens to have focus when a response arrives.
pub struct Feed {
    pub stop: std::sync::mpsc::Sender<()>,
    pub workspace: String,
    pub project: String,
    pub id: u64,
    pub patches: Vec<String>,
    pub started: u64,
    pub interrupted_before_launch: bool,
    pub report: Report,
    pub updates: Receiver<Report>,
}
impl Feed {
    pub fn snapshot(&self, generation: i64) -> rednib_core::session::SavedReport {
        rednib_core::session::SavedReport {
            generation,
            pins: self.report.pins.clone(),
            patches: self.patches.clone(),
            findings: self.report.findings.clone(),
            covered: self.report.covered.clone(),
            complete: matches!(self.report.status, Status::Complete | Status::Empty),
            started: self.started,
        }
    }
    pub fn restore(approval: &Approval, saved: &rednib_core::session::SavedReport) -> Option<Self> {
        if &saved.pins != approval.pins()
            || saved.patches.iter().any(|p| approval.patch(p).is_none())
            || saved
                .findings
                .iter()
                .any(|f| !saved.patches.contains(&f.path) || f.validate(approval).is_err())
            || saved.covered.iter().any(|p| !saved.patches.contains(p))
            || (saved.complete
                && super::recovery::now().saturating_sub(saved.started) >= 90 * 86400)
        {
            return None;
        }
        let mut feed = Self::channel(approval).0;
        feed.started = saved.started;
        feed.patches.clone_from(&saved.patches);
        feed.report.findings.clone_from(&saved.findings);
        feed.report.covered.clone_from(&saved.covered);
        feed.report.status = if !saved.complete {
            feed.report.limitations.push(
                "Interrupted / provider outcome unknown / restart explicitly or discard".into(),
            );
            Status::Incomplete
        } else if saved.findings.is_empty() {
            Status::Empty
        } else {
            Status::Complete
        };
        Some(feed)
    }
    pub fn cancel(&mut self) {
        if self.report.status == Status::Running {
            let _ = self.stop.send(());
            self.updates = std::sync::mpsc::channel().1;
            self.report.status = Status::Incomplete;
            self.report
                .limitations
                .push("Cancelled by reviewer / remote outcome unknown".into());
        }
    }
    pub(super) fn channel(approval: &Approval) -> (Self, SyncSender<Report>, Receiver<()>) {
        let (tx, updates) = sync_channel(2);
        let (stop, cancelled) = std::sync::mpsc::channel();
        let (workspace, project, id) = approval.target();
        (
            Self {
                stop,
                workspace: workspace.into(),
                project: project.into(),
                id,
                patches: approval.patch_paths().map(str::to_owned).collect(),
                started: super::recovery::now(),
                interrupted_before_launch: false,
                report: Report::new(approval.pins().clone()),
                updates,
            },
            tx,
            cancelled,
        )
    }
    /// Stored decisions establish neither full coverage nor a completed run.
    pub fn retained(approval: &Approval, decisions: &rednib_core::assessment::Decisions) -> Self {
        let mut feed = Self::channel(approval).0;
        feed.report.findings = decisions
            .originals()
            .filter(|f| f.validate(approval).is_ok())
            .cloned()
            .collect();
        feed.report.status = Status::Incomplete;
        feed.report
            .limitations
            .push("Restored assessed findings only / previous coverage unavailable".into());
        feed
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Response {
    findings: Vec<Value>,
    #[serde(default)]
    covered: Vec<String>,
    #[serde(default)]
    limitations: Vec<String>,
}

pub struct Stream<'a> {
    approval: &'a Approval,
    pub report: Report,
    attempt: usize,
    seen: HashSet<String>,
    valid: bool,
    damaged: bool,
}
impl<'a> Stream<'a> {
    /// Each event can only append evidence or advance a tool counter.
    /// Ignore lifecycle and reasoning events when scheduling repaints.
    #[cfg(target_os = "linux")]
    pub(super) fn progress(&self) -> [usize; 6] {
        let r = &self.report;
        [
            r.findings.len(),
            r.covered.len(),
            r.fragments.len(),
            r.limitations.len(),
            r.tools.reads,
            r.tools.failed,
        ]
    }
    pub fn new(approval: &'a Approval) -> Self {
        Self {
            approval,
            report: Report::new(approval.pins().clone()),
            attempt: 1,
            seen: Default::default(),
            valid: false,
            damaged: false,
        }
    }
    pub(super) fn invalid(&mut self, reason: &'static str, text: &str) {
        self.damaged = true;
        self.report.fragments.push(Fragment {
            attempt: self.attempt,
            reason,
            text: text.to_owned(),
        });
    }
    pub(super) fn retry(&mut self) {
        self.attempt += 1;
        self.damaged = false;
        self.valid = false;
        self.seen.clear();
    }
    pub fn event(&mut self, line: &str) {
        let Ok(event) = serde_json::from_str::<Value>(line) else {
            self.invalid("Unreadable event", line);
            return;
        };
        match event["type"].as_str() {
            Some("retry") => self.retry(),
            Some("error") => self.invalid("Agent reported failure", ""),
            Some("text") => {
                let part = &event["part"];
                if let Some(id) = part["id"].as_str()
                    && !self.seen.insert(id.into())
                {
                    return;
                }
                if let Some(text) = part["text"].as_str() {
                    self.response(text)
                } else {
                    self.invalid("Missing response text", "")
                }
            }
            Some("tool_use") => {
                let part = &event["part"];
                // Never retain tool arguments, output or arbitrary tool names.
                if part["tool"] != "review_read" {
                    self.invalid("Unexpected tool activity", "");
                    return;
                }
                match part["state"]["status"].as_str() {
                    Some("completed") => self.report.tools.reads += 1,
                    Some("error") => {
                        self.report.tools.failed += 1;
                        if self.report.tools.failed == 1 {
                            self.report
                                .limitations
                                .push("A pinned read failed. Coverage may be incomplete.".into());
                        }
                    }
                    Some("pending" | "running") => (),
                    _ => self.invalid("Unknown tool outcome", ""),
                }
            }
            Some("step_start" | "step_finish" | "reasoning") => (),
            _ => self.invalid("Unknown stream event", ""),
        }
    }
    pub fn receive(
        &mut self,
        events: impl IntoIterator<Item = std::io::Result<String>>,
        mut update: impl FnMut(&Report),
    ) {
        for event in events {
            let Ok(line) = event else {
                self.invalid("Interrupted event stream", "");
                break;
            };
            self.event(&line);
            update(&self.report);
        }
    }
    pub(super) fn response(&mut self, text: &str) {
        let Ok(response) = serde_json::from_str::<Response>(text) else {
            self.invalid("Invalid response schema", text);
            return;
        };
        self.valid = true;
        for path in response.covered {
            if self.approval.patch(&path).is_none() {
                self.invalid("Unapproved coverage claim", &path)
            } else if !self.report.covered.contains(&path) {
                self.report.covered.push(path)
            }
        }
        for limit in response.limitations {
            if !self.report.limitations.contains(&limit) {
                self.report.limitations.push(limit)
            }
        }
        for raw in response.findings {
            let finding = serde_json::from_value::<Finding>(raw.clone())
                .map_err(|_| "Invalid finding schema")
                .and_then(|f| {
                    f.validate(self.approval)?;
                    Ok(f)
                });
            match finding {
                Ok(f) if !self.report.findings.contains(&f) => self.report.findings.push(f),
                Ok(_) => (),
                Err(reason) => self.invalid(reason, &raw.to_string()),
            }
        }
    }
    pub fn finish(mut self, success: bool) -> Report {
        self.report.status = if !success || self.damaged || !self.valid {
            Status::Incomplete
        } else if self.report.findings.is_empty() {
            Status::Empty
        } else {
            Status::Complete
        };
        self.report
    }
}

/// Replay fixture text through the same validator used for OpenCode parts.
/// No process, network, or access to the user's checkout.
pub fn simulate(approval: Approval) -> Feed {
    use serde_json::json;
    let (feed, tx, cancelled) = Feed::channel(&approval);
    std::thread::spawn(move || {
        let mut stream = Stream::new(&approval);
        let mut count = 0;
        for path in approval.patch_paths() {
            let file = rednib_core::Diff::parse(path.into(), approval.patch(path).unwrap());
            let Some(first) = file
                .lines
                .iter()
                .find(|l| l.marker() == '+')
                .and_then(|l| l.after)
            else {
                continue;
            };
            if !matches!(
                cancelled.recv_timeout(std::time::Duration::from_millis(650)),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout)
            ) {
                return;
            }
            let (message, evidence, remedy) = if path == "CHANGELOG.md" {
                (
                    "Release note repeats the PR title",
                    "The entry names the change without explaining its effect on users.",
                    "Describe the user-visible effect.",
                )
            } else {
                (
                    "Missing input case is untested",
                    "The supplied patch adds a step before update() without a test for missing input.",
                    "Exercise the missing input case in a test.",
                )
            };
            let part = json!({"findings":[{"path":path,"side":"After","first":first,"last":first,
                "severity":"medium","confidence":"low","category":"Demo","message":message,
                "evidence":evidence,"remedy":remedy,"limitations":["Simulated response"]}],"covered":[path]});
            let event =
                json!({"type":"text","part":{"id":path,"text":part.to_string()}}).to_string();
            count += 1;
            stream.event(&event);
            if tx.send(stream.report.clone()).is_err() {
                return;
            }
        }
        if count == 0 {
            stream
                .report
                .limitations
                .push("No approved additions to inspect".into());
        }
        let _ = tx.send(stream.finish(count > 0));
    });
    feed
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use rednib_core::{
        Change,
        comparison::{Comparison, Patch, Pins},
        context::Preview,
    };
    use serde_json::json;
    pub(crate) fn approval() -> Approval {
        let pin = || "a".repeat(40).try_into().unwrap();
        let source = Change {
            id: 1,
            project: "org/ui".into(),
            comparison: Some(Comparison {
                pins: Pins {
                    base: pin(),
                    target: pin(),
                    head: pin(),
                },
                truncated: false,
                files: vec![Patch {
                    filename: "lib.rs".into(),
                    previous_filename: None,
                    status: "modified".into(),
                    additions: None,
                    deletions: None,
                    patch: Some("@@ -5 +1,2 @@\n-old\n+new\n+more\n@@ -10 +4 @@\n last".into()),
                }],
            }),
            ..Default::default()
        };
        Preview::new("work", &source, &Default::default(), &Default::default())
            .approve()
            .unwrap()
    }
    #[test]
    fn stored_report_is_bound_to_approved_paths_and_revision() {
        let a = approval();
        let mut saved = Feed::channel(&a).0.snapshot(1);
        saved.complete = true;
        assert_eq!(
            Feed::restore(&a, &saved).unwrap().report.status,
            Status::Empty
        );
        saved.covered.push("excluded".into());
        assert!(Feed::restore(&a, &saved).is_none());
        saved.covered.clear();
        saved.started = 0;
        assert!(Feed::restore(&a, &saved).is_none());
    }
    pub(crate) fn finding() -> Value {
        json!({"path":"lib.rs","side":"After","first":1,"last":2,"message":"Missing bounds check","severity":"high","confidence":"medium","category":"correctness","evidence":"Index from request","remedy":"Validate index","limitations":[]})
    }
    fn text(id: &str, s: &str) -> String {
        json!({"type":"text","part":{"id":id,"text":s}}).to_string()
    }
    #[test]
    fn interrupted_transport_keeps_evidence_without_storing_tool_payloads() {
        let approval = approval();
        let mut stream = Stream::new(&approval);
        let event = json!({"type":"tool_use","part":{"tool":"review_read","state":{"status":"error","input":"private-input","output":"private-output"}}});
        let mut updates = vec![];
        stream.receive(
            [
                Ok(text("first", &json!({"findings":[finding()]}).to_string())),
                Ok(event.to_string()),
                Err(std::io::Error::other("private-error")),
            ],
            |r| updates.push((r.findings.len(), r.tools.failed)),
        );
        let r = stream.finish(true);
        assert_eq!(updates, [(1, 0), (1, 1)]);
        assert_eq!(r.status, Status::Incomplete);
        assert_eq!(r.findings.len(), 1);
        assert_eq!(r.fragments.len(), 1);
        assert!(r.fragments[0].text.is_empty());
        assert_eq!(r.limitations.len(), 1);
        assert!(!r.limitations[0].contains("private"));
    }
    #[test]
    fn partial_results_preserve_valid_findings_and_reject_fabricated_ranges() {
        let approval = approval();
        for (field, value) in [
            ("path", json!(".env")),
            ("side", json!("Before")),
            ("side", json!("left")),
            ("first", json!(0)),
            ("last", json!(4)),
            ("last", json!(99)),
            ("first", json!(true)),
            ("confidence", json!("sure")),
            ("evidence", json!(" ")),
            ("blocking", json!(true)),
        ] {
            let mut bad = finding();
            bad[field] = value;
            let mut stream = Stream::new(&approval);
            let event=text("a",&json!({"findings":[finding(),bad],"covered":["lib.rs"],"limitations":["No tests run"]}).to_string());
            stream.event(&event);
            stream.event(&event);
            let report = stream.finish(true);
            assert_eq!(report.status, Status::Incomplete);
            assert_eq!(report.findings.len(), 1);
            assert_eq!(report.fragments.len(), 1);
            assert_eq!(report.covered, ["lib.rs"]);
            assert_eq!(report.limitations, ["No tests run"]);
        }
    }
    #[test]
    fn retries_never_splice_or_erase_evidence() {
        let approval = approval();
        let mut stream = Stream::new(&approval);
        stream.event(&text("a", r#"{"findings":["#));
        stream.event(&text("b", "]}"));
        assert_eq!(stream.finish(true).status, Status::Incomplete);
        let mut stream = Stream::new(&approval);
        stream.event(&text("a", "Readable fragment"));
        stream.event(r#"{"type":"retry"}"#);
        let valid = json!({"findings":[finding()]}).to_string();
        stream.event(&text("a", &valid));
        stream.event(&text("b", &valid));
        let report = stream.finish(true);
        assert_eq!(report.status, Status::Complete);
        assert_eq!(report.findings.len(), 1);
        assert_eq!(report.fragments[0].text, "Readable fragment");
        assert_eq!(report.fragments[0].attempt, 1);
        let mut stream = Stream::new(&approval);
        stream.event(&text("a", &valid));
        stream.event(r#"{"type":"text""#);
        let report = stream.finish(false);
        assert_eq!(report.status, Status::Incomplete);
        assert_eq!(report.findings.len(), 1);
        assert_eq!(
            Stream::new(&approval).finish(true).status,
            Status::Incomplete
        );
        let mut stream = Stream::new(&approval);
        stream.event(&text("empty", r#"{"findings":[]}"#));
        assert_eq!(stream.finish(true).status, Status::Empty);
    }
}
