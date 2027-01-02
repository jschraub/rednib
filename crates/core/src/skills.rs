//! Personal skill proposals. Source text stays in the original review.
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Decision {
    Pending,
    Approved,
    Disapproved,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Recommendation {
    original: String,
    pub wording: String,
    pub reason: String,
    pub repository: Option<String>,
    pub reviews: Vec<i64>,
    pub decision: Decision,
}

#[derive(Default, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct List(Vec<Recommendation>);

pub enum Action {
    Suggest {
        reviews: Vec<i64>,
        repository: Option<String>,
        wording: String,
        reason: String,
    },
    Edit(usize, String),
    Decide(usize, Decision),
}

fn checked(text: String) -> Result<String, &'static str> {
    if text.trim().is_empty()
        || text.len() > 4096
        || text
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\t'))
    {
        return Err("Expected readable text up to 4096 bytes");
    }
    Ok(text)
}

impl List {
    pub fn items(&self) -> &[Recommendation] {
        &self.0
    }
    pub fn apply(&mut self, action: Action) -> Result<(), &'static str> {
        match action {
            Action::Suggest {
                mut reviews,
                repository,
                wording,
                reason,
            } => {
                reviews.sort_unstable();
                reviews.dedup();
                if reviews.is_empty() {
                    return Err("Select reviewer activity");
                }
                let wording = checked(wording)?;
                let reason = checked(reason)?;
                let same = |s: &str| s.split_whitespace().eq(wording.split_whitespace());
                if let Some(item) = self
                    .0
                    .iter_mut()
                    .find(|r| r.repository == repository && (same(&r.original) || same(&r.wording)))
                {
                    item.reviews.extend(reviews);
                    item.reviews.sort_unstable();
                    item.reviews.dedup();
                } else {
                    self.0.push(Recommendation {
                        original: wording.clone(),
                        wording,
                        reason,
                        repository,
                        reviews,
                        decision: Decision::Pending,
                    });
                }
            }
            Action::Edit(i, text) => {
                let item = self.0.get_mut(i).ok_or("Unknown recommendation")?;
                item.wording = checked(text)?;
                item.decision = Decision::Pending;
            }
            Action::Decide(i, decision) => {
                self.0.get_mut(i).ok_or("Unknown recommendation")?.decision = decision
            }
        }
        Ok(())
    }
}

#[test]
fn edits_invalidate_approval_and_repeat_evidence_preserves_decisions() {
    let mut list = List::default();
    let suggest = |review, repository, wording: &str| Action::Suggest {
        reviews: vec![review],
        repository,
        wording: wording.into(),
        reason: "Repeated parser review".into(),
    };
    let rule = "Check malformed input";
    assert!(
        list.apply(Action::Suggest {
            reviews: vec![],
            repository: None,
            wording: rule.into(),
            reason: "missing".into()
        })
        .is_err()
    );
    list.apply(suggest(1, None, rule)).unwrap();
    list.apply(Action::Decide(0, Decision::Approved)).unwrap();
    let edit = "Check malformed input.\nInclude truncated records.";
    list.apply(Action::Edit(0, edit.into())).unwrap();
    assert_eq!(list.items()[0].decision, Decision::Pending);
    list.apply(Action::Decide(0, Decision::Disapproved))
        .unwrap();
    for text in [rule, "Check  malformed input", edit] {
        list.apply(suggest(2, None, text)).unwrap();
    }
    list.apply(suggest(3, Some("org/parser".into()), rule))
        .unwrap();
    assert_eq!(list.items().len(), 2);
    assert_eq!(list.items()[0].decision, Decision::Disapproved);
    assert_eq!(list.items()[0].wording, edit);
    assert_eq!(list.items()[0].reviews, [1, 2]);
    let saved = list.clone();
    for text in [" ".to_owned(), "\x1b[H".into(), "a".repeat(4097)] {
        assert!(list.apply(Action::Edit(0, text)).is_err());
    }
    assert!(list.apply(Action::Decide(4, Decision::Approved)).is_err());
    assert_eq!(list, saved);
}
