#[derive(Debug, Default, PartialEq, Eq)]
pub struct Change {
    pub id: u64,
    pub title: String,
    pub project: String,
    pub status: String,
    pub description: String,
    pub excerpt: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Up,
    Down,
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
        match action {
            Action::Up | Action::Down => {
                let target = if action == Action::Up {
                    index.saturating_sub(1)
                } else {
                    index + 1
                };
                if let Some(change) = changes.get(target) {
                    next.selected = Some(change.id);
                }
            }
            Action::TogglePreview => next.preview_hidden = !next.preview_hidden,
            Action::Back => (),
            Action::Quit => return (next, Some(Command::Exit)),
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
