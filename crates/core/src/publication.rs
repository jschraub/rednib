use crate::{
    annotation::{Item, Location},
    comparison::Comparison,
    source::Side,
};
use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Inline {
    pub path: String,
    pub left: bool,
    pub first: usize,
    pub last: usize,
    pub body: String,
    pub source: String,
}
impl Inline {
    pub fn map(diff: &Comparison, item: &Item, fallback: bool) -> Result<Self, &'static str> {
        let a = item.location();
        if !item.can_replace() || a.first > a.last {
            return Err("Relocate or convert to a general comment");
        }
        let before = a.side == Side::Before;
        let rev = if before {
            &diff.pins.base
        } else {
            &diff.pins.head
        };
        if a.revision.as_deref() != Some(rev.id()) {
            return Err("Stale revision / relocate");
        }
        let mut paths = diff.files.iter().filter(|p| {
            if before {
                p.previous_filename.as_ref().unwrap_or(&p.filename) == &a.path
            } else {
                p.filename == a.path
            }
        });
        let p = paths.next().ok_or("Path absent from hosted diff")?;
        if paths.next().is_some() || p.patch.is_none() {
            return Err("Ambiguous or omitted patch");
        }
        let file = p.diff();
        let rows: Vec<_> = file
            .lines
            .iter()
            .filter(|r| {
                r.number(a.side)
                    .is_some_and(|n| (a.first..=a.last).contains(&n))
            })
            .collect();
        let first = rows.first().ok_or("Range absent from hosted diff")?;
        let left = first.after.is_none();
        let side = if left { Side::Before } else { Side::After };
        let start = first.number(side).unwrap();
        if rows.len() != a.last - a.first + 1
            || rows.iter().enumerate().any(|(i, r)| {
                r.hunk != first.hunk
                    || r.after.is_none() != left
                    || r.number(side) != Some(start + i)
                    || r.number(a.side) != Some(a.first + i)
            })
            || rows
                .iter()
                .map(|r| r.text.as_str())
                .collect::<Vec<_>>()
                .join("\n")
                != a.source
        {
            return Err("Changed source, mixed sides or gap / relocate or exclude");
        }
        let body = match item.replacement {
            None => item.text.clone(),
            Some(false) => return Err("Replacement not approved"),
            Some(true) => {
                if !fallback && (left || item.text.contains("```")) {
                    return Err("Native suggestion unavailable / choose Use code block fallback");
                }
                fenced(&item.text, if fallback { "" } else { "suggestion" })
            }
        };
        Ok(Self {
            path: p.filename.clone(),
            left,
            first: start,
            last: start + rows.len() - 1,
            source: a.source.clone(),
            body,
        })
    }
}
pub fn fenced(text: &str, language: &str) -> String {
    let mut fence = "```".to_owned();
    while text.contains(&fence) {
        fence.push('`')
    }
    format!("{fence}{language}\n{text}\n{fence}")
}
pub fn general(a: &Location, body: &str) -> String {
    if a.path.is_empty() {
        body.into()
    } else {
        format!(
            "{} {:?} {}-{} @ {}\n\n{body}",
            a.path,
            a.side,
            a.first,
            a.last,
            a.revision.as_deref().unwrap_or("unknown")
        )
    }
}
#[test]
fn renamed_context_maps_to_right_and_deletions_stay_left() {
    use crate::{annotation::Destination, comparison::*};
    let rev: Commit = "a".repeat(40).try_into().unwrap();
    let d = Comparison {
        pins: Pins {
            base: rev.clone(),
            head: rev.clone(),
            target: rev.clone(),
        },
        truncated: true,
        files: vec![Patch {
            filename: "new".into(),
            previous_filename: Some("old".into()),
            status: "renamed".into(),
            additions: None,
            deletions: None,
            patch: Some("@@ -2,3 +8,3 @@\n-gone\n+added\n keep\n end".into()),
        }],
    };
    let mut item = Item {
        link: None,
        placement: None,
        replacement: Some(true),
        text: "new".into(),
        destination: Destination::Comment,
        copied_from: None,
        original: Location {
            path: "old".into(),
            side: Side::Before,
            first: 3,
            last: 4,
            revision: Some(rev.id().into()),
            source: "keep\nend".into(),
        },
    };
    let row = Inline::map(&d, &item, false).unwrap();
    assert_eq!(
        (row.path.as_str(), row.first, row.last, row.left),
        ("new", 9, 10, false)
    );
    item.original.first = 2;
    assert!(Inline::map(&d, &item, false).is_err());
    item.original.last = 2;
    item.original.source = "gone".into();
    assert!(Inline::map(&d, &item, false).is_err());
    assert!(Inline::map(&d, &item, true).unwrap().left);
    item.original.source = "stale".into();
    assert!(Inline::map(&d, &item, true).is_err());
}
use crate::{
    annotation::Destination,
    discussion::{Discussion, Link},
    reconcile::Placement,
    session::Session,
};
use std::collections::BTreeSet;
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Selection {
    pub generated_for: Option<Verdict>,
    pub verdict: Option<Verdict>,
    pub blocking: BTreeSet<usize>,
    pub acknowledged: bool,
    pub summary: String,
    pub excluded: BTreeSet<usize>,
    pub fallback: BTreeSet<usize>,
}
impl Selection {
    pub fn outdated(&self) -> bool {
        self.generated_for.is_some() && self.generated_for != self.verdict
    }
    pub fn includes(&self, work: &crate::session::Work, n: usize, item: &Item) -> bool {
        !work.published(n)
            && item.destination == Destination::Comment
            && item.replacement != Some(false)
            && !matches!(
                item.placement,
                Some(Placement::Addressed | Placement::Discarded | Placement::Stack(_))
            )
            && !matches!(item.link, Some(Link::Imported(_)))
            && !self.excluded.contains(&n)
    }
}
pub mod summary;
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Verdict {
    Approve,
    Comment,
    Changes,
}
impl Verdict {
    pub fn event(&self) -> &'static str {
        match self {
            Self::Approve => "APPROVE",
            Self::Comment => "COMMENT",
            Self::Changes => "REQUEST_CHANGES",
        }
    }
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Operation {
    Correct(ChangeRequest),
    Resolution {
        thread: String,
        resolve: bool,
    },
    Review {
        verdict: Option<Verdict>,
        summary: String,
        comments: Vec<Inline>,
    },
    Reply {
        thread: String,
        body: String,
    },
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Action {
    pub items: Vec<usize>,
    pub op: Operation,
}
impl Action {
    pub fn describe(&self) -> String {
        let mut out = format!("Items {:?}\n", self.items);
        match &self.op {
            Operation::Review {
                summary,
                comments,
                verdict,
            } => {
                out += &format!(
                    "Verdict: {}\nSummary\n{summary}\n",
                    verdict.as_ref().map_or("None", Verdict::event)
                );
                for row in comments {
                    out += &format!(
                        "\n{} {} {}-{}\nOriginal:\n{}\nOutgoing:\n{}\n",
                        row.path,
                        if row.left { "LEFT" } else { "RIGHT" },
                        row.first,
                        row.last,
                        row.source,
                        row.body
                    )
                }
            }
            Operation::Correct(change) => {
                out += &format!(
                    "{:?} {} / before:\n{}\n",
                    change.kind, change.id, change.before
                );
                match &change.action {
                    Correction::Delete => out += "DELETE permanently",
                    Correction::Edit(body) => out += &format!("Replace with:\n{body}"),
                    Correction::Withdraw(body) => out += &format!("Withdraw approval:\n{body}"),
                }
            }
            Operation::Resolution { thread, resolve } => {
                out += &format!(
                    "{} thread {thread}\n",
                    if *resolve { "Resolve" } else { "Reopen" }
                )
            }
            Operation::Reply { thread, body } => out += &format!("Reply / {thread}\n{body}\n"),
        }
        out
    }
}
#[derive(Default, Debug, Clone, PartialEq, Eq)]
pub enum Intent {
    Correct(ChangeRequest),
    #[default]
    Review,
    One {
        item: usize,
        resolve: bool,
    },
    Resolution {
        thread: String,
        resolve: bool,
    },
}
#[derive(Default, Debug, Clone, PartialEq, Eq)]
pub struct Preview {
    pub intent: Intent,
    pub actions: Vec<Action>,
    pub problems: Vec<String>,
    pub excluded: Vec<usize>,
}
impl Preview {
    pub fn build(s: &Session, d: &Discussion) -> Self {
        Self::prepare(s, d, &Intent::Review)
    }
    pub fn prepare(s: &Session, d: &Discussion, intent: &Intent) -> Self {
        let mut plan = Self {
            intent: intent.clone(),
            ..Default::default()
        };
        let mut selection = s.work.selection.clone();
        if *intent == Intent::Review && selection.outdated() {
            plan.problems
                .push("Verdict changed / edit or regenerate the summary".into());
        }
        let mut resolution = None;
        match intent {
            Intent::Review | Intent::Correct(_) => (),
            Intent::One { item, resolve } => {
                selection.summary.clear();
                selection.verdict = Some(Verdict::Comment);
                selection
                    .excluded
                    .extend((1..=s.work.items.len()).filter(|i| i != item));
                if *resolve {
                    if let Some(Link::Reply(id)) = item
                        .checked_sub(1)
                        .and_then(|i| s.work.items.get(i))
                        .and_then(|i| i.link.as_ref())
                    {
                        resolution = Some((id, true))
                    } else {
                        plan.problems.push("Select a reply to resolve".into())
                    }
                }
            }
            Intent::Resolution { thread, resolve } => resolution = Some((thread, *resolve)),
        }
        let w = &s.work;
        if w.records.iter().any(|r| {
            matches!(
                r.outcome,
                Outcome::InFlight | Outcome::Uncertain | Outcome::Staged(_)
            )
        }) {
            plan.problems
                .push("Verification required / open Publication receipts".into())
        }
        let Some(diff) = s.source.comparison.as_ref() else {
            plan.problems.push("No hosted comparison".into());
            return plan;
        };
        if d.proposal != s.source.id
            || d.target != s.source.target
            || d.head != diff.pins.head.id()
            || d.base != diff.pins.target.id()
        {
            plan.problems.push(
                "Comparison changed / Check new revisions, then Preview revision impact".into(),
            )
        }
        if !d.pending.is_empty() {
            plan.problems
                .push("Inspect Pending GitHub review before submitting".into())
        }
        if !d.open || d.locked || d.permission.is_empty() {
            plan.problems
                .push("Closed, locked or permission unknown".into())
        }
        if let Intent::Correct(change) = intent {
            if !change.allowed(d) {
                plan.problems
                    .push("Feedback or permission changed / open GitHub discussions".into())
            }
            plan.actions.push(Action {
                items: vec![],
                op: Operation::Correct(change.clone()),
            });
            return plan;
        }
        let mut summary = vec![];
        if !selection.summary.trim().is_empty() {
            summary.push(selection.summary.clone())
        }
        let mut comments = vec![];
        let mut items = vec![];
        for (i, item) in w.items.iter().enumerate() {
            if matches!(intent, Intent::Resolution { .. }) {
                break;
            }
            let n = i + 1;
            if !selection.includes(w, n, item) {
                plan.excluded.push(n);
                continue;
            }
            if w.unfinished.iter().any(|(id, _)| *id == Some(i)) {
                plan.problems
                    .push(format!("Item {n}: finish editing first"));
                continue;
            }
            if let Some(Link::Reply(thread)) = &item.link {
                if !d.threads.iter().any(|t| {
                    t.id == *thread && t.viewer_can_reply && !t.is_resolved && !t.is_outdated
                }) {
                    plan.problems
                        .push(format!("Reply {n}: thread changed or unavailable"));
                    continue;
                }
                plan.actions.push(Action {
                    items: vec![n],
                    op: Operation::Reply {
                        thread: thread.clone(),
                        body: item.text.clone(),
                    },
                });
                continue;
            }
            let a = item.location();
            if item.placement == Some(Placement::General) || a.path.is_empty() {
                summary.push(general(a, &item.text))
            } else {
                match Inline::map(diff, item, selection.fallback.contains(&n)) {
                    Ok(row) => comments.push(row),
                    Err(e) => {
                        plan.problems.push(format!("Item {n}: {e}"));
                        continue;
                    }
                }
            }
            items.push(n);
        }
        if matches!(intent, Intent::Resolution { .. }) {
            plan.actions.clear()
        } else if let Intent::One { item, .. } = intent {
            if !items.is_empty() {
                plan.actions.push(Action {
                    items,
                    op: Operation::Review {
                        verdict: Some(Verdict::Comment),
                        summary: summary.join("\n\n"),
                        comments,
                    },
                })
            }
            if plan.actions.len() != 1 || plan.actions[0].items != [*item] {
                plan.problems
                    .push("Select one eligible unpublished public item".into())
            }
        } else {
            match selection.verdict {
                None => plan
                    .problems
                    .push("Choose Approve, Comment only or Request changes in Commands".into()),
                Some(Verdict::Approve | Verdict::Changes)
                    if d.author.eq_ignore_ascii_case(&d.login) =>
                {
                    plan.problems
                        .push("Own change / choose Comment only".into())
                }
                Some(Verdict::Approve)
                    if !selection.blocking.is_empty() && !selection.acknowledged =>
                {
                    plan.problems
                        .push("Acknowledge blocking concerns before approval".into())
                }
                Some(Verdict::Changes) if summary.is_empty() => plan
                    .problems
                    .push("Add a summary to request changes".into()),
                Some(Verdict::Comment) if summary.is_empty() && comments.is_empty() => plan
                    .problems
                    .push("Add a summary or inline comment, or post one reply".into()),
                _ => (),
            }
            plan.actions.push(Action {
                items,
                op: Operation::Review {
                    verdict: selection.verdict.clone(),
                    summary: summary.join("\n\n"),
                    comments,
                },
            });
        }
        if let Some((id, resolve)) = resolution {
            if !d.threads.iter().any(|t| {
                t.id == *id
                    && t.is_resolved != resolve
                    && if resolve {
                        t.viewer_can_resolve
                    } else {
                        t.viewer_can_unresolve
                    }
            }) {
                plan.problems
                    .push("Thread changed or resolution unavailable".into())
            }
            plan.actions.push(Action {
                items: vec![],
                op: Operation::Resolution {
                    thread: id.clone(),
                    resolve,
                },
            });
        }
        for a in &plan.actions {
            if !a.op.matches(d, &d.head).is_empty() {
                plan.problems
                    .push("Matching feedback already on GitHub / open GitHub discussions".into())
            }
        }
        plan
    }
    pub fn render(&self, s: &Session, d: &Discussion) -> String {
        let mut out = format!(
            "Submission preview / github.com/{} #{} / @{}\nTarget {} / {}\nExcluded item numbers: {:?}\n",
            s.source.project,
            s.source.number.unwrap_or_default(),
            d.login,
            s.source.target,
            s.source
                .comparison
                .as_ref()
                .map_or(String::new(), |c| c.pins.label()),
            self.excluded
        );
        if self.intent == Intent::Review {
            out += &format!(
                "Verdict {} / blocking {:?} / {} unfinished / {} unreviewed files / merge requirements unknown\n",
                s.work
                    .selection
                    .verdict
                    .as_ref()
                    .map_or("None", Verdict::event),
                s.work.selection.blocking,
                s.work.unfinished.len(),
                s.source
                    .files
                    .iter()
                    .filter(|f| s.work.progress.status(f) != crate::session::FileProgress::Reviewed)
                    .count()
            );
        } else {
            out += "Single action / review stays open\n";
        }
        for e in &self.problems {
            out += &format!("Blocked: {e}\n")
        }
        for a in &self.actions {
            out += "\n";
            out += &a.describe()
        }
        out
    }
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Outcome {
    Prepared,
    InFlight,
    Staged(String),
    Published(String),
    Failed(String),
    Uncertain,
    Cancelled,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    #[serde(default)]
    pub prior: Vec<String>,
    pub action: Action,
    pub outcome: Outcome,
    pub started: i64,
    pub head: String,
    pub reviewer: u64,
    pub node: String,
}
impl Verdict {
    pub fn state(&self) -> &'static str {
        match self {
            Self::Approve => "APPROVED",
            Self::Comment => "COMMENTED",
            Self::Changes => "CHANGES_REQUESTED",
        }
    }
}
impl Preview {
    pub fn confirm(&self, s: &Session, d: &Discussion) -> Result<Vec<Record>, &'static str> {
        if !self.problems.is_empty()
            || self.actions.is_empty()
            || Self::prepare(s, d, &self.intent) != *self
        {
            return Err("Selection changed or blocked / inspect preview");
        }
        Ok(self
            .actions
            .iter()
            .map(|action| Record {
                prior: action
                    .op
                    .matches(d, &d.head)
                    .iter()
                    .map(|m| m.id.clone())
                    .collect(),
                action: action.clone(),
                outcome: Outcome::Prepared,
                started: 0,
                head: d.head.clone(),
                reviewer: d.reviewer,
                node: d.node.clone(),
            })
            .collect())
    }
}
impl Operation {
    fn gitlab_matches<'a>(
        &self,
        d: &'a Discussion,
        head: &str,
    ) -> Vec<&'a crate::discussion::Message> {
        if d.head != head {
            return vec![];
        }
        match self {
            Self::Reply { thread, body } => d
                .threads
                .iter()
                .filter(|t| t.id == *thread)
                .flat_map(|t| t.messages.iter().skip(1))
                .filter(|m| m.viewer_did_author && m.body == *body)
                .collect(),
            Self::Review {
                comments,
                summary,
                verdict: Some(Verdict::Comment),
            } => match comments.as_slice() {
                [] => d
                    .general
                    .iter()
                    .filter(|m| m.viewer_did_author && m.body == *summary)
                    .collect(),
                [row] => d
                    .threads
                    .iter()
                    .filter(|t| {
                        !t.is_outdated
                            && t.path == row.path
                            && t.diff_side == if row.left { "LEFT" } else { "RIGHT" }
                            && t.line == Some(row.last)
                            && t.start_line == Some(row.first)
                    })
                    .filter_map(|t| t.messages.first())
                    .filter(|m| {
                        m.viewer_did_author
                            && m.body == row.body
                            && m.original_commit.as_ref().is_some_and(|c| c.oid == head)
                    })
                    .collect(),
                _ => vec![],
            },
            _ => vec![],
        }
    }
    pub fn matches<'a>(
        &self,
        d: &'a Discussion,
        head: &str,
    ) -> Vec<&'a crate::discussion::Message> {
        if d.merge_access.is_some() {
            return self.gitlab_matches(d, head);
        }
        match self {
            Self::Correct(_) | Self::Resolution { .. } => vec![],
            Self::Reply { thread, body } => d
                .threads
                .iter()
                .filter(|t| t.id == *thread)
                .flat_map(|t| t.messages.iter().skip(1))
                .filter(|m| {
                    m.viewer_did_author
                        && m.body == *body
                        && m.state.as_deref() == Some("SUBMITTED")
                })
                .collect(),
            Self::Review {
                summary,
                comments,
                verdict,
            } => d
                .reviews
                .iter()
                .filter(|m| {
                    if !m.viewer_did_author
                        || m.body != *summary
                        || m.state.as_deref() != verdict.as_ref().map(Verdict::state)
                        || m.commit.as_ref().is_none_or(|c| c.oid != head)
                    {
                        return false;
                    }
                    let mut remaining = comments.clone();
                    for t in &d.threads {
                        for entry in &t.messages {
                            if entry
                                .pull_request_review
                                .as_ref()
                                .is_some_and(|r| r.id == m.id)
                            {
                                let Some(pos) = remaining.iter().position(|r| {
                                    entry.viewer_did_author
                                        && entry.body == r.body
                                        && t.path == r.path
                                        && t.diff_side == if r.left { "LEFT" } else { "RIGHT" }
                                        && t.original_line.or(t.line) == Some(r.last)
                                        && t.original_start_line.or(t.start_line).unwrap_or(r.last)
                                            == r.first
                                }) else {
                                    return false;
                                };
                                remaining.remove(pos);
                            }
                        }
                    }
                    remaining.is_empty()
                })
                .collect(),
        }
    }
}
impl Record {
    pub fn needs_check(&self) -> bool {
        matches!(
            self.outcome,
            Outcome::InFlight | Outcome::Uncertain | Outcome::Staged(_)
        )
    }
    pub fn candidates(&self, d: &Discussion) -> Vec<String> {
        if self.reviewer != d.reviewer || self.node != d.node {
            return vec![];
        }
        if let Some(access) = &d.merge_access
            && matches!(
                self.action.op,
                Operation::Review {
                    verdict: Some(Verdict::Approve),
                    ..
                }
            )
        {
            return if d.head == self.head && access.approved_by_viewer == Some(true) {
                vec![format!("approval:{}:{}", d.reviewer, d.head)]
            } else {
                vec![]
            };
        }
        if let Operation::Correct(change) = &self.action.op {
            if let Some(access) = &d.merge_access
                && matches!(change.action, Correction::Withdraw(_))
                && access.approved_by_viewer == Some(false)
                && self.head == d.head
                && change.id == format!("approval:{}", d.reviewer)
            {
                return vec![change.id.clone()];
            }
            if let Some(m) = change.target(d)
                && m.viewer_did_author
                && match &change.action {
                    Correction::Edit(body) => m.body == *body,
                    Correction::Withdraw(_) => m.state.as_deref() == Some("DISMISSED"),
                    Correction::Delete => false,
                }
            {
                return vec![m.id.clone()];
            }
            return vec![];
        }
        if let Operation::Resolution { thread, resolve } = &self.action.op {
            return d
                .threads
                .iter()
                .filter(|t| t.id == *thread && t.is_resolved == *resolve)
                .map(|t| t.id.clone())
                .collect();
        }
        self.action
            .op
            .matches(d, &self.head)
            .into_iter()
            .filter(|m| {
                if let Outcome::Staged(id) = &self.outcome {
                    return &m.id == id;
                }
                !self.prior.contains(&m.id)
                    && time::OffsetDateTime::parse(
                        &m.created_at,
                        &time::format_description::well_known::Rfc3339,
                    )
                    .is_ok_and(|t| (t.unix_timestamp() - self.started).abs() < 180)
            })
            .map(|m| m.id.clone())
            .collect()
    }
}
impl Outcome {
    pub fn published_id(&self) -> Option<&String> {
        match self {
            Self::Published(id) => Some(id),
            _ => None,
        }
    }
}
pub fn verify(records: &mut [Record], d: &Discussion) {
    let mut used: BTreeSet<_> = records
        .iter()
        .filter_map(|r| r.outcome.published_id().cloned())
        .collect();
    for r in records.iter_mut().filter(|r| r.needs_check()) {
        if let [id] = r.candidates(d).as_slice()
            && (matches!(
                r.action.op,
                Operation::Correct(_) | Operation::Resolution { .. }
            ) || used.insert(id.clone()))
        {
            r.outcome = Outcome::Published(id.clone())
        } else if r.outcome == Outcome::InFlight {
            r.outcome = Outcome::Uncertain
        }
    }
}

/// Accept only changes attributable to already receipted replies in this batch.
pub fn unchanged(expected: &Discussion, current: &Discussion, done: &[Record]) -> bool {
    let mut actual = current.clone();
    for record in done {
        let Outcome::Published(id) = &record.outcome else {
            return false;
        };
        if let Operation::Reply { thread, .. } = &record.action.op {
            for t in &mut actual.threads {
                if &t.id == thread {
                    t.messages.retain(|m| &m.id != id)
                }
            }
            actual.reviews.retain(|r| {
                !(r.viewer_did_author
                    && r.body.is_empty()
                    && r.state.as_deref() == Some("COMMENTED")
                    && !expected.reviews.iter().any(|old| old.id == r.id)
                    && current.threads.iter().flat_map(|t| &t.messages).any(|m| {
                        m.id == *id && m.pull_request_review.as_ref().is_some_and(|v| v.id == r.id)
                    }))
            });
        }
    }
    &actual == expected
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    General,
    Inline,
    Summary,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Correction {
    Edit(String),
    Delete,
    Withdraw(String),
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangeRequest {
    pub kind: Kind,
    pub id: String,
    pub before: String,
    pub updated: String,
    pub action: Correction,
}
impl ChangeRequest {
    pub fn target<'a>(&self, d: &'a Discussion) -> Option<&'a crate::discussion::Message> {
        match self.kind {
            Kind::General => d.general.iter().find(|m| m.id == self.id),
            Kind::Inline => d
                .threads
                .iter()
                .flat_map(|t| &t.messages)
                .find(|m| m.id == self.id),
            Kind::Summary => d.reviews.iter().find(|m| m.id == self.id),
        }
    }
    pub fn allowed(&self, d: &Discussion) -> bool {
        let Some(m) = self.target(d) else {
            return false;
        };
        m.viewer_did_author
            && self.before == m.body
            && self.updated == m.updated_at
            && m.state.as_deref() != Some("PENDING")
            && match &self.action {
                Correction::Edit(text) => {
                    m.viewer_can_update && !text.trim().is_empty() && text != &self.before
                }
                Correction::Delete => m.viewer_can_delete && self.kind != Kind::Summary,
                Correction::Withdraw(reason) => {
                    self.kind == Kind::Summary
                        && m.state.as_deref() == Some("APPROVED")
                        && d.merge_access.as_ref().map_or_else(
                            || matches!(d.permission.as_str(), "WRITE" | "MAINTAIN" | "ADMIN"),
                            |a| {
                                a.approved_by_viewer == Some(true)
                                    && self.id == format!("approval:{}", d.reviewer)
                            },
                        )
                        && !reason.trim().is_empty()
                }
            }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    pub fn fixture() -> (Session, Discussion) {
        let rev: crate::comparison::Commit = "a".repeat(40).try_into().unwrap();
        let mut s = Session {
            id: 1,
            version: 1,
            source: crate::Change {
                comparison: Some(Comparison {
                    pins: crate::comparison::Pins {
                        base: rev.clone(),
                        head: rev.clone(),
                        target: rev.clone(),
                    },
                    files: vec![],
                    truncated: false,
                }),
                ..Default::default()
            },
            work: Default::default(),
        };
        s.work.items.push(Item {
            link: None,
            placement: None,
            replacement: None,
            text: "secret".into(),
            destination: Destination::Note,
            copied_from: None,
            original: Location {
                revision: None,
                path: String::new(),
                side: Side::After,
                first: 0,
                last: 0,
                source: String::new(),
            },
        });
        (
            s,
            Discussion {
                head: rev.id().into(),
                base: rev.id().into(),
                login: "sam".into(),
                author: "lee".into(),
                permission: "READ".into(),
                open: true,
                ..Default::default()
            },
        )
    }
    #[test]
    fn verdict_requires_deliberate_readiness() {
        let (mut s, mut d) = fixture();
        let blocked = |s: &Session, d: &Discussion| !Preview::build(s, d).problems.is_empty();
        assert!(blocked(&s, &d));
        s.work.selection.verdict = Some(Verdict::Approve);
        assert!(!blocked(&s, &d));
        assert!(!Preview::build(&s, &d).render(&s, &d).contains("secret"));
        s.work.selection.blocking.insert(1);
        assert!(blocked(&s, &d));
        s.work.selection.acknowledged = true;
        assert!(!blocked(&s, &d));
        d.author = "sam".into();
        assert!(blocked(&s, &d));
        s.work.selection.verdict = Some(Verdict::Comment);
        assert!(blocked(&s, &d));
        s.work.selection.summary = "ok".into();
        assert!(!blocked(&s, &d));
        d.permission.clear();
        assert!(blocked(&s, &d));
    }
}
#[test]
fn verify_lost_reply_once_and_stop_on_push() {
    use crate::discussion::{Message, Thread};
    let mut d = Discussion::default();
    let mut r = Record {
        started: 1,
        prior: vec![],
        node: String::new(),
        reviewer: 0,
        head: String::new(),
        outcome: Outcome::InFlight,
        action: Action {
            items: vec![1],
            op: Operation::Reply {
                thread: "thread".into(),
                body: "done".into(),
            },
        },
    };
    d.threads.push(Thread {
        id: "thread".into(),
        messages: vec![Default::default()],
        ..Default::default()
    });
    let before = d.clone();
    let msg = Message {
        id: "result".into(),
        created_at: "1970-01-01T00:00:01Z".into(),
        viewer_did_author: true,
        body: "done".into(),
        state: Some("SUBMITTED".into()),
        ..Default::default()
    };
    d.threads[0].messages.push(msg.clone());
    let mut ambiguous = d.clone();
    ambiguous.threads[0].messages.push(msg);
    verify(std::slice::from_mut(&mut r), &ambiguous);
    assert_eq!(r.outcome, Outcome::Uncertain);
    verify(std::slice::from_mut(&mut r), &d);
    assert_eq!(r.outcome, Outcome::Published("result".into()));
    assert!(unchanged(&before, &d, std::slice::from_ref(&r)));
    d.head = "push".into();
    assert!(!unchanged(&before, &d, &[r]));
}
#[test]
fn edits_require_owned_unchanged_feedback() {
    let mut d = Discussion::default();
    d.general.push(crate::discussion::Message {
        viewer_did_author: true,
        viewer_can_update: true,
        id: "mine".into(),
        body: "old".into(),
        ..Default::default()
    });
    let change = ChangeRequest {
        kind: Kind::General,
        id: "mine".into(),
        before: "old".into(),
        updated: String::new(),
        action: Correction::Edit("new".into()),
    };
    assert!(change.allowed(&d));
    d.general[0].viewer_can_update = false;
    assert!(!change.allowed(&d));
    d.general[0].viewer_can_update = true;
    d.general[0].body = "other".into();
    assert!(!change.allowed(&d));
    d.reviews.push(crate::discussion::Message {
        state: Some("APPROVED".into()),
        viewer_did_author: true,
        ..Default::default()
    });
    let withdraw = ChangeRequest {
        kind: Kind::Summary,
        id: String::new(),
        before: String::new(),
        updated: String::new(),
        action: Correction::Withdraw("rebased".into()),
    };
    assert!(!withdraw.allowed(&d));
    d.permission = "WRITE".into();
    assert!(withdraw.allowed(&d));
}
