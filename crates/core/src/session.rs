use crate::{Change, Review};
use serde::{Deserialize, Serialize};
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Work {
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
    pub items: Vec<crate::annotation::Item>,
    pub progress: Progress,
    pub view: Review,
}
use std::collections::{BTreeMap, BTreeSet};
type Marks = BTreeMap<String, BTreeSet<usize>>;
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Progress {
    pub marks: Marks,
    undo: Option<Marks>,
}
impl Progress {
    pub fn label(&self, file: &crate::Diff) -> &'static str {
        match self.marks.get(&file.path) {
            None => "",
            Some(set)
                if set.contains(&0)
                    || (!file.lines.is_empty()
                        && file.lines.iter().all(|l| set.contains(&l.hunk))) =>
            {
                "[x] "
            }
            Some(_) => "[-] ",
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
    assert_eq!(p.label(&c.files[0]), "[-] ");
    p.mark(&c, &mut v, "review file").unwrap();
    assert_eq!(p.label(&c.files[0]), "[x] ");
    p.mark(&c, &mut v, "undo mark").unwrap();
    assert_eq!(p.label(&c.files[0]), "[-] ");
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
        let Operation::Review { verdict, .. } = &batch.last()?.action.op else {
            return None;
        };
        if !batch
            .iter()
            .all(|r| matches!(r.outcome, Outcome::Published(_)))
        {
            return None;
        }
        Some((
            verdict.clone()?,
            batch.iter().map(|r| r.action.items.len()).sum(),
        ))
    }
    pub fn published(&self, n: usize) -> bool {
        self.records.iter().any(|r| {
            matches!(r.outcome, crate::publication::Outcome::Published(_))
                && r.action.items.contains(&n)
        })
    }
}
