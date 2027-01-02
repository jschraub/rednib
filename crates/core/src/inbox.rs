use crate::Change;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Pull {
    #[serde(skip)]
    pub dependency: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stack: Option<Membership>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gitlab: Option<MergePermissions>,
    pub outcome: Option<String>,
    pub discussions: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conflicts: Option<bool>,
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
    #[serde(skip_serializing_if = "String::is_empty")]
    pub base_revision: String,
    pub created: String,
    pub updated: String,
    pub source: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fork: Option<String>,
    pub target: String,
    pub labels: Vec<String>,
    pub direct: bool,
    pub assigned: bool,
    pub bot: bool,
}
mod relationships;
pub use relationships::{StackOrigin, relationships};
/// The stack base is distinct from this proposal's parent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Membership {
    #[serde(default)]
    pub origin: StackOrigin,
    pub id: u64,
    pub number: u64,
    pub position: u32,
    pub size: u32,
    pub base: String,
    pub revision: crate::comparison::Commit,
}

/// Keep the inbox's existing priority for each group. Only reorder visible
/// members. Never synthesize a PR for a gap or use the host's size to allocate.
pub fn group_stacks(rows: &mut [Change]) {
    use std::collections::{BTreeMap, BTreeSet};
    let mut groups = BTreeMap::new();
    for (i, row) in rows.iter().enumerate() {
        if let Some(member) = row.inbox_row.as_ref().and_then(|r| r.stack.as_ref()) {
            groups
                .entry((row.project.as_str(), member.origin, member.id))
                .or_insert_with(Vec::new)
                .push((i, member));
        }
    }
    if groups.is_empty() {
        return;
    }
    let mut order: Vec<_> = (0..rows.len()).map(|i| (i, 0)).collect();
    let mut invalid = vec![];
    for group in groups.values() {
        let (first, base) = group[0];
        let mut positions = BTreeSet::new();
        if group.iter().any(|(_, m)| {
            m.number != base.number
                || m.size != base.size
                || m.base != base.base
                || m.revision != base.revision
                || m.position == 0
                || m.position > m.size
                || !positions.insert(m.position)
        }) {
            invalid.extend(group.iter().map(|(i, _)| *i));
            continue;
        }
        for &(i, m) in group {
            order[i] = (first, m.position);
        }
    }
    for i in invalid {
        rows[i].inbox_row.as_mut().unwrap().stack = None;
    }
    let mut sorted: Vec<_> = rows
        .iter_mut()
        .zip(order)
        .map(|(r, key)| (key, std::mem::take(r)))
        .collect();
    sorted.sort_unstable_by_key(|(key, _)| *key);
    for (row, (_, value)) in rows.iter_mut().zip(sorted) {
        *row = value;
    }
}

#[test]
fn group_visible_members_only_and_reject_mixed_snapshots() {
    group_stacks(&mut []);
    let row = |id, position, project: &str| {
        Pull {
            id,
            repo: project.into(),
            stack: Some(Membership {
                origin: Default::default(),
                id: 88,
                number: 42,
                position,
                size: 3,
                base: "main".into(),
                revision: "a".repeat(40).try_into().unwrap(),
            }),
            ..Default::default()
        }
        .row(0)
    };
    let mut rows = vec![
        row(3, 3, "org/ui"),
        row(7, 1, "org/other"),
        Pull {
            id: 8,
            ..Default::default()
        }
        .row(0),
        row(1, 1, "org/ui"),
    ];
    group_stacks(&mut rows);
    assert_eq!(rows.iter().map(|r| r.id).collect::<Vec<_>>(), [1, 3, 7, 8]);
    for (position, size) in [(1, 3), (2, 4), (0, 3), (4, 3)] {
        let mut mixed = rows.clone();
        let member = mixed[1].inbox_row.as_mut().unwrap().stack.as_mut().unwrap();
        member.position = position;
        member.size = size;
        group_stacks(&mut mixed);
        assert!(
            mixed[..2]
                .iter()
                .all(|r| r.inbox_row.as_ref().unwrap().stack.is_none())
        );
        assert!(mixed[2].inbox_row.as_ref().unwrap().stack.is_some());
    }
}
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MergePermissions {
    pub can_approve: Option<bool>,
    pub create_note: Option<bool>,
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
fn elapsed(timestamp: &str, now: i64) -> Option<i64> {
    let date =
        time::OffsetDateTime::parse(timestamp, &time::format_description::well_known::Rfc3339)
            .ok()?;
    Some(now.saturating_sub(date.unix_timestamp()).max(0))
}

pub fn compact_age(seconds: i64) -> String {
    match seconds {
        ..60 => "now".into(),
        60..3600 => format!("{}m", seconds / 60),
        3600..86400 => format!("{}h", seconds / 3600),
        _ => match seconds / 86400 {
            days @ 1..=6 => format!("{days}d"),
            days @ 7..=364 => format!("{}w", days / 7),
            days => {
                let tenths = (days * 10 + 182) / 365;
                if tenths % 10 == 0 {
                    format!("{}y", tenths / 10)
                } else {
                    format!("{}.{}y", tenths / 10, tenths % 10)
                }
            }
        },
    }
}

pub fn timestamp_age(timestamp: &str, now: i64) -> Option<String> {
    elapsed(timestamp, now).map(compact_age)
}

#[test]
fn display_ages_keep_filters_in_days() {
    for (seconds, label) in [
        (0, "now"),
        (60, "1m"),
        (3600, "1h"),
        (86400, "1d"),
        (7 * 86400 - 1, "6d"),
        (7 * 86400, "1w"),
        (29 * 86400, "4w"),
        (30 * 86400, "4w"),
        (62 * 86400, "8w"),
        (112 * 86400, "16w"),
        (364 * 86400, "52w"),
        (365 * 86400, "1y"),
        (630 * 86400, "1.7y"),
        (1093 * 86400, "3y"),
    ] {
        assert_eq!(compact_age(seconds), label);
    }
    let pull = Pull {
        created: "1970-01-01T00:00:00Z".into(),
        ..Default::default()
    };
    assert_eq!(pull.age(630 * 86400), Some(630));
    assert_eq!(pull.row(630 * 86400).inbox_row.unwrap().age, "1.7y");
    assert_eq!(timestamp_age("", 0), None);
}
#[test]
fn preview_omits_absent_metadata_and_flags_unverified_access() {
    let mut p = Pull::default();
    assert!(p.activity(0).is_empty() && p.branches().is_empty());
    p.target = "main".into();
    assert_eq!(p.branches(), "Target: main");
    p.target.clear();
    p.source = "fix".into();
    assert_eq!(p.branches(), "Source: fix");
    p.gitlab = Some(Default::default());
    p.ci = Some("unknown".into());
    p.discussions = Some(2);
    p.conflicts = Some(true);
    p.updated = "1970-01-01T00:00:00Z".into();
    assert_eq!(
        p.activity(3600),
        "Updated 1h / Discussions: 2 / Conflicts / Access unverified"
    );
}
impl Pull {
    pub fn since_update(&self, now: i64) -> Option<i64> {
        elapsed(&self.updated, now)
    }
    pub fn age(&self, now: i64) -> Option<i64> {
        elapsed(&self.created, now).map(|seconds| seconds / 86400)
    }
    pub fn row(&self, now: i64) -> Change {
        let age = timestamp_age(&self.created, now).unwrap_or_else(|| "?".into());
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
                reason: self
                    .outcome
                    .clone()
                    .unwrap_or_else(|| if self.draft { "Draft" } else { "Open" }.into()),
                activity: self.activity(now),
                branches: self.branches(),
                endpoint: None,
                stack: self.stack.clone(),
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
            excerpt: [
                self.branches(),
                if self.revision.is_empty() {
                    "head unknown".into()
                } else {
                    self.revision.clone()
                },
            ]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" / "),
            ..Default::default()
        }
    }
    fn branches(&self) -> String {
        let source = match &self.fork {
            Some(repo) if !self.source.is_empty() => format!("{repo}:{}", self.source),
            _ => self.source.clone(),
        };
        match (source.is_empty(), self.target.is_empty()) {
            (false, false) => format!("{source} -> {}", self.target),
            (true, false) => format!("Target: {}", self.target),
            (false, true) => format!("Source: {source}"),
            _ => String::new(),
        }
    }
    fn activity(&self, now: i64) -> String {
        let mut parts = vec![];
        if !self.author.is_empty() {
            parts.push(format!("@{}", self.author));
        }
        if let Some(age) = timestamp_age(&self.updated, now) {
            parts.push(format!("Updated {age}"));
        }
        if let Some(n) = self.discussions.filter(|n| *n > 0) {
            parts.push(format!("Discussions: {n}"));
        }
        if let Some(ci) = self
            .ci
            .as_deref()
            .filter(|s| !s.is_empty() && *s != "unknown")
        {
            parts.push(format!("CI {ci}"));
        }
        if self.conflicts == Some(true) {
            parts.push("Conflicts".into());
        }
        if self
            .gitlab
            .is_some_and(|p| p.create_note.is_none() || p.can_approve.is_none())
        {
            parts.push("Access unverified".into());
        }
        parts.join(" / ")
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Row {
    pub reason: String,
    pub activity: String,
    pub branches: String,
    pub details: String,
    pub endpoint: Option<StackEndpoint>,
    pub stack_pinned: bool,
    pub folded: bool,
    pub stack: Option<Membership>,
    pub draft: bool,
    pub author: String,
    pub age: String,
    pub badges: String,
    pub compact: bool,
    pub show_repo: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StackEndpoint {
    project: u64,
    source: String,
    target: String,
    head: String,
    parent: String,
    base: String,
    outcome: Option<String>,
}

impl Pull {
    pub fn endpoint(&self) -> StackEndpoint {
        StackEndpoint {
            project: self.repo_id,
            source: self.source.clone(),
            target: self.target.clone(),
            head: self.revision.clone(),
            parent: self.target_revision.clone(),
            base: self.base_revision.clone(),
            outcome: self.outcome.clone(),
        }
    }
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
