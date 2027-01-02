use crate::{
    Change, Diff, Review,
    annotation::Location,
    session::{Progress, Session},
    source::Side,
};
use serde::{Deserialize, Serialize};
mod feedback;
pub use feedback::{Choice, Feedback, Followups, Impact};
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Placement {
    /// Private feedback on a cumulative diff, never a host position.
    Stack(u64),
    At(Location),
    Uncertain,
    General,
    Addressed,
    Discarded,
}
fn previous(c: &Change, index: usize) -> &str {
    c.comparison
        .as_ref()
        .and_then(|d| d.files.get(index))
        .and_then(|p| p.previous_filename.as_deref())
        .unwrap_or(&c.files[index].path)
}
fn locate(a: &Location, c: &Change) -> Option<Location> {
    let side = a.side;
    let mut found = None;
    if a.source.trim().is_empty() || a.first == 0 {
        return None;
    }
    let expected = a.source.split('\n').collect::<Vec<_>>();
    for (i, f) in c.files.iter().enumerate() {
        if a.path != f.path && a.path != previous(c, i) {
            continue;
        }
        let rows = f
            .lines
            .iter()
            .filter_map(|l| l.number(side).map(|n| (n, l.text.as_str())))
            .collect::<Vec<_>>();
        for window in rows.windows(expected.len()) {
            if window
                .iter()
                .enumerate()
                .all(|(k, (n, s))| *n == window[0].0 + k && *s == expected[k])
            {
                if found.is_some() {
                    return None;
                }
                let mut location = a.clone();
                location.first = window[0].0;
                location.last = location.first + expected.len() - 1;
                location.path = if side == Side::Before {
                    previous(c, i).into()
                } else {
                    f.path.clone()
                };
                location.revision = c.comparison.as_ref().map(|d| {
                    match side {
                        Side::Before => d.pins.base.id(),
                        Side::After => d.pins.head.id(),
                    }
                    .into()
                });
                found = Some(location);
            }
        }
    }
    found
}
fn hunks(f: &Diff) -> std::collections::BTreeMap<usize, Vec<(char, &str)>> {
    let mut rows = std::collections::BTreeMap::<usize, Vec<_>>::new();
    for l in &f.lines {
        rows.entry(l.hunk)
            .or_default()
            .push((l.marker(), l.text.as_str()))
    }
    rows
}
impl Session {
    pub fn reconcile(&self, next: &Change, ack: bool) -> Result<Self, &'static str> {
        if next.id != self.source.id || next.project != self.source.project || next.files.is_empty()
        {
            return Err("Missing or unrelated comparison");
        }
        if !ack && self.source.target != next.target {
            return Err("Target changed / use update --retarget");
        }
        let mut updated = self.clone();
        let w = &mut updated.work;
        w.followups = Followups::default();
        w.selection.acknowledged = false;
        w.selection.fallback.clear();
        w.history.push((self.source.clone(), w.progress.clone()));
        w.context = None;
        w.view = Review {
            options: w.view.options,
            ..Default::default()
        };
        w.progress = Progress::default();
        for (i, f) in next.files.iter().enumerate() {
            let Some(old) = self
                .source
                .files
                .iter()
                .find(|old| old.path == f.path || old.path == previous(next, i))
            else {
                continue;
            };
            let Some(marks) = self.work.progress.marks.get(&old.path) else {
                continue;
            };
            if f.lines.is_empty() {
                continue;
            }
            if old.lines == f.lines {
                w.progress.marks.insert(f.path.clone(), marks.clone());
                continue;
            }
            let before = hunks(old);
            let after = hunks(f);
            for (h, rows) in &after {
                let mut matches = before.iter().filter(|(_, v)| *v == rows);
                if let Some((origin, _)) = matches.next()
                    && matches.next().is_none()
                    && after.values().filter(|v| *v == rows).count() == 1
                    && (marks.contains(&0) || marks.contains(origin))
                {
                    w.progress
                        .marks
                        .entry(f.path.clone())
                        .or_default()
                        .insert(*h);
                }
            }
        }
        for item in w
            .items
            .iter_mut()
            .chain(w.unfinished.iter_mut().map(|p| &mut p.1))
        {
            if item.link.is_some() {
                continue;
            }
            if item.replacement.is_some() {
                item.replacement = Some(false)
            }
            let a = match &item.placement {
                Some(Placement::At(a)) => a,
                None => &item.original,
                _ => continue,
            };
            if a.path.is_empty() {
                continue;
            }
            item.placement = Some(if locate(a, &self.source).as_ref() == Some(a) {
                locate(a, next).map_or(Placement::Uncertain, Placement::At)
            } else {
                Placement::Uncertain
            });
        }
        updated.source = next.clone();
        Ok(updated)
    }
}
#[test]
fn repeated_lines_never_move_silently() {
    let c = Change {
        files: vec![Diff::parse("a".into(), "@@ -1 +1,2 @@\n+same\n+same")],
        ..Default::default()
    };
    let a = Location::capture(&c, &Review::default(), "").unwrap();
    assert!(locate(&a, &c).is_none());
    let newer = Change {
        files: vec![Diff::parse("a".into(), "@@ -1 +7 @@\n+same")],
        ..Default::default()
    };
    assert_eq!(locate(&a, &newer).unwrap().first, 7);
}
