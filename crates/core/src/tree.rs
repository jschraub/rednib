use crate::{Change, Pane, Review};
use std::collections::{BTreeMap, BTreeSet};
#[derive(Default, Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Tree {
    pub query: String,
    pub grouped: bool,
    pub collapsed: BTreeSet<String>,
    pub positions: BTreeMap<usize, usize>,
}
fn parent(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |p| p.0)
}
impl Tree {
    pub fn visible(&self, change: &Change) -> Vec<usize> {
        let mut seen = BTreeSet::new();
        let mut indices: Vec<_> = change
            .files
            .iter()
            .enumerate()
            .filter_map(|(i, file)| {
                let dir = parent(&file.path);
                let status = change.status_at(i);
                if !self.query.is_empty()
                    && !file.path.to_lowercase().contains(&self.query)
                    && !status.contains(&self.query)
                {
                    return None;
                }
                if self.collapsed.contains(dir) && !seen.insert(dir) {
                    return None;
                }
                Some(i)
            })
            .collect();
        if self.grouped {
            indices.sort_by_key(|&i| (change.status_at(i), &change.files[i].path))
        }
        indices
    }
    pub fn label(&self, change: &Change, i: usize) -> String {
        let path = &change.files[i].path;
        if change.tree_revision.is_some() {
            return path.clone();
        }
        if self.collapsed.contains(parent(path)) {
            return format!("[+] {}/", parent(path));
        }
        let Some(f) = change.comparison.as_ref().and_then(|d| d.files.get(i)) else {
            return path.clone();
        };
        let number = |v: Option<u64>| v.map_or_else(|| "?".into(), |v| v.to_string());
        let from = f
            .previous_filename
            .as_ref()
            .map(|p| format!(" <- {p}"))
            .unwrap_or_default();
        format!(
            "{} {path}{from} +{} -{}",
            f.status.chars().next().unwrap_or('?').to_ascii_uppercase(),
            number(f.additions),
            number(f.deletions)
        )
    }
}
impl Change {
    pub fn status_at(&self, i: usize) -> &str {
        self.comparison
            .as_ref()
            .and_then(|d| d.files.get(i))
            .map_or("modified", |p| &p.status)
    }
}
impl Review {
    pub fn tree_action(&mut self, change: &Change, action: &str) -> Result<(), &'static str> {
        let mut tree = self.tree.clone();
        match action {
            "group" => tree.grouped = !tree.grouped,
            "directory" => {
                let path = &change.files.get(self.highlighted).ok_or("No file")?.path;
                let dir = parent(path);
                if dir.is_empty() {
                    return Err("At repository root");
                }
                if !tree.collapsed.remove(dir) {
                    tree.collapsed.insert(dir.to_owned());
                }
            }
            "files" => tree.query.clear(),
            _ => {
                tree.query = action
                    .strip_prefix("files ")
                    .ok_or("Use files PATH, directory or group")?
                    .to_lowercase()
            }
        }
        let rows = tree.visible(change);
        if !rows.contains(&self.highlighted) {
            let dir = parent(&change.files[self.highlighted].path);
            self.highlighted = *rows
                .iter()
                .find(|&&i| parent(&change.files[i].path) == dir)
                .or_else(|| rows.first())
                .ok_or("No matching files")?;
        }
        self.tree = tree;
        self.focus = Pane::Files;
        Ok(())
    }
}
#[test]
fn filter_preserves_open_file_and_line() {
    use crate::{Action::*, Diff, State};
    let change = Change {
        files: ["nested/lib/a", "nested/lib/b", "README"]
            .map(|p| Diff::parse(p.into(), "@@ -1 +1 @@\n a\n b"))
            .into(),
        ..Default::default()
    };
    let mut v = Review {
        line: 1,
        ..Default::default()
    };
    v.tree_action(&change, "directory").unwrap();
    assert_eq!(v.tree.visible(&change), [0, 2]);
    v.tree_action(&change, "files readme").unwrap();
    assert_eq!((v.highlighted, v.open), (2, 0));
    v.tree_action(&change, "files").unwrap();
    let mut state = State {
        review: Some(v),
        ..State::initial(std::slice::from_ref(&change))
    };
    for a in [Open, Left, Up, Open] {
        state = state.update(std::slice::from_ref(&change), a).0;
    }
    assert_eq!(state.review.unwrap().line, 1);
}
