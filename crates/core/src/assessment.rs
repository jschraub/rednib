//! A reviewer's decisions belong to one run. Incoming reports never own them.
use crate::{comparison::Pins, findings::Finding};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Decision {
    #[default]
    NeedsReview,
    Investigating,
    Accepted,
    Dismissed,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Assessment {
    #[serde(default)]
    pub scope: Scope,
    pub decision: Decision,
    pub wording_requested: bool,
    pub blocking: bool,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Scope {
    #[default]
    Occurrence,
    Session,
    Change,
}

#[derive(Clone, Copy)]
pub enum Action {
    Accept { request_wording: bool },
    Investigate,
    Dismiss,
    DismissSimilar(Scope),
    Reopen,
    ToggleBlocking,
    Undo,
}

impl Assessment {
    pub fn outstanding(self) -> bool {
        matches!(
            self.decision,
            Decision::NeedsReview | Decision::Investigating
        )
    }

    fn apply(self, action: Action) -> Self {
        use Action::*;
        match action {
            Accept { request_wording } => Self {
                scope: Scope::Occurrence,
                decision: Decision::Accepted,
                wording_requested: request_wording,
                ..self
            },
            ToggleBlocking => Self {
                blocking: !self.blocking,
                ..self
            },
            Investigate | Dismiss | DismissSimilar(_) | Reopen => Self {
                scope: if let DismissSimilar(scope) = action {
                    scope
                } else {
                    Scope::Occurrence
                },
                decision: if matches!(action, Investigate) {
                    Decision::Investigating
                } else if matches!(action, Dismiss | DismissSimilar(_)) {
                    Decision::Dismissed
                } else {
                    Decision::NeedsReview
                },
                wording_requested: false,
                ..self
            },
            Undo => self,
        }
    }
}

#[derive(Default, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Decisions(Vec<(Finding, Vec<Assessment>)>);

impl Decisions {
    pub fn originals(&self) -> impl Iterator<Item = &Finding> {
        self.0.iter().map(|(finding, _)| finding)
    }
    pub fn get(&self, finding: &Finding) -> Assessment {
        self.0
            .iter()
            .find(|(f, _)| f == finding)
            .and_then(|(_, history)| history.last().copied())
            .unwrap_or_else(|| {
                self.0
                    .iter()
                    .find_map(|(original, history)| {
                        let state = history.last()?;
                        (state.decision == Decision::Dismissed
                            && state.scope != Scope::Occurrence
                            && original.relation(finding)
                                == Some(crate::findings::Relation::LikelyDuplicate)
                            && original.severity == finding.severity
                            && original.confidence == finding.confidence)
                            .then_some(Assessment {
                                decision: Decision::Dismissed,
                                scope: state.scope,
                                ..Default::default()
                            })
                    })
                    .unwrap_or_default()
            })
    }

    pub fn record(&mut self, finding: &Finding, action: Action) {
        let previous = self.get(finding);
        let history = match self.0.iter_mut().find(|(f, _)| f == finding) {
            Some((_, history)) => history,
            None => {
                self.0.push((finding.clone(), vec![]));
                &mut self.0.last_mut().unwrap().1
            }
        };
        if matches!(action, Action::Undo) {
            history.pop();
        } else {
            let next = previous.apply(action);
            if previous != next {
                history.push(next);
            }
        }
    }
}

#[derive(Default, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct History(Vec<(Pins, Decisions)>);
impl History {
    pub(crate) fn originals(&self) -> impl Iterator<Item = (&Pins, &Finding)> {
        self.0
            .iter()
            .flat_map(|(pins, d)| d.originals().map(move |f| (pins, f)))
    }
    /// Carry only the explicit suppression into the next local review of
    /// this proposal. Retain the original pins and drop all blocking flags.
    pub fn for_next_session(&self) -> Self {
        let mut next = Self::default();
        for (pins, decisions) in &self.0 {
            let mut carried = Decisions::default();
            for (finding, history) in &decisions.0 {
                if history
                    .last()
                    .is_some_and(|a| a.scope == Scope::Change && a.decision == Decision::Dismissed)
                {
                    carried.record(finding, Action::DismissSimilar(Scope::Change));
                }
            }
            if !carried.0.is_empty() {
                next.0.push((pins.clone(), carried));
            }
        }
        next
    }
    pub fn at(&self, pins: &Pins) -> Option<&Decisions> {
        self.0.iter().find(|(p, _)| p == pins).map(|(_, d)| d)
    }
    pub fn update(&mut self, pins: &Pins, finding: &Finding, action: Action) {
        let decisions = match self.0.iter_mut().find(|(p, _)| p == pins) {
            Some((_, d)) => d,
            None => {
                self.0.push((pins.clone(), Decisions::default()));
                &mut self.0.last_mut().unwrap().1
            }
        };
        decisions.record(finding, action);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    proptest! {
        #[test]
        fn only_explicit_choices_change_blocking_or_request_wording(sequence in prop::collection::vec(0..6usize, 1..100)) {
            let mut state=Assessment::default();
            for index in sequence {
                let action=[Action::Accept{request_wording:true}, Action::Dismiss, Action::Investigate, Action::Reopen, Action::ToggleBlocking,Action::Undo][index];
                let next=state.apply(action);
                prop_assert_eq!(next.blocking,state.blocking ^ (index==4));
                prop_assert_eq!(next.wording_requested,index==0 || (index>=4 && state.wording_requested));
                state=next;
            }
        }
    }
}
