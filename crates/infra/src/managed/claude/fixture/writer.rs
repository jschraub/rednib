use super::*;
use crate::managed::{
    results::tests::{approval, finding},
    writer::Writer,
};
use rednib_core::{
    annotation::{Destination, Item, Location},
    assessment::Action,
    findings::Finding,
    publication::Verdict,
    session::Work,
    writing::{Proposal, Request, Style},
};

#[test]
fn claude_writer_keeps_approval_separate_from_the_reviewer_and_submission() {
    let approved = approval();
    let pins = approved.pins();
    let evidence: Finding = serde_json::from_value(finding()).unwrap();
    evidence.validate(&approved).unwrap();
    let location = Location {
        path: evidence.path.clone(),
        side: evidence.side,
        first: evidence.first,
        last: evidence.last,
        revision: Some(pins.head.id().into()),
        source: "new\nmore".into(),
    };
    let mut work = Work::default();
    work.items.push(Item {
        destination: Destination::Note,
        original: location.clone(),
        text: "PRIVATE NOTE".into(),
        replacement: None,
        copied_from: None,
        placement: None,
        link: None,
    });
    work.assessments.update(
        pins,
        &evidence,
        Action::Accept {
            request_wording: true,
        },
    );
    work.selection.verdict = Some(Verdict::Changes);
    work.selection.summary = "PREPARED SUMMARY".into();
    let shown = work.clone();
    let settings = crate::config::Writing {
        model: Some("sonnet".into()),
        ..Default::default()
    };
    let writer = Writer::prepare(&settings, "openai/reviewer", &["sonnet"]).unwrap();
    let profile = Review {
        agent: Some("claude".into()),
        model: Some(writer.model().into()),
        ..Default::default()
    };
    let generate = |style| {
        let cwd = tempfile::tempdir().unwrap();
        let input = writer.payload(&Request {
            evidence: &evidence,
            style,
        });
        let request = json!({"mode":"propose","input":input});
        let actual = observed();
        let raw = run(
            &profile,
            actual.team.check().unwrap(),
            actual,
            cwd.path(),
            request,
            None,
        )
        .unwrap();
        let result: Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(result["is_error"], false);
        result["result"].as_str().unwrap().to_owned()
    };
    let mut proposal = Proposal::default();
    let add =
        |p: &Proposal, w: &mut Work| p.add(w, &shown, pins, &evidence, location.clone(), false);
    proposal.request(Style::Direct);
    assert!(add(&proposal, &mut work).is_err());
    proposal.edit(generate(Style::Direct));
    assert_eq!(proposal.text(), "Validate index.");
    proposal.edit(String::new());
    assert!(add(&proposal, &mut work).is_err());
    proposal.request(Style::Question);
    let late = generate(Style::Question);
    proposal.edit("My own wording".into());
    proposal.finish(late);
    assert_eq!(proposal.text(), "My own wording");
    proposal.request(Style::Question);
    proposal.finish(generate(Style::Question));
    assert_eq!(proposal.text(), "Can we validate index?");
    proposal.edit("```suggestion\nreplacement\n```".into());
    assert_eq!(
        add(&proposal, &mut work),
        Err("Use a separate replacement suggestion")
    );
    assert_eq!(work.items, shown.items);
    assert_eq!(work.selection, shown.selection);
    proposal.edit("Can we validate this index before use?".into());
    assert_eq!(add(&proposal, &mut work), Ok(1));
    assert_eq!(add(&proposal, &mut work), Ok(1));
    assert_eq!(work.items.len(), 2);
    assert_eq!(work.items[1].destination, Destination::Comment);
    assert_eq!(work.items[1].text, proposal.text());
    assert_eq!(work.selection, shown.selection);
    assert!(!work.published(2));
}
