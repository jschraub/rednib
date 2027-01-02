//! Proposed prose stays outside review work until the reviewer adds it.
use crate::{
    annotation::{Destination, Item, Location},
    assessment::Decision,
    comparison::Pins,
    findings::Finding,
    session::Work,
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize)]
pub enum Style {
    #[default]
    Direct,
    Collaborative,
    Question,
    Explanatory,
    Mentoring,
}
impl Style {
    pub fn next(self) -> Self {
        use Style::*;
        match self {
            Direct => Collaborative,
            Collaborative => Question,
            Question => Explanatory,
            Explanatory => Mentoring,
            Mentoring => Direct,
        }
    }
}

/// The complete input to the demo writer. No session, source or tool handles.
#[derive(Serialize)]
pub struct Request<'a> {
    pub evidence: &'a Finding,
    pub style: Style,
}
impl Request<'_> {
    pub fn simulate(&self) -> String {
        let f = self.evidence;
        let remedy = f.remedy.trim_end_matches('.');
        let message = f.message.trim_end_matches('.');
        match self.style {
            Style::Direct => format!("{message}. {remedy}."),
            Style::Collaborative => format!("{message}. Could we address this together? {remedy}."),
            Style::Question => format!("{message}. Would this help? {remedy}."),
            Style::Explanatory => format!("{message}. {} {remedy}.", f.evidence),
            Style::Mentoring => format!("{} One way to address this: {remedy}.", f.evidence),
        }
    }
}

#[derive(Default)]
pub struct Proposal {
    text: String,
    pending: Option<Style>,
    style: Style,
}
impl Proposal {
    pub fn text(&self) -> &str {
        &self.text
    }
    pub fn style(&self) -> Style {
        self.style
    }
    pub fn waiting(&self) -> bool {
        self.pending.is_some()
    }
    pub fn request(&mut self, style: Style) {
        self.style = style;
        self.pending = Some(style);
    }
    pub fn edit(&mut self, text: String) {
        self.pending = None;
        self.text = text;
    }
    pub fn finish(&mut self, text: String) {
        if self.pending.take().is_some() {
            self.text = text;
        }
    }
    pub fn finish_demo(&mut self, evidence: &Finding) {
        if let Some(style) = self.pending.take() {
            self.text = Request { evidence, style }.simulate();
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Approvals(Vec<(Pins, Finding, usize)>);
impl Approvals {
    pub fn draft(&self, pins: &Pins, f: &Finding) -> Option<usize> {
        self.0
            .iter()
            .find(|(p, original, _)| p == pins && original == f)
            .map(|(_, _, i)| *i)
    }
}

pub fn overlaps<'a>(work: &'a Work, f: &'a Finding) -> impl Iterator<Item = &'a Item> {
    work.items
        .iter()
        .chain(work.unfinished.iter().map(|(_, item)| item))
        .filter(move |item| {
            let l = item.location();
            item.destination == Destination::Comment
                && l.path == f.path
                && l.side == f.side
                && l.first <= f.last
                && l.last >= f.first
        })
}

impl Proposal {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.waiting() || self.text.trim().is_empty() || self.text.contains('\0') {
            return Err("Finish the wording first");
        }
        if self.text.lines().any(|line| {
            let line = line.to_ascii_lowercase();
            (line.contains("```") || line.contains("~~~")) && line.contains("suggestion")
        }) {
            return Err("Use a separate replacement suggestion");
        }
        Ok(())
    }
    /// Call within the journal update, comparing the displayed overlaps with
    /// the latest ones before accepting a separate comment.
    pub fn add(
        &self,
        work: &mut Work,
        shown: &Work,
        pins: &Pins,
        f: &Finding,
        location: Location,
        separate: bool,
    ) -> Result<usize, &'static str> {
        if let Some(i) = work.wording.draft(pins, f) {
            return Ok(i);
        }
        self.validate()?;
        if location.path != f.path
            || location.side != f.side
            || location.first != f.first
            || location.last != f.last
            || !work
                .assessments
                .at(pins)
                .is_some_and(|d| d.get(f).decision == Decision::Accepted)
        {
            return Err("Recheck the accepted finding and selection");
        }
        if !overlaps(work, f).eq(overlaps(shown, f)) {
            return Err("Draft changed / reopen the review");
        }
        if !separate && overlaps(work, f).next().is_some() {
            return Err("Overlapping draft / confirm a separate comment");
        }
        let index = work.items.len();
        work.items.push(Item {
            destination: Destination::Comment,
            original: location,
            text: self.text.clone(),
            link: None,
            placement: None,
            replacement: None,
            copied_from: None,
        });
        work.wording.0.push((pins.clone(), f.clone(), index));
        Ok(index)
    }
}

#[test]
fn approval_is_local_idempotent_and_checks_concurrent_drafts() {
    use crate::{
        assessment::Action,
        findings::{Confidence, Severity},
        source::Side,
    };
    let commit = |n: &str| n.repeat(40).try_into().unwrap();
    let pins = Pins {
        target: commit("a"),
        base: commit("b"),
        head: commit("c"),
    };
    let f = Finding {
        path: "src/read.rs".into(),
        first: 7,
        last: 9,
        side: Side::Before,
        category: "correctness".into(),
        severity: Severity::Medium,
        confidence: Confidence::High,
        message: "The empty input case is missing".into(),
        evidence: "Only nonempty lists are tested.".into(),
        remedy: "Test an empty list.".into(),
        limitations: vec![],
    };
    let l = Location {
        revision: Some(pins.base.id().into()),
        path: f.path.clone(),
        side: f.side,
        first: 7,
        last: 9,
        source: "private source".into(),
    };
    let mut p = Proposal::default();
    let mut work = Work::default();
    work.selection.summary = "Existing summary".into();
    let original = work.clone();
    assert!(
        p.add(&mut work, &original, &pins, &f, l.clone(), false)
            .is_err()
    );
    for _ in 0..5 {
        p.request(p.style().next());
        p.finish_demo(&f);
        assert!(p.text().contains("Test an empty list") && !p.text().contains("private"));
    }
    assert_eq!(p.style(), Style::Direct);
    p.request(Style::Mentoring);
    p.edit("Reviewer's edit".into());
    p.finish_demo(&f);
    assert_eq!(p.text(), "Reviewer's edit");
    assert!(
        p.add(&mut work, &original, &pins, &f, l.clone(), false)
            .is_err()
    );
    work.assessments.update(
        &pins,
        &f,
        Action::Accept {
            request_wording: false,
        },
    );
    p.edit("> ```suggestion\nreplacement\n```".into());
    assert!(
        p.add(&mut work, &original, &pins, &f, l.clone(), false)
            .is_err()
    );
    p.edit("Please cover empty input.".into());
    let mut manual = Item {
        destination: Destination::Note,
        original: l.clone(),
        text: "private".into(),
        link: None,
        placement: None,
        replacement: None,
        copied_from: None,
    };
    work.items.push(manual.clone());
    manual.destination = Destination::Comment;
    manual.original.first = 9;
    work.unfinished.push((None, manual.clone()));
    assert!(
        p.add(&mut work, &original, &pins, &f, l.clone(), true)
            .is_err()
    );
    let shown = work.clone();
    assert!(
        p.add(&mut work, &shown, &pins, &f, l.clone(), false)
            .is_err()
    );
    for _ in 0..2 {
        assert_eq!(p.add(&mut work, &shown, &pins, &f, l.clone(), true), Ok(1));
    }
    assert_eq!(work.items.len(), 2);
    assert_eq!(work.items[1].text, p.text());
    assert_eq!(work.items[1].replacement, None);
    assert_eq!(work.unfinished[0].1, manual);
    assert_eq!(work.selection, original.selection);
    assert!(work.records.is_empty());
}
