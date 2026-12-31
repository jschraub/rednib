use crate::controls::{Command, Controls};
use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::{Position, Rect};
use rednib_app::App;
use rednib_core::{Action, Pane};
use std::{
    ops::ControlFlow,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Target {
    List(Option<Pane>, usize),
    Result(usize),
    Shortcut(Command),
}

#[derive(Default)]
pub struct Hits(Vec<(Rect, Target)>);
impl Hits {
    pub fn add(&mut self, rect: Rect, target: Target) {
        self.0.push((rect, target));
    }
    pub fn clear(&mut self) {
        self.0.clear();
    }
    fn at(&self, event: MouseEvent) -> Option<(Target, usize)> {
        self.0
            .iter()
            .rev()
            .find(|(area, _)| area.contains(Position::new(event.column, event.row)))
            .map(|(area, target)| (*target, usize::from(event.row - area.y)))
    }
}

#[derive(Default)]
pub struct Pointer {
    last: Option<(Target, Instant)>,
}

impl Pointer {
    pub fn handle(
        &mut self,
        event: MouseEvent,
        hits: &Hits,
        c: &mut Controls,
        app: &mut App,
    ) -> ControlFlow<()> {
        use MouseEventKind::*;
        let Some((target, offset)) = hits.at(event) else {
            return ControlFlow::Continue(());
        };
        let wheel = match event.kind {
            ScrollUp => Some(Action::Up),
            ScrollDown => Some(Action::Down),
            Down(MouseButton::Left) => None,
            _ => return ControlFlow::Continue(()),
        };
        let invoke = |app: &mut App, c: &mut Controls, a| c.invoke(app, Command::Review(a));
        match target {
            Target::Shortcut(command) if wheel.is_none() => return c.invoke(app, command),
            Target::Shortcut(_) => (),
            Target::Result(first) => {
                let count = c.results(app).len();
                let index = first + offset;
                if let Some(dialog) = &mut c.dialog {
                    match wheel {
                        Some(Action::Up) => dialog.selected = dialog.selected.saturating_sub(1),
                        Some(_) => {
                            dialog.selected = (dialog.selected + 1).min(count.saturating_sub(1))
                        }
                        None if index < count => {
                            dialog.selected = index;
                            let command = c.results(app)[index].command;
                            return c.invoke(app, command);
                        }
                        None => (),
                    }
                }
            }
            Target::List(pane, first) => {
                let old = app.state.review.as_ref().map(|v| v.focus);
                let Some(i) = app.state.index(&app.changes) else {
                    return ControlFlow::Continue(());
                };
                let (current, len) = match (pane, &app.state.review) {
                    (None, None) => (i, app.changes.len()),
                    (Some(Pane::Files), Some(v)) => (v.highlighted, app.changes[i].files.len()),
                    (Some(Pane::Code), Some(v)) => (
                        v.line,
                        app.changes[i]
                            .files
                            .get(v.open)
                            .map_or(0, |f| f.lines.len()),
                    ),
                    _ => return ControlFlow::Continue(()),
                };
                let index = first + offset;
                if wheel.is_none() && index >= len {
                    return ControlFlow::Continue(());
                }
                let focus = |p| {
                    if p == Pane::Files {
                        Action::Left
                    } else {
                        Action::Right
                    }
                };
                if let Some(p) = pane {
                    invoke(app, c, focus(p))?;
                }
                if let Some(direction) = wheel {
                    self.last = None;
                    invoke(app, c, direction)?;
                    if let Some(p) = old {
                        invoke(app, c, focus(p))?;
                    }
                } else {
                    for _ in 0..index.abs_diff(current) {
                        invoke(
                            app,
                            c,
                            if index < current {
                                Action::Up
                            } else {
                                Action::Down
                            },
                        )?;
                    }
                    let item = Target::List(pane, index);
                    if self.last.take().is_some_and(|(t, time)| {
                        t == item && time.elapsed() < Duration::from_millis(400)
                    }) {
                        invoke(app, c, Action::Open)?;
                    } else {
                        self.last = Some((item, Instant::now()));
                    }
                }
            }
        }
        ControlFlow::Continue(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rednib_infra::Demo;
    #[test]
    fn row_boundaries_activation_and_hover_scroll() {
        let mut a = App::load(&Demo);
        let mut c = Controls::default();
        let mut p = Pointer::default();
        let mut hits = Hits::default();
        hits.add(Rect::new(0, 2, 50, 6), Target::List(None, 0));
        let click = MouseEvent {
            column: 50,
            row: 3,
            kind: MouseEventKind::Down(MouseButton::Left),
            modifiers: crossterm::event::KeyModifiers::NONE,
        };
        let _ = p.handle(click, &hits, &mut c, &mut a);
        assert_eq!(a.state.selected, Some(418));
        let click = MouseEvent {
            column: 49,
            ..click
        };
        let _ = p.handle(click, &hits, &mut c, &mut a);
        assert_eq!(a.state.selected, Some(407));
        assert!(a.state.review.is_none());
        let _ = p.handle(click, &hits, &mut c, &mut a);
        hits.clear();
        hits.add(Rect::new(0, 2, 50, 6), Target::List(Some(Pane::Files), 0));
        let _ = p.handle(
            MouseEvent {
                kind: MouseEventKind::ScrollDown,
                ..click
            },
            &hits,
            &mut c,
            &mut a,
        );
        let v = a.state.review.unwrap();
        assert_eq!(
            (v.focus, v.highlighted, v.open, v.line),
            (Pane::Code, 1, 0, 0)
        );
    }
}
