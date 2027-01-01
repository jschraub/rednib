use rednib_core::{Action, Change, Command, State};
pub mod hosts;
use std::ops::ControlFlow;

pub mod agents;

pub trait Inbox {
    fn changes(&self) -> Vec<Change>;
}

pub struct App {
    pub changes: Vec<Change>,
    pub state: State,
}

impl App {
    pub fn showing_details(&self) -> bool {
        self.state.review.is_some()
            && self
                .state
                .index(&self.changes)
                .is_some_and(|i| self.changes[i].files.is_empty())
    }

    pub fn load(source: &impl Inbox) -> Self {
        let changes = source.changes();
        Self {
            state: State::initial(&changes),
            changes,
        }
    }

    pub fn dispatch(&mut self, action: Action) -> ControlFlow<()> {
        let (state, command) = self.state.update(&self.changes, action);
        self.state = state;
        match command {
            Some(Command::Exit) => ControlFlow::Break(()),
            None => ControlFlow::Continue(()),
        }
    }
}
