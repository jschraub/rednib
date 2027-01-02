use crate::{Change, Review, source::Side};
use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Destination {
    Comment,
    Note,
    Instruction,
}
impl Destination {
    pub fn next(self) -> Self {
        match self {
            Self::Comment => Self::Note,
            Self::Note => Self::Instruction,
            Self::Instruction => Self::Comment,
        }
    }
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "comment" => Some(Self::Comment),
            "note" => Some(Self::Note),
            "instruction" => Some(Self::Instruction),
            _ => None,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Comment => "Review draft",
            Self::Note => "Private note",
            Self::Instruction => "Saved instruction",
        }
    }
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Location {
    pub revision: Option<String>,
    pub path: String,
    pub side: Side,
    pub first: usize,
    pub last: usize,
    pub source: String,
}
impl Location {
    pub fn capture(c: &Change, v: &Review, scope: &str) -> Result<Self, &'static str> {
        let mut view = v.clone();
        let file = c.files.get(view.open).ok_or("Open a file first")?;
        if scope == "hunk" {
            view.region(file, false)?
        }
        if matches!(scope, "change" | "file") {
            return Ok(Self {
                revision: c.comparison.as_ref().map(|d| d.pins.head.id().to_owned()),
                path: if scope == "file" {
                    file.path.clone()
                } else {
                    String::new()
                },
                side: view.side,
                first: 0,
                last: 0,
                source: String::new(),
            });
        }
        if !matches!(scope, "" | "hunk") {
            return Err("Use file, hunk, change or a selected range");
        }
        let a = view.anchor(c).ok_or("Select a source line")?;
        let rows = file
            .lines
            .iter()
            .filter(|l| {
                l.number(a.side)
                    .is_some_and(|n| (a.first..=a.last).contains(&n))
            })
            .map(|l| l.text.as_str())
            .collect::<Vec<_>>();
        if rows.len() != a.last - a.first + 1 {
            return Err("Select a continuous source range");
        }
        Ok(Self {
            revision: a.revision.map(str::to_owned),
            path: a.path.into(),
            side: a.side,
            first: a.first,
            last: a.last,
            source: rows.join("\n"),
        })
    }
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    #[serde(default)]
    pub link: Option<crate::discussion::Link>,
    #[serde(default)]
    pub placement: Option<crate::reconcile::Placement>,
    #[serde(default)]
    pub replacement: Option<bool>,
    pub destination: Destination,
    pub original: Location,
    pub text: String,
    pub copied_from: Option<usize>,
}
impl Item {
    pub fn stack_note(&self) -> bool {
        matches!(self.placement, Some(crate::reconcile::Placement::Stack(_)))
    }
    pub fn covers(&self, a: &crate::source::Anchor<'_>) -> bool {
        let loc = self.location();
        matches!(
            self.placement,
            None | Some(crate::reconcile::Placement::At(_))
        ) && loc.first > 0
            && !loc.path.is_empty()
            && a.path == loc.path
            && a.revision == loc.revision.as_deref()
            && a.side == loc.side
            && a.last >= loc.first
            && a.first <= loc.last
    }
    pub fn location(&self) -> &Location {
        match &self.placement {
            Some(crate::reconcile::Placement::At(a)) => a,
            _ => &self.original,
        }
    }
    pub fn can_replace(&self) -> bool {
        matches!(
            self.placement,
            None | Some(crate::reconcile::Placement::At(_))
        ) && self.location().first > 0
    }
    pub fn preview(&self) -> String {
        if !self.can_replace() {
            return "Relocate this suggestion before approval".into();
        }
        let mut rows = vec![];
        for line in self.location().source.split('\n') {
            rows.push(format!("- {line}"))
        }
        for line in self.text.split('\n') {
            rows.push(format!("+ {line}"))
        }
        rows.join("\n")
    }
}
#[test]
fn deleted_selection_keeps_original() {
    let c = Change {
        files: vec![crate::Diff::parse("a".into(), "@@ -5 +8 @@\n-old\n+new")],
        ..Default::default()
    };
    let a = Location::capture(&c, &Review::default(), "").unwrap();
    assert_eq!((a.first, a.side, a.source), (5, Side::Before, "old".into()));
}
