use super::*;
use crate::session::Work;

pub const REVIEW: &str = "## Review\n\n## Verification";
pub const CHANGES: &str = "## Requested changes\n\n## Rationale";

/// Only this value crosses the writer boundary. The existing summary can
/// contain manual edits and is never treated as a template.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Request {
    pub verdict: Verdict,
    pub template: Option<&'static str>,
    pub comments: Vec<String>,
    pub extra: Option<String>,
}

#[derive(Clone)]
pub struct Draft {
    pub request: Request,
    before: Selection,
}
impl Draft {
    pub fn prepare(work: &Work, extra: Option<String>) -> Result<Self, &'static str> {
        if work.records.iter().any(|r| {
            matches!(
                r.outcome,
                Outcome::Prepared | Outcome::InFlight | Outcome::Staged(_) | Outcome::Uncertain
            )
        }) || work.confirmed_review().is_some()
        {
            return Err("Review already confirmed / inspect publication receipts");
        }
        let before = work.selection.clone();
        let verdict = before.verdict.clone().ok_or("Choose a verdict first")?;
        let template = match before.summary.as_str() {
            REVIEW => Some(REVIEW),
            CHANGES => Some(CHANGES),
            _ => None,
        };
        let comments = work
            .items
            .iter()
            .enumerate()
            .filter(|(i, item)| {
                before.includes(work, i + 1, item)
                    && item.link.is_none()
                    && item.placement != Some(Placement::Uncertain)
                    && !work.unfinished.iter().any(|(id, _)| *id == Some(*i))
            })
            .map(|(_, item)| item.text.clone())
            .collect();
        Ok(Self {
            request: Request {
                verdict,
                template,
                comments,
                extra,
            },
            before,
        })
    }
    pub fn approve(&self, work: &mut Work, text: &str) -> Result<(), &'static str> {
        if text.trim().is_empty() || text.contains('\0') {
            return Err("Check summary text");
        }
        let current = Self::prepare(work, self.request.extra.clone())?;
        if current.before != self.before || current.request != self.request {
            return Err("Selection changed / reopen summary");
        }
        work.selection.summary = text.into();
        work.selection.generated_for = Some(self.request.verdict.clone());
        work.selection.acknowledged = false;
        Ok(())
    }
}

#[test]
fn summary_input_and_confirmation_are_independent() {
    let (mut session, discussion) = super::tests::fixture();
    let w = &mut session.work;
    assert!(Draft::prepare(w, None).is_err());
    w.selection.verdict = Some(Verdict::Comment);
    w.selection.summary = REVIEW.into();
    let mut item = w.items[0].clone();
    item.destination = Destination::Comment;
    item.original.source = "private source".into();
    item.text = "Check the empty list".into();
    w.items.push(item.clone());
    item.text = "excluded".into();
    w.items.push(item.clone());
    w.selection.excluded.insert(3);
    w.items.push(item.clone());
    w.unfinished.push((Some(3), item.clone()));
    item.replacement = Some(false);
    w.items.push(item.clone());
    item.replacement = None;
    item.placement = Some(Placement::Uncertain);
    w.items.push(item.clone());
    item.placement = None;
    item.link = Some(Link::Reply("thread".into()));
    w.items.push(item);
    let draft = Draft::prepare(w, None).unwrap();
    assert_eq!(
        draft.request,
        Request {
            verdict: Verdict::Comment,
            comments: vec!["Check the empty list".into()],
            template: Some(REVIEW),
            extra: None
        }
    );
    w.selection.summary = "Reviewer edit".into();
    assert!(draft.approve(w, "Late answer").is_err());
    assert_eq!(w.selection.summary, "Reviewer edit");
    assert!(Draft::prepare(w, None).unwrap().request.template.is_none());
    w.selection.summary = CHANGES.into();
    let draft = Draft::prepare(w, Some("Explicit context".into())).unwrap();
    assert_eq!(draft.request.template, Some(CHANGES));
    assert!(draft.approve(w, " ").is_err());
    draft.approve(w, "Please check empty input").unwrap();
    assert!(!w.selection.outdated());
    let confirmed = Preview::build(&session, &discussion);
    session.work.selection.verdict = Some(Verdict::Changes);
    assert!(
        Preview::build(&session, &discussion)
            .problems
            .iter()
            .any(|e| e.contains("Verdict changed"))
    );
    let draft = Draft::prepare(&session.work, None).unwrap();
    session.work.records.push(Record {
        prior: vec![],
        action: confirmed.actions.last().unwrap().clone(),
        outcome: Outcome::Prepared,
        started: 0,
        head: String::new(),
        reviewer: 1,
        node: String::new(),
    });
    let before = session.work.clone();
    assert!(draft.approve(&mut session.work, "Replace").is_err());
    assert_eq!(session.work, before);
    assert_eq!(session.work.records[0].action, confirmed.actions[0]);
}
