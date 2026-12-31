use crate::inbox::Pull;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Decision {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reviewed: Option<String>,
    pub location: Option<(String, u64)>,
    pub pinned: bool,
    pub followed: bool,
    pub hidden: Option<Until>,
    pub seen: Option<String>,
    pub requested: bool,
    pub updated: String,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Until {
    Time(i64),
    Passing,
    Ready,
    Commit(String),
    Request(bool),
    Update(String),
    Forever,
}
impl Decision {
    pub fn wake(&mut self, p: &Pull, now: i64) -> bool {
        let wake = match &mut self.hidden {
            None | Some(Until::Forever) => false,
            Some(Until::Time(t)) => now >= *t,
            Some(Until::Passing) => p.ci.as_deref() == Some("passed"),
            Some(Until::Ready) => !p.draft,
            Some(Until::Commit(old)) => p.revision != *old,
            Some(Until::Update(old)) => p.updated != *old,
            Some(Until::Request(previous)) => {
                let changed = !*previous && p.direct;
                *previous = p.direct;
                changed
            }
        };
        if wake {
            self.hidden = None;
        }
        wake
    }
    pub fn apply(&mut self, action: &str, p: &Pull, now: i64) -> Result<(), &'static str> {
        match action {
            "pin" => self.pinned = true,
            "unpin" => self.pinned = false,
            "follow" => {
                self.followed = true;
                self.location = Some((p.repo.clone(), p.number));
            }
            "unfollow" => self.followed = false,
            "seen" => self.mark(p),
            "restore" => self.hidden = None,
            "dismiss" => self.hidden = Some(Until::Forever),
            "update" => self.hidden = Some(Until::Update(p.updated.clone())),
            "commit" => self.hidden = Some(Until::Commit(p.revision.clone())),
            "request" => self.hidden = Some(Until::Request(p.direct)),
            "ready" if p.draft => self.hidden = Some(Until::Ready),
            "passing" if p.ci.as_deref() != Some("passed") => self.hidden = Some(Until::Passing),
            _ => {
                if let Some(n) = action
                    .strip_prefix("snooze ")
                    .and_then(|s| s.parse::<u32>().ok())
                {
                    self.hidden = Some(Until::Time(now + 60 * i64::from(n)));
                } else {
                    return Err("Unknown or inapplicable queue action");
                }
            }
        }
        Ok(())
    }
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
        if self.seen.as_ref() != Some(&p.revision) || self.updated != p.updated {
            self.reviewed = None
        }
        self.seen = Some(p.revision.clone());
        self.requested = p.direct;
        self.updated.clone_from(&p.updated);
    }
    pub fn priority(&self, p: &Pull, policy: &Priority) -> Option<(u8, &'static str)> {
        let failing = p.ci.as_deref() != Some("passed");
        if (p.bot && policy.bots == Bots::Exclude) || (failing && policy.ci == Checks::Passing) {
            return None;
        }
        Some(if self.pinned {
            (0, "Pinned")
        } else if p.bot && policy.bots != Bots::Normal {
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
fn wake_boundary_preserves_pin() {
    let mut d = Decision::default();
    let mut p = Pull::default();
    d.apply("pin", &p, 10).unwrap();
    d.apply("snooze 60", &p, 10).unwrap();
    assert!(!d.wake(&p, 3609));
    assert!(d.wake(&p, 3610));
    assert!(d.pinned);
    d.apply("request", &p, 3610).unwrap();
    p.direct = true;
    assert!(d.wake(&p, 3611));
    assert!(!d.wake(&p, 3612));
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
