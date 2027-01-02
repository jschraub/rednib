use super::*;
use rednib_core::discussion::{Discussion, Message, Person, Revision, Thread};

#[derive(Deserialize)]
struct Author {
    id: u64,
    username: String,
}
#[derive(Deserialize)]
struct Point {
    old_line: Option<usize>,
    new_line: Option<usize>,
}
#[derive(Deserialize)]
struct Range {
    start: Point,
    end: Point,
}
#[derive(Deserialize)]
struct Position {
    base_sha: String,
    start_sha: String,
    head_sha: String,
    old_path: String,
    new_path: String,
    old_line: Option<usize>,
    new_line: Option<usize>,
    line_range: Option<Range>,
}
#[derive(Deserialize)]
struct Note {
    id: u64,
    author: Author,
    body: String,
    created_at: String,
    updated_at: String,
    system: bool,
    resolvable: bool,
    resolved: Option<bool>,
    position: Option<Position>,
    noteable_id: u64,
    noteable_type: String,
}
#[derive(Deserialize)]
struct Group {
    id: String,
    individual_note: bool,
    notes: Vec<Note>,
}
#[derive(Deserialize)]
struct Draft {
    id: u64,
    author_id: u64,
    merge_request_id: u64,
    note: String,
}

fn anchor(t: &mut Thread, pos: &Position, p: &Pull) {
    let left = pos.new_line.is_none() && pos.old_line.is_some();
    t.path = if left { &pos.old_path } else { &pos.new_path }.clone();
    t.diff_side = if left { "LEFT" } else { "RIGHT" }.into();
    let number = |point: &Point| if left { point.old_line } else { point.new_line };
    let last = if left { pos.old_line } else { pos.new_line };
    let (start, end) = pos
        .line_range
        .as_ref()
        .map_or((last, last), |r| (number(&r.start), number(&r.end)));
    t.original_line = end;
    t.original_start_line = start;
    t.is_outdated = pos.base_sha != p.base_revision
        || pos.start_sha != p.target_revision
        || pos.head_sha != p.revision
        || end != last
        || !matches!((start,end),(Some(a),Some(b)) if a>0 && a<=b);
    if !t.is_outdated {
        t.line = end;
        t.start_line = start;
    }
}

fn assemble(
    login: &str,
    uid: u64,
    p: &Pull,
    groups: Vec<Group>,
    drafts: Option<Vec<Draft>>,
) -> Result<Discussion, Failure> {
    let mut d = Discussion {
        merge_access: Some(rednib_core::discussion::MergeAccess {
            project: p.repo_id,
            path: p.repo.clone(),
            number: p.number,
            merge_base: p.base_revision.clone(),
            permissions: p.gitlab.unwrap_or_default(),
            ..Default::default()
        }),
        reviewer: uid,
        login: login.into(),
        proposal: p.id,
        node: format!("gid://gitlab/MergeRequest/{}", p.id),
        head: p.revision.clone(),
        base: p.target_revision.clone(),
        target: p.target.clone(),
        author: p.author.clone(),
        open: p.outcome.is_none(),
        drafts_unknown: drafts.is_none(),
        ..Default::default()
    };
    let link = format!(
        "https://gitlab.com/{}/-/merge_requests/{}",
        p.repo, p.number
    );
    let mut ids = HashSet::new();
    let mut notes = HashSet::new();
    for group in groups {
        if group.id.is_empty() || !ids.insert(group.id.clone()) {
            return Err(Failure::Invalid);
        }
        let first = group.notes.first().ok_or(Failure::Denied)?;
        let mut t = Thread {
            id: group.id,
            viewer_can_resolve: first.resolvable
                && first.resolved == Some(false)
                && !first.system
                && p.author.eq_ignore_ascii_case(login),
            viewer_can_unresolve: first.resolvable
                && first.resolved == Some(true)
                && !first.system
                && p.author.eq_ignore_ascii_case(login),
            is_resolved: first.resolvable && first.resolved == Some(true),
            viewer_can_reply: !first.system
                && !group.individual_note
                && p.gitlab.as_ref().and_then(|g| g.create_note) == Some(true),
            ..Default::default()
        };
        if let Some(pos) = &first.position {
            anchor(&mut t, pos, p)
        }
        for n in group.notes {
            if n.noteable_id != p.id || n.noteable_type != "MergeRequest" || !notes.insert(n.id) {
                return Err(Failure::Mismatch);
            }
            t.messages.push(Message {
                id: n.id.to_string(),
                body: n.body,
                url: format!("{link}#note_{}", n.id),
                created_at: n.created_at,
                updated_at: n.updated_at,
                viewer_did_author: n.author.id == uid,
                viewer_can_update: !n.system
                    && n.author.id == uid
                    && p.gitlab.is_some_and(|a| a.create_note == Some(true)),
                viewer_can_delete: !n.system
                    && n.author.id == uid
                    && p.gitlab.is_some_and(|a| a.create_note == Some(true)),
                author: Some(Person {
                    login: n.author.username,
                }),
                state: n.system.then(|| "System activity".into()),
                original_commit: n.position.map(|pos| Revision { oid: pos.head_sha }),
                ..Default::default()
            });
        }
        if group.individual_note && t.path.is_empty() {
            d.general.extend(t.messages)
        } else {
            d.threads.push(t)
        }
    }
    let mut seen = HashSet::new();
    for draft in drafts.into_iter().flatten() {
        if draft.author_id != uid || draft.merge_request_id != p.id || !seen.insert(draft.id) {
            return Err(Failure::Mismatch);
        }
        d.pending.push(Message {
            id: format!("gitlab:draft:{}", draft.id),
            body: draft.note,
            url: link.clone(),
            viewer_did_author: true,
            author: Some(Person {
                login: login.into(),
            }),
            state: Some("Private draft".into()),
            ..Default::default()
        });
    }
    Ok(d)
}

pub(super) fn get<T: serde::de::DeserializeOwned>(
    cli: Command,
    token: Option<&str>,
    path: &str,
) -> Result<Vec<T>, Failure> {
    let output = authenticated(cli, token)?
        .current_dir("/")
        .args(["api", "--hostname", "gitlab.com", "--paginate", path])
        .stdin(Stdio::null())
        .output()
        .map_err(|_| Failure::MissingTool)?;
    if !output.status.success() {
        return Err(Failure::Denied);
    }
    serde_json::from_slice(&output.stdout).map_err(|_| Failure::Invalid)
}

pub fn discussion(
    login: &str,
    uid: u64,
    p: &Pull,
    token: Option<&str>,
    stop: &AtomicBool,
) -> Result<Discussion, Failure> {
    let verify = || {
        let (_, mut rows) = inbox(login, Some(uid), &p.repo, Some(p.number), token, stop)?;
        let current = rows.remove(0);
        if current.id != p.id
            || current.repo_id != p.repo_id
            || current.target != p.target
            || current.revision != p.revision
            || current.base_revision != p.base_revision
            || current.target_revision != p.target_revision
        {
            return Err(Failure::Mismatch);
        }
        Ok(current)
    };
    verify()?;
    let path = format!("projects/{}/merge_requests/{}", p.repo_id, p.number);
    let groups = get(
        Command::new("glab"),
        token,
        &format!("{path}/discussions?per_page=100"),
    )?;
    let drafts = get(
        Command::new("glab"),
        token,
        &format!("{path}/draft_notes?per_page=100"),
    )
    .ok();
    let approvals = approval_state(authenticated(Command::new("glab"), token)?, &path);
    Ok(with_approvals(
        assemble(login, uid, &verify()?, groups, drafts)?,
        approvals,
    ))
}
fn with_approvals(mut d: Discussion, approvals: Option<ApprovalState>) -> Discussion {
    if let Some(access) = &mut d.merge_access
        && let Some(a) = approvals.filter(|a| {
            a.id == d.proposal && a.iid == access.number && a.project_id == access.project
        })
    {
        access.approved_by_viewer = Some(
            a.approved_by
                .iter()
                .any(|entry| entry.user.id == d.reviewer),
        );
        access.approvals_left = Some(a.approvals_left);
        if access.approved_by_viewer == Some(true) {
            d.reviews.push(Message {
                id: format!("approval:{}", d.reviewer),
                state: Some("APPROVED".into()),
                viewer_did_author: true,
                author: Some(Person {
                    login: d.login.clone(),
                }),
                body: "Your approval".into(),
                updated_at: d.head.clone(),
                ..Default::default()
            });
        }
    }
    d
}

#[derive(Deserialize)]
struct ApprovalState {
    id: u64,
    iid: u64,
    project_id: u64,
    approvals_left: u64,
    approved_by: Vec<Approver>,
}
#[derive(Deserialize)]
struct Approver {
    user: Author,
}
fn approval_state(mut cli: Command, path: &str) -> Option<ApprovalState> {
    let output = cli
        .current_dir("/")
        .args([
            "api",
            "--hostname",
            "gitlab.com",
            &format!("{path}/approvals"),
        ])
        .stdin(Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    serde_json::from_slice(&output.stdout).ok()
}

#[test]
fn approvals_must_match_the_verified_merge_request() {
    let p = Pull {
        id: 42,
        number: 2,
        repo_id: 9,
        ..Default::default()
    };
    let d = assemble("sam", 7, &p, vec![], Some(vec![])).unwrap();
    let read = || {
        let mut cli = Command::new("/bin/sh");
        cli.args(["-c",r#"echo '{"id":42,"iid":2,"project_id":9,"approvals_left":1,"approved_by":[{"user":{"id":7,"username":"sam"}}]}'"#]);
        approval_state(cli, "test")
    };
    let mut wrong = d.clone();
    wrong.proposal = 41;
    assert!(
        with_approvals(wrong, read())
            .merge_access
            .unwrap()
            .approved_by_viewer
            .is_none()
    );
    let access = with_approvals(d, read()).merge_access.unwrap();
    assert_eq!(access.approved_by_viewer, Some(true));
    assert_eq!(access.approvals_left, Some(1));
    assert!(approval_state(Command::new("/bin/false"), "test").is_none());
}
#[test]
fn overlapping_positions_and_private_drafts() {
    assert!(matches!(
        get::<Group>(Command::new("/nonexistent/glab"), None, ""),
        Err(Failure::MissingTool)
    ));
    use serde_json::json;
    let p = Pull {
        id: 42,
        number: 2,
        repo: "org/repo".into(),
        revision: "head".into(),
        base_revision: "base".into(),
        target_revision: "start".into(),
        ..Default::default()
    };
    let note = json!({"id":1,"noteable_type":"MergeRequest","noteable_id":42,"body":"question","author":{"id":3,"username":"author"},"created_at":"now","updated_at":"now","system":false,"resolvable":true,"resolved":false,
        "position":{"base_sha":"base","start_sha":"start","head_sha":"head","old_path":"a","new_path":"b","new_line":7,"line_range":{"start":{"new_line":6},"end":{"new_line":7}}}});
    let mut reply = note.clone();
    reply["id"] = json!(2);
    reply["author"] = json!({"id":7,"username":"sam"});
    reply["position"] = json!(null);
    let mut old = note.clone();
    old["id"] = json!(3);
    old["position"]["start_sha"] = json!("older");
    let mut system = reply.clone();
    system["id"] = json!(4);
    system["system"] = json!(true);
    let mut deletion = note.clone();
    deletion["id"] = json!(5);
    deletion["position"]["new_line"] = json!(null);
    deletion["position"]["old_line"] = json!(2);
    deletion["position"]["line_range"] = json!({"start":{"old_line":1},"end":{"old_line":2}});
    let groups = json!([{"id":"a","individual_note":false,"notes":[note,reply]},{"id":"b","individual_note":false,"notes":[old]},{"id":"system","individual_note":true,"notes":[system]},{"id":"c","individual_note":false,"notes":[deletion]}]);
    let read = |groups, drafts| {
        assemble(
            "sam",
            7,
            &p,
            serde_json::from_value(groups).unwrap(),
            drafts,
        )
    };
    let d = read(groups.clone(), None).unwrap();
    let mut resolved = groups.clone();
    resolved[0]["notes"][0]["resolved"] = json!(true);
    let own = assemble(
        "sam",
        7,
        &Pull {
            author: "sam".into(),
            ..p.clone()
        },
        serde_json::from_value(resolved).unwrap(),
        None,
    )
    .unwrap();
    assert!(own.threads[0].viewer_can_unresolve && !own.threads[0].viewer_can_resolve);
    assert!(!d.threads[0].viewer_can_resolve);
    assert!(
        d.text(false).contains("System activity") && d.text(false).contains("drafts unavailable")
    );
    assert_eq!(d.threads[0].start_line, Some(6));
    assert_eq!(d.threads[0].line, Some(7));
    assert!(d.threads[0].messages[1].viewer_did_author);
    assert!(d.threads[1].is_outdated && d.threads[1].line.is_none());
    assert_eq!(d.threads[1].original_line, Some(7));
    assert_eq!(d.threads[2].path, "a");
    assert_eq!(d.threads[2].start_line, Some(1));
    assert!(
        read(
            groups.clone(),
            Some(vec![Draft {
                id: 1,
                author_id: 8,
                merge_request_id: 42,
                note: "other".into()
            }])
        )
        .is_err()
    );
    for (path, value) in [
        ("id", json!("a")),
        ("notes", json!([])),
        ("notes", json!([note])),
    ] {
        let mut changed = groups.clone();
        changed[1][path] = value;
        assert!(read(changed, None).is_err());
    }
}
