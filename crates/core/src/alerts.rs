use crate::inbox::Pull;
use schemars::JsonSchema;
use serde::Deserialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Event {
    Direct,
    RequestedAgain,
    Reply,
    Mention,
    Wake,
    AgentComplete,
    AgentFailed,
    Team,
    Commit,
    Ci,
    Resolved,
    Merged,
    Closed,
}
#[derive(Clone, Copy, Default, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Detail {
    Full,
    Restricted,
    #[default]
    Minimal,
}
#[derive(Clone, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Alerts {
    pub events: Vec<Event>,
    pub bell: bool,
    pub desktop: bool,
    pub detail: Detail,
    pub command: Vec<String>,
}
impl Default for Alerts {
    fn default() -> Self {
        use Event::*;
        Self {
            events: vec![
                Direct,
                RequestedAgain,
                Reply,
                Mention,
                Wake,
                AgentComplete,
                AgentFailed,
            ],
            bell: false,
            desktop: false,
            detail: Detail::Minimal,
            command: vec![],
        }
    }
}
pub fn changes(old: Option<&Pull>, new: &Pull) -> Vec<Event> {
    use Event::*;
    let mut events = vec![];
    if new.direct && old.is_none_or(|p| !p.direct) {
        events.push(if old.is_some() {
            RequestedAgain
        } else {
            Direct
        });
    }
    if new.team && old.is_none_or(|p| !p.team) {
        events.push(Team);
    }
    if let Some(p) = old {
        if p.revision != new.revision {
            events.push(Commit);
        }
        if p.ci != new.ci && new.ci.is_some() {
            events.push(Ci);
        }
        if p.outcome != new.outcome
            && let Some(state) = &new.outcome
        {
            events.push(if state == "merged" { Merged } else { Closed });
        }
        if p.attention != new.attention {
            match new.attention.as_deref() {
                Some("reply") => events.push(Reply),
                Some("mention") => events.push(Mention),
                Some("resolved") => events.push(Resolved),
                _ => (),
            }
        }
    }
    events
}
impl Event {
    pub fn message(self, level: Detail, workspace: &str, p: &Pull) -> String {
        match level {
            Detail::Minimal => "RedNib needs attention".into(),
            Detail::Restricted => format!("{workspace}: {self:?}"),
            Detail::Full => format!(
                "{workspace}: {self:?} / {} {}{} @{} {}",
                p.repo,
                if p.gitlab.is_some() { '!' } else { '#' },
                p.number,
                p.author,
                p.title
            ),
        }
        .chars()
        .filter(|c| !c.is_control())
        .take(240)
        .collect()
    }
}
#[test]
fn privacy_and_edges() {
    let mut p = Pull {
        title: "secret".into(),
        ..Default::default()
    };
    assert!(changes(None, &p).is_empty());
    p.direct = true;
    assert_eq!(changes(None, &p), [Event::Direct]);
    assert!(changes(Some(&p), &p).is_empty());
    for level in [Detail::Restricted, Detail::Minimal] {
        assert!(!Event::Direct.message(level, "home", &p).contains("secret"));
    }
    let defaults = Alerts::default();
    assert!(!defaults.desktop && !defaults.bell && defaults.command.is_empty());
    assert!(
        defaults.events.contains(&Event::AgentFailed)
            && defaults.events.contains(&Event::AgentComplete)
    );
}
