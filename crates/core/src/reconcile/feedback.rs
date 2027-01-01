use super::*;
use crate::{
    annotation::{Destination, Item},
    comparison::Pins,
    findings::Finding,
    session::Answer,
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum Original {
    Item(usize, Item),
    Answer(usize),
    Finding(Pins, Finding),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Choice {
    Independent,
    Informed,
    Addressed,
}

/// Reset decisions on every comparison transition, even a force push back
/// to an earlier head. The original evidence lives with the review.
#[derive(Default, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Followups(Vec<(Original, Choice)>);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Impact {
    Current,
    Affected,
    Outdated,
    Uncertain,
}
pub struct Feedback {
    safe: bool,
    original: Original,
    pub kind: &'static str,
    pub path: String,
    pub text: String,
    pub revision: Option<String>,
    pub impact: Impact,
    pub choice: Option<Choice>,
}
impl Feedback {
    pub(crate) fn permitted(&self) -> bool {
        self.safe
    }
    pub fn choose(&self, state: &mut Followups, next: Option<Choice>) -> Result<(), &'static str> {
        if state.get(&self.original) != self.choice {
            return Err("Decision changed / reopen earlier feedback");
        }
        state.0.retain(|(k, _)| k != &self.original);
        if let Some(choice) = next {
            state.0.push((self.original.clone(), choice))
        }
        Ok(())
    }
}
impl Followups {
    fn get(&self, key: &Original) -> Option<Choice> {
        self.0.iter().find(|(k, _)| k == key).map(|(_, c)| *c)
    }
}

fn impact(loc: &Location, c: &Change) -> Impact {
    if loc.first == 0 || loc.source.trim().is_empty() {
        return Impact::Uncertain;
    }
    let Some(file) = c
        .files
        .iter()
        .enumerate()
        .find(|(i, f)| f.path == loc.path || previous(c, *i) == loc.path)
        .map(|(_, f)| f)
    else {
        return Impact::Uncertain;
    };
    if file.lines.is_empty() {
        return Impact::Uncertain;
    }
    match locate(loc, c) {
        Some(new) if new == *loc => Impact::Current,
        Some(_) => Impact::Affected,
        None if file
            .lines
            .iter()
            .any(|l| Some(l.text.as_str()) == loc.source.lines().next()) =>
        {
            Impact::Uncertain
        }
        None if file
            .lines
            .iter()
            .any(|l| l.number(loc.side) == Some(loc.first)) =>
        {
            Impact::Outdated
        }
        None => Impact::Uncertain,
    }
}
impl Session {
    pub fn feedback(&self) -> Vec<Feedback> {
        let mut rows = Vec::new();
        let mut push = |original: Original, kind, text: String, loc: &Location, impact| {
            let allowed = |item: &Item| {
                crate::context::permitted(&item.original.path)
                    && crate::context::permitted(&item.location().path)
            };
            let safe = match &original {
                Original::Item(_, i) => allowed(i),
                Original::Finding(_, f) => crate::context::permitted(&f.path),
                Original::Answer(i) => {
                    let answer = &self.work.answers[*i];
                    allowed(&answer.question)
                        && answer
                            .references
                            .iter()
                            .all(|l| crate::context::permitted(&l.path))
                }
            };
            rows.push(Feedback {
                safe,
                choice: self.work.followups.get(&original),
                original,
                kind,
                path: loc.path.clone(),
                revision: loc.revision.clone(),
                text,
                impact,
            });
        };
        for (i, item) in self.work.items.iter().enumerate() {
            if item.link.is_some() || item.destination == Destination::Note {
                continue;
            }
            push(
                Original::Item(i, item.clone()),
                item.destination.label(),
                item.text.clone(),
                &item.original,
                impact(&item.original, &self.source),
            );
        }
        for (i, Answer { question, text, .. }) in self.work.answers.iter().enumerate() {
            let loc = question.location();
            push(
                Original::Answer(i),
                "Answer",
                format!("{}\n\n{text}", question.text),
                loc,
                impact(loc, &self.source),
            );
        }
        for (pins, f) in self.work.assessments.originals() {
            let origin = std::iter::once(&self.source)
                .chain(self.work.history.iter().map(|(c, _)| c))
                .find(|c| c.comparison.as_ref().is_some_and(|d| d.pins == *pins));
            let loc = origin
                .and_then(|c| {
                    let open = c.files.iter().position(|file| file.path == f.path)?;
                    let at = |n| {
                        c.files[open]
                            .lines
                            .iter()
                            .position(|l| l.number(f.side) == Some(n))
                    };
                    Location::capture(
                        c,
                        &Review {
                            open,
                            side: f.side,
                            line: at(f.last)?,
                            origin: Some(at(f.first)?),
                            ..Default::default()
                        },
                        "",
                    )
                    .ok()
                })
                .unwrap_or_else(|| Location {
                    path: f.path.clone(),
                    side: f.side,
                    first: f.first,
                    last: f.last,
                    source: String::new(),
                    revision: Some(
                        match f.side {
                            Side::Before => pins.base.id(),
                            Side::After => pins.head.id(),
                        }
                        .into(),
                    ),
                });
            let mut state = impact(&loc, &self.source);
            if state == Impact::Current
                && self
                    .source
                    .comparison
                    .as_ref()
                    .is_some_and(|d| d.pins != *pins)
            {
                state = Impact::Affected;
            }
            push(
                Original::Finding(pins.clone(), f.clone()),
                "Finding",
                format!("{}\n\n{}\n\n{}", f.message, f.evidence, f.remedy),
                &loc,
                state,
            );
        }
        rows
    }
    pub fn uncovered(&self) -> Vec<&str> {
        self.source
            .files
            .iter()
            .filter(|f| self.work.progress.status(f) != crate::session::FileProgress::Reviewed)
            .map(|f| f.path.as_str())
            .collect()
    }
}

#[test]
fn force_pushes_keep_original_evidence_and_invalidate_followups() {
    use crate::{
        assessment::Action,
        comparison::Comparison,
        findings::{Confidence, Severity},
    };
    let commit = |c: &str| c.repeat(40).try_into().unwrap();
    let pins = Pins {
        base: commit("a"),
        target: commit("a"),
        head: commit("b"),
    };
    let source = Change {
        files: vec![Diff::parse("lib.rs".into(), "@@ -1 +1 @@\n-old\n+guard")],
        comparison: Some(Comparison {
            pins: pins.clone(),
            files: vec![],
            truncated: false,
        }),
        ..Default::default()
    };
    let view = Review {
        line: 1,
        side: Side::After,
        ..Default::default()
    };
    let original = Location::capture(&source, &view, "").unwrap();
    assert_eq!(impact(&original, &Change::default()), Impact::Uncertain);
    let item = Item {
        original: original.clone(),
        destination: Destination::Instruction,
        text: "What guards empty input?".into(),
        placement: None,
        link: None,
        replacement: None,
        copied_from: None,
    };
    let mut s = Session {
        id: 1,
        version: 1,
        source,
        work: Default::default(),
    };
    s.work.items.push(item.clone());
    s.work.items.push(Item {
        destination: Destination::Note,
        ..item.clone()
    });
    s.work.answers.push(Answer {
        index: 0,
        question: item,
        independent: false,
        follow_up: None,
        references: vec![],
        text: "No guard on the second path".into(),
    });
    let mut f = Finding {
        path: "lib.rs".into(),
        first: 1,
        last: 1,
        side: Side::After,
        severity: Severity::Low,
        confidence: Confidence::Low,
        category: "test".into(),
        message: "Empty input".into(),
        evidence: "Unchecked".into(),
        remedy: "Add coverage".into(),
        limitations: vec![],
    };
    let mut record = |f: &Finding| s.work.assessments.update(&pins, f, Action::Investigate);
    record(&f);
    record(&f);
    f.side = Side::Before;
    f.path = "unavailable".into();
    record(&f);
    f.side = Side::After;
    record(&f);
    let rows = s.feedback();
    let mut private = s.clone();
    private.work.answers[0].references.push(Location {
        path: ".env".into(),
        ..original.clone()
    });
    assert!(!private.feedback()[1].permitted());
    assert_eq!(rows.len(), 5);
    assert!(rows[..3].iter().all(|r| r.impact == Impact::Current));
    assert!(rows[3..].iter().all(|r| r.impact == Impact::Uncertain));
    assert_eq!(s.uncovered(), ["lib.rs"]);
    s.work
        .progress
        .mark(&s.source, &mut Review::default(), "review hunk")
        .unwrap();
    assert!(s.uncovered().is_empty());
    rows[0]
        .choose(&mut s.work.followups, Some(Choice::Independent))
        .unwrap();
    assert!(
        rows[0]
            .choose(&mut s.work.followups, Some(Choice::Addressed))
            .is_err()
    );
    s.feedback()[0].choose(&mut s.work.followups, None).unwrap();
    rows[2]
        .choose(&mut s.work.followups, Some(Choice::Addressed))
        .unwrap();
    let mut next = s.source.clone();
    next.target = "release".into();
    next.comparison.as_mut().unwrap().pins.target = commit("c");
    assert!(s.reconcile(&next, false).is_err());
    let updated = s.reconcile(&next, true).unwrap();
    assert_eq!(updated.feedback()[2].impact, Impact::Affected);
    assert!(updated.feedback()[2].choice.is_none());
    next.comparison.as_mut().unwrap().pins.head = commit("d");
    for (patch, expected) in [
        ("@@ -1 +1 @@\n-old\n+other", Impact::Outdated),
        ("@@ -1 +2 @@\n-old\n+guard", Impact::Affected),
        ("@@ -1 +1,2 @@\n+guard\n+guard", Impact::Uncertain),
        ("@@ -1 +5 @@\n+other", Impact::Uncertain),
        ("", Impact::Uncertain),
    ] {
        next.files[0] = Diff::parse("lib.rs".into(), patch);
        let revised = updated.reconcile(&next, true).unwrap();
        assert_eq!(revised.feedback()[2].impact, expected);
        assert_eq!(revised.work.answers, s.work.answers);
        assert_eq!(revised.work.assessments, s.work.assessments);
    }
}
