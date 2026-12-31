use crate::Change;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Pull {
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
    pub created: String,
    pub updated: String,
    pub source: String,
    pub target: String,
    pub labels: Vec<String>,
    pub direct: bool,
    pub assigned: bool,
    pub bot: bool,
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
            "@{} / {} / open {age} / CI unknown",
            self.author,
            if self.draft { "Draft" } else { "Ready" }
        );
        Change {
            id: self.id,
            project: self.repo.clone(),
            title: format!(
                "{} #{} {} {} @{}/{}",
                self.repo,
                self.number,
                if self.draft { "Draft" } else { "Ready" },
                self.title,
                self.author,
                age
            ),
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
