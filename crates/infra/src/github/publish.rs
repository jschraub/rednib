use super::Github;
use rednib_core::publication::*;
use serde_json::{Value, json};
fn thread(row: &Inline) -> Value {
    let side = if row.left { "LEFT" } else { "RIGHT" };
    let mut v = json!({"path":row.path,"body":row.body,"line":row.last,"side":side});
    if row.first != row.last {
        v["startLine"] = json!(row.first);
        v["startSide"] = json!(side)
    }
    v
}
impl Github {
    pub(crate) fn dispatch(&self, record: &Record) -> Outcome {
        let (name, input, fields, object, expected) = match &record.action.op {
            Operation::Review {
                summary,
                comments,
                verdict: Some(verdict),
            } => (
                "addPullRequestReview",
                json!({"pullRequestId":record.node,"commitOID":record.head,"body":summary,"event":verdict.event(),"threads":comments.iter().map(thread).collect::<Vec<_>>()}),
                "pullRequestReview{id state url}",
                "pullRequestReview",
                verdict.state(),
            ),
            Operation::Resolution { thread, resolve } => (
                if *resolve {
                    "resolveReviewThread"
                } else {
                    "unresolveReviewThread"
                },
                json!({"threadId":thread}),
                "thread{id isResolved}",
                "thread",
                "",
            ),
            Operation::Reply { thread, body } => (
                "addPullRequestReviewThreadReply",
                json!({"pullRequestReviewThreadId":thread,"body":body}),
                "comment{id state url}",
                "comment",
                "SUBMITTED",
            ),
            Operation::Review { verdict: None, .. } => return Outcome::Failed("No verdict".into()),
        };
        let mut ty = name.to_string();
        ty[..1].make_ascii_uppercase();
        let query = format!("mutation($input:{ty}Input!){{{name}(input:$input){{{fields}}}}}");
        let t = &self.transport;
        let Ok(response) = t
            .client
            .post(format!("{}/graphql", t.base))
            .bearer_auth(&t.token)
            .json(&json!({"query":query,"variables":{"input":input}}))
            .send()
        else {
            return Outcome::Uncertain;
        };
        let status = response.status().as_u16();
        if matches!(status, 401 | 403 | 429) {
            return Outcome::Failed(format!("GitHub HTTP {status}"));
        }
        if status != 200 {
            return Outcome::Uncertain;
        }
        let Ok(v) = response.json::<Value>() else {
            return Outcome::Uncertain;
        };
        let result = &v["data"][name][object];
        let Some(id) = result["id"].as_str() else {
            return Outcome::Uncertain;
        };
        if let Operation::Resolution { thread, resolve } = &record.action.op {
            return if id == thread && result["isResolved"] == *resolve && v["errors"].is_null() {
                Outcome::Published(id.into())
            } else {
                Outcome::Uncertain
            };
        }
        if result["state"] == "PENDING" {
            return Outcome::Staged(id.into());
        }
        if !v["errors"].is_null() || result["state"] != expected {
            return Outcome::Uncertain;
        }
        Outcome::Published(id.into())
    }
}
#[test]
fn multi_line_request_has_both_endpoints() {
    let row = Inline {
        path: "lib.rs".into(),
        left: true,
        first: 3,
        last: 5,
        body: "text".into(),
        source: "private context".into(),
    };
    assert_eq!(
        thread(&row),
        json!({"path":"lib.rs","body":"text","line":5,"startLine":3,"side":"LEFT","startSide":"LEFT"})
    );
}
