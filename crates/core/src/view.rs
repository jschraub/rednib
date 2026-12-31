use crate::inbox::Pull;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Section {
    #[default]
    Inbox,
    Mine,
    History,
}
impl Section {
    pub fn key(self) -> &'static str {
        match self {
            Self::Inbox => "views",
            Self::Mine => "mine",
            Self::History => "history",
        }
    }
    pub fn includes(self, p: &Pull, login: &str) -> bool {
        match self {
            Self::Inbox => p.outcome.is_none(),
            Self::Mine => p.outcome.is_none() && p.author.eq_ignore_ascii_case(login),
            Self::History => p.outcome.is_some(),
        }
    }
}
#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct View {
    pub query: String,
    pub sort: String,
    pub grouped: bool,
    pub compact: bool,
}
#[derive(Default, Clone, Serialize, Deserialize)]
pub struct Views {
    pub saved: BTreeMap<String, View>,
    pub current: View,
}
impl Views {
    pub fn edit(
        &self,
        action: &str,
        configured: &BTreeMap<String, String>,
    ) -> Result<Option<Self>, &'static str> {
        let (command, arg) = action.split_once(' ').unwrap_or((action, ""));
        let mut next = self.clone();
        match command {
            "filter" => next.current.query = arg.into(),
            "save" if !arg.is_empty() && !configured.contains_key(arg) => {
                next.saved.insert(arg.into(), self.current.clone());
            }
            "view" => {
                if let Some(query) = configured.get(arg) {
                    next.current.query = query.clone();
                } else {
                    next.current = self.saved.get(arg).ok_or("Unknown view")?.clone();
                }
            }
            "sort"
                if matches!(
                    arg,
                    "priority" | "author" | "repo" | "size" | "age" | "recent"
                ) =>
            {
                next.current.sort = arg.into()
            }
            "group" => next.current.grouped = !self.current.grouped,
            "columns" => next.current.compact = !self.current.compact,
            _ => return Ok(None),
        }
        next.current.matches(&Pull::default(), 0)?;
        Ok(Some(next))
    }
}
fn number(test: &str, value: Option<u64>) -> Result<bool, &'static str> {
    let digits = test.strip_prefix(['<', '>']).unwrap_or(test);
    let n = digits
        .parse::<u64>()
        .map_err(|_| "Expected a number, <N or >N")?;
    Ok(value.is_some_and(|v| {
        if test.starts_with('<') {
            v < n
        } else if test.starts_with('>') {
            v > n
        } else {
            v == n
        }
    }))
}
impl View {
    pub fn matches(&self, p: &Pull, now: i64) -> Result<bool, &'static str> {
        let mut included = true;
        for token in self.query.split_whitespace() {
            let term = token.to_lowercase();
            let Some((field, x)) = term.split_once(':') else {
                let text =
                    format!("{} {} {} {}", p.title, p.author, p.number, p.repo).to_lowercase();
                let mut chars = text.chars();
                included &= term.chars().all(|q| chars.any(|c| c == q));
                continue;
            };
            if x.is_empty() {
                return Err("Missing filter value");
            }
            included &= match field {
                "date" => p.updated.starts_with(x),
                "revision" => p.revision.starts_with(x),
                "outcome" => p.outcome.as_deref() == Some(x),
                "author" => p.author.eq_ignore_ascii_case(x),
                "repo" => p.repo.to_lowercase().contains(x),
                "label" => p.labels.iter().any(|l| l.eq_ignore_ascii_case(x)),
                "draft" => {
                    p.draft
                        == x.parse::<bool>()
                            .map_err(|_| "Use draft:true or draft:false")?
                }
                "status" => p.status.as_deref() == Some(x),
                "ci" => p.ci.as_deref() == Some(x),
                "lines" => number(x, p.adjusted)?,
                "files" => number(x, p.paths.as_ref().map(|v| v.len() as u64))?,
                "age" => number(x, p.age(now).map(|d| d as u64))?,
                "discussions" => number(x, p.discussions)?,
                "findings" => number(x, p.findings)?,
                _ => return Err("Unknown filter field"),
            };
        }
        Ok(included)
    }
}
#[test]
fn authored_and_retained_are_distinct() {
    let mut p = Pull {
        author: "Sam".into(),
        direct: true,
        revision: "abc123".into(),
        ..Default::default()
    };
    assert!(Section::Mine.includes(&p, "sam") && Section::Inbox.includes(&p, "sam"));
    p.outcome = Some("merged".into());
    assert!(Section::History.includes(&p, "sam") && !Section::Inbox.includes(&p, "sam"));
    assert!(
        View {
            query: "outcome:merged revision:abc".into(),
            ..Default::default()
        }
        .matches(&p, 0)
        .unwrap()
    );
}
#[test]
fn named_search_survives_temporary_filters() {
    let config = BTreeMap::new();
    let views = Views::default()
        .edit("filter repo:api draft:false lines:<200", &config)
        .unwrap()
        .unwrap()
        .edit("save small", &config)
        .unwrap()
        .unwrap();
    let mut p = Pull {
        repo: "org/API".into(),
        ..Default::default()
    };
    assert!(!views.current.matches(&p, 0).unwrap());
    p.adjusted = Some(0);
    assert!(views.current.matches(&p, 0).unwrap());
    let next = views.edit("filter other", &config).unwrap().unwrap();
    assert!(!next.current.matches(&p, 0).unwrap());
    assert!(
        next.edit("view small", &config)
            .unwrap()
            .unwrap()
            .current
            .matches(&p, 0)
            .unwrap()
    );
    assert!(next.edit("filter age:bad", &config).is_err());
}
