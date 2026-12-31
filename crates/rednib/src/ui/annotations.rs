use super::*;
use crate::groups::Groups;
use rednib_core::session::Work;

fn ink(group: usize) -> Color {
    [Color::Red, Color::Yellow, Color::Blue][group]
}

pub(super) fn destination_ink(destination: rednib_core::annotation::Destination) -> Color {
    ink(Groups::index(destination))
}

pub(super) fn border(theme: Theme, color: Color) -> Block<'static> {
    rule(Borders::ALL, theme).border_style(Style::new().fg(color))
}

pub(super) fn height(g: &Groups, work: &Work, width: u16) -> u16 {
    // Use the largest item to keep the panel still when changing tabs.
    let lines = g
        .ordered()
        .map(|key| {
            let (_, item) = g.item(work, key);
            Paragraph::new(description_lines(&item.text).take(7).collect::<Vec<_>>())
                .wrap(Wrap { trim: false })
                .line_count(width.saturating_sub(4))
        })
        .max()
        .unwrap_or(1)
        .clamp(3, 6);
    (3 + lines) as u16 + u16::from(g.ordered().nth(1).is_some())
}

pub(super) fn summaries(
    frame: &mut Frame,
    area: Rect,
    hits: &mut Hits,
    g: &Groups,
    work: &Work,
    theme: Theme,
) {
    for (i, key @ (group, pos)) in g.ordered().take(area.height.into()).enumerate() {
        let target = Rect::new(area.x, area.y + i as u16, area.width, 1);
        let (unfinished, item) = g.item(work, key);
        let n = g.count(group);
        let name = if n == 1 {
            ["1 review draft", "1 private note", "1 instruction"][group]
        } else {
            item.destination.label()
        };
        let mut spans = vec![Span::raw("  ")];
        if i == 0 {
            spans.push(Span::raw("[Enter] ").bold());
        } else {
            spans.push(Span::raw("        "));
        }
        let number = if n > 1 {
            format!(" {}", pos + 1)
        } else {
            String::new()
        };
        spans.push(Span::raw(format!("{name}{number}")).fg(ink(group)).bold());
        if unfinished {
            spans.push(Span::raw(" (unfinished)").italic());
        }
        let preview = item
            .text
            .lines()
            .find(|s| !s.trim().is_empty())
            .unwrap_or("");
        spans.push(Span::raw(format!("  {}", safe(preview.trim()))));
        clipped(frame, target, Line::from(spans), theme == Theme::Ascii);
        hits.add(target, Target::Annotation(group, Some(pos)));
    }
}

fn tabs(frame: &mut Frame, area: Rect, hits: &mut Hits, g: &Groups) {
    let (active, _) = g.active();
    let mut x = area.x + 1;
    let compact = area.width < 44;
    for (group, n) in g.types() {
        let label = if compact {
            ["Draft", "Note", "AI"][group]
        } else {
            ["Drafts", "Notes", "Instructions"][group]
        };
        let text = if group == active {
            format!(" [{label} {n}] ")
        } else {
            format!(" {label} {n} ")
        };
        let rect = Rect::new(x, area.y, text.len() as u16, 1).intersection(area);
        let style = Style::new().fg(ink(group));
        frame.render_widget(
            Span::styled(text, if group == active { style.bold() } else { style }),
            rect,
        );
        hits.add(rect, Target::Annotation(group, None));
        x += rect.width;
    }
}

pub(super) fn panel(
    frame: &mut Frame,
    area: Rect,
    hits: &mut Hits,
    c: &Controls,
    g: &Groups,
    work: &Work,
) {
    if area.is_empty() {
        return;
    }
    let theme = c.prefs.theme;
    let (group, pos) = g.active();
    let (unfinished, item) = g.item(work, g.active());
    let loc = item.location();
    let n = g.count(group);
    let extra = u16::from(g.ordered().nth(1).is_some() && area.height >= 7);
    let panel = Rect {
        height: area.height - extra,
        ..area
    };
    let block = border(theme, ink(group)).padding(Padding::horizontal(1));
    let inner = block.inner(panel);
    frame.render_widget(block, panel);
    tabs(frame, panel, hits, g);
    let [heading, body] =
        Layout::vertical([Length(u16::from(inner.height > 1)), Fill(1)]).areas(inner);
    let kind = match item.replacement {
        Some(true) => "Included suggestion",
        Some(false) => "Excluded suggestion",
        None => item.destination.label(),
    };
    let state = if unfinished { " (unfinished)" } else { "" };
    let range = if loc.first == 0 {
        String::new()
    } else if loc.first == loc.last {
        format!("  {:?} {}", loc.side, loc.first)
    } else {
        format!("  {:?} {}-{}", loc.side, loc.first, loc.last)
    };
    clipped(
        frame,
        heading,
        Line::from(vec![
            Span::raw(format!("{kind}  {}/{n}{state}", pos + 1))
                .bold()
                .fg(ink(group)),
            Span::raw(range).dim(),
        ]),
        theme == Theme::Ascii,
    );
    let text = Paragraph::new(description_lines(&item.text).collect::<Vec<_>>())
        .wrap(Wrap { trim: false });
    let last = text
        .line_count(body.width)
        .saturating_sub(body.height.into())
        .min(u16::MAX.into()) as u16;
    frame.render_widget(text.scroll((g.scroll.min(last), 0)), body);
    let actions = c.modal_actions();
    modal_hints(frame, bottom(panel), hits, &actions[..2]);
    if extra > 0 {
        let mut x = area.x + 1;
        use crossterm::event::{KeyCode, KeyEvent};
        for (text, key, enabled) in [
            ("[Left/Right] Type  ", KeyCode::Right, g.types().count() > 1),
            ("[Up/Down] Item", KeyCode::Down, n > 1),
        ] {
            if !enabled {
                continue;
            }
            let rect = Rect::new(x, area.bottom() - 1, text.len() as u16, 1).intersection(area);
            frame.render_widget(text, rect);
            hits.add(rect, Target::Shortcut(Command::Modal(KeyEvent::from(key))));
            x += rect.width;
        }
    }
}
