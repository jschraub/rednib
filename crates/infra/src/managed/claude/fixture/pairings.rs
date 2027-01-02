use super::*;
use crate::{
    hosts::registered,
    managed::{agents, broker::tests::setup, results::tests::finding},
};
use rednib_core::{
    annotation::{Destination, Item, Location},
    assessment::Action,
    session::{Edit, Work},
    source::Side,
    writing::{Proposal, Request},
};

#[test]
fn host_identity_never_expands_an_agents_grants_or_authorizes_publication() {
    let (root, mut source, _) = setup();
    let diff = source.comparison.as_mut().unwrap();
    diff.files[0].patch = Some("@@ -1 +1 @@\n-removed\n+original".into());
    let loc = Location {
        path: "file".into(),
        side: Side::After,
        first: 1,
        last: 1,
        revision: Some(diff.pins.head.id().into()),
        source: "original".into(),
    };
    let mut unavailable = source.clone();
    unavailable.id += 1;
    unavailable.comparison = None;
    for (host, other) in [("github.com", "gitlab.com"), ("gitlab.com", "github.com")] {
        let workspace = registered(host).unwrap().domain;
        let mut manual = Work::default();
        let disabled = Review {
            agent: Some("disabled".into()),
            ..Default::default()
        };
        assert!(agents::validate(&disabled).is_err());
        let note = Item {
            original: loc.clone(),
            destination: Destination::Note,
            text: "PRIVATE NOTE".into(),
            link: None,
            replacement: None,
            copied_from: None,
            placement: None,
        };
        manual
            .apply_edit(&Work::default(), None, None, Edit::Save(&note), 1)
            .unwrap();
        assert_eq!(manual.items, [note]);
        let mut unassisted = manual.clone();
        unassisted.items.push(Item {
            text: "Please test the empty case".into(),
            destination: Destination::Comment,
            ..manual.items[0].clone()
        });
        check_confirmation(host, &source, unassisted);
        for agent in ["opencode", "claude"] {
            let mut work = manual.clone();
            let profile = Review {
                agent: Some(agent.into()),
                model: Some(
                    if agent == "claude" {
                        "sonnet"
                    } else {
                        "openai/reviewer"
                    }
                    .into(),
                ),
                ..Default::default()
            };
            let [eligible, skipped] = [&source, &unavailable].map(|change| {
                let mut preview = Preview::new(workspace, change, &work, &profile);
                for choice in &mut preview.choices {
                    if choice.selected() {
                        assert!(!choice.inspect().text.contains("PRIVATE NOTE"));
                    }
                }
                preview.approve()
            });
            assert!(skipped.is_err());
            let approval = eligible.unwrap();
            assert!(approval.material(other, &source).is_err());
            assert!(approval.material(workspace, &unavailable).is_err());
            let broker = Broker::open(root.path(), workspace, "sam", &source, &approval).unwrap();
            assert!(broker.request(r#"{"tool":"publish"}"#).is_err());
            assert!(broker.request(r#"{"tool":"file","path":"file"}"#).is_err());
            assert!(broker.request(r#"{"tool":"diff","path":".env"}"#).is_err());
            let patch = broker.request(r#"{"tool":"diff","path":"file"}"#).unwrap();
            assert!(patch.contains("-removed"));
            let mut row = finding();
            row["path"] = json!("file");
            row["last"] = json!(1);
            let text = json!({"findings":[row],"covered":["file"]}).to_string();
            let mut stream = Stream::new(&approval);
            if agent == "claude" {
                review_result(
                    &mut stream,
                    &json!({"type":"result","is_error":false,"result":text}).to_string(),
                );
            } else {
                stream.event(&json!({"type":"text","part":{"text":text}}).to_string());
            }
            let report = stream.finish(true);
            assert_eq!(report.status, Status::Complete);
            let finding = &report.findings[0];
            work.assessments
                .update(&report.pins, finding, Action::Investigate);
            let answer = if agent == "claude" {
                let cwd = tempfile::tempdir().unwrap();
                let reader = Effective {
                    tools: Some(&["review_read"]),
                    ..observed()
                };
                let raw = run(
                    &profile,
                    reader.team.check().unwrap(),
                    reader,
                    cwd.path(),
                    json!({"mode":"read","path":"file"}),
                    Some(&broker),
                )
                .unwrap();
                serde_json::from_str::<Value>(&raw).unwrap()["result"].clone()
            } else {
                json!(patch)
            };
            assert_eq!(answer, approval.patch("file").unwrap());
            work.assessments.update(
                &report.pins,
                finding,
                Action::Accept {
                    request_wording: true,
                },
            );
            let request = Request {
                evidence: finding,
                style: Default::default(),
            };
            let mut proposal = Proposal::default();
            proposal.request(request.style);
            if agent == "claude" {
                let cwd = tempfile::tempdir().unwrap();
                let actual = observed();
                let raw = run(
                    &profile,
                    actual.team.check().unwrap(),
                    actual,
                    cwd.path(),
                    json!({"mode":"write","input":request}),
                    None,
                )
                .unwrap();
                proposal.finish(
                    serde_json::from_str::<Value>(&raw).unwrap()["result"]
                        .as_str()
                        .unwrap()
                        .into(),
                );
            } else {
                proposal.finish_demo(finding);
            }
            assert_eq!(work.items, manual.items);
            let shown = work.clone();
            proposal
                .add(&mut work, &shown, &report.pins, finding, loc.clone(), false)
                .unwrap();
            assert_eq!(work.items[1].destination, Destination::Comment);
            assert!(work.selection.verdict.is_none() && work.records.is_empty());
            assert!(!work.published(2));
            check_late_report(host, &source, &work, finding);
            check_confirmation(host, &source, work);
        }
    }
}

fn check_late_report(
    host: &str,
    change: &rednib_core::Change,
    work: &Work,
    finding: &rednib_core::findings::Finding,
) {
    use crate::sessions::Journal;
    use rednib_core::{publication::Verdict, session::SavedReport};
    let who = if host == "github.com" {
        "github:7"
    } else {
        "gitlab:7"
    };
    let home = tempfile::tempdir().unwrap();
    let mut reviewer = Journal::shared(home.path()).unwrap();
    let mut worker = Journal::shared(home.path()).unwrap();
    let mut source = change.clone();
    source.number = Some(42);
    source.files = vec![rednib_core::Diff::parse(
        "file".into(),
        "@@ -1 +1 @@\n-removed\n+original",
    )];
    let mut shown = reviewer.start(who, &source, &Default::default()).unwrap();
    let mut approved = work.clone();
    approved.selection.verdict = Some(Verdict::Comment);
    reviewer.save_work(&mut shown, approved.clone()).unwrap();
    let mut late = worker.claim(shown.id, false).unwrap();
    let report = SavedReport {
        pins: source.comparison.unwrap().pins,
        generation: 1,
        patches: vec!["file".into()],
        findings: vec![finding.clone()],
        covered: vec!["file".into()],
        complete: true,
        started: 1,
    };
    late.work.agent_report = Some(report.clone());
    worker.save(&mut late).unwrap();
    assert!(reviewer.reserve_for(&mut shown, who, approved).is_err());
    let mut fresh = reviewer.load(shown.id).unwrap();
    assert_eq!(fresh.work.agent_report, Some(report));
    assert_eq!(fresh.work.items, work.items);
    assert!(fresh.work.records.is_empty());
    let next = fresh.work.clone();
    let _guard = reviewer.reserve_for(&mut fresh, who, next.clone()).unwrap();
    assert!(worker.reserve_for(&mut late, who, next).is_err());
    reviewer.release_submission(&mut fresh, false).unwrap();
}

fn check_confirmation(host: &str, change: &rednib_core::Change, mut work: Work) {
    use crate::gitlab::submission::Plan;
    use rednib_core::{
        discussion::{Discussion, MergeAccess},
        inbox::MergePermissions,
        publication::{Intent, Operation, Preview as GithubPlan, Verdict},
        session::Session,
    };
    let mut source = change.clone();
    source.number = Some(42);
    source.target = "main".into();
    let pins = &source.comparison.as_ref().unwrap().pins;
    let gitlab = host == "gitlab.com";
    let discussion = Discussion {
        reviewer: 7,
        login: "sam".into(),
        author: "lee".into(),
        node: if gitlab {
            "gid://gitlab/MergeRequest/1"
        } else {
            "PR_1"
        }
        .into(),
        permission: "WRITE".into(),
        proposal: source.id,
        head: pins.head.id().into(),
        base: pins.target.id().into(),
        target: source.target.clone(),
        open: true,
        merge_access: gitlab.then(|| MergeAccess {
            project: 9,
            number: 42,
            path: source.project.clone(),
            merge_base: pins.base.id().into(),
            permissions: MergePermissions {
                create_note: Some(true),
                can_approve: Some(true),
            },
            approved_by_viewer: Some(false),
            approvals_left: Some(1),
        }),
        ..Default::default()
    };
    work.selection.verdict = Some(Verdict::Comment);
    let session = Session {
        id: 1,
        version: 1,
        source,
        work,
    };
    let github = GithubPlan::build(&session, &discussion);
    let lab = Plan::prepare(&session, &discussion, &Intent::Review);
    let body = &session.work.items[1].text;
    // Generate all subsets of edits that can race the confirmation dialog.
    for mask in 0..16 {
        let mut changed = session.clone();
        let mut remote = discussion.clone();
        if mask & 1 != 0 {
            changed.work.items[1].text.push_str(" unconfirmed");
        }
        if mask & 2 != 0 {
            remote.head = "f".repeat(40);
        }
        if mask & 4 != 0 {
            remote.open = false;
        }
        if mask & 8 != 0 {
            changed.work.selection.verdict = None;
        }
        if gitlab {
            let result = lab.confirm(&changed, &remote);
            assert_eq!(result.is_ok(), mask == 0, "{mask} {:?}", lab.problems);
            if let Ok(requests) = result {
                assert_eq!(requests.len(), 1);
                assert_eq!(
                    requests[0].endpoint,
                    "projects/9/merge_requests/42/discussions"
                );
                assert_eq!(requests[0].body["body"], *body);
                assert_eq!(requests[0].body["position"]["new_line"], 1);
                assert!(!requests[0].body.to_string().contains("PRIVATE NOTE"));
            }
        } else {
            let result = github.confirm(&changed, &remote);
            assert_eq!(result.is_ok(), mask == 0, "{mask} {:?}", github.problems);
            if let Ok(records) = result {
                assert_eq!(records.len(), 1);
                assert_eq!(
                    records[0].action.op,
                    Operation::Review {
                        verdict: Some(Verdict::Comment),
                        summary: String::new(),
                        comments: vec![rednib_core::publication::Inline {
                            path: "file".into(),
                            left: false,
                            first: 1,
                            last: 1,
                            body: body.clone(),
                            source: "original".into(),
                        }],
                    }
                );
            }
        }
        assert!(changed.work.records.is_empty());
    }
}
