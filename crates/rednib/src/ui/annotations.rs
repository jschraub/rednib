use super::*;
use crate::groups::{FINDINGS, Groups};
use rednib_core::discussion::{Link, Thread};
use rednib_core::session::Work;

#[derive(Default)]
pub(super) struct Activity([usize; 4]);

impl Activity {
    pub fn badges(&self) -> Line<'static> {
        let mut line = Line::default();
        for (index, tag) in [(FINDINGS, "F"), (1, "N"), (0, "C"), (2, "A")] {
            let count = self.0[index];
            if count > 0 {
                line.push_span(format!(" {count}{tag}").fg(ink(index)));
            }
        }
        line
    }
}

pub(super) fn activity<'a>(
    work: Option<&'a Work>,
    findings: impl Iterator<Item = &'a str>,
) -> std::collections::HashMap<&'a str, Activity> {
    use rednib_core::reconcile::Placement;
    let mut counts = std::collections::HashMap::<&str, Activity>::new();
    for path in findings {
        counts.entry(path).or_default().0[FINDINGS] += 1;
    }
    if let Some(work) = work {
        for item in work
            .items
            .iter()
            .enumerate()
            .filter(|(i, _)| !work.published(i + 1))
            .map(|(_, item)| item)
            .chain(
                work.unfinished
                    .iter()
                    .filter(|(index, _)| index.is_none())
                    .map(|(_, item)| item),
            )
        {
            let path = item.location().path.as_str();
            if !path.is_empty() && matches!(item.placement, None | Some(Placement::At(_))) {
                counts.entry(path).or_default().0[Groups::index(item.destination)] += 1;
            }
        }
        if let Some(discussion) = &work.discussion {
            for thread in &discussion.threads {
                if !thread.is_outdated {
                    counts.entry(&thread.path).or_default().0[0] += thread.messages.len();
                }
            }
        }
    }
    counts
}

fn thread<'a>(work: &'a Work, item: &rednib_core::annotation::Item) -> Option<&'a Thread> {
    let Link::Reply(id) = item.link.as_ref()? else {
        return None;
    };
    work.discussion
        .as_ref()?
        .threads
        .iter()
        .find(|t| t.id == *id && !t.messages.is_empty())
}

fn message(text: &str) -> Paragraph<'static> {
    Paragraph::new(description_lines(text).collect::<Vec<_>>()).wrap(Wrap { trim: false })
}

fn ink(group: usize) -> Color {
    [Color::Red, Color::Yellow, Color::Blue, Color::Magenta][group]
}

pub(super) fn marker(work: &Work, anchor: &rednib_core::source::Anchor<'_>) -> Option<Color> {
    work.items
        .iter()
        .chain(work.unfinished.iter().map(|(_, item)| item))
        .filter(|item| item.covers(anchor))
        .map(|item| destination_ink(item.destination))
        .reduce(|a, b| if a == b { a } else { ACCENT })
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
            if key.0 == FINDINGS {
                return 12;
            }
            let (_, item) = g.item(work, key);
            let lines = Paragraph::new(description_lines(&item.text).take(7).collect::<Vec<_>>())
                .wrap(Wrap { trim: false })
                .line_count(width.saturating_sub(4))
                .clamp(3, 6);
            let Some(t) = thread(work, item) else {
                return lines;
            };
            t.messages
                .iter()
                .take(6)
                .fold(lines + 1, |height, m| {
                    height + 1 + message(&m.body).line_count(width.saturating_sub(4)).max(1)
                })
                .min(12)
        })
        .max()
        .unwrap_or(3);
    (3 + lines) as u16 + u16::from(g.ordered().nth(1).is_some())
}

pub(super) struct Hint<'a> {
    pub groups: &'a Groups,
    pub row: crate::groups::HintRow,
    pub first: bool,
    pub source: Option<(usize, rednib_core::source::Side)>,
}
pub(super) fn summary(
    frame: &mut Frame,
    area: Rect,
    hits: &mut Hits,
    hint: Hint<'_>,
    work: &Work,
    theme: Theme,
) {
    use crate::groups::HintRow::*;
    let Hint {
        groups: g,
        row,
        first,
        source,
    } = hint;
    let (only, pos) = match row {
        Total => (None, None),
        Type(group) => (Some(group), None),
        Item(group, pos) => (Some(group), Some(pos)),
    };
    let target = |group| match source {
        Some((line, side)) => Target::Hint(line, side, group, pos),
        None => Target::Annotation(group, pos),
    };
    let group = only.unwrap_or(g.active().0);
    hits.add(area, target(group));
    let mut line = Line::from("  ");
    if source.is_none() {
        line.push_span(if first {
            "[Enter] ".fg(ACCENT)
        } else {
            Span::raw("        ")
        });
    }
    let single = match row {
        Total => g.ordered().nth(1).is_none(),
        Type(group) => g.count(group) == 1,
        Item(..) => true,
    };
    let compact = (!single && (area.width < 53 || (g.types().count() > 2 && area.width < 74)))
        || (only.is_some() && area.width < 44);
    let labels = if compact {
        ["draft", "note", "ask", "finding"]
    } else {
        ["review draft", "note", "instruction", "finding"]
    };
    for (i, (group, n)) in g
        .types()
        .filter(|(group, _)| only.is_none_or(|v| v == *group))
        .enumerate()
    {
        if i > 0 {
            line.push_span(if theme == Theme::Ascii { " / " } else { " · " }.dim());
        }
        let label = if let Some(p) = pos
            && n > 1
        {
            format!("{} {}/{}", labels[group], p + 1, n)
        } else {
            format!("{n} {}{}", labels[group], if n == 1 { "" } else { "s" })
        };
        let rect = Rect::new(
            area.x.saturating_add(line.width() as u16),
            area.y,
            label.len() as u16,
            1,
        )
        .intersection(area);
        hits.add(rect, target(group));
        line.push_span(label.fg(ink(group)).bold());
    }
    if single {
        let p = pos.unwrap_or_default();
        let (unfinished, text) = if group == FINDINGS {
            (false, &g.finding_at(p).message)
        } else {
            let (draft, item) = g.item(work, (group, p));
            (draft, &item.text)
        };
        if unfinished {
            line.push_span(" (unfinished)".italic());
        }
        let preview = text.lines().find(|s| !s.trim().is_empty()).unwrap_or("");
        line.push_span(format!("  {}", safe(preview.trim())).italic());
    }
    clipped(frame, area, line, theme == Theme::Ascii);
}

fn tabs(frame: &mut Frame, area: Rect, hits: &mut Hits, g: &Groups) {
    let (active, _) = g.active();
    let mut x = area.x + 1;
    let labels = ["Drafts", "Notes", "Instructions", "Findings"];
    let required = g
        .types()
        .map(|(i, n)| labels[i].len() + 3 + n.to_string().len())
        .sum::<usize>()
        + 2;
    let compact = required > usize::from(area.width);
    let gap = u16::from(required + g.types().count() <= usize::from(area.width));
    let single = g.types().count() == 1;
    let end = area.right().saturating_sub(1);
    for (group, n) in g.types() {
        let label = if compact {
            ["Draft", "Note", "Ask", "Finding"][group]
        } else {
            labels[group]
        };
        let text = format!(" {label} {n} ");
        let rect = Rect::new(x, area.y, (text.len() as u16).min(end.saturating_sub(x)), 1);
        let style = Style::new().fg(Color::Reset);
        frame.render_widget(
            Span::styled(
                text,
                if group == active && !single {
                    style.reversed()
                } else {
                    style
                },
            ),
            rect,
        );
        hits.add(rect, Target::Annotation(group, None));
        x += rect.width + gap;
    }
}

pub(super) fn finding_lines(
    f: &rednib_core::findings::Finding,
    width: u16,
    status: Line<'static>,
) -> Vec<Line<'static>> {
    let mut lines = description_lines(&f.message)
        .map(|l| l.bold())
        .collect::<Vec<_>>();
    let mut location = format!("{:?} {}", f.side, f.first);
    if f.last != f.first {
        location.push_str(&format!("-{}", f.last));
    }
    let fields = [
        ("Severity", format!("{:?}", f.severity)),
        ("Confidence", format!("{:?}", f.confidence)),
        ("Category", safe(&f.category)),
        ("Location", location),
    ];
    let columns = fields
        .map(|(label, value)| Line::from(vec![format!("{label:<12}").dim(), Span::raw(value)]));
    let left = columns[0].width().max(columns[2].width()) + 4;
    lines.push(status);
    if left + columns[1].width().max(columns[3].width()) <= usize::from(width) {
        let [a, b, c, d] = columns;
        for [mut a, b] in [[a, b], [c, d]] {
            a.push_span(" ".repeat(left - a.width()));
            a.spans.extend(b.spans);
            lines.push(a);
        }
    } else {
        lines.extend(columns);
    }
    for (label, text) in [("Evidence", &f.evidence), ("Proposed remedy", &f.remedy)] {
        lines.push(Line::default());
        lines.push(label.fg(ink(FINDINGS)).into());
        lines.extend(description_lines(text));
    }
    if !f.limitations.is_empty() {
        lines.push(Line::default());
        lines.push("Limitations".fg(ink(FINDINGS)).into());
        for limit in &f.limitations {
            lines.extend(description_lines(limit));
        }
    }
    lines
}

pub(super) fn decision(a: rednib_core::assessment::Assessment) -> &'static str {
    use rednib_core::assessment::{Decision, Scope};
    match a.decision {
        Decision::NeedsReview => "Needs review",
        Decision::Investigating => "Investigating",
        Decision::Dismissed => match a.scope {
            Scope::Occurrence => "Handled · Dismissed",
            Scope::Session => "Dismissed · Session",
            Scope::Change => "Dismissed · Change",
        },
        Decision::Accepted => "Handled · Accepted",
    }
}

pub(super) fn panel(
    frame: &mut Frame,
    area: Rect,
    hits: &mut Hits,
    c: &Controls,
    g: &Groups,
    work: &Work,
    app: &App,
) {
    if area.is_empty() {
        return;
    }
    let theme = c.prefs.theme;
    let (group, pos) = g.active();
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
    if let Some(f) = g.finding() {
        let Some(index) = c.inline_index(app) else {
            frame.render_widget("Finding changed · Esc to reopen", inner);
            return;
        };
        let actions = c.modal_actions();
        let bar = bottom(panel);
        let width = actions[..3]
            .iter()
            .map(|a| a.label.len() + 6)
            .sum::<usize>();
        let compact = width > usize::from(bar.width) && inner.height > 2;
        let body = if compact {
            modal_hints(
                frame,
                Rect {
                    y: bar.y - 1,
                    ..bar
                },
                hits,
                &actions[..1],
            );
            modal_hints(frame, bar, hits, &actions[1..3]);
            Rect {
                height: inner.height - 1,
                ..inner
            }
        } else {
            modal_hints(frame, bar, hits, &actions[..3]);
            inner
        };
        if panel.width >= 32 && g.types().count() == 1 || panel.width >= 68 {
            modal_hints(
                frame,
                Rect::new(panel.right() - 13, panel.y, 12, 1),
                hits,
                &actions[3..4],
            );
        }
        let status = {
            let change = &app.changes[app.state.index(&app.changes).unwrap()];
            let workspace = c.storage.as_deref().unwrap_or("default");
            let report = c.findings.visible(workspace, change).unwrap();
            let a = c.findings.assessment(workspace, change, index);
            let remaining = c.findings.overview(workspace, change).unwrap().findings;
            let mut status = format!(
                "{} · {remaining} remaining · {} of {}",
                decision(a),
                index + 1,
                report.findings.len()
            );
            if work.wording.draft(&report.pins, f).is_some() {
                status.push_str(" · Draft added");
            }
            if a.blocking {
                status.push_str(" · Blocking");
            }
            status.into()
        };
        let lines = finding_lines(f, body.width, status);
        let text = Paragraph::new(lines).wrap(Wrap { trim: false });
        let last = text
            .line_count(body.width)
            .saturating_sub(body.height.into())
            .min(u16::MAX.into()) as u16;
        frame.render_widget(text.scroll((g.scroll.min(last), 0)), body);
        if last > 0 && usize::from(body.width) >= width + 12 {
            frame.render_widget(
                " PgUp/PgDn ".fg(ACCENT),
                Rect::new(body.right() - 11, body.bottom(), 11, 1),
            );
        }
    } else {
        modal_hints(frame, bottom(panel), hits, &c.modal_actions()[..2]);
        let (unfinished, item) = g.item(work, g.active());
        let loc = item.location();
        let linked = thread(work, item);
        let kind = match item.replacement {
            _ if linked.is_some_and(|t| t.is_outdated) => "Outdated thread",
            _ if linked.is_some_and(|t| t.is_resolved) => "Resolved thread",
            _ if linked.is_some() => "Unresolved thread",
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
        if let Some(t) = linked {
            let status = if unfinished {
                "Unfinished reply"
            } else if g.published(work) {
                "Published reply / local copy"
            } else {
                "Unpublished reply"
            };
            let messages = t
                .messages
                .iter()
                .map(|m| {
                    let author = m.author.as_ref().map_or("deleted", |a| &a.login);
                    let label = format!(
                        "@{author}  {}  {}",
                        m.author_association,
                        m.state.as_deref().unwrap_or("")
                    );
                    (label, Color::Green, message(&m.body))
                })
                .chain(std::iter::once((
                    status.to_owned(),
                    ink(group),
                    message(&item.text),
                )));
            conversation(frame, body, theme, g.scroll, messages);
        } else {
            let text = message(&item.text);
            let last = text
                .line_count(body.width)
                .saturating_sub(body.height.into())
                .min(u16::MAX.into()) as u16;
            frame.render_widget(text.scroll((g.scroll.min(last), 0)), body);
        }
    }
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
            frame.render_widget(hotkeys(text), rect);
            hits.add(rect, Target::Shortcut(Command::Modal(KeyEvent::from(key))));
            x += rect.width;
        }
    }
}

fn conversation(
    frame: &mut Frame,
    body: Rect,
    theme: Theme,
    scroll: u16,
    messages: impl Iterator<Item = (String, Color, Paragraph<'static>)>,
) {
    if body.is_empty() {
        return;
    }
    let mut height = 0;
    let rows = messages
        .map(|(label, color, text)| {
            let start = height;
            height += 1 + text.line_count(body.width).max(1);
            (start, height, label, color, text)
        })
        .collect::<Vec<_>>();
    let first = usize::from(scroll).min(height.saturating_sub(body.height.into()));
    let end = first + usize::from(body.height);
    let ascii = theme == Theme::Ascii;
    if height > usize::from(body.height) && body.width >= 38 {
        let hint = if first == 0 {
            " PgDn "
        } else if end >= height {
            " PgUp "
        } else {
            " PgUp/PgDn "
        };
        let width = hint.len() as u16;
        frame.render_widget(
            hint.fg(ACCENT),
            Rect::new(body.right() - width, body.bottom(), width, 1),
        );
    }
    for (start, stop, label, color, text) in rows {
        if stop <= first || start >= end {
            continue;
        }
        if start >= first {
            let y = body.y + (start - first) as u16;
            let divider = Rect::new(body.x - 2, y, body.width + 4, 1);
            let (left, bar, right) = if ascii {
                ("+", "-", "+")
            } else {
                ("├", "─", "┤")
            };
            frame.render_widget(
                Span::styled(
                    format!(
                        "{left}{}{right}",
                        bar.repeat(usize::from(divider.width - 2))
                    ),
                    divider_style(theme),
                ),
                divider,
            );
            clipped(
                frame,
                Rect::new(body.x, y, body.width, 1),
                Line::from(format!(" {} ", safe(label.trim())))
                    .fg(color)
                    .bold(),
                ascii,
            );
        }
        let top = first.max(start + 1);
        if top < end {
            let area = Rect::new(
                body.x,
                body.y + (top - first) as u16,
                body.width,
                (stop.min(end) - top) as u16,
            );
            frame.render_widget(text.scroll(((top - start - 1) as u16, 0)), area);
        }
    }
}
