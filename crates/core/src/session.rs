use crate::{Change, Review};
use serde::{Deserialize, Serialize};
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Work {
    pub integration_report: Option<(String, SavedReport)>,
    pub agent_report: Option<SavedReport>,
    pub wording: crate::writing::Approvals,
    pub assessments: crate::assessment::History,
    pub setup: crate::criteria::Setup,
    pub final_batch: Option<usize>,
    pub records: Vec<crate::publication::Record>,
    pub selection: crate::publication::Selection,
    pub discussion: Option<crate::discussion::Discussion>,
    pub previous: Option<i64>,
    pub history: Vec<(Change, Progress)>,
    pub paused: bool,
    pub tab: i64,
    pub context: Option<(Change, Review)>,
    pub unfinished: Vec<(Option<usize>, crate::annotation::Item)>,
    // Creation versions survive removal of earlier drafts. Legacy slots use negative IDs.
    pub draft_ids: Vec<i64>,
    /// Detached draft ID → saved item index. Neither side is copied into metadata.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub conflicts: BTreeMap<i64, usize>,
    pub answers: Vec<Answer>,
    /// Journal version and the exact outstanding request. A restarted
    /// request gets a fresh version even when its wording is unchanged.
    pub investigations: Vec<(i64, Answer)>,
    pub followups: crate::reconcile::Followups,
    pub items: Vec<crate::annotation::Item>,
    pub progress: Progress,
    pub view: Review,
}
/// Contains validated results and an execution generation, never a reusable prompt.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedReport {
    pub generation: i64,
    pub pins: crate::comparison::Pins,
    pub patches: Vec<String>,
    pub findings: Vec<crate::findings::Finding>,
    pub covered: Vec<String>,
    pub complete: bool,
    pub started: u64,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Answer {
    pub independent: bool,
    pub index: usize,
    pub question: crate::annotation::Item,
    pub references: Vec<crate::annotation::Location>,
    pub follow_up: Option<String>,
    pub text: String,
}
pub enum Edit<'a> {
    Keep(&'a crate::annotation::Item),
    Save(&'a crate::annotation::Item),
    Cancel,
}
#[derive(Debug, PartialEq, Eq)]
pub enum Edited {
    Saved(usize),
    Kept(usize),
    Conflict(usize),
    Cancelled,
}
impl Work {
    pub fn draft_id(&self, i: usize) -> i64 {
        self.draft_ids.get(i).copied().unwrap_or(-(i as i64) - 1)
    }
    pub fn apply_edit(
        &mut self,
        base: &Work,
        index: Option<usize>,
        slot: Option<usize>,
        action: Edit<'_>,
        version: i64,
    ) -> Result<Edited, &'static str> {
        self.draft_ids = (0..self.unfinished.len())
            .map(|i| self.draft_id(i))
            .collect();
        let current = slot.and_then(|i| {
            self.draft_ids
                .iter()
                .position(|id| *id == base.draft_id(i))
                // Saving a sibling edit detaches this draft from its old item.
                // Its stable ID and unchanged contents still identify our text.
                .filter(|&j| {
                    self.unfinished
                        .get(j)
                        .zip(base.unfinished.get(i))
                        .is_some_and(|((target, text), (old, original))| {
                            text == original && (target == old || target.is_none())
                        })
                })
        });
        let conflict = slot.is_some() && current.is_none_or(|i| self.unfinished[i].0 != index)
            || index
                .is_some_and(|i| self.items.get(i) != base.items.get(i) || self.published(i + 1));
        let draft_id = if let Some(i) = current {
            self.unfinished.remove(i);
            self.draft_ids.remove(i)
        } else {
            version
        };
        if matches!(action, Edit::Cancel) {
            self.conflicts.remove(&draft_id);
            return Ok(Edited::Cancelled);
        }
        if let Edit::Save(item) = action
            && !conflict
        {
            self.conflicts.remove(&draft_id);
            self.selection.acknowledged = false;
            if let Some(i) = index {
                self.selection.fallback.remove(&(i + 1));
                for (slot, (id, _)) in self.unfinished.iter_mut().enumerate() {
                    if *id == Some(i) {
                        self.conflicts.insert(self.draft_ids[slot], i);
                        *id = None;
                    }
                }
                *self.items.get_mut(i).ok_or("Missing review item")? = item.clone();
                return Ok(Edited::Saved(i));
            }
            self.items.push(item.clone());
            return Ok(Edited::Saved(self.items.len() - 1));
        }
        let (Edit::Keep(item) | Edit::Save(item)) = action else {
            unreachable!()
        };
        let i = current.unwrap_or(self.unfinished.len());
        self.draft_ids.insert(i, draft_id);
        self.unfinished
            .insert(i, (if conflict { None } else { index }, item.clone()));
        Ok(if conflict {
            if let Some(original) = index {
                self.conflicts.insert(draft_id, original);
            }
            Edited::Conflict(i)
        } else {
            Edited::Kept(i)
        })
    }
}
#[test]
fn concurrent_legacy_drafts_survive_slot_shifts_and_conflicts() {
    use crate::annotation::{Destination, Item, Location};
    let c = Change {
        files: vec![crate::Diff::parse(
            "src/app.rs".into(),
            "@@ -1 +1 @@\n-before\n+after",
        )],
        ..Default::default()
    };
    let item = Item {
        destination: Destination::Note,
        original: Location::capture(&c, &Review::default(), "file").unwrap(),
        text: "same text".into(),
        link: None,
        placement: None,
        replacement: None,
        copied_from: None,
    };
    let base = Work {
        unfinished: vec![(None, item.clone()); 2],
        ..Default::default()
    };
    let mut w = base.clone();
    w.apply_edit(&base, None, Some(0), Edit::Cancel, 2).unwrap();
    let changed = Item {
        text: "second draft".into(),
        ..item.clone()
    };
    assert_eq!(
        w.apply_edit(&base, None, Some(1), Edit::Keep(&changed), 3),
        Ok(Edited::Kept(0))
    );
    assert_eq!(
        w.apply_edit(&base, None, Some(1), Edit::Save(&item), 4),
        Ok(Edited::Conflict(1))
    );
    assert_eq!(
        w.unfinished,
        vec![(None, changed.clone()), (None, item.clone())]
    );
    assert!(w.items.is_empty());

    let editing = Work {
        items: vec![item.clone()],
        unfinished: vec![(Some(0), item.clone())],
        ..Default::default()
    };
    let mut latest = editing.clone();
    latest
        .apply_edit(&editing, Some(0), None, Edit::Save(&changed), 5)
        .unwrap();
    assert_eq!(
        latest.apply_edit(&editing, Some(0), Some(0), Edit::Save(&item), 6),
        Ok(Edited::Conflict(0))
    );
    assert_eq!(latest.conflicts.get(&latest.draft_id(0)), Some(&0));
    assert_eq!(latest.unfinished, vec![(None, item.clone())]);
    assert_eq!(latest.items, vec![changed.clone()]);
    let snapshot = latest.clone();
    latest
        .apply_edit(&snapshot, None, Some(0), Edit::Cancel, 7)
        .unwrap();
    assert!(latest.conflicts.is_empty() && latest.items == [changed]);
    latest = snapshot.clone();
    latest
        .apply_edit(&snapshot, None, Some(0), Edit::Save(&item), 7)
        .unwrap();
    assert!(latest.conflicts.is_empty() && latest.items.len() == 2);
}
use std::collections::{BTreeMap, BTreeSet};
type Marks = BTreeMap<String, BTreeSet<usize>>;
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Progress {
    pub marks: Marks,
    undo: Option<Marks>,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FileProgress {
    #[default]
    Unreviewed,
    Partial,
    Reviewed,
}
impl Progress {
    pub fn status(&self, file: &crate::Diff) -> FileProgress {
        match self.marks.get(&file.path) {
            None => FileProgress::Unreviewed,
            Some(set)
                if set.contains(&0)
                    || (!file.lines.is_empty()
                        && file.lines.iter().all(|l| set.contains(&l.hunk))) =>
            {
                FileProgress::Reviewed
            }
            Some(_) => FileProgress::Partial,
        }
    }
    pub fn mark(
        &mut self,
        c: &Change,
        v: &mut Review,
        action: &str,
    ) -> Result<String, &'static str> {
        if c.tree_revision.is_some() {
            return Err("Return to the comparison");
        }
        if action == "undo mark" {
            self.marks = self.undo.take().ok_or("No marker to undo")?
        } else {
            let i = if v.focus == crate::Pane::Files {
                v.highlighted
            } else {
                v.open
            };
            let f = c.files.get(i).ok_or("Select a file")?;
            let hunk = if action == "review hunk" {
                f.lines
                    .get(v.line)
                    .filter(|_| i == v.open)
                    .ok_or("Open the hunk first")?
                    .hunk
            } else {
                0
            };
            self.undo = Some(self.marks.clone());
            self.marks.entry(f.path.clone()).or_default().insert(hunk);
            if action == "review next" && i + 1 < c.files.len() {
                v.tree.positions.insert(v.open, v.line);
                v.open = i + 1;
                v.highlighted = v.open;
                v.clear_range();
                v.line = 0;
                v.horizontal = 0;
                v.returning = None;
            }
        }
        let mut done = 0;
        let mut total = 0;
        for f in &c.files {
            for l in f.lines.iter().filter(|l| l.marker() != ' ') {
                total += 1;
                if self
                    .marks
                    .get(&f.path)
                    .is_some_and(|m| m.contains(&0) || m.contains(&l.hunk))
                {
                    done += 1
                }
            }
        }
        Ok(format!("{done}/{total} loaded changed lines reviewed"))
    }
}
#[test]
fn partial_and_undo() {
    let c = Change {
        files: vec![crate::Diff::parse(
            "a".into(),
            "@@ -1 +1 @@\n-old\n+new\n@@ -8 +8 @@\n+more",
        )],
        ..Default::default()
    };
    let mut p = Progress::default();
    let mut v = Review::default();
    assert!(
        p.mark(&c, &mut v, "review hunk")
            .unwrap()
            .starts_with("2/3")
    );
    assert_eq!(p.status(&c.files[0]), FileProgress::Partial);
    p.mark(&c, &mut v, "review file").unwrap();
    assert_eq!(p.status(&c.files[0]), FileProgress::Reviewed);
    p.mark(&c, &mut v, "undo mark").unwrap();
    assert_eq!(p.status(&c.files[0]), FileProgress::Partial);
}
#[derive(Clone, Debug)]
pub struct Session {
    pub id: i64,
    pub version: i64,
    pub source: Change,
    pub work: Work,
}
impl Work {
    pub fn confirmed_review(&self) -> Option<(crate::publication::Verdict, usize)> {
        use crate::publication::{Operation, Outcome};
        let batch = self.records.get(self.final_batch?..)?;
        let last = batch.last()?;
        let verdict = match &last.action.op {
            Operation::Review { verdict, .. } => verdict.clone()?,
            Operation::Reply { .. } if last.node.starts_with("gid://gitlab/MergeRequest/") => {
                crate::publication::Verdict::Comment
            }
            _ => return None,
        };
        if !batch
            .iter()
            .all(|r| matches!(r.outcome, Outcome::Published(_)))
        {
            return None;
        }
        Some((verdict, batch.iter().map(|r| r.action.items.len()).sum()))
    }
    pub fn published(&self, n: usize) -> bool {
        self.records.iter().any(|r| {
            matches!(r.outcome, crate::publication::Outcome::Published(_))
                && r.action.items.contains(&n)
        })
    }
}
