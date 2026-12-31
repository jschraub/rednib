use ratatui::{
    Frame,
    layout::{Constraint::*, Layout, Rect},
    style::{Style, Stylize},
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph, Wrap},
};
use rednib_app::App;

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
        Paragraph::new(format!("{pointer}{text}")).style(style),
        target,
    );
}

fn page(index: usize, height: u16) -> usize {
    let count = usize::from(height.max(1));
    index / count * count
}

fn inbox(frame: &mut Frame, app: &App, area: Rect) {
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

pub fn draw(frame: &mut Frame, app: &App) {
    let [header, body, footer] =
        Layout::vertical([Length(2), Fill(1), Length(2)]).areas(frame.area());
    frame.render_widget(
        Line::from(vec![
            Span::raw(" RedNib ").bold(),
            "  Synthetic workspace  /  Inbox".into(),
        ]),
        header,
    );
    inbox(frame, app, body);
    frame.render_widget(
        Paragraph::new("\n [Up/Down] Browse   [p] Preview   [q] Quit"),
        footer,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{Terminal, backend::TestBackend};
    use rednib_core::Action;
    use rednib_infra::Demo;

    fn screen(app: &App, width: u16, height: u16) -> String {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|f| draw(f, app)).unwrap();
        terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|c| c.symbol())
            .collect()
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
