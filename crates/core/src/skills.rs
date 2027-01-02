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
    #[serde(default)]
    pub applied: Option<Applied>,
    #[serde(default)]
    pub revision_of: Option<usize>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Applied {
    pub enabled: bool,
    pub companion: Option<String>,
}

impl Recommendation {
    pub fn status(&self) -> &'static str {
        match (&self.decision, &self.applied) {
            (Decision::Pending, _) => "Pending",
            (Decision::Disapproved, _) => "Disapproved",
            (_, None) => "Approved · not applied",
            (_, Some(a)) if a.enabled => "Applied",
            _ => "Disabled",
        }
    }
}

#[derive(Default, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct List(Vec<Recommendation>);

#[derive(Clone)]
pub enum Action {
    Suggest {
        reviews: Vec<i64>,
        repository: Option<String>,
        wording: String,
        reason: String,
    },
    Edit(usize, String),
    KeepCopy(usize, String),
    Decide(usize, Decision),
    Apply(usize, Option<String>),
    Disable(usize),
    Remove(usize),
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
    pub fn guidance<'a>(&'a self, project: &str, skills: &[String]) -> Vec<&'a str> {
        self.0
            .iter()
            .filter(|r| {
                r.decision == Decision::Approved
                    && r.repository.as_deref().is_none_or(|p| p == project)
                    && r.applied.as_ref().is_some_and(|a| {
                        a.enabled
                            && a.companion
                                .as_ref()
                                .is_none_or(|name| skills.contains(name))
                    })
            })
            .map(|r| r.wording.as_str())
            .collect()
    }
    pub fn conflict(&self, i: usize) -> Option<usize> {
        let rule = self.0.get(i)?;
        let key = |s: &str| {
            s.split_whitespace()
                .map(str::to_lowercase)
                .filter(|s| !matches!(s.as_str(), "never" | "always" | "do" | "not" | "don't"))
                .collect::<Vec<_>>()
        };
        let words = key(&rule.wording);
        self.0
            .iter()
            .enumerate()
            .find(|(j, r)| {
                *j != i
                    && r.decision != Decision::Disapproved
                    && (r.repository.is_none()
                        || rule.repository.is_none()
                        || r.repository == rule.repository)
                    && (key(&r.wording) == words
                        || rule.revision_of == Some(*j)
                        || r.revision_of == Some(i))
            })
            .map(|(j, _)| j)
    }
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
                        applied: None,
                        revision_of: None,
                    });
                }
            }
            Action::KeepCopy(i, text) => {
                let mut copy = self.0.get(i).ok_or("Unknown recommendation")?.clone();
                let wording = checked(text)?;
                if self
                    .0
                    .iter()
                    .any(|r| r.repository == copy.repository && r.wording == wording)
                {
                    return Err("This wording is already saved");
                }
                copy.original = wording.clone();
                copy.wording = wording;
                copy.decision = Decision::Pending;
                copy.applied = None;
                copy.revision_of = Some(i);
                self.0.push(copy);
            }
            Action::Edit(i, text) => {
                let item = self.0.get_mut(i).ok_or("Unknown recommendation")?;
                item.wording = checked(text)?;
                item.decision = Decision::Pending;
                item.applied = None;
            }
            Action::Decide(i, decision) => {
                let item = self.0.get_mut(i).ok_or("Unknown recommendation")?;
                if decision != Decision::Approved {
                    item.applied = None;
                }
                item.decision = decision;
            }
            Action::Apply(i, companion) => {
                if self.conflict(i).is_some() {
                    return Err("Check the overlapping recommendation first");
                }
                let item = self.0.get_mut(i).ok_or("Unknown recommendation")?;
                if item.decision != Decision::Approved {
                    return Err("Approve the recommendation first");
                }
                item.applied = Some(Applied {
                    enabled: true,
                    companion,
                });
            }
            Action::Disable(i) => {
                self.0
                    .get_mut(i)
                    .and_then(|r| r.applied.as_mut())
                    .ok_or("Guidance is not applied")?
                    .enabled = false
            }
            Action::Remove(i) => self.0.get_mut(i).ok_or("Unknown recommendation")?.applied = None,
        }
        Ok(())
    }
}

#[test]
fn only_applied_wording_follows_the_selected_scope() {
    let mut list = List::default();
    let suggest = |wording: &str| Action::Suggest {
        reviews: vec![3, 3, 5],
        repository: Some("team/app".into()),
        wording: wording.into(),
        reason: "private evidence".into(),
    };
    list.apply(suggest("Always check empty inputs")).unwrap();
    assert_eq!(list.items()[0].status(), "Pending");
    assert!(list.apply(Action::Apply(0, None)).is_err());
    list.apply(Action::Decide(0, Decision::Approved)).unwrap();
    assert_eq!(list.items()[0].status(), "Approved · not applied");
    list.apply(suggest("Never check empty inputs")).unwrap();
    assert_eq!(list.conflict(0), Some(1));
    assert!(list.apply(Action::Apply(0, None)).is_err());
    list.apply(Action::Decide(1, Decision::Disapproved))
        .unwrap();
    assert_eq!(list.items()[1].status(), "Disapproved");
    list.apply(Action::Apply(0, None)).unwrap();
    assert_eq!(list.items()[0].status(), "Applied");
    assert!(list.guidance("other/app", &[]).is_empty());
    assert_eq!(
        list.guidance("team/app", &[]),
        ["Always check empty inputs"]
    );
    list.apply(Action::Disable(0)).unwrap();
    assert_eq!(list.items()[0].status(), "Disabled");
    assert!(list.guidance("team/app", &[]).is_empty());
    list.apply(Action::Apply(0, Some("parser".into()))).unwrap();
    assert!(list.guidance("team/app", &[]).is_empty());
    assert_eq!(
        list.guidance("team/app", &["parser".into()]),
        ["Always check empty inputs"]
    );
    list.apply(Action::Remove(0)).unwrap();
    assert!(list.items()[0].applied.is_none());
    list.apply(Action::Apply(0, None)).unwrap();
    list.apply(Action::Edit(0, "Changed".into())).unwrap();
    assert!(list.items()[0].applied.is_none());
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
