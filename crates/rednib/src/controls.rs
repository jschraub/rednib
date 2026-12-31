use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use rednib_app::App;
use rednib_core::{Action, Pane};
use std::ops::ControlFlow;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Review(Action),
    Palette,
    Help,
}

pub struct Binding {
    pub command: Command,
    pub label: &'static str,
    pub aliases: &'static str,
    pub keys: Vec<String>,
}

impl Binding {
    pub fn disabled(&self, app: &App) -> Option<&'static str> {
        use Action::*;
        let pane = app.state.review.as_ref().map(|v| v.focus);
        match self.command {
            Command::Review(Open) if app.state.index(&app.changes).is_none() => {
                Some("No change selected")
            }
            Command::Review(Open) if pane == Some(Pane::Code) => Some("Select a file in Files"),
            Command::Review(TogglePreview) if pane.is_some() => Some("Available in Inbox"),
            Command::Review(Back | Left | Right) if pane.is_none() => Some("Open a change first"),
            Command::Review(Left) if pane == Some(Pane::Files) => Some("Already in Files"),
            Command::Review(Right) if pane == Some(Pane::Code) => Some("Already in code"),
            _ => None,
        }
    }
}

fn bindings() -> Vec<Binding> {
    use Action::*;
    use Command::*;
    [
        (Review(Open), "Open", "change file diff", "Enter"),
        (Review(Left), "Files", "focus left", "e Left Tab"),
        (Review(Right), "Code", "focus right diff", "Right"),
        (
            Review(TogglePreview),
            "Toggle preview",
            "show hide inbox",
            "p",
        ),
        (Review(Back), "Back", "return inbox", "b Esc"),
        (Review(Up), "Move up", "previous", "Up"),
        (Review(Down), "Move down", "next", "Down"),
        (Palette, "Commands", "palette search", "Ctrl+P"),
        (Help, "Help", "shortcuts bindings", "?"),
        (Review(Quit), "Quit", "exit", "q Ctrl+C"),
    ]
    .into_iter()
    .map(|(command, label, aliases, keys)| Binding {
        command,
        label,
        aliases,
        keys: keys.split_whitespace().map(str::to_owned).collect(),
    })
    .collect()
}

pub fn key_name(key: KeyEvent) -> Option<String> {
    let mods = key.modifiers;
    match key.code {
        KeyCode::Char(c) if mods == KeyModifiers::CONTROL => {
            Some(format!("Ctrl+{}", c.to_ascii_uppercase()))
        }
        KeyCode::Char(c) if (mods - KeyModifiers::SHIFT).is_empty() => Some(c.to_string()),
        KeyCode::Esc
        | KeyCode::Enter
        | KeyCode::Left
        | KeyCode::Right
        | KeyCode::Up
        | KeyCode::Down
        | KeyCode::Tab
            if mods.is_empty() =>
        {
            Some(format!("{:?}", key.code))
        }
        _ => None,
    }
}

#[derive(Default)]
pub struct Dialog {
    pub help: bool,
    pub query: String,
    pub selected: usize,
}

fn fuzzy(query: &str, text: &str) -> bool {
    let mut chars = text.chars().flat_map(char::to_lowercase);
    query
        .chars()
        .flat_map(char::to_lowercase)
        .all(|q| chars.any(|c| c == q))
}

pub struct Controls {
    pub bindings: Vec<Binding>,
    pub dialog: Option<Dialog>,
}

impl Default for Controls {
    fn default() -> Self {
        Self {
            bindings: bindings(),
            dialog: None,
        }
    }
}

impl Controls {
    pub fn binding(&self, command: Command) -> &Binding {
        self.bindings
            .iter()
            .find(|b| b.command == command)
            .expect("registered command")
    }

    pub fn results(&self, app: &App) -> Vec<&Binding> {
        let Some(dialog) = &self.dialog else {
            return vec![];
        };
        let mut matches: Vec<_> = self
            .bindings
            .iter()
            .filter(|b| {
                fuzzy(
                    &dialog.query,
                    &format!("{} {} {}", b.label, b.aliases, b.keys.join(" ")),
                )
            })
            .collect();
        matches.sort_by_key(|b| {
            (
                b.disabled(app).is_some(),
                !b.label
                    .to_lowercase()
                    .starts_with(&dialog.query.to_lowercase()),
            )
        });
        matches
    }

    pub fn invoke(&mut self, app: &mut App, command: Command) -> ControlFlow<()> {
        if self.binding(command).disabled(app).is_some() {
            return ControlFlow::Continue(());
        }
        self.dialog = None;
        match command {
            Command::Review(action) => return app.dispatch(action),
            Command::Palette | Command::Help => {
                self.dialog = Some(Dialog {
                    help: command == Command::Help,
                    ..Dialog::default()
                })
            }
        }
        ControlFlow::Continue(())
    }

    pub fn key(&mut self, app: &mut App, key: KeyEvent) -> ControlFlow<()> {
        if self.dialog.is_some() {
            let results = self.results(app);
            let count = results.len();
            let choice = results
                .get(self.dialog.as_ref().unwrap().selected)
                .map(|b| b.command);
            let dialog = self.dialog.as_mut().unwrap();
            match key.code {
                KeyCode::Esc => self.dialog = None,
                KeyCode::Enter => {
                    if let Some(command) = choice {
                        return self.invoke(app, command);
                    }
                }
                KeyCode::Up => dialog.selected = dialog.selected.saturating_sub(1),
                KeyCode::Down => {
                    dialog.selected = (dialog.selected + 1).min(count.saturating_sub(1))
                }
                KeyCode::Backspace => {
                    dialog.query.pop();
                    dialog.selected = 0;
                }
                KeyCode::Char(c) if (key.modifiers - KeyModifiers::SHIFT).is_empty() => {
                    dialog.query.push(c);
                    dialog.selected = 0;
                }
                _ => (),
            }
        } else if let Some(name) = key_name(key)
            && let Some(b) = self.bindings.iter().find(|b| b.keys.contains(&name))
        {
            return self.invoke(app, b.command);
        }
        ControlFlow::Continue(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rednib_infra::Demo;
    fn press(c: &mut Controls, app: &mut App, code: KeyCode) {
        assert!(c.key(app, KeyEvent::from(code)).is_continue());
    }
    #[test]
    fn command_search_is_inert_until_invocation() {
        use KeyCode::*;
        let mut app = App::load(&Demo);
        let mut c = Controls::default();
        let before = app.state.clone();
        for key in [Char('?'), Char('q'), Esc] {
            press(&mut c, &mut app, key);
        }
        assert_eq!(before, app.state);
        let _ = c.invoke(&mut app, Command::Palette);
        for key in [Char('b'), Char('a'), Char('c'), Char('k'), Enter] {
            press(&mut c, &mut app, key);
        }
        assert!(c.dialog.is_some());
        press(&mut c, &mut app, Esc);
        let _ = c.invoke(&mut app, Command::Palette);
        for key in [Char('o'), Char('p'), Char('n'), Enter] {
            press(&mut c, &mut app, key);
        }
        assert!(app.state.review.is_some());
        assert!(c.dialog.is_none());
    }
}
