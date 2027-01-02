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
        }
    }
}
