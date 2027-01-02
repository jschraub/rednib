use super::*;
use crate::managed::broker::tests::{grant, setup};
use rednib_core::{
    annotation::{Destination, Item, Location},
    session::Answer,
    source::Side,
};

fn ask(root: &Path, change: &Change, approval: &Approval, previous: Option<&Answer>) -> Answer {
    let broker = Broker::open(root, "work", "sam", change, approval).unwrap();
    let profile = Review {
        agent: Some("claude".into()),
        model: Some("sonnet".into()),
        ..Default::default()
    };
    let reader = Effective {
        tools: Some(&["review_read"]),
        ..observed()
    };
    let question = Item {
        destination: Destination::Instruction,
        original: Location {
            revision: Some(approval.pins().base.id().into()),
            path: "file".into(),
            side: Side::Before,
            first: 1,
            last: 1,
            source: "removed".into(),
        },
        text: "What did this line replace?".into(),
        placement: None,
        replacement: None,
        copied_from: None,
        link: None,
    };
    let follow_up = previous.map(|_| String::from("Can you verify the reference?"));
    let request = json!({
        "mode":"question","question":question.text,"side":question.original.side,
        "head":approval.pins().head.id(),"follow_up":follow_up,
        "previous":previous.map(|a| &a.text),
    });
    let cwd = tempfile::tempdir().unwrap();
    let raw = run(
        &profile,
        reader.team.check().unwrap(),
        reader,
        cwd.path(),
        request,
        Some(&broker),
    )
    .unwrap();
    let result: Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(result["is_error"], false);
    Answer {
        question,
        follow_up,
        references: vec![],
        independent: false,
        index: 0,
        text: result["result"].as_str().unwrap().into(),
    }
}

#[test]
fn simultaneous_questions_keep_before_evidence_and_read_grants_separate() {
    // setup seeds the pinned commit, then advances the development branch.
    let (root, mut change, _) = setup();
    change.comparison.as_mut().unwrap().files[0].patch =
        Some("@@ -1 +1 @@\n-removed\n+original".into());
    let mut preview = Preview::new("work", &change, &Default::default(), &Default::default());
    let limited = preview.approve().unwrap();
    grant(&mut preview, "History");
    grant(&mut preview, "Read pinned file / file");
    let full = preview.approve().unwrap();
    let (restricted, first) = std::thread::scope(|scope| {
        let other = scope.spawn(|| ask(root.path(), &change, &limited, None));
        let first = ask(root.path(), &change, &full, None);
        (other.join().unwrap(), first)
    });
    assert_eq!(
        restricted.text,
        "Before: removed. Incomplete: source and history unavailable."
    );
    let follow = ask(root.path(), &change, &full, Some(&first));
    assert_eq!(first.text, "Before: removed. Pinned source: original.");
    assert_eq!(follow.question, first.question);
    assert_eq!(follow.text, "Unverified reference: excluded file.");
    assert!(follow.references.is_empty());
}
