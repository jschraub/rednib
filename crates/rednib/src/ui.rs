use crate::controls::{Command, Controls};
use crate::mouse::{Hits, Target};
use ratatui::{
    Frame,
    layout::{Constraint::*, Layout, Rect},
    style::{Style, Stylize},
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph, Wrap},
};
use rednib_app::App;
use rednib_core::{Action, Pane, Review};

fn safe(text: &str) -> String {
    text.chars()
        .map(|ch| if ch.is_control() { '�' } else { ch })
        .collect()
}

fn row(frame: &mut Frame, area: Rect, y: usize, text: &str, active: bool) {
    if y >= usize::from(area.height) {
        return;
    }
    let target = Rect::new(area.x, area.y + y as u16, area.width, 1);
    let style = if active {
        Style::new().reversed().bold()
    } else {
        Style::new()
    };
    let pointer = if active { "> " } else { "  " };
    frame.render_widget(
        Paragraph::new(format!("{pointer}{}", safe(text))).style(style),
        target,
    );
}

fn page(index: usize, height: u16) -> usize {
    let count = usize::from(height.max(1));
    index / count * count
}

fn inbox(frame: &mut Frame, app: &App, area: Rect, hits: &mut Hits) {
    let Some(index) = app.state.index(&app.changes) else {
        frame.render_widget("No proposed changes", area);
        return;
    };
    let list = if app.state.preview_hidden || area.height < 5 {
        area
    } else {
        let (layout, border) = if area.width >= 96 {
            (Layout::horizontal([Percentage(55), Fill(1)]), Borders::LEFT)
        } else {
            (Layout::vertical([Percentage(50), Fill(1)]), Borders::TOP)
        };
        let [list, preview] = layout.areas(area);
        let c = &app.changes[index];
        let lines = vec![
            Line::from(format!(" {}  #{}", c.project, c.id)).bold(),
            Line::from(format!(" {}", c.status)).italic(),
            Line::default(),
            Line::from(format!(" {}", c.description)),
            Line::default(),
            Line::from(format!(" + {}", c.excerpt)),
        ];
        frame.render_widget(
            Paragraph::new(lines)
                .block(Block::new().borders(border))
                .wrap(Wrap { trim: false }),
            preview,
        );
        list
    };
    let first = page(index, list.height);
    hits.add(list, Target::List(None, first));
    for (y, c) in app
        .changes
        .iter()
        .skip(first)
        .take(list.height.into())
        .enumerate()
    {
        row(
            frame,
            list,
            y,
            &format!("#{}  {}", c.id, c.title),
            index == first + y,
        );
    }
}

fn review(frame: &mut Frame, app: &App, area: Rect, view: &Review, hits: &mut Hits) {
    let Some(change) = app.state.index(&app.changes).map(|i| &app.changes[i]) else {
        return;
    };
    let files = &change.files;
    let (tree, code) = if area.width >= 56 {
        let [tree, code] = Layout::horizontal([Length(24), Fill(1)]).areas(area);
        (tree, code)
    } else if view.focus == Pane::Files {
        (area, Rect::default())
    } else {
        (Rect::default(), area)
    };
    if !tree.is_empty() {
        let first = page(view.highlighted, tree.height);
        hits.add(tree, Target::List(Some(Pane::Files), first));
        for (i, file) in files
            .iter()
            .enumerate()
            .skip(first)
            .take(tree.height.into())
        {
            row(
                frame,
                tree,
                i - first,
                &file.path,
                view.focus == Pane::Files && i == view.highlighted,
            );
        }
    }
    let Some(file) = files.get(view.open) else {
        frame.render_widget("No changed files", area);
        return;
    };
    if code.is_empty() {
        return;
    }
    let [name, lines] = Layout::vertical([Length(1), Fill(1)]).areas(code);
    frame.render_widget(Line::from(safe(&file.path)).bold(), name);
    if file.lines.is_empty() {
        frame.render_widget("Diff unavailable", lines);
    }
    let first = page(view.line, lines.height);
    hits.add(lines, Target::List(Some(Pane::Code), first));
    for (i, text) in file
        .lines
        .iter()
        .enumerate()
        .skip(first)
        .take(lines.height.into())
    {
        row(
            frame,
            lines,
            i - first,
            text,
            view.focus == Pane::Code && view.line == i,
        );
    }
}

fn palette(frame: &mut Frame, app: &App, controls: &Controls, hits: &mut Hits) {
    use ratatui::widgets::Clear;
    let Some(dialog) = &controls.dialog else {
        return;
    };
    let area = frame.area().centered(Max(72), Max(17));
    let block = Block::bordered().title(if dialog.help {
        " Help · action or key "
    } else {
        " Commands "
    });
    let inner = block.inner(area);
    frame.render_widget(Clear, area);
    frame.render_widget(block, area);
    let [query, rows, hints] = Layout::vertical([Length(1), Fill(1), Length(1)]).areas(inner);
    frame.render_widget(format!(" / {}", safe(&dialog.query)), query);
    let first = page(dialog.selected, rows.height);
    hits.clear();
    hits.add(rows, Target::Result(first));
    let results = controls.results(app);
    if results.is_empty() {
        frame.render_widget(" No matching commands", rows);
    }
    for (i, b) in results
        .iter()
        .enumerate()
        .skip(first)
        .take(rows.height.into())
    {
        let text = format!(
            "{:<18} {:<18} {}",
            b.label,
            b.keys.join(", "),
            b.disabled(app).unwrap_or("")
        );
        row(frame, rows, i - first, &text, i == dialog.selected);
    }
    frame.render_widget(" [Up/Down] Select  [Enter] Run  [Esc] Cancel", hints);
}

pub fn draw(frame: &mut Frame, app: &App, controls: &Controls, hits: &mut Hits) {
    use Action::*;
    use Command::*;
    let [header, body, footer] =
        Layout::vertical([Length(2), Fill(1), Length(2)]).areas(frame.area());
    frame.render_widget(
        Line::from(vec![
            Span::raw(" RedNib ").bold(),
            format!(
                " [{}] Commands",
                controls.binding(app, Palette).keys.join(", ")
            )
            .into(),
            format!(
                "  Synthetic workspace  /  {}",
                if app.state.review.is_some() {
                    format!("#{}", app.state.selected.unwrap_or_default())
                } else {
                    "Inbox".into()
                }
            )
            .into(),
        ]),
        header,
    );
    if header.height > 1 {
        frame.render_widget(
            safe(&controls.notice),
            Rect::new(header.x, header.y + 1, header.width, 1),
        );
    }
    let hints = if let Some(view) = &app.state.review {
        review(frame, app, body, view, hits);
        match view.focus {
            Pane::Files => [Review(Open), Review(Right), Review(Back)],
            Pane::Code => [Review(Left), Review(Back), Help],
        }
    } else {
        inbox(frame, app, body, hits);
        [Review(Open), Review(TogglePreview), Review(Quit)]
    };
    if controls.dialog.is_some() {
        palette(frame, app, controls, hits);
    } else {
        let mut text = String::from("\n");
        for command in hints {
            let b = controls.binding(app, command);
            if let Some(key) = b.keys.first() {
                let hint = format!(" [{key}] {}  ", b.label);
                if footer.height == 2 {
                    hits.add(
                        Rect::new(
                            footer.x + (text.len() - 1) as u16,
                            footer.y + 1,
                            hint.len() as u16,
                            1,
                        )
                        .intersection(footer),
                        Target::Shortcut(command),
                    );
                }
                text.push_str(&hint);
            }
        }
        frame.render_widget(Paragraph::new(text), footer);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{Terminal, backend::TestBackend};
    use rednib_core::Action;
    use rednib_infra::Demo;

    fn screen(app: &App, width: u16, height: u16) -> String {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal
            .draw(|f| draw(f, app, &Controls::default(), &mut Hits::default()))
            .unwrap();
        terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|c| c.symbol())
            .collect()
    }

    #[test]
    fn browse_without_opening_and_restore_inbox() {
        use Action::*;
        let mut app = App::load(&Demo);
        let _ = app.dispatch(Down);
        let before = screen(&app, 120, 24);
        for action in [Open, Down, Left, Down, Right] {
            let _ = app.dispatch(action);
        }
        assert!(screen(&app, 120, 24).contains("verified_bytes"));
        assert_eq!(app.state.review.as_ref().unwrap().line, 1);
        for action in [Left, Open] {
            let _ = app.dispatch(action);
        }
        assert!(screen(&app, 50, 24).contains("Retry interrupted"));
        let _ = app.dispatch(Back);
        assert_eq!(before, screen(&app, 120, 24));
    }

    #[test]
    fn neutralize_controls() {
        assert_eq!(safe("\x1b[2J\x07"), "�[2J�");
    }

    #[test]
    fn preview_follows_selection_and_can_be_hidden() {
        let mut app = App::load(&Demo);
        assert!(screen(&app, 120, 36).contains("Review requested"));
        let _ = app.dispatch(Action::Down);
        let narrow = screen(&app, 70, 30);
        assert!(narrow.contains("> #407") && narrow.contains("verified_bytes"));
        let _ = app.dispatch(Action::TogglePreview);
        assert!(!screen(&app, 70, 30).contains("verified_bytes"));
        app.changes.clear();
        assert!(screen(&app, 70, 30).contains("No proposed changes"));
    }
}
