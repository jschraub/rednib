use crate::controls::{Controls, Reader};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use rednib_app::App;
use rednib_core::criteria::{self, BUILTINS, Depth, Effective, Focus, Reporting, Scope, Setup};

pub struct Panel {
    original: Setup,
    pub draft: Setup,
    pub editing: Option<String>,
    pub error: String,
    project: String,
    change: u64,
}

fn cycle<T: PartialEq + Clone>(values: &[T], current: &T, back: bool) -> T {
    let i = values.iter().position(|v| v == current).unwrap_or(0);
    values[(i + if back { values.len() - 1 } else { 1 }) % values.len()].clone()
}

impl Panel {
    pub fn effective(&self, c: &Controls) -> Result<Effective, String> {
        match &c.resolved {
            Some(config) => config.criteria(&self.project, &self.draft),
            None if c.config.is_none() => criteria::resolve(
                &Default::default(),
                &[("review", &self.draft.review)],
                self.draft.reset_builtin,
            ),
            None => Err("Configuration unavailable / check settings".into()),
        }
    }
    fn change(&mut self, c: &Controls, row: u16, back: bool) {
        let effective = self.effective(c);
        let r = &mut self.draft.review;
        let current = effective.as_ref().map(|e| &e.review).unwrap_or(r);
        match row {
            0 => {
                let mut names = BUILTINS.to_vec();
                if let Some(cfg) = &c.resolved {
                    names.extend(
                        cfg.settings
                            .profiles
                            .keys()
                            .map(String::as_str)
                            .filter(|n| !BUILTINS.contains(n)),
                    );
                }
                r.profile = Some(
                    cycle(
                        &names,
                        &current.profile.as_deref().unwrap_or("standard"),
                        back,
                    )
                    .into(),
                );
                self.draft.reset_builtin = false;
            }
            1 => {
                r.depth = Some(cycle(
                    Depth::ALL,
                    &current.depth.unwrap_or(Depth::Standard),
                    back,
                ))
            }
            2 => {
                r.scope = Some(cycle(
                    Scope::ALL,
                    &current.scope.unwrap_or(Scope::ChangeRelated),
                    back,
                ))
            }
            3 => {
                r.reporting = Some(cycle(
                    Reporting::ALL,
                    &current.reporting.unwrap_or(Reporting::Balanced),
                    back,
                ))
            }
            4 => r.positive = Some(!current.positive.unwrap_or(false)),
            5 => self.editing = Some(self.draft.brief.clone()),
            6 => self.draft.reset_builtin = !self.draft.reset_builtin,
            7 => {
                self.draft.review = Default::default();
                self.draft.reset_builtin = false;
            }
            _ => {
                if let Some(area) = Focus::ALL.get(usize::from(row - 8)) {
                    let mut focus = current.focus.clone().unwrap_or_default();
                    if focus.contains(area) {
                        focus.retain(|f| f != area)
                    } else {
                        focus.push(*area)
                    }
                    r.focus = Some(focus);
                }
            }
        }
    }
}

impl Controls {
    pub fn open_setup(&mut self, app: &App) {
        let Some(i) = app.state.index(&app.changes) else {
            return;
        };
        let source = &app.changes[i];
        let original = self
            .local
            .active
            .as_ref()
            .map(|s| s.work.setup.clone())
            .unwrap_or_default();
        self.setup = Some(Panel {
            draft: original.clone(),
            original,
            editing: None,
            error: String::new(),
            project: source.project.clone(),
            change: source.id,
        });
        self.inspect = true;
        self.configuration = Reader::default();
    }
    fn save_setup(&mut self, app: &mut App, panel: &Panel) -> Result<(), String> {
        panel.effective(self)?;
        let i = app
            .state
            .index(&app.changes)
            .ok_or("Reopen the comparison")?;
        let change = &mut app.changes[i];
        if panel.change != change.id || panel.project != change.project {
            return Err("Change switched / reopen setup".into());
        }
        let view = app.state.review.as_mut().ok_or("Open a review")?;
        self.local_action(change, view, "start")?;
        let s = self.local.active.as_mut().ok_or("No local review")?;
        self.local
            .db
            .as_mut()
            .ok_or("No local database")?
            .update(s, |work, _, _| {
                if work.setup != panel.original {
                    return Err("Setup changed in another terminal / reopen setup");
                }
                work.setup = panel.draft.clone();
                Ok(())
            })
            .map_err(|e| e.to_string())
    }
    pub fn setup_key(&mut self, app: &mut App, key: KeyEvent) {
        use KeyCode::*;
        let Some(mut panel) = self.setup.take() else {
            return;
        };
        let save = key.code == Char('s') && key.modifiers.contains(KeyModifiers::CONTROL);
        if let Some(text) = &mut panel.editing {
            match key.code {
                Esc => panel.editing = None,
                Char('s') if save => panel.draft.brief = panel.editing.take().unwrap(),
                Backspace => {
                    text.pop();
                }
                Enter => text.push('\n'),
                Char(ch) if (key.modifiers - KeyModifiers::SHIFT).is_empty() => text.push(ch),
                _ => (),
            }
        } else {
            panel.error.clear();
            match key.code {
                Esc => {
                    self.inspect = false;
                    return;
                }
                Char('s') if save => match self.save_setup(app, &panel) {
                    Ok(()) => {
                        self.inspect = false;
                        self.notice = "Review setup saved locally".into();
                        return;
                    }
                    Err(e) => panel.error = e,
                },
                Up => self.configuration.move_by(-1),
                Down => self.configuration.move_by(1),
                PageUp => self.configuration.move_by(-8),
                PageDown => self.configuration.move_by(8),
                Enter | Right | Left => {
                    panel.change(self, self.configuration.row, key.code == Left)
                }
                _ => (),
            }
        }
        self.setup = Some(panel);
    }
}
