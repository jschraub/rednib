use super::*;
use crate::groups::Groups;
use rednib_core::session::Work;

fn ink(group: usize) -> Color {
    [Color::Red, Color::Yellow, Color::Blue][group]
}

pub(super) fn destination_ink(destination: rednib_core::annotation::Destination) -> Color {
    ink(Groups::index(destination))
}

pub(super) fn margin(frame: &mut Frame, area: Rect, theme: Theme, color: Color) {
    if area.width > 0 && area.height > 2 {
        frame.render_widget(
            rule(Borders::LEFT, theme).fg(color),
            Rect::new(area.x, area.y + 1, 1, area.height - 2),
        );
    }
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
        .clamp(1, 6);
    let related = g.ordered().count().saturating_sub(1).min(4);
    (3 + lines + related + usize::from(related > 0)) as u16
}

pub(super) fn summaries(
    frame: &mut Frame,
    area: Rect,
    hits: &mut Hits,
    g: &Groups,
    work: &Work,
    theme: Theme,
    expanded: bool,
) {
    let entries = g.ordered().skip(usize::from(expanded));
    for (i, key @ (group, pos)) in entries.take(area.height.into()).enumerate() {
        let target = Rect::new(area.x, area.y + i as u16, area.width, 1);
        let (unfinished, item) = g.item(work, key);
        let n = g.count(group);
        let name = if n == 1 && !expanded {
            ["1 review draft", "1 private note", "1 instruction"][group]
        } else {
            item.destination.label()
        };
        let mut spans = vec![Span::raw("  ")];
        if !expanded && i == 0 {
            spans.push(Span::raw("[Enter] ").bold());
        } else if !expanded {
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
    let more = g.ordered().count().saturating_sub(1);
    let extra = usize::from(more > 0 && area.height >= 6) as u16;
    let panel = Rect {
        height: area.height - extra,
        ..area
    };
    let block = rule(Borders::ALL, theme).padding(Padding::horizontal(1));
    let inner = block.inner(panel);
    frame.render_widget(block, panel);
    margin(frame, panel, theme, ink(group));
    tabs(frame, panel, hits, g);
    let count = more.min(4).min(inner.height.saturating_sub(2).into()) as u16;
    let [heading, body, related] =
        Layout::vertical([Length(u16::from(inner.height > 1)), Fill(1), Length(count)])
            .areas(inner);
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
    summaries(frame, related, hits, g, work, theme, true);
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
