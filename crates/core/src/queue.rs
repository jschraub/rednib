use crate::inbox::Pull;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Decision {
    pub seen: Option<String>,
    pub requested: bool,
    pub updated: String,
}
pub type Decisions = BTreeMap<u64, Decision>;
#[derive(Default, Clone, Copy, Deserialize, JsonSchema, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Bots {
    #[default]
    Group,
    Normal,
    Last,
    Exclude,
}
#[derive(Default, Clone, Copy, Deserialize, JsonSchema, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Checks {
    #[default]
    Show,
    Last,
    Passing,
}
#[derive(Clone, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Priority {
    pub bots: Bots,
    pub ci: Checks,
    pub bands: [u64; 5],
    pub exclude: Vec<String>,
    pub metadata: bool,
}
impl Default for Priority {
    fn default() -> Self {
        Self {
            bots: Bots::Group,
            ci: Checks::Show,
            bands: [25, 100, 300, 750, 1500],
            exclude: vec![
                "vendor/".into(),
                "generated/".into(),
                "Cargo.lock".into(),
                "package-lock.json".into(),
            ],
            metadata: false,
        }
    }
}
impl Decision {
    pub fn mark(&mut self, p: &Pull) {
        self.seen = Some(p.revision.clone());
        self.requested = p.direct;
        self.updated.clone_from(&p.updated);
    }
    pub fn priority(&self, p: &Pull, policy: &Priority) -> Option<(u8, &'static str)> {
        let failing = p.ci.as_deref() != Some("passed");
        if (p.bot && policy.bots == Bots::Exclude) || (failing && policy.ci == Checks::Passing) {
            return None;
        }
        Some(if p.bot && policy.bots != Bots::Normal {
            (8, "Automation")
        } else if failing && policy.ci == Checks::Last {
            (8, "CI pending or failed")
        } else if self.updated != p.updated && p.attention.is_some() {
            (1, "Conversation")
        } else if self.seen.is_some() && !self.requested && p.direct {
            (2, "Requested again")
        } else if p.active {
            (3, "In progress")
        } else if p.direct {
            (4, "Direct")
        } else if self.seen.as_ref().is_some_and(|s| s != &p.revision) {
            (5, "New commits")
        } else if p.team {
            (6, "Team")
        } else {
            (7, "Monitored")
        })
    }
}
impl Priority {
    pub fn size(&self, p: &Pull) -> String {
        match (p.lines, p.adjusted) {
            (Some(raw), Some(n)) => format!(
                "{} / {raw} raw / {n} adjusted",
                ["XS", "S", "M", "L", "XL", "XXL"][self.bands.partition_point(|limit| n > *limit)]
            ),
            _ => "Size unknown".into(),
        }
    }
    pub fn count(&self, p: &mut Pull, files: Vec<(String, u64)>) {
        p.lines = Some(files.iter().map(|f| f.1).sum());
        p.adjusted = Some(
            files
                .iter()
                .filter(|(path, _)| {
                    !self
                        .exclude
                        .iter()
                        .any(|x| path.starts_with(x) || path.rsplit('/').next() == Some(x.as_str()))
                })
                .map(|f| f.1)
                .sum(),
        );
        p.paths = Some(files.into_iter().map(|f| f.0).collect());
    }
}
#[test]
fn counts_and_resurfacing() {
    let policy = Priority::default();
    let mut p = Pull::default();
    policy.count(
        &mut p,
        vec![("main.rs".into(), 20), ("Cargo.lock".into(), 4000)],
    );
    assert_eq!(policy.size(&p), "XS / 4020 raw / 20 adjusted");
    let mut local = Decision::default();
    local.mark(&p);
    p.revision = "next".into();
    assert_eq!(local.priority(&p, &policy).unwrap().0, 5);
    p.direct = true;
    assert_eq!(local.priority(&p, &policy).unwrap().0, 2);
}
