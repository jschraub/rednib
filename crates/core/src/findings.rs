//! Only a finding validated against approved bytes may enter the review UI.
use crate::{Diff, comparison::Pins, context::Approval, source::Side};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Critical,
    High,
    Medium,
    Low,
    Informational,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Confidence {
    High,
    Medium,
    Low,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Finding {
    pub path: String,
    pub side: Side,
    pub first: usize,
    pub last: usize,
    pub severity: Severity,
    pub confidence: Confidence,
    pub category: String,
    pub message: String,
    pub evidence: String,
    pub remedy: String,
    pub limitations: Vec<String>,
}

impl Finding {
    pub fn view(
        &self,
        c: &crate::Change,
        v: &crate::Review,
    ) -> Result<crate::Review, &'static str> {
        let (open, file) = c
            .files
            .iter()
            .enumerate()
            .find(|(_, file)| file.path == self.path)
            .ok_or("Finding file unavailable")?;
        let at = |n| {
            file.lines
                .iter()
                .position(|l| l.number(self.side) == Some(n))
                .ok_or("Finding range unavailable")
        };
        let mut view = v.clone();
        view.open = open;
        view.highlighted = open;
        view.line = at(self.last)?;
        view.origin = Some(at(self.first)?);
        view.side = self.side;
        view.focus = crate::Pane::Code;
        view.horizontal = 0;
        view.folds.clear();
        Ok(view)
    }
    pub fn relation(&self, other: &Self) -> Option<Relation> {
        if self.path != other.path
            || self.side != other.side
            || self.first != other.first
            || self.last != other.last
            || self.category != other.category
        {
            return None;
        }
        Some(
            if self.evidence == other.evidence
                && self.remedy == other.remedy
                && self.message == other.message
            {
                Relation::LikelyDuplicate
            } else {
                Relation::Compare
            },
        )
    }
    pub fn validate(&self, approval: &Approval) -> Result<(), &'static str> {
        if [&self.message, &self.category, &self.evidence, &self.remedy]
            .into_iter()
            .chain(&self.limitations)
            .any(|s| s.trim().is_empty() || s.contains('\0'))
        {
            return Err("Missing or invalid finding details");
        }
        if self.first == 0 || self.last < self.first {
            return Err("Invalid line range");
        }
        let patch = approval
            .patch(&self.path)
            .ok_or("Path outside approved patches")?;
        let file = Diff::parse(self.path.clone(), patch);
        let mut expected = self.first;
        for line in &file.lines {
            if line.number(self.side) != Some(expected) {
                continue;
            }
            if expected == self.last {
                return Ok(());
            }
            expected += 1;
        }
        Err("Range outside approved source")
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Relation {
    LikelyDuplicate,
    Compare,
    Linked,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Running,
    Incomplete,
    Empty,
    Complete,
}

#[derive(Clone)]
pub struct Fragment {
    pub attempt: usize,
    pub reason: &'static str,
    pub text: String,
}

#[derive(Clone)]
pub struct Report {
    pub tools: ToolActivity,
    pub pins: Pins,
    pub findings: Vec<Finding>,
    pub fragments: Vec<Fragment>,
    pub limitations: Vec<String>,
    pub covered: Vec<String>,
    pub status: Status,
}
#[derive(Clone, Default)]
pub struct ToolActivity {
    pub reads: usize,
    pub failed: usize,
}
impl Report {
    pub fn new(pins: Pins) -> Self {
        Self {
            tools: Default::default(),
            pins,
            findings: vec![],
            fragments: vec![],
            limitations: vec![],
            covered: vec![],
            status: Status::Running,
        }
    }
}
