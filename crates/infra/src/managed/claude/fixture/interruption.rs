use super::*;
use crate::managed::{recovery::Recovery, results::Feed, sandbox::Sent};
use rednib_core::managed::Interruption;
use std::time::{Duration, Instant};

fn event(stream: &mut Stream<'_>, line: &str) {
    let value: Value = serde_json::from_str(line).unwrap();
    if value["type"] != "error" {
        review_result(stream, line);
        return;
    }
    let (reason, message) = match value["code"].as_str() {
        Some("authentication_failed") => (
            Interruption::Authentication,
            "Sign in again / restart explicitly",
        ),
        Some("quota_exceeded") => (
            Interruption::Quota,
            "Quota exhausted / wait before restarting",
        ),
        _ => (Interruption::Unknown, "Provider outcome unknown"),
    };
    assert_eq!(
        reason.restart_delay(
            &Review {
                max_retries: Some(3),
                ..Default::default()
            },
            0
        ),
        None
    );
    stream.report.limitations.push(message.into());
    stream.invalid("Interrupted Claude review", "");
}

// Each synthetic runtime writes one validated partial result before either
// waiting in backoff or reporting its own final outcome.
fn launch(change: &Change, code: &str, limit: Duration) -> Feed {
    let source = Demo::pinned(change).unwrap();
    let approval = Preview::new("default", &source, &Default::default(), &Default::default())
        .approve()
        .unwrap();
    let result = json!({"type":"result","is_error":false,"result":json!({"findings":[],"covered":["CHANGELOG.md"]}).to_string()});
    let mut child = Command::new("/usr/bin/python3")
        .env_clear()
        .current_dir("/")
        .args([
            "-I",
            "-c",
            r#"
import json,sys,time
print(sys.stdin.readline().strip(),flush=True)
code=sys.stdin.readline().strip()
if code=="backoff":
    time.sleep(30)
elif code!="success":
    print(json.dumps({"type":"error","code":code,"detail":"PRIVATE SENTINEL"}))
"#,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    writeln!(input, "{result}\n{code}").unwrap();
    drop(input);
    let output = BufReader::new(child.stdout.take().unwrap());
    Sent::fixture(approval, child, output, Instant::now() + limit, event)
}

fn update(feed: &mut Feed) {
    feed.report = feed.updates.recv_timeout(Duration::from_secs(5)).unwrap();
}

#[test]
fn simultaneous_failures_preserve_partial_work_without_replaying_on_renewal() {
    let changes = Demo.changes();
    let codes = [
        "authentication_failed",
        "authentication_failed",
        "quota_exceeded",
        "unknown",
        "success",
    ];
    let mut runs: Vec<_> = codes
        .iter()
        .enumerate()
        .map(|(i, code)| launch(&changes[i], code, Duration::from_secs(10)))
        .collect();
    for feed in &mut runs {
        while feed.report.status == Status::Running {
            update(feed)
        }
        assert_eq!(feed.report.covered, ["CHANGELOG.md"]);
        assert!(feed.report.fragments.iter().all(|f| f.text.is_empty()));
        assert!(
            !feed
                .report
                .limitations
                .join(" ")
                .contains("PRIVATE SENTINEL")
        );
    }
    for feed in &runs[..2] {
        assert!(feed.report.limitations[0].contains("Sign in"));
    }
    assert!(runs[2].report.limitations[0].contains("Quota"));
    assert!(runs[3].report.limitations[0].contains("unknown"));
    assert_eq!(runs[4].report.status, Status::Empty);
    let root = tempfile::tempdir().unwrap();
    Recovery::open(root.path(), "default")
        .unwrap()
        .save(&runs, std::iter::empty())
        .unwrap();
    assert!(observed().team.check().is_ok());
    let restored = Recovery::open(root.path(), "default")
        .unwrap()
        .restore(&changes)
        .unwrap();
    assert_eq!(restored.len(), 5);
    for feed in &restored[..4] {
        assert_eq!(feed.report.status, Status::Incomplete);
        assert_eq!(feed.report.covered, ["CHANGELOG.md"]);
        assert!(feed.updates.recv().is_err());
    }
    assert_eq!(restored[4].report.status, Status::Empty);
}

#[test]
fn cancellation_and_deadline_during_claude_backoff_keep_partial_coverage() {
    let change = &Demo.changes()[0];
    let mut cancelled = launch(change, "backoff", Duration::from_secs(30));
    update(&mut cancelled);
    let late = std::mem::replace(&mut cancelled.updates, std::sync::mpsc::channel().1);
    cancelled.cancel();
    assert_eq!(
        late.recv_timeout(Duration::from_secs(3)).unwrap().status,
        Status::Incomplete
    );
    assert!(cancelled.report.limitations[0].contains("remote outcome unknown"));
    assert_eq!(cancelled.report.covered, ["CHANGELOG.md"]);
    let mut expired = launch(change, "backoff", Duration::from_secs(1));
    while expired.report.status == Status::Running {
        update(&mut expired)
    }
    assert_eq!(expired.report.status, Status::Incomplete);
    assert_eq!(expired.report.covered, ["CHANGELOG.md"]);
    assert!(
        expired
            .report
            .limitations
            .iter()
            .any(|s| s.contains("deadline"))
    );
}
