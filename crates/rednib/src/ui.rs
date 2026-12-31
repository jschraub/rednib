use crate::controls::{Command, Controls};
use crate::mouse::{Hits, Target};
use ratatui::style::{Color, Modifier};
use ratatui::{
    Frame,
    layout::{Constraint::*, Layout, Rect},
    style::{Style, Stylize},
    text::{Line, Span},
    widgets::{Block, Borders, Padding, Paragraph, Wrap},
};
use rednib_app::App;
use rednib_core::{Action, Pane, Review};
use rednib_infra::settings::Theme;

fn safe(text: &str) -> String {
    text.chars()
        .map(|ch| if ch.is_control() { '�' } else { ch })
        .collect()
}

fn description_lines(text: &str) -> impl Iterator<Item = Line<'static>> + '_ {
    text.lines()
        .map(|line| Line::from(safe(&line.replace('\t', "    "))))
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
    frame.buffer_mut().set_style(target, style);
    let content = Rect {
        width: target.width.saturating_sub(1),
        ..target
    };
    frame.render_widget(Paragraph::new(format!("{pointer}{}", safe(text))), content);
}

fn page(index: usize, height: u16) -> usize {
    let count = usize::from(height.max(1));
    index / count * count
}

fn rule(borders: Borders, theme: Theme) -> Block<'static> {
    let block = Block::new().borders(borders);
    if theme == Theme::Ascii {
        block.border_set(ratatui::symbols::border::Set {
            top_left: "+",
            top_right: "+",
            bottom_left: "+",
            bottom_right: "+",
            vertical_left: "|",
            vertical_right: "|",
            horizontal_top: "-",
            horizontal_bottom: "-",
        })
    } else {
        block
    }
}

fn inbox(frame: &mut Frame, app: &App, area: Rect, hits: &mut Hits, c: &Controls) -> Rect {
    let Some(index) = app.state.index(&app.changes) else {
        frame.render_widget("No proposed changes", area);
        return area;
    };
    let list = if app.state.preview_hidden || c.zoom || area.height < 5 {
        area
    } else {
        let (layout, border) = if area.width >= 96 {
            (
                Layout::horizontal([Percentage(c.prefs.inbox.clamp(25, 75)), Fill(1)]),
                Borders::LEFT,
            )
        } else {
            (
                Layout::vertical([Percentage(c.prefs.inbox.clamp(25, 75)), Fill(1)]),
                Borders::TOP,
            )
        };
        let [list, preview] = layout.areas(area);
        let vertical = border == Borders::TOP;
        let edge = if vertical {
            Rect {
                height: 1,
                ..preview
            }
        } else {
            Rect {
                width: 1,
                ..preview
            }
        };
        hits.add(edge, Target::Divider(area, vertical));
        let block = rule(border, c.prefs.theme).padding(Padding::horizontal(1));
        let c = &app.changes[index];
        let mut lines = vec![
            Line::from(if c.id == 0 {
                safe(&c.project)
            } else {
                format!("{}  #{}", safe(&c.project), c.id)
            })
            .bold(),
            Line::from(safe(&c.status)).italic(),
            Line::default(),
        ];
        lines.extend(description_lines(&c.description));
        lines.push(Line::default());
        lines.push(Line::from(format!("+ {}", safe(&c.excerpt))));
        frame.render_widget(
            Paragraph::new(lines)
                .block(block)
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
            &if c.files.is_empty() {
                c.title.clone()
            } else {
                format!("#{}  {}", c.id, c.title)
            },
            index == first + y,
        );
    }
    list
}

fn review(
    frame: &mut Frame,
    app: &App,
    area: Rect,
    view: &Review,
    hits: &mut Hits,
    c: &Controls,
) -> Rect {
    let Some(change) = app.state.index(&app.changes).map(|i| &app.changes[i]) else {
        return area;
    };
    let files = &change.files;
    let Some(file) = files.get(view.open) else {
        if files.is_empty() && !change.excerpt.is_empty() {
            let mut lines = vec![
                Line::from(safe(&change.title)),
                Line::from(safe(&change.status)),
                Line::from(safe(&change.excerpt)),
                Line::default(),
            ];
            lines.extend(description_lines(&change.description));
            lines.push(Line::default());
            lines.push(Line::from("Diff unavailable in this milestone"));
            frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), area);
        } else {
            frame.render_widget("No changed files", area);
        }
        return area;
    };
    let (tree, code) = if area.width >= 56 && !c.zoom && !c.prefs.collapsed {
        let [tree, divider, code] = Layout::horizontal([
            Length(c.prefs.files.clamp(14, area.width - 32)),
            Length(1),
            Fill(1),
        ])
        .areas(area);
        frame.render_widget(rule(Borders::LEFT, c.prefs.theme), divider);
        hits.add(divider, Target::Divider(area, false));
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
    if code.is_empty() {
        return tree;
    }
    let [name, lines] = Layout::vertical([Length(1), Fill(1)]).areas(code);
    frame.render_widget(Line::from(format!("  {}", safe(&file.path))).bold(), name);
    if file.lines.is_empty() {
        frame.render_widget("  Diff unavailable", lines);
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
    if view.focus == Pane::Files {
        tree
    } else {
        code
    }
}

fn clear_overlay(frame: &mut Frame, area: Rect) {
    // Clear also the leading cell if the dialog starts on a wide glyph's second cell.
    if area.x > frame.area().x && !area.is_empty() {
        for y in area.top()..area.bottom() {
            let cell = &mut frame.buffer_mut()[(area.x - 1, y)];
            if Span::raw(cell.symbol()).width() > 1 {
                cell.reset();
            }
        }
    }
    frame.render_widget(ratatui::widgets::Clear, area);
}

fn palette(frame: &mut Frame, app: &App, controls: &Controls, hits: &mut Hits) {
    let Some(dialog) = &controls.dialog else {
        return;
    };
    let area = frame.area().centered(Max(72), Max(17));
    let block = rule(Borders::ALL, controls.prefs.theme).title(if dialog.help {
        " Help / action or key "
    } else {
        " Commands "
    });
    let inner = block.inner(area);
    clear_overlay(frame, area);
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
            if b.command == Command::Footer {
                if controls.prefs.footer {
                    "Hide footer"
                } else {
                    "Show footer"
                }
            } else {
                b.label
            },
            b.keys.join(", "),
            b.disabled(app, controls).unwrap_or("")
        );
        row(frame, rows, i - first, &text, i == dialog.selected);
    }
    frame.render_widget(" [Up/Down] Select  [Enter] Run  [Esc] Cancel", hints);
}

pub fn draw(frame: &mut Frame, app: &App, controls: &Controls, hits: &mut Hits) {
    use Action::*;
    use Command::{Help, Palette, Review};
    let show = controls.prefs.footer && frame.area().height >= 7;
    let [header, body, footer] = Layout::vertical([
        Length(if frame.area().height < 5 && controls.notice.is_empty() {
            1
        } else {
            2
        }),
        Fill(1),
        Length(if show { 2 } else { 0 }),
    ])
    .areas(frame.area());
    let theme = controls.prefs.theme;
    let mono = controls.plain || matches!(theme, Theme::Mono | Theme::Ascii);
    let logo = match theme {
        Theme::Ascii => " {v} RedNib ",
        Theme::Enhanced => " {✒} RedNib \u{e0b0} ",
        _ => " {✒} RedNib ",
    };
    let commands = format!(
        " [{}] Commands",
        controls.binding(app, Palette).keys.join(", ")
    );
    hits.add(
        Rect::new(
            header.x + Span::raw(logo).width() as u16,
            header.y,
            commands.len() as u16,
            1,
        ),
        Target::Shortcut(Palette),
    );
    frame.render_widget(
        Line::from(vec![
            Span::raw(logo)
                .bold()
                .fg(if mono { Color::Reset } else { Color::Red }),
            Span::raw(commands).fg(if mono {
                Color::Reset
            } else if theme == Theme::Dark || theme == Theme::Enhanced {
                Color::Rgb(255, 145, 200)
            } else {
                Color::Magenta
            }),
            format!(
                "  {}  /  {}",
                safe(&controls.workspace),
                if app.state.review.is_some()
                    && let Some(i) = app.state.index(&app.changes)
                    && app.changes[i].files.is_empty()
                {
                    safe(&app.changes[i].project)
                } else if app.state.review.is_some() {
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
    let (focused, hints) = if let Some(view) = &app.state.review {
        (
            review(frame, app, body, view, hits, controls),
            match view.focus {
                Pane::Files => [Review(Open), Review(Right), Review(Back)],
                Pane::Code => [Review(Left), Review(Back), Help],
            },
        )
    } else {
        (
            inbox(frame, app, body, hits, controls),
            [
                Review(Open),
                Review(TogglePreview),
                Review(if controls.repository_inbox {
                    Back
                } else {
                    Quit
                }),
            ],
        )
    };
    if controls.dialog.is_some() {
        palette(frame, app, controls, hits);
    } else {
        let footer = Rect {
            x: focused.x,
            width: focused.width,
            ..footer
        };
        let mut text = String::from("\n");
        for command in hints {
            let b = controls.binding(app, command);
            if let Some(key) = b.keys.first() {
                let hint = format!(" [{key}] {}  ", b.label);
                if text.len() - 1 + hint.trim_end().len() > usize::from(footer.width) {
                    break;
                }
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
    if let Some(input) = &controls.prompt {
        hits.clear();
        let area = frame.area().centered(Max(76), Max(6));
        clear_overlay(frame, area);
        frame.render_widget(Paragraph::new(format!(": {}\nmark | pin | unpin | seen | follow | unfollow | hidden | restore\nsnooze MINUTES | commit | ready | passing | request | update | dismiss",safe(input))).wrap(Wrap{trim:false}).block(rule(Borders::ALL,theme).title(" Local inbox [Enter] Apply [Esc] Cancel ")),area);
    }
    if controls.inspect {
        hits.clear();
        let area = frame.area().centered(Max(90), Max(16));
        clear_overlay(frame, area);
        let text = controls
            .resolved
            .as_ref()
            .map_or("Configuration unavailable", |s| &s.explanation);
        frame.render_widget(
            Paragraph::new(text)
                .wrap(Wrap { trim: false })
                .block(rule(Borders::ALL, theme).title(" Configuration [Esc] Back ")),
            area,
        );
    }
    if !mono && theme != Theme::Terminal {
        for cell in &mut frame.buffer_mut().content {
            if cell.modifier.contains(Modifier::REVERSED) {
                cell.modifier.remove(Modifier::REVERSED);
                cell.bg = Color::Rgb(66, 66, 66);
                cell.fg = if cell.symbol() == ">" {
                    Color::Rgb(255, 213, 115)
                } else {
                    Color::White
                };
            } else if theme == Theme::Light {
                cell.bg = Color::White;
                if cell.fg == Color::Reset {
                    cell.fg = Color::Black;
                }
            } else {
                cell.bg = Color::Rgb(25, 25, 25);
                if cell.fg == Color::Reset {
                    cell.fg = Color::White;
                }
            }
        }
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
    fn temporary_collapse_and_zoom_preserve_selection() {
        let mut app = App::load(&Demo);
        let mut c = Controls::default();
        let _ = app.dispatch(Action::Open);
        let _ = app.dispatch(Action::Down);
        let original = app.state.clone();
        let wide = screen(&app, 110, 24);
        assert!(wide.contains("CHANGELOG"));
        assert!(!screen(&app, 44, 18).contains("CHANGELOG"));
        let _ = c.invoke(&mut app, Command::Zoom);
        let mut term = Terminal::new(TestBackend::new(110, 24)).unwrap();
        term.draw(|f| draw(f, &app, &c, &mut Hits::default()))
            .unwrap();
        assert!(
            !term
                .backend()
                .buffer()
                .content
                .iter()
                .map(|x| x.symbol())
                .collect::<String>()
                .contains("CHANGELOG")
        );
        let _ = c.invoke(&mut app, Command::Zoom);
        assert_eq!(app.state, original);
        assert_eq!(screen(&app, 110, 24), wide);
    }

    #[test]
    fn preview_and_details_preserve_description_layout() {
        let mut app = App::load(&Demo);
        app.changes[0].files.clear();
        app.changes[0].description =
            "## Summary\r\n\r\n\tqueue → rows\n## Evidence\n\x1b[2J".into();
        let preview = screen(&app, 120, 30);
        let _ = app.dispatch(Action::Open);
        for text in [preview, screen(&app, 120, 30)] {
            let cells: Vec<_> = text.chars().collect();
            let lines: Vec<String> = cells.chunks(120).map(|row| row.iter().collect()).collect();
            let start = lines
                .iter()
                .position(|line| line.contains("## Summary"))
                .unwrap();
            let column = lines[start]
                .split_once("## Summary")
                .unwrap()
                .0
                .chars()
                .count();
            for (offset, expected) in ["## Summary", "", "    queue → rows", "## Evidence", "�[2J"]
                .iter()
                .enumerate()
            {
                let line: String = lines[start + offset].chars().skip(column).collect();
                assert_eq!(line.trim_end(), *expected);
            }
        }
    }

    #[test]
    fn metadata_has_no_files_boundary() {
        let mut app = App::load(&Demo);
        app.changes[0].files.clear();
        app.changes[0].title = "A long title that crosses the old Files pane".into();
        let _ = app.dispatch(Action::Open);
        let text = screen(&app, 96, 18);
        assert!(!text.contains('│'), "orphaned Files divider in metadata");
    }

    #[test]
    fn boundary_clearance() {
        let mut app = App::load(&Demo);
        app.changes[0].title = "X".repeat(150);
        app.changes[0].description = "body ".repeat(50);
        let mut terminal = Terminal::new(TestBackend::new(120, 36)).unwrap();
        terminal
            .draw(|f| draw(f, &app, &Controls::default(), &mut Hits::default()))
            .unwrap();
        let buf = terminal.backend().buffer();
        for y in 2..32 {
            assert_eq!(buf[(66, y)].symbol(), "│");
            assert_eq!(
                buf[(65, y)].symbol(),
                " ",
                "text against left of divider at {y}"
            );
            assert_eq!(
                buf[(67, y)].symbol(),
                " ",
                "text against right of divider at {y}"
            );
        }
    }

    #[test]
    fn wide_text_cannot_cross_dialog_boundary() {
        let mut app = App::load(&Demo);
        app.changes[0].title = "界".repeat(80);
        let mut c = Controls::default();
        let _ = c.invoke(&mut app, Command::Palette);
        for width in 96..102 {
            let mut terminal = Terminal::new(TestBackend::new(width, 18)).unwrap();
            terminal
                .draw(|f| draw(f, &app, &c, &mut Hits::default()))
                .unwrap();
            let buf = terminal.backend().buffer();
            let x = buf.area.centered(Max(72), Max(17)).x;
            assert_eq!(buf[(x, 2)].symbol(), "│");
            assert!(
                Line::from(buf[(x - 1, 2)].symbol()).width() <= 1,
                "wide character spans border at {x}"
            );
        }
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
