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
    Conversation(usize),
    Stack(u64),
    Member(u16),
    Preference(usize),
    ReviewTab(usize),
    Skill(usize),
    Owner(usize),
    Reveal(usize),
    Divider(Rect, bool),
    List(Option<Pane>, usize),
    Result(usize),
    Category,
    Annotation(usize, Option<usize>),
    Text(u16),
    Preview,
    Source(usize, rednib_core::source::Side),
    Shortcut(Command),
    Hint(usize, rednib_core::source::Side, usize, Option<usize>),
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
    drag: Option<(Rect, bool)>,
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
        if c.board.visible && c.local.editor.is_none() && c.prompt.is_none() && c.dialog.is_none() {
            match event.kind {
                Down(MouseButton::Left)
                    if let Some((Target::Conversation(index), _)) = hits.at(event) =>
                {
                    if c.board.conversation.selected == index {
                        c.board_key(crossterm::event::KeyCode::Enter);
                    } else {
                        c.board.conversation.selected = index;
                        c.board.scroll = 0;
                    }
                }
                ScrollDown => c.board_key(crossterm::event::KeyCode::Down),
                ScrollUp => c.board_key(crossterm::event::KeyCode::Up),
                Down(MouseButton::Left)
                    if matches!(
                        hits.at(event),
                        Some((Target::Shortcut(Command::Palette), _))
                    ) =>
                {
                    return c.invoke(app, Command::Palette);
                }
                _ => (),
            }
            return ControlFlow::Continue(());
        }
        if let (Drag(MouseButton::Left), Some((area, vertical))) = (event.kind, self.drag) {
            let (pos, span) = if vertical {
                (event.row.saturating_sub(area.y), area.height)
            } else {
                (event.column.saturating_sub(area.x), area.width)
            };
            if app
                .state
                .review
                .as_ref()
                .is_some_and(|v| v.focus == Pane::Files)
            {
                c.focused_files = Some(pos.clamp(14, 100));
            } else if app.state.review.is_some() {
                c.prefs.files = pos.clamp(14, 100);
            } else {
                c.prefs.inbox =
                    ((u32::from(pos) * 100 / u32::from(span.max(1))).clamp(25, 75)) as u16;
            }
            return ControlFlow::Continue(());
        }
        if matches!(event.kind, Up(_) | Down(_)) {
            self.drag = None;
        }
        let Some((target, offset)) = hits.at(event) else {
            return ControlFlow::Continue(());
        };
        if let Target::Source(index, side) = target
            && matches!(
                event.kind,
                Down(MouseButton::Left) | Drag(MouseButton::Left)
            )
            && let Some(i) = app.state.index(&app.changes)
            && let Some(v) = &mut app.state.review
        {
            v.focus = Pane::Code;
            if matches!(event.kind, Down(_))
                && !event
                    .modifiers
                    .contains(crossterm::event::KeyModifiers::SHIFT)
            {
                v.side = side;
            }
            v.select(
                &app.changes[i].files[v.open],
                index,
                matches!(event.kind, Drag(_))
                    || event
                        .modifiers
                        .contains(crossterm::event::KeyModifiers::SHIFT),
            );
            if matches!(event.kind, Down(_))
                && event
                    .modifiers
                    .contains(crossterm::event::KeyModifiers::ALT)
            {
                c.submitted = Some("comment".into())
            }
            return ControlFlow::Continue(());
        }
        let wheel = match event.kind {
            ScrollUp => Some(Action::Up),
            ScrollDown => Some(Action::Down),
            Down(MouseButton::Left) => None,
            _ => return ControlFlow::Continue(()),
        };
        let invoke = |app: &mut App, c: &mut Controls, a| c.invoke(app, Command::Review(a));
        match target {
            Target::Skill(i) => {
                let Some(p) = &mut c.skills else {
                    return ControlFlow::Continue(());
                };
                p.selected = i;
                p.scroll = 0;
            }
            Target::ReviewTab(i) => {
                if let Some(direction) = wheel {
                    use crossterm::event::KeyCode;
                    c.tabs_key(
                        if direction == Action::Up {
                            KeyCode::Up
                        } else {
                            KeyCode::Down
                        }
                        .into(),
                    );
                } else {
                    c.choose_tab(i)
                }
            }
            Target::Preference(index) => {
                if wheel.is_none() {
                    c.choose_preference(index)
                }
            }
            Target::Stack(id) => {
                if let Some(direction) = wheel {
                    invoke(app, c, direction)?
                } else if app.changes.iter().any(|row| row.id == id) {
                    app.state.selected = Some(id);
                    return c.invoke(app, Command::Stack);
                }
            }
            Target::Owner(index) => {
                if let Some(direction) = wheel {
                    invoke(app, c, direction)?
                } else {
                    c.picker.toggle(app, index)
                }
            }
            Target::Annotation(group, position) => {
                if let Some(direction) = wheel {
                    c.group_key(
                        app,
                        if direction == Action::Up {
                            crossterm::event::KeyCode::Up
                        } else {
                            crossterm::event::KeyCode::Down
                        },
                    );
                } else {
                    if c.local.groups.is_none() {
                        invoke(app, c, Action::Open)?;
                    }
                    if let Some(groups) = &mut c.local.groups {
                        groups.select(group, position);
                    }
                }
            }
            Target::Category => c.cycle_category(app, wheel == Some(Action::Up)),
            Target::Shortcut(Command::Explore(action @ ("tab next" | "tab previous")))
                if event
                    .modifiers
                    .contains(crossterm::event::KeyModifiers::SHIFT) =>
            {
                c.submitted = Some(
                    if action == "tab next" {
                        "tab last"
                    } else {
                        "tab first"
                    }
                    .into(),
                )
            }
            Target::Reveal(start) => {
                if wheel.is_none()
                    && let Some(v) = &mut app.state.review
                {
                    v.folds.retain(|f| f.file != v.open || f.start != start)
                }
            }
            Target::Source(..) => {
                if let Some(direction) = wheel {
                    let old = app.state.review.as_ref().map(|v| v.focus);
                    if let Some(v) = &mut app.state.review {
                        v.focus = Pane::Code;
                    }
                    invoke(app, c, direction)?;
                    if old == Some(Pane::Files)
                        && let Some(v) = &mut app.state.review
                    {
                        v.focus = Pane::Files;
                    }
                }
            }
            Target::Preview => {
                if let Some(direction) = wheel {
                    return c.invoke(
                        app,
                        Command::ScrollPreview(if direction == Action::Up { -1 } else { 1 }),
                    );
                }
            }
            Target::Member(i) => {
                if let Some(direction) = wheel {
                    c.configuration
                        .move_by(if direction == Action::Up { -1 } else { 1 });
                } else {
                    c.configuration.row = i;
                    return c.key(app, crossterm::event::KeyCode::Enter.into());
                }
            }
            Target::Text(first) => {
                let reader = if c.inspect {
                    &mut c.configuration
                } else {
                    &mut c.details
                };
                match wheel {
                    Some(Action::Up) => reader.move_by(-1),
                    Some(_) => reader.move_by(1),
                    None => {
                        let row = first.saturating_add(offset as u16);
                        if row <= reader.last {
                            reader.row = row;
                        }
                    }
                }
            }
            Target::Divider(area, vertical) => {
                if wheel.is_none() {
                    self.drag = Some((area, vertical));
                }
            }
            Target::Hint(line, side, group, pos) => {
                if wheel.is_none()
                    && let Some(i) = app.state.index(&app.changes)
                    && let Some(view) = &mut app.state.review
                    && let Some(file) = app.changes[i].files.get(view.open)
                    && let Some(last) = file.lines.get(line).and_then(|l| l.number(side))
                {
                    view.focus = Pane::Code;
                    view.side = side;
                    view.select(file, line, false);
                    if let Some(mut groups) = c.inline_groups(&app.changes[i], view) {
                        let empty = Default::default();
                        groups.select_hint(
                            c.local.active.as_ref().map_or(&empty, |s| &s.work),
                            group,
                            pos,
                            last,
                        );
                        c.local.groups = Some(groups);
                    }
                }
            }
            Target::Shortcut(command) if wheel.is_none() => return c.invoke(app, command),
            Target::Shortcut(_) | Target::Conversation(_) => (),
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
                    (Some(Pane::Files), Some(v)) => {
                        let rows = v.tree.visible(&app.changes[i]);
                        (
                            rows.iter().position(|r| *r == v.highlighted).unwrap_or(0),
                            rows.len(),
                        )
                    }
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
                if let (Some(p), Some(v)) = (pane, &mut app.state.review) {
                    v.focus = p;
                }
                if let Some(direction) = wheel {
                    self.last = None;
                    invoke(app, c, direction)?;
                    if let (Some(p), Some(v)) = (old, &mut app.state.review) {
                        v.focus = p;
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
                    if pane.is_none()
                        && c.findings.demo
                        && ((!c.findings.marks.is_empty() && (2..5).contains(&event.column))
                            || event
                                .modifiers
                                .contains(crossterm::event::KeyModifiers::CONTROL))
                    {
                        self.last = None;
                        return c.invoke(app, Command::MarkReview);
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
