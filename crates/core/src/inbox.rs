use crate::Change;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Pull {
    pub outcome: Option<String>,
    pub discussions: Option<u64>,
    pub findings: Option<u64>,
    pub adjusted: Option<u64>,
    pub attention: Option<String>,
    pub requested_at: Option<String>,
    pub team: bool,
    pub team_ids: Vec<u64>,
    pub active: bool,
    pub participated: bool,
    pub owner: bool,
    pub ci: Option<String>,
    pub paths: Option<Vec<String>>,
    pub lines: Option<u64>,
    pub status: Option<String>,
    pub outside: bool,
    pub id: u64,
    pub number: u64,
    pub repo: String,
    pub repo_id: u64,
    pub title: String,
    pub body: String,
    pub author: String,
    pub draft: bool,
    pub revision: String,
    pub target_revision: String,
    pub created: String,
    pub updated: String,
    pub source: String,
    pub target: String,
    pub labels: Vec<String>,
    pub direct: bool,
    pub assigned: bool,
    pub bot: bool,
}
use schemars::JsonSchema;
#[derive(Debug, Clone, Copy, Deserialize, JsonSchema, Ord, PartialOrd, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Direct,
    Team,
    Active,
    All,
    Assigned,
    Owner,
    Participated,
    Authored,
}
#[derive(Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    Both,
    Ready,
    Draft,
}
#[derive(Clone, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Rules {
    pub modes: std::collections::BTreeMap<Mode, Stage>,
    pub author: Option<String>,
    pub label: Option<String>,
    pub source: Option<String>,
    pub target: Option<String>,
    pub path: Option<String>,
    pub max_lines: Option<u64>,
    pub ci: Option<String>,
    pub status: Option<String>,
    pub repo: Option<String>,
}
impl Default for Rules {
    fn default() -> Self {
        Self {
            modes: [
                (Mode::Direct, Stage::Both),
                (Mode::Team, Stage::Ready),
                (Mode::Active, Stage::Ready),
            ]
            .into(),
            author: None,
            label: None,
            source: None,
            target: None,
            path: None,
            max_lines: None,
            ci: None,
            status: None,
            repo: None,
        }
    }
}
impl Rules {
    pub fn reasons(&self, p: &Pull, login: &str) -> Vec<&'static str> {
        let eligible = self
            .author
            .as_ref()
            .is_none_or(|x| p.author.eq_ignore_ascii_case(x))
            && self
                .repo
                .as_ref()
                .is_none_or(|x| p.repo.eq_ignore_ascii_case(x))
            && self.label.as_ref().is_none_or(|x| p.labels.contains(x))
            && self.source.as_ref().is_none_or(|x| x == &p.source)
            && self.target.as_ref().is_none_or(|x| x == &p.target)
            && self.ci.as_ref().is_none_or(|x| Some(x) == p.ci.as_ref())
            && self
                .status
                .as_ref()
                .is_none_or(|x| Some(x) == p.status.as_ref())
            && self
                .max_lines
                .is_none_or(|max| p.lines.is_some_and(|n| n <= max))
            && self.path.as_ref().is_none_or(|x| {
                p.paths
                    .as_ref()
                    .is_some_and(|paths| paths.iter().any(|path| path.starts_with(x)))
            });
        self.modes
            .iter()
            .filter_map(|(mode, stage)| {
                if !eligible && *mode != Mode::Direct {
                    return None;
                }
                if matches!(
                    (stage, p.draft),
                    (Stage::Ready, true) | (Stage::Draft, false)
                ) {
                    return None;
                }
                let (yes, reason) = match mode {
                    Mode::Direct => (p.direct, "Direct request"),
                    Mode::Team => (p.team, "Team request"),
                    Mode::Active => (p.active, "Active review"),
                    Mode::All => (true, "All open"),
                    Mode::Assigned => (p.assigned, "Assigned"),
                    Mode::Owner => (p.owner, "Code owner"),
                    Mode::Participated => (p.participated, "Participated"),
                    Mode::Authored => (p.author.eq_ignore_ascii_case(login), "Authored"),
                };
                yes.then_some(reason)
            })
            .collect()
    }
}
pub fn push_age(timestamp: &str, now: i64) -> Option<String> {
    let pushed =
        time::OffsetDateTime::parse(timestamp, &time::format_description::well_known::Rfc3339)
            .ok()?;
    let seconds = (now - pushed.unix_timestamp()).max(0);
    Some(match seconds {
        0..60 => "now".into(),
        60..3600 => format!("{}m", seconds / 60),
        3600..86400 => format!("{}h", seconds / 3600),
        _ => format!("{}d", seconds / 86400),
    })
}
impl Pull {
    pub fn age(&self, now: i64) -> Option<i64> {
        let date = time::OffsetDateTime::parse(
            &self.created,
            &time::format_description::well_known::Rfc3339,
        )
        .ok()?;
        Some((now - date.unix_timestamp()).max(0) / 86400)
    }
    pub fn row(&self, now: i64) -> Change {
        let age = self.age(now).map_or("?".into(), |d| format!("{d}d"));
        let status = format!(
            "@{} / {} / {} {age} / CI {} / {}",
            self.author,
            if self.draft { "Draft" } else { "Ready" },
            self.outcome.as_deref().unwrap_or("open"),
            self.ci.as_deref().unwrap_or("unknown"),
            self.status.as_deref().unwrap_or("review unknown")
        );
        Change {
            target: self.target.clone(),
            id: self.id,
            number: Some(self.number),
            project: self.repo.clone(),
            title: self.title.clone(),
            inbox_row: Some(Row {
                author: format!("@{}", self.author),
                age,
                draft: self.draft,
                badges: String::new(),
                ..Default::default()
            }),
            status,
            description: if self.outside {
                format!(
                    "Outside monitored repositories. {}\nAdd {} to repositories to enroll.",
                    self.body, self.repo
                )
            } else {
                self.body.clone()
            },
            excerpt: format!("{} -> {} / {}", self.source, self.target, self.revision),
            ..Default::default()
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Row {
    pub draft: bool,
    pub author: String,
    pub age: String,
    pub badges: String,
    pub compact: bool,
    pub show_repo: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    proptest! {
        #[test]
        fn direct_is_independent(draft in any::<bool>(),team in any::<bool>(),filtered in any::<bool>()){
            let p=Pull{draft,team,direct:true,..Default::default()};
            let rules=Rules{author:filtered.then(||"sam".into()),..Default::default()};
            let reasons=rules.reasons(&p,"sam");
            prop_assert_eq!(reasons[0],"Direct request");
            prop_assert_eq!(reasons.len(),1+usize::from(team&&!draft&&!filtered));
        }
    }
}
