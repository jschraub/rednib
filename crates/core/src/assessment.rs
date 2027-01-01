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
    pub decision: Decision,
    pub wording_requested: bool,
    pub blocking: bool,
}

#[derive(Clone, Copy)]
pub enum Action {
    Accept { request_wording: bool },
    Investigate,
    Dismiss,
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
                decision: Decision::Accepted,
                wording_requested: request_wording,
                ..self
            },
            ToggleBlocking => Self {
                blocking: !self.blocking,
                ..self
            },
            Investigate | Dismiss | Reopen => Self {
                decision: if matches!(action, Investigate) {
                    Decision::Investigating
                } else if matches!(action, Dismiss) {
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
            .unwrap_or_default()
    }

    pub fn record(&mut self, finding: &Finding, action: Action) {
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
            let previous = history.last().copied().unwrap_or_default();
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
    pub fn at(&self, pins: &Pins) -> Option<&Decisions> {
        self.0.iter().find(|(p, _)| p == pins).map(|(_, d)| d)
    }
    pub fn update(
        &mut self,
        pins: &Pins,
        finding: &Finding,
        expected: Assessment,
        action: Action,
    ) -> Result<(), &'static str> {
        let decisions = match self.0.iter_mut().find(|(p, _)| p == pins) {
            Some((_, d)) => d,
            None => {
                self.0.push((pins.clone(), Decisions::default()));
                &mut self.0.last_mut().unwrap().1
            }
        };
        if decisions.get(finding) != expected {
            return Err("Finding changed in another terminal / reopen Findings");
        }
        decisions.record(finding, action);
        Ok(())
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
