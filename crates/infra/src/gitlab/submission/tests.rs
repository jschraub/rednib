use super::*;
use crate::Demo;
use rednib_app::Inbox;
use rednib_core::{
    annotation::{Destination, Item, Location},
    discussion::{MergeAccess, Message, Thread},
    inbox::MergePermissions,
    source::Side,
};

pub(super) fn example() -> (Session, Discussion) {
    let mut source = Demo::pinned(&Demo.changes()[0]).unwrap();
    source.project = "studio/tools/editor".into();
    source.number = Some(42);
    source.target = "main".into();
    let pins = &source.comparison.as_ref().unwrap().pins;
    let d = Discussion {
        reviewer: 7,
        login: "sam".into(),
        proposal: source.id,
        node: format!("gid://gitlab/MergeRequest/{}", source.id),
        author: "lee".into(),
        open: true,
        target: source.target.clone(),
        head: pins.head.id().into(),
        base: pins.target.id().into(),
        merge_access: Some(MergeAccess {
            project: 9,
            path: source.project.clone(),
            number: 42,
            merge_base: pins.base.id().into(),
            permissions: MergePermissions {
                create_note: Some(true),
                can_approve: Some(true),
            },
            approved_by_viewer: Some(false),
            approvals_left: Some(1),
        }),
        threads: vec![Thread {
            id: "abc".into(),
            messages: vec![Message {
                id: "123".into(),
                ..Default::default()
            }],
            viewer_can_reply: true,
            ..Default::default()
        }],
        pending: vec![Message {
            body: "PRIVATE DRAFT".into(),
            ..Default::default()
        }],
        ..Default::default()
    };
    let item = Item {
        original: Location {
            path: "src/editor.rs".into(),
            revision: Some(d.head.clone()),
            side: Side::After,
            first: 13,
            last: 13,
            source: format!("    {}", source.excerpt),
        },
        destination: Destination::Comment,
        text: "Cover this branch".into(),
        link: None,
        placement: None,
        copied_from: None,
        replacement: None,
    };
    let mut s = Session {
        id: 1,
        version: 3,
        source,
        work: Default::default(),
    };
    s.work.items = vec![
        item.clone(),
        Item {
            destination: Destination::Note,
            text: "PRIVATE NOTE".into(),
            ..item.clone()
        },
        Item {
            link: Some(Link::Reply("abc".into())),
            text: "Agreed".into(),
            ..item.clone()
        },
        Item {
            text: "EXCLUDED".into(),
            ..item
        },
    ];
    s.work.selection.excluded.insert(4);
    s.work.selection.summary = "Please add a test".into();
    (s, d)
}

#[test]
fn resume_only_after_verifying_recorded_gitlab_operations() {
    use crate::sessions::Journal;
    use rednib_core::{
        discussion::Revision,
        publication::{Outcome, verify},
    };
    use std::{cell::RefCell, sync::atomic::AtomicBool};
    let stop = AtomicBool::new(false);
    for fault in [
        "push",
        "permission",
        "lost",
        "approval",
        "success",
        "cancel",
    ] {
        let (mut sample, d) = example();
        let home = tempfile::tempdir().unwrap();
        let mut db = Journal::shared(home.path()).unwrap();
        let mut s = db
            .start("gitlab:7", &sample.source, &Default::default())
            .unwrap();
        sample.work.selection.verdict = Some(Verdict::Approve);
        db.save_work(&mut s, sample.work).unwrap();
        let plan = Plan::prepare(&s, &d, &Intent::Review);
        let remote = RefCell::new(d.clone());
        let sent = RefCell::new(Vec::new());
        let mut competing = Journal::shared(home.path()).unwrap();
        let mut stale = competing.claim(s.id, false).unwrap();
        let read = |_: &Session| Ok(remote.borrow().clone());
        let send = |request: &Request| {
            let mut calls = sent.borrow_mut();
            calls.push(request.endpoint.clone());
            let id = calls.len().to_string();
            let mut state = remote.borrow_mut();
            let msg = Message {
                id: id.clone(),
                viewer_did_author: true,
                created_at: "2026-01-01T00:00:00Z".into(),
                body: request.body["body"].as_str().unwrap_or_default().into(),
                ..Default::default()
            };
            match calls.len() {
                1 => {
                    state.threads.push(Thread {
                        id: "added".into(),
                        path: "src/editor.rs".into(),
                        diff_side: "RIGHT".into(),
                        line: Some(13),
                        start_line: Some(13),
                        messages: vec![Message {
                            original_commit: Some(Revision {
                                oid: d.head.clone(),
                            }),
                            ..msg
                        }],
                        ..Default::default()
                    });
                    match fault {
                        "lost" => return Outcome::Uncertain,
                        "push" => state.head = "f".repeat(40),
                        "permission" => {
                            state.merge_access.as_mut().unwrap().permissions.can_approve =
                                Some(false)
                        }
                        _ => (),
                    }
                }
                2 => state.threads[0].messages.push(msg),
                3 => state.general.push(msg),
                _ if fault == "approval" => return Outcome::Uncertain,
                _ => state.merge_access.as_mut().unwrap().approved_by_viewer = Some(true),
            }
            if fault == "cancel" {
                stop.store(true, std::sync::atomic::Ordering::Relaxed);
            }
            Outcome::Published(id)
        };
        let result = plan.submit(&mut db, &mut s, &stop, read, send);
        assert_eq!(result.is_ok(), fault == "success", "{fault}: {result:?}");
        assert_eq!(
            sent.borrow().len(),
            if matches!(fault, "approval" | "success") {
                4
            } else {
                1
            }
        );
        assert!(
            plan.submit(&mut competing, &mut stale, &stop, read, send)
                .is_err()
        );
        let mut restored = db.load(s.id).unwrap();
        assert_eq!(s.work.records, restored.work.records);
        restored.work.records[0].started = 1767225600;
        let mut fresh = remote.into_inner();
        verify(&mut restored.work.records, &fresh);
        assert!(restored.work.published(1));
        if fault == "approval" {
            assert!(restored.work.records[3].needs_check());
            fresh.merge_access.as_mut().unwrap().approved_by_viewer = Some(true);
            verify(&mut restored.work.records, &fresh);
            assert!(restored.work.confirmed_review().is_some());
            fresh.merge_access.as_mut().unwrap().approved_by_viewer = Some(false);
            restored.work.records[3].outcome = Outcome::Cancelled;
            let remaining = Plan::prepare(&restored, &fresh, &Intent::Review);
            assert_eq!(remaining.requests.len(), 1);
            assert!(remaining.requests[0].endpoint.ends_with("/approve"));
        }
        if fault == "lost" {
            let remaining = Plan::prepare(&restored, &fresh, &Intent::Review);
            assert_eq!(remaining.requests.len(), 3);
            assert!(remaining.requests.iter().all(|r| r.item != Some(1)));
        }
    }
}
#[test]
fn record_only_exact_confirmed_actions() {
    let (mut s, d) = example();
    let prepare = |s: &Session| Plan::prepare(s, &d, &Intent::Review);
    let mut recorded = Vec::new();
    assert!(
        Plan::prepare(
            &s,
            &d,
            &Intent::One {
                item: 2,
                resolve: false
            }
        )
        .confirm(&s, &d)
        .is_err()
    );
    let missing = prepare(&s);
    assert!(missing.confirm(&s, &d).is_err());
    assert!(missing.render().contains("Choose Comment only"));
    s.work.selection.verdict = Some(Verdict::Changes);
    assert!(prepare(&s).confirm(&s, &d).is_err());
    s.work.selection.verdict = Some(Verdict::Comment);
    let comments = prepare(&s);
    assert!(comments.problems.is_empty(), "{}", comments.render());
    assert!(comments.render().contains("does not block merging"));
    assert_eq!(comments.confirm(&s, &d).unwrap().len(), 3);
    s.work.selection.verdict = Some(Verdict::Approve);
    assert!(comments.confirm(&s, &d).is_err());
    let plan = prepare(&s);
    for request in plan.confirm(&s, &d).unwrap() {
        recorded.push((request.endpoint.clone(), request.body.clone()));
    }
    assert_eq!(recorded.len(), 4);
    assert_eq!(recorded[0].0, "projects/9/merge_requests/42/discussions");
    assert_eq!(recorded[0].1["position"]["head_sha"], d.head);
    assert_eq!(
        recorded[1].0,
        "projects/9/merge_requests/42/discussions/abc/notes"
    );
    assert_eq!(recorded[1].1, json!({"body":"Agreed"}));
    assert_eq!(recorded[2].1, json!({"body":"Please add a test"}));
    assert_eq!(recorded[3].1, json!({"sha":d.head}));
    for secret in ["PRIVATE", "EXCLUDED", "draft_notes"] {
        assert!(!format!("{recorded:?}{}", plan.render()).contains(secret));
    }
    let mut changed = d.clone();
    changed.pending.clear();
    assert!(plan.confirm(&s, &changed).is_err());
    use rednib_core::publication::{Action, Operation, Outcome, Record};
    s.work.records.push(Record {
        action: Action {
            items: vec![3],
            op: Operation::Reply {
                thread: "abc".into(),
                body: "Agreed".into(),
            },
        },
        prior: vec![],
        reviewer: d.reviewer,
        node: d.node.clone(),
        head: d.head.clone(),
        started: 0,
        outcome: Outcome::Uncertain,
    });
    assert!(prepare(&s).render().contains("Verify previous publication"));
    s.work.records.clear();
    s.version += 1;
    assert!(plan.confirm(&s, &d).is_err());
}

#[test]
fn permissions_are_specific_to_the_action_and_fresh_version() {
    let (mut s, d) = example();
    s.work.selection.verdict = Some(Verdict::Approve);
    let check = |s: &Session, d: &Discussion| Plan::prepare(s, d, &Intent::Review).render();
    let mut changed = d.clone();
    changed.merge_access = None;
    assert!(check(&s, &changed).contains("Refresh"));
    changed = d.clone();
    changed.merge_access.as_mut().unwrap().merge_base = "changed".into();
    assert!(check(&s, &changed).contains("revision changed"));
    changed = d.clone();
    changed.locked = true;
    changed.drafts_unknown = true;
    changed.author = "Sam".into();
    changed.threads.clear();
    for problem in [
        "closed or locked",
        "Cannot verify",
        "different author",
        "thread changed",
    ] {
        assert!(check(&s, &changed).contains(problem));
    }
    for (permission, approved, expected) in [
        (None, None, "permission unknown"),
        (Some(false), Some(false), "Project rules"),
        (Some(true), Some(true), "already approved"),
    ] {
        let mut changed = d.clone();
        let access = changed.merge_access.as_mut().unwrap();
        access.permissions.can_approve = permission;
        access.permissions.create_note = permission;
        access.approved_by_viewer = approved;
        assert!(check(&s, &changed).contains(expected));
    }
    s.work.selection.blocking.insert(1);
    assert!(check(&s, &d).contains("Acknowledge"));
    s.work.selection.acknowledged = true;
    assert!(!check(&s, &d).contains("Blocked"));
    s.work.selection.generated_for = Some(Verdict::Comment);
    assert!(check(&s, &d).contains("regenerate"));
    s.work.selection.generated_for = None;
    s.work.unfinished.push((Some(0), s.work.items[0].clone()));
    assert!(check(&s, &d).contains("Finish editing"));
    s.work.unfinished.clear();
    s.work.items[0].original.source.clear();
    assert!(check(&s, &d).contains("Changed source"));
    s.work.items[0].placement = Some(Placement::General);
    assert!(check(&s, &d).contains("General comment"));
    s.work.selection.verdict = Some(Verdict::Comment);
    s.work.selection.summary.clear();
    s.work.items.clear();
    assert!(check(&s, &d).contains("Add feedback"));
}
