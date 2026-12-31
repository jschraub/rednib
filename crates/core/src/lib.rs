#[derive(Debug, PartialEq, Eq)]
pub struct Change {
    pub id: u64,
    pub title: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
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
}

impl State {
    pub fn initial(changes: &[Change]) -> Self {
        Self {
            selected: changes.first().map(|c| c.id),
        }
    }

    pub fn update(&self, action: Action) -> (Self, Option<Command>) {
        let command = match action {
            Action::Back => None,
            Action::Quit => Some(Command::Exit),
        };
        (self.clone(), command)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn back_never_exits(id in any::<u64>()) {
            let state = State { selected: Some(id) };
            prop_assert_eq!(state.update(Action::Back), (state, None));
        }
    }
}
