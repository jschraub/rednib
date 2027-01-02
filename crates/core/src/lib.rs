pub mod annotation;
pub mod assessment;
pub mod comparison;
pub mod context;
pub mod criteria;
pub mod findings;
pub mod fold;
pub mod managed;
pub mod presentation;
pub mod reconcile;
pub mod session;
pub mod skills;
pub mod source;
pub mod tree;
pub mod writing;
#[derive(Debug, Default, PartialEq, Eq, Clone, serde::Serialize, serde::Deserialize)]
pub struct Change {
    #[serde(default)]
    pub target: String,
    pub number: Option<u64>,
    pub tree_revision: Option<comparison::Commit>,
    pub comparison: Option<comparison::Comparison>,
    pub id: u64,
    #[serde(skip)]
    pub pinned: bool,
    #[serde(skip)]
    pub inbox_row: Option<inbox::Row>,
    pub title: String,
    pub project: String,
    pub status: String,
    pub description: String,
    pub excerpt: String,
    pub files: Vec<Diff>,
}

#[derive(Debug, PartialEq, Eq, Clone, serde::Serialize, serde::Deserialize)]
pub struct Diff {
    pub path: String,
    pub lines: Vec<source::SourceLine>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Pane {
    #[default]
    Code,
    Files,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Review {
    pub folds: Vec<fold::Fold>,
    pub split: bool,
    pub options: presentation::Options,
    pub returning: Option<source::Return>,
    pub origin: Option<usize>,
    pub visual: bool,
    pub side: source::Side,
    pub tree: tree::Tree,
    pub horizontal: u16,
    pub focus: Pane,
    pub highlighted: usize,
    pub open: usize,
    pub line: usize,
}

impl Review {
    pub fn open_file(&mut self, change: &Change, path: &str) -> Result<(), &'static str> {
        let index = change
            .files
            .iter()
            .position(|f| f.path == path)
            .ok_or("File changed / reopen destinations")?;
        self.tree.query.clear();
        if let Some(parent) = self.tree.collapsed_parent(path) {
            self.tree.collapsed.remove(parent);
        }
        self.highlighted = index;
        self.focus = Pane::Files;
        self.navigate(change, Action::Open);
        Ok(())
    }
    fn navigate(&mut self, change: &Change, action: Action) {
        let files = &change.files;
        if files.is_empty() {
            return;
        }
        match action {
            Action::Left | Action::Right => {
                self.horizontal_move(&files[self.open], action == Action::Left)
            }
            Action::Open if self.focus == Pane::Files && self.highlighted < files.len() => {
                if self.open != self.highlighted {
                    self.clear_range();
                    self.returning = None;
                    self.horizontal = 0;
                    self.side = source::Side::After;
                    self.tree.positions.insert(self.open, self.line);
                    self.open = self.highlighted;
                    self.line = self.tree.positions.get(&self.open).copied().unwrap_or(0);
                }
                self.focus = Pane::Code;
            }
            Action::Up | Action::Down => {
                match self.focus {
                    Pane::Files => {
                        let rows = self.tree.visible(change);
                        let pos = rows
                            .iter()
                            .position(|i| *i == self.highlighted)
                            .unwrap_or(0);
                        if let Some(&i) = rows.get(step(pos, rows.len(), action)) {
                            self.highlighted = i
                        }
                    }
                    Pane::Code => {
                        if let Some(f) = files.get(self.open) {
                            if self.visual {
                                self.extend(f, action == Action::Up)
                            } else {
                                let mut index = self.line;
                                while let Some(line) = f.lines.get(self.line) {
                                    let next = step(index, f.lines.len(), action);
                                    if next == index {
                                        self.clear_range();
                                        if self.options.continuous {
                                            let other = step(self.open, files.len(), action);
                                            if other != self.open {
                                                self.highlighted = other;
                                                self.focus = Pane::Files;
                                                self.navigate(change, Action::Open);
                                                self.line = if action == Action::Up {
                                                    files[other].lines.len().saturating_sub(1)
                                                } else {
                                                    0
                                                };
                                            }
                                        }
                                        break;
                                    }
                                    if self.fold_at(f.lines[next].aligned).is_none()
                                        && !self.options.hidden(f, next)
                                        && (!self.split
                                            || f.lines[next].number(line.side(self.side)).is_some())
                                    {
                                        self.select(f, next, false);
                                        break;
                                    }
                                    index = next;
                                }
                            }
                        }
                    }
                };
            }
            Action::Open | Action::Back | Action::Quit | Action::TogglePreview => (),
        }
    }
}

fn step(index: usize, count: usize, action: Action) -> usize {
    if action == Action::Up {
        index.saturating_sub(1)
    } else {
        (index + 1).min(count.saturating_sub(1))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Up,
    Down,
    Open,
    Left,
    Right,
    TogglePreview,
    Back,
    Quit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Exit,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct State {
    pub selected: Option<u64>,
    pub preview_hidden: bool,
    pub review: Option<Review>,
}

impl State {
    pub fn initial(changes: &[Change]) -> Self {
        Self {
            selected: changes.first().map(|c| c.id),
            ..Self::default()
        }
    }

    pub fn index(&self, changes: &[Change]) -> Option<usize> {
        changes.iter().position(|c| Some(c.id) == self.selected)
    }

    pub fn update(&self, changes: &[Change], action: Action) -> (Self, Option<Command>) {
        let mut next = self.clone();
        let index = self.index(changes).unwrap_or(0);
        next.selected = changes.get(index).map(|c| c.id);
        if action == Action::Back {
            if let Some(v) = &mut next.review
                && v.origin.is_some()
            {
                v.clear_range()
            } else {
                next.review = None;
            }
        } else if action == Action::Quit {
            return (next, Some(Command::Exit));
        } else if let Some(review) = &mut next.review {
            if let Some(change) = changes.get(index) {
                review.navigate(change, action);
            }
        } else {
            match action {
                Action::Up | Action::Down => {
                    let target = step(index, changes.len(), action);
                    if let Some(change) = changes.get(target) {
                        next.selected = Some(change.id);
                    }
                }
                Action::TogglePreview => next.preview_hidden = !next.preview_hidden,
                Action::Open if next.selected.is_some() => next.review = Some(Review::default()),
                Action::Back | Action::Quit | Action::Open | Action::Left | Action::Right => (),
            }
        }
        (next, None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn pane_navigation_never_changes_the_open_file_by_browsing(events in proptest::collection::vec(0..5usize,0..100)){
            let changes=[Change{files:(0..3).map(|i|Diff::parse(i.to_string(),&format!("@@ -1 +1 @@\n{}"," \n".repeat(i+1)))).collect(),..Default::default()}];
            let mut state=State::initial(&changes).update(&changes,Action::Open).0;
            for i in events{
                let action=[Action::Left,Action::Right,Action::Up,Action::Down,Action::Open][i];
                let old=state.review.as_ref().unwrap();
                let (next,command)=state.update(&changes,action);
                let v=next.review.as_ref().unwrap();
                prop_assert!(command.is_none());
                prop_assert!(v.highlighted<3 && v.open<3 && v.line<=v.open);
                if action!=Action::Open || old.focus!=Pane::Files {prop_assert_eq!(v.open,old.open);}
                if old.focus==Pane::Files && action!=Action::Open {prop_assert_eq!(v.line,old.line);}
                state=next;
            }
        }

        #[test]
        fn navigation_stays_visible(ids in proptest::collection::btree_set(0..100u64,0..10), moves in proptest::collection::vec(any::<bool>(),0..50)) {
            let mut rows:Vec<_>=ids.into_iter().map(|id|Change{id,..Default::default()}).collect();
            let mut state=State::initial(&rows);
            for down in moves {
                let (next, effect)=state.update(&rows, if down {Action::Down} else {Action::Up});
                prop_assert!(effect.is_none());
                prop_assert_eq!(next.index(&rows).is_none(),rows.is_empty());
                rows.reverse();
                prop_assert_eq!(next.update(&rows,Action::Back),(next.clone(),None));
                state=next;
                if down { rows.pop(); }
            }
        }
    }
}
pub mod alerts;
pub mod inbox;
pub mod queue;
pub mod view;

pub mod discussion;
pub mod publication;
pub mod search;
