//! OpenCode emits complete text parts. Never splice separate parts or attempts.
use rednib_core::{
    context::Approval,
    findings::{Finding, Fragment, Report, Status},
};
use serde::Deserialize;
use serde_json::Value;
use std::collections::HashSet;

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
    fn invalid(&mut self, reason: &'static str, text: &str) {
        self.damaged = true;
        self.report.fragments.push(Fragment {
            attempt: self.attempt,
            reason,
            text: text.to_owned(),
        });
    }
    pub fn event(&mut self, line: &str) {
        let Ok(event) = serde_json::from_str::<Value>(line) else {
            self.invalid("Unreadable event", line);
            return;
        };
        match event["type"].as_str() {
            Some("retry") => {
                self.attempt += 1;
                self.damaged = false;
                self.valid = false;
                self.seen.clear();
            }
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
            Some("step_start" | "step_finish" | "tool_use" | "reasoning") => (),
            _ => self.invalid("Unknown stream event", ""),
        }
    }
    fn response(&mut self, text: &str) {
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

#[cfg(test)]
mod tests {
    use super::*;
    use rednib_core::{
        Change,
        comparison::{Comparison, Patch, Pins},
        context::Preview,
    };
    use serde_json::json;
    fn approval() -> Approval {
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
    fn finding() -> Value {
        json!({"path":"lib.rs","side":"After","first":1,"last":2,"message":"Missing bounds check","severity":"high","confidence":"medium","category":"correctness","evidence":"Index from request","remedy":"Validate index","limitations":[]})
    }
    fn text(id: &str, s: &str) -> String {
        json!({"type":"text","part":{"id":id,"text":s}}).to_string()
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
