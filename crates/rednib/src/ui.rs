mod annotations;
mod conversations;
use crate::controls::{Command, Controls};
use crate::mouse::{Hits, Target};
use ratatui::style::{Color, Modifier};
use ratatui::{
    Frame,
    layout::{Constraint::*, Layout, Rect},
    style::{Style, Stylize},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Padding, Paragraph, Wrap},
};
use rednib_app::App;
use rednib_core::{Action, Pane, Review};
use rednib_infra::{config::Accent, settings::Theme};

fn safe(text: &str) -> String {
    text.chars()
        .map(|ch| if ch.is_control() { '�' } else { ch })
        .collect()
}

fn description_lines(text: &str) -> impl Iterator<Item = Line<'static>> + '_ {
    text.lines()
        .map(|line| Line::from(safe(&line.replace('\t', "    "))))
}

const fn rgb(Accent([r, g, b]): Accent) -> Color {
    Color::Rgb(r, g, b)
}
// Resolve this shared foreground in the final theme pass.
const ACCENT: Color = rgb(Accent::ROSE);

// Only apply shortcut styling to interface labels, never source or user text.
fn hotkeys(mut text: &str) -> Line<'_> {
    let mut spans = Vec::new();
    while let Some((prefix, rest)) = text.split_once('[')
        && let Some(end) = rest.find(']')
    {
        let (key, tail) = text[prefix.len()..].split_at(end + 2);
        spans.push(Span::raw(prefix));
        spans.push(Span::raw(key).fg(ACCENT));
        text = tail;
    }
    spans.push(Span::raw(text));
    Line::from(spans)
}

fn draw_pointer(frame: &mut Frame, area: Rect) {
    frame.render_widget("▶".fg(ACCENT).bold(), area);
}

fn row(frame: &mut Frame, area: Rect, y: usize, text: &str, active: bool) {
    marked_row(frame, area, y, text, active, "");
}

fn marked_row<'a>(
    frame: &mut Frame,
    area: Rect,
    y: usize,
    text: &str,
    active: bool,
    marker: impl Into<Span<'a>>,
) {
    if y >= usize::from(area.height) {
        return;
    }
    let target = Rect::new(area.x, area.y + y as u16, area.width, 1);
    if active {
        frame
            .buffer_mut()
            .set_style(target, Style::new().reversed());
    }
    let marker = marker.into();
    let width = marker.width() as u16;
    let end = target.right().saturating_sub(1);
    let mut content = Rect {
        width: target.width.saturating_sub(1),
        ..target
    };
    if width > 0 && content.width >= width + 3 {
        content.width -= width + 1;
        frame.render_widget(marker, Rect::new(end - width, target.y, width, 1));
    }
    frame.render_widget(Paragraph::new(format!("  {}", safe(text))), content);
    if active {
        draw_pointer(frame, target)
    }
}

fn page(index: usize, height: u16) -> usize {
    let count = usize::from(height.max(1));
    index / count * count
}

fn dark_foreground(color: Color) -> Color {
    match color {
        Color::Red => Color::Rgb(255, 146, 140),
        Color::Green => Color::Rgb(130, 220, 158),
        Color::Yellow => Color::Rgb(255, 199, 98),
        Color::Blue => Color::Rgb(139, 194, 255),
        Color::Magenta => Color::Rgb(210, 169, 255),
        other => other,
    }
}
fn light_foreground(color: Color) -> Color {
    match color {
        Color::Reset => Color::Black,
        Color::Cyan => Color::Rgb(0, 86, 105),
        Color::Green => Color::Rgb(19, 93, 49),
        Color::Red => Color::Rgb(161, 32, 42),
        Color::Yellow => Color::Rgb(115, 76, 0),
        Color::Blue => Color::Rgb(32, 72, 152),
        Color::Magenta => Color::Rgb(118, 44, 135),
        Color::DarkGray => Color::Rgb(82, 87, 96),
        other => other,
    }
}

fn divider_style(theme: Theme) -> Style {
    match theme {
        Theme::Terminal | Theme::Dark | Theme::Enhanced => Style::new().fg(Color::Rgb(78, 78, 78)),
        Theme::Light => Style::new().fg(Color::Rgb(196, 200, 205)),
        Theme::Mono | Theme::Ascii => Style::new().dim(),
    }
}

fn pane_divider(border: Borders, theme: Theme) -> Block<'static> {
    rule(border, theme).border_style(divider_style(theme))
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
    } else if borders == Borders::ALL {
        block.border_type(BorderType::Rounded)
    } else {
        block
    }
}

fn clipped(frame: &mut Frame, area: Rect, line: Line, ascii: bool) {
    if area.is_empty() {
        return;
    }
    if line.width() <= usize::from(area.width) {
        frame.render_widget(line, area);
    } else {
        frame.render_widget(
            Paragraph::new(line),
            Rect {
                width: area.width - 1,
                ..area
            },
        );
        frame.render_widget(
            if ascii { "~" } else { "…" },
            Rect::new(area.right() - 1, area.y, 1, 1),
        );
    }
}

fn pull_list(
    frame: &mut Frame,
    app: &App,
    controls: &Controls,
    hits: &mut Hits,
    list: Rect,
    index: usize,
    meta: &rednib_core::inbox::Row,
) {
    let ascii = controls.prefs.theme == Theme::Ascii;
    let w = list.width;
    let show_repo = meta.show_repo && w >= 48;
    let detailed = !meta.compact && w >= if show_repo { 80 } else { 54 };
    let [header, rows] =
        Layout::vertical([Length(u16::from(list.height >= 4)), Fill(1)]).areas(list);
    let first = page(index, rows.height);
    let visible = &app.changes[first..(first + usize::from(rows.height)).min(app.changes.len())];
    let author_width = visible
        .iter()
        .filter_map(|c| c.inbox_row.as_ref())
        .map(|r| Span::raw(&r.author).width() + 2)
        .max()
        .unwrap_or(0)
        .clamp(8, usize::from((w / 5).clamp(12, 22))) as u16;
    let number_width = visible
        .iter()
        .filter_map(|c| c.number)
        .max()
        .unwrap_or_default()
        .to_string()
        .len()
        .clamp(3, 10) as u16
        + 3;
    let workspace = controls.storage.as_deref().unwrap_or("default");
    let selecting = !controls.findings.marks.is_empty();
    let labels: Vec<_> = visible
        .iter()
        .map(|row| {
            controls.findings.waiting_label(workspace, row).or_else(|| {
                controls
                    .findings
                    .overview(workspace, row)
                    .map(|o| o.indicator())
            })
        })
        .collect();
    let agent_width = if labels.iter().any(Option::is_some) && w >= 65 {
        17
    } else {
        0
    };
    let [
        pointer,
        mark,
        number,
        draft,
        repo,
        title,
        agent,
        author,
        age,
        pin,
    ] = Layout::horizontal([
        Length(2),
        Length(if selecting { 4 } else { 0 }),
        Length(number_width),
        Length(2),
        Length(if show_repo { (w / 5).clamp(13, 26) } else { 0 }),
        Fill(1),
        Length(agent_width),
        Length(if detailed { author_width } else { 0 }),
        Length(if detailed { 6 } else { 0 }),
        Length(5),
    ])
    .areas(Rect { height: 1, ..list });
    for (area, label) in [
        (number, if controls.gitlab { "MR" } else { "PR" }),
        (repo, "Repository"),
        (title, "Title"),
        (agent, "Agent"),
        (author, "Author"),
    ] {
        frame.render_widget(
            label.bold().dim(),
            Rect {
                height: header.height,
                ..area
            },
        );
    }
    frame.render_widget(
        Line::from("Age").right_aligned().bold().dim(),
        Rect {
            height: header.height,
            ..age
        },
    );
    hits.add(rows, Target::List(None, first));
    for (offset, c) in visible.iter().enumerate() {
        let Some(data) = &c.inbox_row else { continue };
        let y = rows.y + offset as u16;
        let active = !controls.overlay() && first + offset == index;
        let cell = |area: Rect| Rect { y, ..area };
        let spaced = |area: Rect| Rect {
            width: area.width.saturating_sub(2),
            ..cell(area)
        };
        let secondary = Style::default().dim();
        if selecting {
            frame.render_widget(
                if controls.findings.marked(c) {
                    "[x]"
                } else {
                    "[ ]"
                },
                cell(mark),
            );
        }
        if active {
            frame
                .buffer_mut()
                .set_style(Rect::new(rows.x, y, w, 1), Style::new().reversed());
            draw_pointer(frame, cell(pointer));
        }
        if data.folded
            && let Some(m) = &data.stack
        {
            let group = if data.stack_pinned {
                "Pinned stack"
            } else {
                "Stack"
            };
            let progress = controls
                .continuation
                .as_ref()
                .filter(|(id, _)| *id == c.id)
                .map_or("Progress unknown", |(_, s)| s);
            let area = Rect::new(number.x, y, rows.right().saturating_sub(number.x), 1);
            clipped(
                frame,
                area,
                Line::raw(format!(
                    "+ {}{group} #{} · {progress} · {} total · {}",
                    m.origin.prefix(),
                    m.number,
                    m.size,
                    safe(&c.project)
                )),
                ascii,
            );
            hits.add(area, Target::Stack(c.id));
            continue;
        }
        let id = format!(
            "{}{}",
            if controls.gitlab { '!' } else { '#' },
            c.number.unwrap_or_default()
        );
        clipped(
            frame,
            Rect {
                width: number.width.saturating_sub(1),
                ..cell(number)
            },
            Line::styled(id, secondary),
            ascii,
        );
        if data.draft {
            frame.render_widget(
                if controls.prefs.show_icons() {
                    "✎"
                } else {
                    "D"
                },
                cell(draft),
            );
        }
        let project = safe(&c.project);
        if show_repo {
            clipped(
                frame,
                spaced(repo),
                Line::styled(project.clone(), secondary),
                ascii,
            );
        }
        let mut spans = vec![];
        if let Some(m) = &data.stack {
            let leader = offset == 0
                || visible[offset - 1].project != c.project
                || visible[offset - 1]
                    .inbox_row
                    .as_ref()
                    .and_then(|row| row.stack.as_ref())
                    .is_none_or(|prev| prev.id != m.id || prev.origin != m.origin);
            if leader {
                let symbol = if data.folded { "+" } else { "-" };
                let label = if data.stack_pinned {
                    "Pinned stack"
                } else {
                    "Stack"
                };
                spans.push(Span::styled(
                    format!("{symbol} {}{label} #{}  ", m.origin.prefix(), m.number),
                    secondary,
                ));
                hits.add(
                    Rect {
                        width: spaced(title).width.min(9),
                        ..cell(title)
                    },
                    Target::Stack(c.id),
                );
            } else {
                let label = if data.stack_pinned {
                    "Pinned stack"
                } else {
                    "Stack"
                };
                spans.push(Span::styled(
                    " ".repeat(format!("- {}{label} #{}  ", m.origin.prefix(), m.number).len()),
                    secondary,
                ));
            }
            spans.push(Span::styled(
                format!("{}/{}  ", m.position, m.size),
                secondary,
            ));
        }
        if let Some(label) = &labels[offset] {
            if agent_width > 0 {
                clipped(
                    frame,
                    spaced(agent),
                    Line::styled(label.clone(), secondary),
                    ascii,
                );
            } else {
                spans.push(Span::styled(format!("{label} · "), secondary));
            }
        }
        if data.show_repo && !show_repo {
            spans.push(Span::styled(format!("{project} "), secondary));
        }
        if !data.badges.is_empty() {
            spans.push(Span::raw(safe(&data.badges)).bold());
        }
        spans.push(Span::raw(safe(&c.title)));
        clipped(frame, spaced(title), Line::from(spans), ascii);
        if detailed {
            clipped(
                frame,
                spaced(author),
                Line::styled(safe(&data.author), secondary),
                ascii,
            );
            frame.render_widget(
                Line::styled(&data.age, secondary).right_aligned(),
                cell(age),
            );
        }
        if c.pinned {
            let marker = if controls.prefs.show_icons() {
                "📌 "
            } else {
                "Pin "
            };
            frame.render_widget(Line::from(marker).right_aligned(), cell(pin));
        }
    }
}

fn repository_list(
    frame: &mut Frame,
    app: &App,
    c: &Controls,
    hits: &mut Hits,
    list: Rect,
    index: usize,
) {
    use crate::picker::owner;
    if list.is_empty() {
        return;
    }
    let w = list.width.min(100);
    let ascii = c.prefs.theme == Theme::Ascii;
    let [search, list] = Layout::vertical([
        Length(u16::from(
            list.height >= 4 || (c.picker.searching && list.height >= 2),
        )),
        Fill(1),
    ])
    .areas(Rect { width: w, ..list });
    let [name, account, count, age] = Layout::horizontal([
        Fill(1),
        Length(if w >= 50 && list.height > 1 {
            (w / 4).min(26)
        } else {
            0
        }),
        Length(if w >= 50 { 13 } else { 0 }),
        Length(if w >= 36 { 9 } else { 0 }),
    ])
    .areas(Rect {
        height: 1,
        ..search
    });
    if search.height > 0 {
        let prompt = if c.picker.searching {
            format!("  / {}_", c.picker.query)
        } else {
            "  [/] Search repositories".into()
        };
        clipped(
            frame,
            Rect {
                width: w.saturating_sub(count.width + age.width),
                ..search
            },
            hotkeys(&prompt),
            ascii,
        );
        hits.add(search, Target::Shortcut(Command::SearchRepositories));
        frame.render_widget(Line::from("Cached PRs  ").right_aligned().dim(), count);
        frame.render_widget(Line::from("Pushed  ").right_aligned().dim(), age);
    }
    if app.changes.is_empty() {
        frame.render_widget(
            if !c.picker.query.is_empty() {
                "  No matching repositories"
            } else if c.refresh_status.is_some() {
                "  Reading repository list…"
            } else if let Some(Err(_)) = c.inbox_read {
                "  Repository list unavailable"
            } else {
                "  No repositories"
            },
            list,
        );
        return;
    }
    enum Row<'a> {
        Space,
        Heading(&'a str, usize, usize),
        Repository(usize),
    }
    let height = usize::from(list.height);
    let mut page_rows = Vec::new();
    let mut start = 0;
    'groups: for group in app.changes.chunk_by(|a, b| {
        c.picker.section(a) == c.picker.section(b)
            && (c.picker.section(a).is_some() || owner(a).eq_ignore_ascii_case(owner(b)))
    }) {
        let first = &group[0];
        let label = c.picker.section(first).unwrap_or_else(|| owner(first));
        let folded = c.picker.collapsed(first).is_some();
        for offset in 0..group.len() {
            let i = start + offset;
            // Keep each heading with a repository. Repeat it on continuation pages.
            let needed = if offset == 0 {
                height.min(if folded { 2 } else { 3 })
            } else {
                1
            };
            if page_rows.len() + needed > height {
                if i > index {
                    break 'groups;
                }
                page_rows.clear();
            }
            if height > 1 && (offset == 0 || page_rows.is_empty()) {
                if height >= 3 || folded {
                    page_rows.push(Row::Space);
                }
                if !folded {
                    page_rows.push(Row::Heading(label, group.len(), i));
                }
            }
            page_rows.push(Row::Repository(i));
        }
        start += group.len();
    }
    for (y, row) in page_rows.into_iter().enumerate() {
        let area = Rect::new(list.x, list.y + y as u16, list.width, 1);
        match row {
            Row::Space => (),
            Row::Repository(i) => {
                let repo = &app.changes[i];
                let active = !c.overlay() && index == i;
                if active {
                    frame.buffer_mut().set_style(area, Style::new().reversed());
                    draw_pointer(frame, area);
                }
                if let Some(n) = c.picker.collapsed(repo) {
                    clipped(
                        frame,
                        Rect {
                            x: area.x + 2,
                            width: area.width.saturating_sub(2),
                            ..area
                        },
                        Line::from(format!(
                            "+ {} ({n})",
                            safe(c.picker.section(repo).unwrap_or_else(|| owner(repo)))
                        ))
                        .bold(),
                        ascii,
                    );
                    hits.add(area, Target::Owner(i));
                    continue;
                }
                let cell = |r: Rect| Rect { y: area.y, ..r };
                let special = c.picker.section(repo).is_some();
                let full = height == 1 || (special && account.width == 0);
                let title = if full {
                    &repo.project
                } else {
                    repo.project
                        .split_once('/')
                        .map_or(repo.project.as_str(), |p| p.1)
                };
                let secondary = Style::default().dim();
                clipped(
                    frame,
                    Rect {
                        x: name.x + 4,
                        width: (if special {
                            name.width
                        } else {
                            name.width + account.width
                        })
                        .saturating_sub(6),
                        ..cell(name)
                    },
                    Line::from(safe(title)),
                    ascii,
                );
                if special && !full {
                    clipped(
                        frame,
                        Rect {
                            width: account.width.saturating_sub(2),
                            ..cell(account)
                        },
                        Line::styled(safe(owner(repo)), secondary),
                        ascii,
                    );
                }
                if let Some(n) = c.picker.counts.get(&repo.id) {
                    frame.render_widget(
                        Line::styled(format!("{n}  "), secondary).right_aligned(),
                        cell(count),
                    );
                }
                if let Some(time) =
                    rednib_core::inbox::timestamp_age(&repo.status, crate::live::now())
                {
                    frame.render_widget(
                        Line::styled(format!("{time}  "), secondary).right_aligned(),
                        cell(age),
                    );
                }
                hits.add(area, Target::List(None, i));
            }
            Row::Heading(label, count, i) => {
                let mut title = Line::from(format!("  {}", safe(label))).dim();
                if c.picker.section(&app.changes[i]).is_none() {
                    title.push_span(format!("  ({count})").not_bold());
                }
                if c.picker.query.is_empty() {
                    hits.add(area, Target::Owner(i))
                }
                clipped(frame, area, title, ascii);
            }
        }
    }
}

fn empty_inbox(c: &Controls) -> &'static str {
    use rednib_infra::github::Failure::*;
    if c.inbox_back == Some("filter") {
        return "No changes match this filter";
    }
    if c.refresh_status.is_some() {
        return "Loading proposed changes…";
    }
    match c.inbox_read {
        Some(Err(Credentials | Rejected | MissingTool)) => {
            "Sign-in required\nCheck your configured credentials and retry."
        }
        Some(Err(Denied | Mismatch)) => {
            "Access unavailable\nCheck the connected account and repository permissions."
        }
        Some(Err(Offline)) => "Offline\nCheck connectivity and retry.",
        Some(Err(Limited)) => "Rate limit reached\nRetry when the host allows more requests.",
        Some(Err(Invalid)) => {
            "Inbox unavailable\nThe latest read was incomplete. Retry to refresh."
        }
        None if c.connected_inbox => "Waiting for inbox data",
        None => "Choose Connect GitHub account in Commands or open a local review.",
        Some(Ok(())) => "No proposed changes",
    }
}

fn inbox(
    frame: &mut Frame,
    app: &App,
    area: Rect,
    hits: &mut Hits,
    controls: &mut Controls,
) -> Rect {
    if controls.inbox_label == "Repositories" {
        repository_list(
            frame,
            app,
            controls,
            hits,
            area,
            app.state.index(&app.changes).unwrap_or_default(),
        );
        return area;
    }
    if controls.preview_id != app.state.selected {
        controls.preview_id = app.state.selected;
        controls.preview_offset = 0;
    }
    let Some(index) = app.state.index(&app.changes) else {
        frame.render_widget(
            Paragraph::new(empty_inbox(controls)).wrap(Wrap { trim: false }),
            area,
        );
        return area;
    };
    let list = if app.state.preview_hidden || controls.zoom || area.height < 5 {
        area
    } else {
        let (layout, border) = if area.width >= 96 {
            (
                Layout::horizontal([Percentage(controls.prefs.inbox.clamp(25, 75)), Fill(1)]),
                Borders::LEFT,
            )
        } else {
            (
                Layout::vertical([Percentage(controls.prefs.inbox.clamp(25, 75)), Fill(1)]),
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
        let block = pane_divider(border, controls.prefs.theme).padding(Padding::horizontal(1));
        let inner = block.inner(preview);
        hits.add(inner, Target::Preview);
        let c = &app.changes[index];
        let mut lines = if let Some(meta) = &c.inbox_row {
            vec![
                Line::from(safe(&meta.reason)).italic(),
                Line::from(safe(&c.title)).bold(),
            ]
        } else {
            vec![
                Line::from(c.number.map_or_else(
                    || safe(&c.project),
                    |n| format!("{}  #{n}", safe(&c.project)),
                ))
                .bold(),
                Line::from(safe(&c.status)).italic(),
            ]
        };
        if !c.description.trim().is_empty() {
            lines.push(Line::default());
            lines.extend(description_lines(&c.description));
        }
        if let Some(meta) = &c.inbox_row {
            if !meta.activity.is_empty() || !meta.branches.is_empty() {
                lines.push(Line::default());
            }
            for text in [&meta.activity, &meta.branches]
                .into_iter()
                .filter(|s| !s.is_empty())
            {
                lines.push(Line::from(safe(text)));
            }
        } else {
            lines.push(Line::default());
            lines.push(Line::from(format!("+ {}", safe(&c.excerpt))));
        }
        if let Some(summary) = &controls.stack_preview {
            if c.inbox_row.as_ref().is_some_and(|r| r.folded) {
                lines.clear();
            }
            lines.push(Line::default());
            lines.extend(summary.lines().map(|line| Line::from(safe(line))));
        }
        let text = Paragraph::new(lines).wrap(Wrap { trim: false });
        if controls.preview_offset > 0 {
            let last = text
                .line_count(inner.width)
                .saturating_sub(inner.height.into());
            controls.preview_offset = controls
                .preview_offset
                .min(u16::try_from(last).unwrap_or(u16::MAX));
        }
        frame.render_widget(block, preview);
        frame.render_widget(text.scroll((controls.preview_offset, 0)), inner);
        list
    };
    if let Some(meta) = &app.changes[index].inbox_row {
        pull_list(frame, app, controls, hits, list, index, meta);
        return list;
    }
    let first = page(index, list.height);
    hits.add(list, Target::List(None, first));
    let workspace = controls.storage.as_deref().unwrap_or("default");
    let selecting = !controls.findings.marks.is_empty();
    for (y, c) in app
        .changes
        .iter()
        .skip(first)
        .take(list.height.into())
        .enumerate()
    {
        let mut marker = if let Some(label) = controls.findings.waiting_label(workspace, c) {
            label
        } else {
            controls
                .findings
                .overview(workspace, c)
                .map_or_else(String::new, |o| o.indicator())
        };
        if c.pinned {
            marker.push_str(if controls.prefs.show_icons() {
                " 📌"
            } else {
                " Pin"
            });
        }
        marked_row(
            frame,
            list,
            y,
            &if c.files.is_empty() {
                c.title.clone()
            } else {
                let mark = if !selecting {
                    ""
                } else if controls.findings.marked(c) {
                    "[x] "
                } else {
                    "[ ] "
                };
                format!("{mark}#{}  {}", c.id, c.title)
            },
            !controls.overlay() && index == first + y,
            marker.dim(),
        );
    }
    list
}

fn reader(
    frame: &mut Frame,
    area: Rect,
    text: Paragraph,
    cursor: &mut crate::controls::Reader,
    hits: &mut Hits,
    focused: bool,
) {
    if area.is_empty() {
        return;
    }
    let content = Rect {
        x: area.x + 2,
        width: area.width.saturating_sub(3),
        ..area
    };
    let text = text.wrap(Wrap { trim: false });
    cursor.last =
        u16::try_from(text.line_count(content.width).saturating_sub(1)).unwrap_or(u16::MAX);
    cursor.row = cursor.row.min(cursor.last);
    let first = (page(cursor.row.into(), area.height) as u16)
        .min(cursor.last.saturating_sub(area.height - 1));
    frame.render_widget(text.scroll((first, 0)), content);
    if !focused {
        return;
    }
    let active = Rect::new(area.x, area.y + (cursor.row - first), area.width, 1);
    draw_pointer(frame, active);
    frame
        .buffer_mut()
        .set_style(active, Style::new().reversed());
    hits.add(area, Target::Text(first));
}

#[derive(Clone, Copy)]
struct Gutter {
    markers_only: bool,
    signs: bool,
    digits: usize,
    side: Option<rednib_core::source::Side>,
}
impl Gutter {
    fn width(self) -> u16 {
        // Pointer, one or two number columns, change marker and spaces.
        let columns = if self.side.is_some() { 1 } else { 2 };
        self.tag_width() + (columns * (self.digits + 1)) as u16 + if self.signs { 2 } else { 0 }
    }
    fn tag_width(self) -> u16 {
        if self.markers_only { 5 } else { 3 }
    }
    fn label(self, line: &rednib_core::source::SourceLine, continuation: u16) -> String {
        if continuation > 0 {
            return format!("{:>width$}", ": ", width = usize::from(self.width()));
        }
        let digits = self.digits;
        let number = |v: Option<usize>| v.map(|n| n.to_string()).unwrap_or_default();
        let tag = " ".repeat(self.tag_width().into());
        let mut label = match self.side {
            Some(side) => format!("{tag}{:>digits$} ", number(line.number(side))),
            None => format!(
                "{tag}{:>digits$} {:>digits$} ",
                number(line.before),
                number(line.after)
            ),
        };
        if self.signs {
            label.push(line.marker());
            label.push(' ');
        }
        label
    }
}

fn code_line(
    frame: &mut Frame,
    area: Rect,
    file: &rednib_core::Diff,
    (index, continuation): (usize, u16),
    gutter: Gutter,
    view: &Review,
    highlight: Option<Theme>,
) {
    let line = &file.lines[index];
    let marker = line.marker();
    let color = match marker {
        '+' => Color::Green,
        '-' => Color::Red,
        _ => Color::DarkGray,
    };
    let [prefix, body] = Layout::horizontal([Length(gutter.width()), Fill(1)]).areas(area);
    frame.render_widget(
        Span::styled(gutter.label(line, continuation), Style::new().fg(color)),
        prefix,
    );
    let text = source_text(&line.text);
    let mut spans = Vec::new();
    let other = line.peer.map(|p| source_text(&file.lines[p].text));
    let common = other.as_ref().map(|o| {
        text.chars()
            .zip(o.chars())
            .take_while(|(a, b)| a == b)
            .map(|(a, _)| a.len_utf8())
            .sum::<usize>()
    });
    if let Some(n) = common.filter(|_| !view.options.plain_words) {
        spans.push(Span::raw(&text[..n]));
        spans.push(Span::raw(&text[n..]).underlined());
    } else if text.len() < 4096
        && [".rs", ".ts", ".js", ".py", ".go"]
            .iter()
            .any(|ext| file.path.ends_with(ext))
    {
        for token in text.split_inclusive(char::is_whitespace) {
            spans.push(match token.trim() {
                "fn" | "let" | "mut" | "pub" | "async" | "if" | "else" | "return" | "def"
                | "func" | "const" | "struct" | "class" | "impl" | "use" | "match" => {
                    Span::raw(token).cyan()
                }
                _ => Span::raw(token),
            });
        }
    } else {
        spans.push(Span::raw(&text));
    }
    frame.render_widget(
        if view.options.wrap {
            Paragraph::new(Line::from(spans))
                .wrap(Wrap { trim: false })
                .scroll((continuation, 0))
        } else {
            Paragraph::new(Line::from(spans)).scroll((0, view.horizontal))
        },
        body,
    );
    if let Some(theme) = highlight {
        let style = match theme {
            Theme::Mono | Theme::Ascii => Style::new().reversed(),
            Theme::Light => Style::new().bg(Color::Rgb(226, 230, 235)),
            _ => Style::new().bg(Color::Rgb(66, 66, 66)),
        };
        frame.buffer_mut().set_style(area, style);
        if continuation == 0 {
            frame.buffer_mut().set_style(
                Rect {
                    x: prefix.x + gutter.tag_width(),
                    width: prefix.width.saturating_sub(gutter.tag_width()),
                    ..prefix
                },
                Style::new().bg(color).fg(Color::Black),
            );
        }
        let tag = area.inner(ratatui::layout::Margin::new(1, 0));
        if index == view.line && continuation == 0 {
            draw_pointer(frame, tag)
        } else if index != view.line {
            let marker = if theme == Theme::Ascii { "|" } else { "┃" };
            frame.render_widget(marker.fg(ACCENT), tag);
        }
    }
}
fn source_text(text: &str) -> String {
    let mut out = String::new();
    for ch in text.chars() {
        match ch {
            '\t' => out.push_str("    "),
            c if c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}') => {
                out.extend(c.escape_default())
            }
            c => out.push(c),
        }
    }
    out
}

// Follow the draft's placement without changing the browsing position on close.
fn editing_view(c: &Controls, change: &rednib_core::Change, view: &Review) -> Option<Review> {
    let editor = c.local.editor.as_ref()?;
    let location = editor.item.location();
    if editor.expanded || location.last == 0 || c.board.visible {
        return None;
    }
    let file = change.files.get(view.open)?;
    let mut target = view.clone();
    target.side = location.side;
    target.line = file
        .lines
        .iter()
        .position(|line| line.number(location.side) == Some(location.last))?;
    target.origin = None;
    let anchor = target.anchor(change)?;
    if anchor.path != location.path || anchor.revision != location.revision.as_deref() {
        return None;
    }
    target.focus = Pane::Code;
    let aligned = file.lines[target.line].aligned;
    target
        .folds
        .retain(|f| !(f.start..=f.end).contains(&aligned));
    if location.first != location.last {
        target.origin = file
            .lines
            .iter()
            .position(|line| line.number(location.side) == Some(location.first));
    }
    Some(target)
}

fn path_suffix(path: &str, width: usize, ascii: bool) -> String {
    let span = Span::raw(path);
    let mut remaining = span.width();
    if remaining <= width {
        return path.into();
    }
    if width == 0 {
        return String::new();
    }
    let mut tail = path;
    for grapheme in span.styled_graphemes(Style::default()) {
        remaining = remaining.saturating_sub(Span::raw(grapheme.symbol).width());
        tail = &tail[grapheme.symbol.len()..];
        if remaining < width {
            break;
        }
    }
    // Prefer complete trailing directories over a fragment of their parent.
    if let Some(slash) = tail.trim_end_matches('/').find('/') {
        tail = &tail[slash..];
    }
    format!("{}{tail}", if ascii { "~" } else { "…" })
}

fn file_label(
    change: &rednib_core::Change,
    view: &Review,
    i: usize,
    width: u16,
    ascii: bool,
) -> String {
    let path = &change.files[i].path;
    let mut prefix = String::new();
    if view.focus == Pane::Files && i == view.open {
        prefix.push_str("Open ");
    }
    let mut previous = None;
    let mut name = safe(path);
    if !view.options.no_renames && change.tree_revision.is_none() {
        if let Some(dir) = view.tree.collapsed_parent(path) {
            prefix.push_str("+ ");
            name = format!("{}/", safe(dir));
        } else if let Some(f) = change.comparison.as_ref().and_then(|d| d.files.get(i)) {
            prefix.push(f.status.chars().next().unwrap_or('?').to_ascii_uppercase());
            prefix.push(' ');
            previous = f.previous_filename.as_deref();
        }
    }
    let room = usize::from(width).saturating_sub(Span::raw(&prefix).width());
    let name_width = Span::raw(&name).width();
    if name_width > room {
        return format!("{prefix}{}", path_suffix(&name, room, ascii));
    }
    prefix.push_str(&name);
    if let Some(old) = previous {
        let from = format!(" <- {}", safe(old));
        if Span::raw(&from).width() <= room - name_width {
            prefix.push_str(&from);
        }
    }
    prefix
}

fn review(
    frame: &mut Frame,
    app: &App,
    area: Rect,
    view: &Review,
    hits: &mut Hits,
    c: &mut Controls,
    inline: &mut Option<Rect>,
) -> Rect {
    let Some(change) = app.state.index(&app.changes).map(|i| &app.changes[i]) else {
        return area;
    };
    let editing = editing_view(c, change, view);
    let view = editing.as_ref().unwrap_or(view);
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
            lines.push(Line::from("Diff details"));
            let focused = !c.overlay();
            reader(
                frame,
                area,
                Paragraph::new(lines),
                &mut c.details,
                hits,
                focused,
            );
        } else {
            frame.render_widget("No changed files", area);
        }
        return area;
    };
    let minimum = if view.split { 76 } else { 32 };
    let report = c
        .findings
        .visible(c.storage.as_deref().unwrap_or("default"), change)
        .filter(|_| c.explorer.preview.is_none());
    let (tree, code) = if area.width >= 96 && !c.zoom && !c.prefs.collapsed {
        let limit = if area.width < 120 {
            18
        } else {
            area.width - minimum
        };
        let compact = c.prefs.files.clamp(14, limit);
        let width = if view.focus == Pane::Files {
            let expanded = (area.width.saturating_mul(45) / 100)
                .clamp(36, 72)
                .max(compact);
            c.focused_files
                .unwrap_or(expanded)
                .clamp(14, area.width - if view.split { 48 } else { 28 })
        } else {
            compact
        };
        let [tree, divider, code] =
            Layout::horizontal([Length(width), Length(1), Fill(1)]).areas(area);
        frame.render_widget(pane_divider(Borders::LEFT, c.prefs.theme), divider);
        hits.add(divider, Target::Divider(area, false));
        (tree, code)
    } else if view.focus == Pane::Files {
        (area, Rect::default())
    } else {
        (Rect::default(), area)
    };
    if !tree.is_empty() {
        let mut tree = tree;
        if let Some(member) = crate::controls::membership(app)
            && tree.height >= 5
        {
            let mut line = |text: String, command: Command| {
                let rect = Rect { height: 1, ..tree };
                clipped(frame, rect, Line::from(text), c.prefs.theme == Theme::Ascii);
                hits.add(rect, Target::Shortcut(command));
                tree.y += 1;
                tree.height -= 1;
            };
            line(
                format!(
                    " {} {}Stack #{}",
                    if c.stack_expanded { "-" } else { "+" },
                    member.origin.prefix(),
                    member.number
                ),
                Command::Stack,
            );
            if c.stack_expanded {
                for next in [false, true] {
                    if let Some(row) = crate::controls::neighbor(app, next) {
                        let command = Command::StackStep(next);
                        let binding = c.binding(app, command);
                        line(
                            format!(
                                " {} #{}  {}",
                                binding.keys.first().map_or("", String::as_str),
                                row.number.unwrap_or_default(),
                                safe(&row.title)
                            ),
                            command,
                        );
                    }
                }
            }
        }
        c.rendered_files = tree.width;
        let patches = change.comparison.as_ref().filter(|_| {
            tree.width >= 40 && change.tree_revision.is_none() && !view.options.no_renames
        });
        let field = patches.map_or(0, |diff| {
            diff.files
                .iter()
                .flat_map(|p| [p.additions, p.deletions])
                .flatten()
                .max()
                .unwrap_or(0)
                .checked_ilog10()
                .unwrap_or(0) as u16
                + 2
        });
        let patches = patches.filter(|_| tree.width >= field * 2 + 30);
        let rows = view.tree.visible(change);
        let activity = annotations::activity(
            c.local
                .active
                .as_ref()
                .filter(|_| c.explorer.preview.is_none() && change.tree_revision.is_none())
                .map(|s| &s.work),
            report
                .into_iter()
                .flat_map(|r| r.findings.iter().map(|f| f.path.as_str())),
        );
        let first = page(
            rows.iter()
                .position(|i| *i == view.highlighted)
                .unwrap_or(0),
            tree.height,
        );
        hits.add(tree, Target::List(Some(Pane::Files), first));
        for (pos, &i) in rows.iter().enumerate().skip(first).take(tree.height.into()) {
            let progress = if c.explorer.preview.is_some() {
                c.explorer.prior_progress.as_ref()
            } else {
                c.local
                    .active
                    .as_ref()
                    .filter(|_| change.tree_revision.is_none())
                    .map(|s| &s.work.progress)
            };
            use rednib_core::session::FileProgress::*;
            let status = progress.map(|p| p.status(&files[i])).unwrap_or_default();
            let marker = match (status, c.prefs.show_icons()) {
                (Unreviewed, _) => Span::default(),
                (Reviewed, true) => "✓".green().bold(),
                (Partial, true) => "◐".yellow().bold(),
                (Reviewed, false) => Span::raw("[x]"),
                (Partial, false) => Span::raw("[-]"),
            };
            let expanded = view.tree.collapsed_parent(&files[i].path).is_none();
            let badges = activity
                .get(files[i].path.as_str())
                .filter(|_| expanded)
                .map(|a| a.badges())
                .unwrap_or_default();
            let badge_width = badges.width() as u16;
            let show_counts = patches
                .and_then(|d| d.files.get(i))
                .filter(|_| expanded && tree.width >= field * 2 + 22 + badge_width);
            let reserved = if show_counts.is_some() {
                field * 2 + 6
            } else if status == Unreviewed {
                0
            } else {
                marker.width() as u16 + 1
            };
            marked_row(
                frame,
                tree,
                pos - first,
                &file_label(
                    change,
                    view,
                    i,
                    tree.width.saturating_sub(3 + reserved + badge_width),
                    c.prefs.theme == Theme::Ascii,
                ),
                !c.overlay() && view.focus == Pane::Files && i == view.highlighted,
                marker,
            );
            if badge_width > 0 {
                let width = badge_width.min(tree.width.saturating_sub(reserved + 5));
                frame.render_widget(
                    badges,
                    Rect::new(
                        tree.right().saturating_sub(reserved + width + 1),
                        tree.y + (pos - first) as u16,
                        width,
                        1,
                    ),
                );
            }
            if let Some(p) = show_counts {
                let y = tree.y + (pos - first) as u16;
                let end = tree.right() - 5;
                for (x, n, sign, color) in [
                    (end - 2 * field - 1, p.additions, '+', Color::Green),
                    (end - field, p.deletions, '-', Color::Red),
                ] {
                    let count = n.map_or_else(|| format!("{sign}?"), |n| format!("{sign}{n}"));
                    frame.render_widget(
                        Line::from(count).right_aligned().fg(color),
                        Rect::new(x, y, field, 1),
                    );
                }
            }
        }
    }
    if code.is_empty() {
        return tree;
    }
    let [name, lines] = Layout::vertical([Length(1), Fill(1)]).areas(code);
    let title = if let Some(a) = view.anchor(change) {
        format!(
            "  {} / {:?} {}-{} {}",
            safe(a.path),
            a.side,
            a.first,
            a.last,
            a.revision.map_or("", |id| &id[..8])
        )
    } else {
        format!("  {}", safe(&file.path))
    };
    let mut end = name.right();
    let title_start = if view.split {
        name.x + name.width / 2 + 1
    } else {
        name.x
    };
    if view.focus == Pane::Code
        && !c.overlay()
        && !file.lines.is_empty()
        && c.explorer.preview.is_none()
    {
        if !view.options.wrap
            && file.lines.get(view.line).is_some_and(|line| {
                view.horizontal > 0
                    || Span::raw(source_text(&line.text)).width()
                        > usize::from(end.saturating_sub(title_start).saturating_sub(12))
            })
        {
            let hint = if view.horizontal > 0 {
                " < Wrap "
            } else {
                " Wrap > "
            };
            let width = hint.len() as u16;
            if end.saturating_sub(title_start) >= width + 8 {
                end -= width;
                let rect = Rect::new(end, name.y, width, name.height);
                frame.render_widget(hint.fg(ACCENT), rect);
                hits.add(rect, Target::Shortcut(Command::Explore("wrap")));
            }
        }
        for (action, label) in [
            ("instruction", "Ask AI"),
            ("note", "Note"),
            ("comment", "Comment"),
        ] {
            let command = Command::Explore(action);
            let binding = c.binding(app, command);
            if let Some(key) = binding.keys.first() {
                let hint = format!(" [{key}] {label} ");
                let width = hint.len() as u16;
                if end.saturating_sub(title_start) >= width + 8 {
                    end -= width;
                    let rect = Rect::new(end, name.y, width, name.height);
                    frame.render_widget(hotkeys(&hint), rect);
                    hits.add(rect, Target::Shortcut(command));
                }
            }
        }
    }
    frame.render_widget(
        Line::from(title).bold(),
        Rect {
            width: end - name.x,
            ..name
        },
    );
    if file.lines.is_empty() {
        let note = if change.tree_revision.is_some() {
            "Select a file and press Enter / empty or unloaded".into()
        } else {
            change
                .comparison
                .as_ref()
                .and_then(|d| d.files.get(view.open))
                .map_or_else(|| "Diff unavailable".into(), |p| p.metadata())
        };
        frame.render_widget(
            Paragraph::new(safe(&note)).wrap(Wrap { trim: false }),
            lines,
        );
    }
    use rednib_core::source::Side::*;
    let Some(current) = file.lines.get(view.line) else {
        return if view.focus == Pane::Files {
            tree
        } else {
            code
        };
    };
    let selected = current.side(view.side);
    let mut columns = vec![(code, selected)];
    if view.split {
        let [before, divider, after] =
            Layout::horizontal([Fill(1), Length(1), Fill(1)]).areas(code);
        frame.render_widget(pane_divider(Borders::LEFT, c.prefs.theme), divider);
        columns = vec![(before, Before), (after, After)];
    }
    let mut labels = view.options.labels();
    if view.options.hidden(file, view.line) {
        labels.push_str(" (cursor retained)")
    }
    let pane_width = columns
        .iter()
        .map(|(r, _)| r.width)
        .min()
        .unwrap_or_default();
    let mut before = None;
    let mut after = None;
    let mut rows = vec![[None; 2]; file.lines.len()];
    for (i, l) in file.lines.iter().enumerate() {
        before = before.max(l.before);
        after = after.max(l.after);
        if let Some(fold) = view.fold_at(l.aligned) {
            if l.aligned == fold.start && l.peer.is_none_or(|peer| peer > i) {
                rows[if view.split { l.aligned } else { i }] = [Some(i); 2];
            }
            continue;
        }
        if view.options.hidden(file, i) && i != view.line {
            continue;
        }
        if view.split {
            if l.before.is_some() {
                rows[l.aligned][0] = Some(i)
            }
            if l.after.is_some() {
                rows[l.aligned][1] = Some(i)
            }
        } else {
            rows[i][0] = Some(i)
        }
    }
    let digits = before.max(after).unwrap_or(1).max(1).ilog10() as usize + 1;
    let mode = c.prefs.annotation_hints;
    let markers_only = mode == rednib_infra::settings::AnnotationHints::MarkersOnly;
    let gutter = |side| Gutter {
        markers_only,
        signs: c.prefs.diff_signs || c.plain || matches!(c.prefs.theme, Theme::Mono | Theme::Ascii),
        digits,
        side: match (before, after) {
            _ if view.split => Some(side),
            (None, _) => Some(After),
            (_, None) => Some(Before),
            _ => None,
        },
    };
    let width = pane_width.saturating_sub(gutter(selected).width());
    // Only measure wrapping near the cursor. A source row always occupies
    // at least one terminal row, even when the other side is empty.
    rows.retain(|pair| *pair != [None, None]);
    let center = rows
        .iter()
        .position(|pair| {
            pair.contains(&Some(view.line))
                || pair[0]
                    .and_then(|i| view.fold_at(file.lines[i].aligned))
                    .is_some_and(|f| (f.start..=f.end).contains(&current.aligned))
        })
        .unwrap_or_default();
    let height = usize::from(lines.height.max(1));
    let start = page(center, lines.height).saturating_sub(height);
    let mut visual = vec![];
    let opened = c.local.groups.as_ref().filter(|g| !g.all);
    let mut groups = if !markers_only
        && c.local.editor.is_none()
        && c.local.groups.is_none()
        && view.focus == Pane::Code
        && !c.local.reading
        && c.explorer.preview.is_none()
        && lines.height > 2
        && view.fold_at(current.aligned).is_none()
    {
        c.inline_groups(change, view)
    } else {
        None
    };
    let work = c.local.active.as_ref().map(|s| &s.work);
    let empty = Default::default();
    let saved = work.unwrap_or(&empty);
    let mut hints = Vec::new();
    let findings = report
        .filter(|_| lines.height > 2)
        .map_or(&[][..], |report| report.findings.as_slice());
    let mut cursor = 0;
    let mut cursor_end = 0;
    for pair in rows.into_iter().skip(start).take(height * 3) {
        if let Some(i) = pair[0]
            && let Some(fold) = view.fold_at(file.lines[i].aligned)
        {
            if (fold.start..=fold.end).contains(&current.aligned) {
                cursor = visual.len()
            }
            visual.push((pair, 0, [None; 2]));
            continue;
        }
        if pair.contains(&Some(view.line)) {
            cursor = visual.len()
        }
        let height = if view.options.wrap {
            pair.iter()
                .flatten()
                .map(|&i| {
                    Paragraph::new(source_text(&file.lines[i].text))
                        .wrap(Wrap { trim: false })
                        .line_count(width)
                })
                .max()
                .unwrap_or(1)
                .clamp(1, 65535)
        } else {
            1
        };
        for n in 0..height {
            visual.push((pair, n as u16, [None; 2]))
        }
        if markers_only
            || c.local.reading
            || c.explorer.preview.is_some()
            || lines.height <= 2
            || (groups.is_none()
                && findings.is_empty()
                && saved.items.is_empty()
                && saved.unfinished.is_empty())
        {
            continue;
        }
        let mut summaries = [Vec::new(), Vec::new()];
        for side in [Before, After] {
            let col = usize::from(view.split && side == After);
            let Some(i) = pair[col] else { continue };
            if file.lines[i].number(side).is_none() {
                continue;
            }
            let current_line = i == view.line && side == selected;
            if current_line && (opened.is_some() || editing.is_some()) {
                continue;
            }
            let focused = current_line && groups.is_some();
            let group = if focused {
                groups.take()
            } else {
                view.line_anchor(change, i, side)
                    .and_then(|a| crate::groups::Groups::ending_at(saved, a, &file.path, findings))
            };
            if let Some(g) = group {
                let index = hints.len();
                let rows = g.hints(mode, usize::from(lines.height));
                summaries[col].extend(
                    rows.into_iter()
                        .enumerate()
                        .map(|(n, row)| (index, row, n == 0)),
                );
                hints.push(((!focused).then_some((i, side)), g));
            }
        }
        for n in 0..summaries[0].len().max(summaries[1].len()) {
            visual.push((
                [None; 2],
                0,
                [summaries[0].get(n).copied(), summaries[1].get(n).copied()],
            ));
        }
        if pair.contains(&Some(view.line)) {
            cursor_end = visual.len();
        }
    }
    let mut first = page(cursor, lines.height).max(cursor_end.saturating_sub(height).min(cursor));
    let active_range = opened
        .and_then(|g| g.finding())
        .map(|f| f.first..=f.last)
        .or_else(|| {
            opened
                .zip(work)
                .map(|(g, w)| g.item(w, g.active()).1.location())
                .filter(|loc| loc.first > 0 && loc.side == selected)
                .map(|loc| loc.first..=loc.last)
        })
        .or_else(|| {
            view.origin?;
            let anchor = view.anchor(change)?;
            Some(anchor.first..=anchor.last)
        });
    let reserved = if editing.is_some() && lines.height >= 4 {
        7
    } else if c.board.anchor_open() {
        12
    } else if let Some(g) = opened
        && lines.height >= 5
    {
        annotations::height(g, saved, pane_width)
    } else {
        0
    }
    .min(lines.height.saturating_sub(1));
    if reserved > 0
        && let Some((pane, _)) = columns.iter().find(|(_, side)| *side == selected)
    {
        let after = cursor
            + visual[cursor..]
                .iter()
                .take_while(|(pair, _, _)| pair.contains(&Some(view.line)))
                .count();
        // Reserve matching rows on both sides, but draw only in the annotated pane.
        first = first.max(after.saturating_sub(usize::from(lines.height - reserved)));
        let slot = Rect::new(
            pane.x,
            lines.y + (after - first) as u16,
            pane.width,
            reserved,
        );
        *inline = Some(slot);
        visual.splice(
            after..after,
            std::iter::repeat_n(([None, None], 0, [None; 2]), usize::from(reserved)),
        );
    }
    let mut focused = tree;
    for (col, (area, side)) in columns.into_iter().enumerate() {
        let [header, body] = Layout::vertical([Length(1), Fill(1)]).areas(area);
        if view.split || !labels.is_empty() {
            let header = Rect {
                width: header.width.min(end.saturating_sub(header.x)),
                ..header
            };
            frame.render_widget(ratatui::widgets::Clear, header);
            let mut text = format!("  {side:?}");
            if !labels.is_empty() {
                text.push(' ');
                text.push_str(&labels);
            }
            let path = safe(&file.path);
            if !view.split
                || col == 0
                || (text.len() + 3 + Span::raw(&path).width()) <= usize::from(header.width)
            {
                text.push_str(" / ");
                text.push_str(&path);
            }
            frame.render_widget(Line::from(text).bold(), header);
        }
        if view.focus == Pane::Code && side == selected {
            focused = area
        }
        for (y, (pair, n, summary)) in visual
            .iter()
            .skip(first)
            .take(body.height.into())
            .enumerate()
        {
            if let Some((index, row, first)) = summary[col] {
                let (source, g) = &hints[index];
                let slot = Rect::new(body.x, body.y + y as u16, body.width, 1);
                annotations::summary(
                    frame,
                    slot,
                    hits,
                    annotations::Hint {
                        open: c.binding(app, Command::Review(Action::Open)).keys.first(),
                        groups: g,
                        row,
                        first,
                        source: *source,
                    },
                    saved,
                    c.prefs.theme,
                );
                continue;
            }
            let Some(i) = pair[col] else { continue };
            if let Some(fold) = view.fold_at(file.lines[i].aligned) {
                let target = Rect::new(body.x, body.y + y as u16, body.width, 1);
                hits.add(target, Target::Reveal(fold.start));
                row(
                    frame,
                    target,
                    0,
                    &fold.label,
                    !c.overlay()
                        && side == selected
                        && view.focus == Pane::Code
                        && (fold.start..=fold.end).contains(&current.aligned),
                );
                continue;
            }
            if *n > 0
                && usize::from(*n)
                    >= Paragraph::new(source_text(&file.lines[i].text))
                        .wrap(Wrap { trim: false })
                        .line_count(width)
            {
                continue;
            }
            let rect = Rect::new(body.x, body.y + y as u16, body.width, 1);
            hits.add(rect, Target::Source(i, file.lines[i].side(side)));
            let highlighted = (!c.overlay() || inline.is_some())
                && view.focus == Pane::Code
                && side == selected
                && (i == view.line
                    || active_range.as_ref().is_some_and(|range| {
                        file.lines[i]
                            .number(selected)
                            .is_some_and(|number| range.contains(&number))
                    }));
            let theme = if c.plain && c.prefs.theme != Theme::Ascii {
                Theme::Mono
            } else {
                c.prefs.theme
            };
            code_line(
                frame,
                rect,
                file,
                (i, *n),
                gutter(side),
                view,
                highlighted.then_some(theme),
            );
            if *n == 0
                && (!highlighted || markers_only)
                && rect.width >= gutter(side).tag_width()
                && c.explorer.preview.is_none()
                && !c.local.reading
            {
                let marker = |preferred| {
                    let anchor = view.line_anchor(change, i, preferred)?;
                    let local = annotations::marker(saved, &anchor);
                    let finding = findings.iter().any(|f| {
                        f.path == file.path
                            && f.side == anchor.side
                            && f.first <= anchor.last
                            && f.last >= anchor.first
                    });
                    let color = match (local, finding) {
                        (Some(_), true) => ACCENT,
                        (None, true) => Color::Magenta,
                        (Some(color), false) => color,
                        _ => return None,
                    };
                    Some((anchor.side, color))
                };
                let mut mark = marker(side);
                if mark.is_none()
                    && !view.split
                    && file.lines[i].before.is_some()
                    && file.lines[i].after.is_some()
                {
                    mark = marker(if side == After { Before } else { After });
                }
                if let Some((marked_side, color)) = mark {
                    let cell = Rect {
                        x: rect.x + gutter(side).tag_width() - 2,
                        width: 1,
                        ..rect
                    };
                    let symbol = if c.prefs.show_icons() && theme != Theme::Ascii {
                        "●"
                    } else {
                        "*"
                    };
                    frame.render_widget(symbol.fg(color).bold(), cell);
                    hits.add(cell, Target::Source(i, marked_side));
                }
            }
        }
    }
    focused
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

fn input_line(frame: &mut Frame, area: Rect, prefix: &str, value: &str) {
    let [label, input] = Layout::horizontal([Length(prefix.len() as u16), Fill(1)]).areas(area);
    frame.render_widget(prefix, label);
    let line = Line::from(safe(value));
    if line.width() > usize::from(input.width) {
        frame.render_widget(line.right_aligned(), input);
    } else {
        frame.render_widget(line, input);
    }
}

fn palette_area(screen: Rect) -> Rect {
    screen.centered(
        Max(76),
        Max(19.min(screen.height.saturating_sub(2).max(10))),
    )
}

fn palette(frame: &mut Frame, app: &App, controls: &mut Controls, hits: &mut Hits) {
    controls.sync_palette(app);
    let Some(dialog) = &controls.dialog else {
        return;
    };
    let area = palette_area(frame.area());
    let theme = controls.prefs.theme;
    let accent = ACCENT;
    let block = rule(Borders::ALL, theme)
        .padding(Padding::horizontal(1))
        .title(if dialog.help { " Help " } else { " Commands " });
    let inner = block.inner(area);
    clear_overlay(frame, area);
    frame.render_widget(block, area);
    let [query, separator, heading, rows, divider, detail, hints] = Layout::vertical([
        Length(1),
        Length(u16::from(inner.height >= 9)),
        Length(1),
        Fill(1),
        Length(u16::from(inner.height >= 8)),
        Length(if inner.height >= 9 { 2 } else { 1 }),
        Length(1),
    ])
    .areas(inner);
    let category = dialog.category.unwrap_or(if inner.width >= 52 {
        "All categories"
    } else {
        "All"
    });
    let filter = format!("[Tab] {category}");
    let [search, filter_area] =
        Layout::horizontal([Fill(1), Length(filter.len() as u16)]).areas(query);
    frame.render_widget(
        Line::from(vec![
            Span::raw("[Tab]").fg(accent),
            Span::raw(format!(" {category}")),
        ]),
        filter_area,
    );
    if dialog.query.is_empty() {
        frame.render_widget(
            if search.width >= 32 {
                "Search by command or shortcut"
            } else {
                "Search..."
            }
            .dim(),
            search,
        );
    } else {
        input_line(frame, search, "Search: ", &dialog.query);
    }
    for rect in [separator, divider] {
        frame.render_widget(pane_divider(Borders::TOP, theme), rect);
    }
    let keys_width = match inner.width {
        0..24 => 0,
        24..36 => 9,
        36..52 => 13,
        _ => 20,
    };
    let category_width = if inner.width >= 62 && dialog.category.is_none() {
        13
    } else {
        0
    };
    let [pointer, names, _, keys, group] = Layout::horizontal([
        Length(2),
        Fill(1),
        Length(1),
        Length(keys_width),
        Length(category_width),
    ])
    .areas(heading);
    frame.render_widget("Command".bold().underlined(), names);
    frame.render_widget("Shortcut".bold().underlined(), keys);
    frame.render_widget("Category".bold().underlined(), group);
    let first = page(dialog.selected, rows.height);
    hits.clear();
    hits.add(filter_area, Target::Category);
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
        let y = rows.y + (i - first) as u16;
        let active = i == dialog.selected;
        if i == first || results[i - 1].category() != b.category() {
            frame.render_widget(b.category().dim(), Rect { y, ..group });
        }
        let disabled = b.disabled(app, controls).is_some();
        let label = b.display_label(controls);
        let mut style = Style::new();
        if disabled {
            style = style.dim();
        }
        if active {
            style = style.reversed();
        }
        frame
            .buffer_mut()
            .set_style(Rect::new(rows.x, y, rows.width, 1), style);
        if active {
            draw_pointer(frame, Rect { y, ..pointer });
        }
        let ellipsis = if theme == Theme::Ascii { "~" } else { "…" };
        let mut name = label.to_owned();
        if Span::raw(label).width() > names.width as usize {
            while Span::raw(&name).width() >= names.width as usize && !name.is_empty() {
                name.pop();
            }
            name.push_str(ellipsis);
        }
        frame.render_widget(name, Rect { y, ..names });
        let mut shortcuts = String::new();
        for key in &b.keys {
            let token = format!("[{key}]");
            if Span::raw(&shortcuts).width()
                + Span::raw(&token).width()
                + usize::from(!shortcuts.is_empty())
                > keys.width as usize
            {
                break;
            }
            if !shortcuts.is_empty() {
                shortcuts.push(' ')
            }
            shortcuts.push_str(&token);
        }
        frame.render_widget(shortcuts.fg(accent), Rect { y, ..keys });
        if active {
            let (caption, description) = match b.disabled(app, controls) {
                Some(reason) => ("Unavailable", reason),
                None => ("Description", b.description()),
            };
            let info = Line::from(vec![
                Span::styled(format!("{caption}: "), Style::new().bold()),
                Span::raw(description),
            ]);
            frame.render_widget(Paragraph::new(info).wrap(Wrap { trim: true }), detail);
        }
    }
    if let Some(label) = dialog.assigning {
        hits.clear();
        clear_overlay(frame, detail);
        frame.render_widget(
            Paragraph::new(format!(
                "{} / {label}: press a shortcut",
                controls.shortcut_scope(app)
            ))
            .wrap(Wrap { trim: true }),
            detail,
        );
        frame.render_widget(hotkeys("[Esc] Cancel  [Backspace] Reset"), hints);
        return;
    }
    if !dialog.shortcut_notice.is_empty() {
        clear_overlay(frame, detail);
        frame.render_widget(
            Paragraph::new(safe(&dialog.shortcut_notice)).wrap(Wrap { trim: true }),
            detail,
        );
    }
    let mut footer = vec![];
    if results
        .get(dialog.selected)
        .is_some_and(|b| b.disabled(app, controls).is_none())
    {
        footer.extend([Span::raw("[Enter]").fg(accent), Span::raw(" Run  ")]);
    }
    if results
        .get(dialog.selected)
        .is_some_and(|b| !matches!(b.command, Command::Modal(_)))
        && !controls.board.visible
    {
        footer.extend([Span::raw("[F2]").fg(accent), Span::raw(" Assign key  ")]);
    }
    footer.extend([Span::raw("[Esc]").fg(accent), Span::raw(" Cancel")]);
    frame.render_widget(Line::from(footer), hints);
}

fn modal_hints(
    frame: &mut Frame,
    area: Rect,
    hits: &mut Hits,
    actions: &[crate::controls::Binding],
) {
    let mut x = area.x;
    let mut shown = 0;
    for action in actions {
        if shown == 3 {
            break;
        }
        let text = format!(" [{}] {} ", action.keys[0], action.label);
        let width = text.len() as u16;
        if x.saturating_add(width) > area.right() || area.is_empty() {
            continue;
        }
        let rect = Rect::new(x, area.y, width, 1);
        frame.render_widget(hotkeys(&text).fg(Color::Reset), rect);
        hits.add(rect, Target::Shortcut(action.command));
        x += width;
        shown += 1;
    }
}
fn destinations(
    frame: &mut Frame,
    inner: &mut Rect,
    hits: &mut Hits,
    current: rednib_core::annotation::Destination,
) {
    use crossterm::event::{KeyCode, KeyEvent};
    use rednib_core::annotation::Destination::*;
    inner.height -= 1;
    let mut x = inner.x;
    let y = inner.bottom();
    let compact = inner.width < 37;
    let tab = Rect::new(x, y, inner.width.min(6), 1);
    frame.render_widget(hotkeys("[Tab] "), tab);
    hits.add(tab, Target::Shortcut(Command::Modal(KeyCode::Tab.into())));
    x += tab.width;
    for (dest, label) in [
        (Comment, "Draft"),
        (Note, if compact { "Note" } else { "Private note" }),
        (Instruction, if compact { "Ask" } else { "Ask AI" }),
    ] {
        let active = dest == current;
        let text = if active {
            format!("[{label}]")
        } else {
            format!(" {label} ")
        };
        let width = (text.len() as u16).min(inner.right().saturating_sub(x));
        let area = Rect::new(x, y, width, 1);
        frame.render_widget(text.fg(annotations::destination_ink(dest)), area);
        if !active {
            let key = if current.next() == dest {
                KeyCode::Tab
            } else {
                KeyCode::BackTab
            };
            hits.add(area, Target::Shortcut(Command::Modal(KeyEvent::from(key))));
        }
        x += width;
    }
}
fn bottom(area: Rect) -> Rect {
    Rect::new(
        area.x.saturating_add(1),
        area.bottom().saturating_sub(1),
        area.width.saturating_sub(2),
        area.height.min(1),
    )
}

fn surface(frame: &mut Frame, app: &App, controls: &mut Controls, hits: &mut Hits) {
    use Action::*;
    use Command::{Help, Palette, Review};
    let show = controls.prefs.footer && frame.area().height >= 7;
    let [header, body, footer] = Layout::vertical([
        Length(
            if frame.area().height < 5
                && controls.feedback().is_empty()
                && controls.refresh_status.is_none()
            {
                1
            } else {
                2
            },
        ),
        Fill(1),
        Length(if show { 2 } else { 0 }),
    ])
    .areas(frame.area());
    let theme = controls.prefs.theme;
    let mono = controls.plain || matches!(theme, Theme::Mono | Theme::Ascii);
    let logo = match (controls.prefs.show_icons(), theme) {
        (false, _) => " RedNib ",
        (true, Theme::Enhanced) => " {✒} RedNib \u{e0b0} ",
        _ => " {✒} RedNib ",
    };
    let modal = controls.local.editor.is_some() || controls.local.groups.is_some();
    let current = app
        .state
        .review
        .as_ref()
        .and_then(|_| app.state.index(&app.changes))
        .map(|i| &app.changes[i]);
    let mut identity = current.map_or_else(
        || controls.inbox_label.to_owned(),
        |row| {
            row.number.map_or_else(
                || {
                    if controls.explorer.preview.is_some() {
                        safe(&row.title)
                    } else {
                        safe(&row.project)
                    }
                },
                |n| {
                    if let Some(m) = crate::controls::membership(app) {
                        format!("#{n}  Stack {}/{}", m.position, m.size)
                    } else {
                        format!("{}{n}", if controls.gitlab { '!' } else { '#' })
                    }
                },
            )
        },
    );
    if controls.demo {
        identity = format!("Demo {identity}");
    }
    let session = controls
        .local
        .active
        .as_ref()
        .filter(|_| current.is_some())
        .map(|s| {
            let access = if controls
                .local
                .db
                .as_ref()
                .is_some_and(|db| db.writable(s.id))
            {
                "Local"
            } else {
                "Read-only"
            };
            let mut label = format!("{access} {}", s.id);
            let status = controls.local.status(s);
            if !status.is_empty() {
                label += &format!(" / {status}");
            }
            label
        });
    let progress = app
        .state
        .index(&app.changes)
        .filter(|_| controls.explorer.preview.is_none() && controls.inbox_label != "Repositories")
        .and_then(|i| {
            controls.findings.overview(
                controls.storage.as_deref().unwrap_or("default"),
                &app.changes[i],
            )
        });
    let selecting = app.state.review.is_none() && !controls.findings.marks.is_empty();
    let indicator = if selecting {
        format!(" {} selected ", controls.findings.marks.len())
    } else if current.is_some() {
        progress
            .as_ref()
            .map_or_else(String::new, |s| format!(" {} ", s.indicator()))
    } else {
        String::new()
    };
    let keys = controls.palette_keys(app);
    let badge_width = Span::raw(&indicator).width() as u16;
    let mut commands = format!(" [{}] Commands ", keys.join(", "));
    if header.width.saturating_sub(badge_width) < commands.len() as u16 + 36 {
        commands = format!(" [{}] ", keys[0]);
    }
    let command_width = (commands.len() as u16).min(header.width);
    let command_rect = Rect::new(header.right() - command_width, header.y, command_width, 1);
    let badge_width = badge_width.min(header.width - command_width);
    let left = header.width - badge_width - command_width;
    let shortcut = |action| {
        if session.is_none() || modal || left < 56 {
            return String::new();
        }
        controls
            .binding(app, Command::Explore(action))
            .keys
            .first()
            .map_or_else(String::new, |key| format!("[{key}]"))
    };
    let prev = shortcut("tab previous");
    let next = shortcut("tab next");
    let nav_width =
        prev.len() + next.len() + usize::from(!prev.is_empty()) + usize::from(!next.is_empty());
    let identity = if let Some(label) = &session {
        let space = usize::from(left).saturating_sub(nav_width + 5 + Span::raw(&identity).width());
        let mut label = label.as_str();
        while Span::raw(label).width() > space {
            label = label.rsplit_once(" / ").map_or("", |(prefix, _)| prefix);
        }
        if label.is_empty() {
            identity
        } else {
            format!("{label} / {identity}")
        }
    } else {
        identity
    };
    let logo = if (left >= 47 || (current.is_none() && left >= 29))
        && (session.is_none()
            || Span::raw(logo).width() + Span::raw(&identity).width() + nav_width + 2
                <= usize::from(left))
    {
        logo
    } else {
        ""
    };
    let logo_width = Span::raw(logo).width() as u16;
    let room = left
        .saturating_sub(logo_width)
        .saturating_sub((Span::raw(&identity).width() + nav_width + 2) as u16);
    let workspace = format!(
        "{}  /  ",
        safe(
            controls
                .workspace
                .strip_suffix(" / Choose repository")
                .unwrap_or(&controls.workspace)
        )
    );
    let fits = Span::raw(&workspace).width() <= usize::from(room);
    let mut heading =
        Line::from(
            Span::raw(logo)
                .bold()
                .fg(if mono { Color::Reset } else { Color::Red }),
        );
    heading.push_span("  ");
    if fits && !(session.is_some() && controls.workspace.starts_with("Local review ")) {
        heading.push_span(workspace);
    }
    if !prev.is_empty() {
        hits.add(
            Rect::new(heading.width() as u16, header.y, prev.len() as u16, 1).intersection(header),
            Target::Shortcut(Command::Explore("tab previous")),
        );
        heading.push_span(prev.as_str().fg(ACCENT));
        heading.push_span(" ");
    }
    heading.push_span(identity);
    if !next.is_empty() {
        heading.push_span(" ");
        hits.add(
            Rect::new(heading.width() as u16, header.y, next.len() as u16, 1).intersection(header),
            Target::Shortcut(Command::Explore("tab next")),
        );
        heading.push_span(next.as_str().fg(ACCENT));
    }
    frame.render_widget(
        heading,
        Rect {
            width: left,
            ..header
        },
    );
    let badge = Rect::new(header.x + left, header.y, badge_width, 1);
    frame.render_widget(hotkeys(&commands), command_rect);
    hits.add(command_rect, Target::Shortcut(Palette));
    if !badge.is_empty() {
        frame.render_widget(indicator.fg(ACCENT), badge);
        if !controls.overlay() && !selecting {
            hits.add(badge, Target::Shortcut(Command::Overview));
        }
    }
    let agent_hint = if progress.is_some() && !selecting {
        Command::Findings
    } else {
        Command::StartAgent
    };
    let show_agent = controls.findings.enabled() && controls.explorer.preview.is_none();
    if header.height > 1 {
        let notice = safe(controls.feedback());
        let status = if let Some(refresh) = &controls.refresh_status {
            let mut spans = vec![Span::raw(refresh.as_str()).bold()];
            if !notice.is_empty() {
                spans.push(Span::raw(format!("  /  {notice}")));
            }
            Line::from(spans)
        } else if !fits && current.is_none() && notice.is_empty() {
            Line::from(safe(&controls.workspace))
        } else {
            Line::from(notice)
        };
        frame.render_widget(status, Rect::new(header.x, header.y + 1, header.width, 1));
    }
    let mut inline = None;
    let (focused, hints) = if let Some(view) = &app.state.review {
        (
            review(frame, app, body, view, hits, controls, &mut inline),
            if app.showing_details() {
                [Review(Back), Review(Up), Review(Down)]
            } else {
                match view.focus {
                    Pane::Files => [
                        Review(Open),
                        if show_agent {
                            agent_hint
                        } else {
                            Review(Right)
                        },
                        Review(Back),
                    ],
                    Pane::Code
                        if app
                            .state
                            .index(&app.changes)
                            .is_some_and(|i| app.changes[i].tree_revision.is_none()) =>
                    {
                        [
                            if show_agent { agent_hint } else { Review(Left) },
                            if body.width < 96 && show_agent {
                                Review(Left)
                            } else {
                                Command::Split
                            },
                            Review(Back),
                        ]
                    }
                    Pane::Code => [Review(Left), Review(Back), Help],
                }
            },
        )
    } else if app.changes.is_empty() && controls.inbox_label != "Repositories" {
        (
            inbox(frame, app, body, hits, controls),
            [Review(Back), Command::Refresh, Review(Quit)],
        )
    } else if controls.inbox_label == "Repositories" {
        (
            inbox(frame, app, body, hits, controls),
            [Review(Open), Command::TogglePin, Command::ToggleOwner],
        )
    } else {
        (
            inbox(frame, app, body, hits, controls),
            [
                Review(Open),
                if show_agent {
                    agent_hint
                } else if controls.selected_pin.is_some() {
                    Command::TogglePin
                } else {
                    Review(TogglePreview)
                },
                if show_agent {
                    Command::MarkReview
                } else {
                    Review(if controls.inbox_back.is_some() {
                        Back
                    } else {
                        Quit
                    })
                },
            ],
        )
    };
    if controls.overlay() {
        hits.clear();
        if modal {
            hits.add(command_rect, Target::Shortcut(Palette))
        }
    } else {
        let footer = Rect {
            x: focused.x,
            width: focused.width,
            ..footer
        };
        let mut text = String::new();
        let mut hints = hints;
        if footer.width < 66
            && let Some(i) = hints.iter().position(|cmd| *cmd == Review(Back))
        {
            hints[..=i].rotate_right(1)
        }
        for command in hints {
            let b = controls.binding(app, command);
            if b.disabled(app, controls).is_some() {
                continue;
            }
            if let Some(key) = b.keys.first() {
                let label = match (command, controls.selected_pin) {
                    (Review(Back), _)
                        if app.changes.is_empty() && controls.inbox_back == Some("filter") =>
                    {
                        "Clear filter"
                    }
                    (Command::Refresh, _) if matches!(controls.inbox_read, Some(Err(_))) => "Retry",
                    (Review(Open), _)
                        if app.state.review.is_none()
                            && app.state.index(&app.changes).is_some_and(|i| {
                                app.changes[i].inbox_row.as_ref().is_some_and(|r| r.folded)
                            }) =>
                    {
                        "Continue stack"
                    }
                    (Command::StartAgent, _) if selecting => "Review selected",
                    (Command::StartAgent, _) => "Agent review",
                    (Command::MarkReview, _) => "Select",
                    (Command::Findings, _) => "Findings",
                    (Command::ToggleOwner, _)
                        if app.state.index(&app.changes).is_some_and(|i| {
                            controls.picker.collapsed(&app.changes[i]).is_some()
                        }) =>
                    {
                        "Expand"
                    }
                    (Command::ToggleOwner, _) => "Collapse",
                    (Command::TogglePin, _)
                        if app.state.index(&app.changes).is_some_and(|i| {
                            app.changes[i].inbox_row.as_ref().is_some_and(|m| m.folded)
                        }) =>
                    {
                        "Toggle stack pin"
                    }
                    (Command::TogglePin, Some(true)) => "Unpin",
                    (Command::TogglePin, Some(false)) => "Pin",
                    _ => b.label,
                };
                let hint = format!(" [{key}] {label}  ");
                if text.len() + hint.trim_end().len() > usize::from(footer.width) {
                    continue;
                }
                if footer.height == 2 {
                    hits.add(
                        Rect::new(
                            footer.x + text.len() as u16,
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
        frame.render_widget(
            Paragraph::new(vec![Line::default(), hotkeys(&text)]),
            footer,
        );
    }
    if controls.findings.wording.open && controls.local.groups.is_some() {
        findings_panel(frame, app, controls, hits);
        return;
    }
    if let Some(g) = &controls.local.groups {
        let empty = Default::default();
        let work = controls.local.active.as_ref().map_or(&empty, |s| &s.work);
        if let Some(slot) = inline.or_else(|| {
            (g.count(crate::groups::FINDINGS) > 0).then(|| body.centered(Max(84), Max(14)))
        }) {
            clear_overlay(frame, slot);
            annotations::panel(frame, slot, hits, controls, g, work, app);
            return;
        }
        let area = body.centered(Max(84), Max(12));
        clear_overlay(frame, area);
        let block = rule(Borders::ALL, theme).title(format!(" {} ", g.summary()));
        let text = g.text(work);
        frame.render_widget(
            Paragraph::new(description_lines(&text).collect::<Vec<_>>())
                .block(block)
                .wrap(Wrap { trim: false })
                .scroll((g.scroll, 0)),
            area,
        );
        let actions = controls.modal_actions();
        modal_hints(frame, bottom(area), hits, &actions[..3]);
        if show {
            modal_hints(frame, bottom(footer), hits, &actions[3..])
        }
        return;
    }
    if let Some(e) = &controls.local.editor {
        let inline = if let Some(slot) = inline
            && controls.board.anchor_open()
            && !e.expanded
            && slot.height >= 9
        {
            let [context, draft] = Layout::vertical([Fill(1), Length(7)]).areas(slot);
            let thread =
                &controls.board.data.as_ref().unwrap().threads[controls.board.current().unwrap()];
            let text = thread.messages.last().map_or_else(String::new, |m| {
                format!(
                    "{}\n{}",
                    conversations::byline(m, crate::live::now()),
                    m.body
                )
            });
            frame.render_widget(
                Paragraph::new(description_lines(&text).collect::<Vec<_>>())
                    .wrap(Wrap { trim: false }),
                context,
            );
            Some(draft)
        } else {
            inline.filter(|_| !e.expanded)
        };
        let (area, extra_area) = match inline {
            Some(slot) if show && slot.height >= 5 => (
                Rect {
                    height: slot.height - 1,
                    ..slot
                },
                bottom(slot),
            ),
            Some(slot) => (slot, Rect::default()),
            None if e.expanded => (body, bottom(footer)),
            None => (body.centered(Max(92), Max(12)), bottom(footer)),
        };
        clear_overlay(frame, area);
        let a = e.item.location();
        let label = match e.item.replacement {
            None if matches!(e.item.link, Some(rednib_core::discussion::Link::Reply(_))) => {
                "Local reply"
            }
            None if e.item.stack_note() => "Private stack note",
            None if e.item.destination == rednib_core::annotation::Destination::Instruction => {
                if controls.findings.enabled() {
                    "Ask AI"
                } else {
                    "Ask AI / agent off · save locally"
                }
            }
            Some(true) => "Included replacement",
            Some(false) => "Excluded replacement",
            None => e.item.destination.label(),
        };
        let color = annotations::destination_ink(e.item.destination);
        let full = format!("/ {:?} {}:{}-{} ", a.side, safe(&a.path), a.first, a.last);
        let label = Span::raw(format!(" {label} ")).bold().fg(color);
        let location =
            if label.width() + Span::raw(&full).width() > area.width.saturating_sub(2) as usize {
                format!("/ {:?} {}-{} ", a.side, a.first, a.last)
            } else {
                full
            };
        let block = annotations::border(theme, color).title(Line::from(vec![
            label,
            Span::raw(location).fg(Color::Reset),
        ]));
        let mut inner = block.inner(area);
        frame.render_widget(block, area);
        let mut actions = controls.modal_actions();
        if e.selectable() && inner.height >= 2 {
            destinations(frame, &mut inner, hits, e.item.destination);
            actions.retain(|a| a.label != "Destination");
        }
        if inner.width < 50
            && let Some(keep) = actions.iter_mut().find(|a| a.label == "Keep unfinished")
        {
            keep.label = "Keep";
        }
        let count = if actions.get(2).is_some_and(|a| a.keys[0] == "F4") {
            3
        } else {
            2
        };
        let (primary, extra) = actions.split_at(count.min(actions.len()));
        modal_hints(frame, bottom(area), hits, primary);
        let text = e.display(theme == Theme::Ascii);
        let prefix = format!("{}▏", &e.item.text[..e.text.cursor]);
        let scroll = if e.preview {
            usize::from(e.scroll)
        } else {
            Paragraph::new(description_lines(&prefix).collect::<Vec<_>>())
                .wrap(Wrap { trim: false })
                .line_count(inner.width)
                .saturating_sub(usize::from(inner.height))
        };
        let mut fenced = false;
        let rows = description_lines(&text)
            .map(|line| {
                if !e.preview {
                    return line;
                }
                let raw = line.to_string();
                if e.item.replacement.is_some() {
                    return match raw.chars().next() {
                        Some('+') => line.green(),
                        Some('-') => line.red(),
                        _ => line,
                    };
                }
                if raw.starts_with("```") {
                    fenced = !fenced;
                    return line.dim();
                }
                if fenced {
                    return line.cyan();
                }
                if raw.starts_with('#') {
                    return Line::from(raw.trim_start_matches('#').trim_start().to_owned()).bold();
                }
                if raw.starts_with("> ") {
                    return line.italic();
                }
                if theme != Theme::Ascii
                    && let Some(bullet) = raw.strip_prefix("- ")
                {
                    return Line::from(format!("• {bullet}"));
                }
                line
            })
            .collect::<Vec<_>>();
        frame.render_widget(
            Paragraph::new(rows)
                .wrap(Wrap { trim: false })
                .scroll((scroll.min(u16::MAX as usize) as u16, 0)),
            inner,
        );
        if show {
            frame.render_widget(ratatui::widgets::Clear, footer);
            modal_hints(frame, extra_area, hits, extra);
        }
        return;
    }
    if controls.board.current().is_some() && !controls.board.conversation.details {
        hits.clear();
        hits.add(command_rect, Target::Shortcut(Palette));
        conversations::draw(frame, inline.unwrap_or(body), controls, hits);
    } else if controls.board.visible {
        hits.clear();
        if !controls.sending() {
            hits.add(command_rect, Target::Shortcut(Palette));
        }
        clear_overlay(frame, body);
        let bar = if theme == Theme::Ascii { "-" } else { "─" };
        let separator = bar.repeat(body.width.saturating_sub(2).into());
        let text = controls.board_text(&separator);
        let title = controls.board_title();
        let block = rule(Borders::ALL, theme).title(hotkeys(&title));
        let mut inner = block.inner(body);
        frame.render_widget(block, body);
        let pinned = controls.preview_header();
        for (index, line) in pinned
            .iter()
            .take(inner.height.saturating_sub(1) as usize)
            .enumerate()
        {
            let row = Rect { height: 1, ..inner };
            if index == 0 {
                frame.render_widget(safe(line).bold(), row);
            } else {
                frame.render_widget(hotkeys(&safe(line)), row);
            }
            inner.y += 1;
            inner.height -= 1;
        }
        if !pinned.is_empty() && inner.height > 2 {
            frame.render_widget(
                pane_divider(Borders::TOP, theme),
                Rect { height: 1, ..inner },
            );
            inner.y += 1;
            inner.height -= 1;
        }
        let mut fenced = false;
        let paragraph = Paragraph::new(
            description_lines(&text)
                .map(|line| {
                    let raw = line.to_string();
                    if !pinned.is_empty() {
                        match raw.as_str() {
                            "Needs attention" => line.yellow().bold(),
                            "Sending" | "Stays local" => line.bold(),
                            _ => line,
                        }
                    } else if raw == separator && !fenced {
                        line.style(divider_style(theme))
                    } else if raw.starts_with("```") {
                        fenced = !fenced;
                        line.dim()
                    } else if fenced {
                        line.cyan()
                    } else if raw.starts_with('#') || raw.starts_with("Thread ") {
                        line.bold()
                    } else if raw.starts_with('>') {
                        line.italic()
                    } else {
                        line
                    }
                })
                .collect::<Vec<_>>(),
        )
        .wrap(Wrap { trim: false });
        controls.board.scroll = controls.board.scroll.min(
            paragraph
                .line_count(inner.width)
                .saturating_sub(inner.height as usize)
                .min(65535) as u16,
        );
        frame.render_widget(paragraph.scroll((controls.board.scroll, 0)), inner);
    }
    if let (Some(input), Some(argument)) = (&controls.prompt, &controls.argument) {
        hits.clear();
        let area = frame.area().centered(Max(76), Max(7));
        clear_overlay(frame, area);
        let block = rule(Borders::ALL, theme).title(format!(" {} ", argument.task.label));
        let [hint, entry, keys] =
            Layout::vertical([Fill(1), Length(1), Length(1)]).areas(block.inner(area));
        frame.render_widget(block, area);
        frame.render_widget(
            Paragraph::new(argument.hint()).wrap(Wrap { trim: false }),
            hint,
        );
        input_line(frame, entry, " > ", input);
        let help = if argument.confirming() {
            " Type yes to confirm  [Esc] Cancel"
        } else {
            " [Enter] Continue  [Esc] Cancel"
        };
        frame.render_widget(hotkeys(help), keys);
    } else if let Some(input) = &controls.prompt {
        hits.clear();
        let area = frame.area().centered(Max(76), Max(6));
        clear_overlay(frame, area);
        let block = rule(Borders::ALL, theme).title(hotkeys(if app.state.review.is_some() {
            " Review [Enter] Run [Esc] Cancel "
        } else {
            " Local inbox [Enter] Apply [Esc] Cancel "
        }));
        let [entry, help] = Layout::vertical([Length(1), Fill(1)]).areas(block.inner(area));
        frame.render_widget(block, area);
        input_line(frame, entry, ": ", input);
        let tips = if controls.board.visible {
            "threads | unresolved | reply N | pending | import N | receipts\nsubmit | approve | comment-only | changes | summary TEXT | block N\npost N | reply-now N | reply-resolve N | resolve N | reopen N"
        } else if app.state.review.is_some() {
            "files PATH | directory | group | tree before/after | link | forward\ncontext N | function | full | inspect | wrap | words | remember\nfind TEXT | change TEXT | search TEXT | repo status | repo fetch"
        } else {
            "mark | pin | unpin | seen | follow | unfollow | hidden | restore\nsnooze MINUTES | commit | ready | passing | request | update | dismiss"
        };
        frame.render_widget(Paragraph::new(tips).wrap(Wrap { trim: false }), help);
    }
    if controls.questions.origin.is_some() {
        hits.clear();
        let [_, bar] = Layout::vertical([Fill(1), Length(1)]).areas(frame.area());
        frame.render_widget(ratatui::widgets::Clear, bar);
        frame.render_widget(hotkeys("[Esc] Back to question"), bar);
    } else if controls.questions.open || controls.feedback.is_some() || controls.summary.is_some() {
        hits.clear();
        let question_keys;
        let editing = controls
            .summary
            .as_ref()
            .is_some_and(|panel| panel.editing.is_some());
        let (title, text, keys, scroll) = if let Some(panel) = &mut controls.summary {
            (
                if controls.findings.installed {
                    " Draft summary · OpenCode "
                } else {
                    " Draft summary · Demo "
                },
                panel.text(),
                panel.keys(),
                &mut panel.scroll,
            )
        } else if let Some(panel) = &mut controls.feedback {
            (
                " Reassess earlier feedback ",
                format!(
                    "[i] Independent  [f] Informed  [a] Addressed\n{}",
                    panel.text()
                ),
                "[Up/Down] Item  [u] Clear  [Esc] Back",
                &mut panel.scroll,
            )
        } else {
            question_keys = controls.questions.footer();
            (
                if controls.questions.installed {
                    " Ask AI · OpenCode "
                } else {
                    " Ask AI · Demo "
                },
                controls.questions.text(),
                question_keys.as_str(),
                &mut controls.questions.scroll,
            )
        };
        let area = frame.area().centered(Max(86), Max(21));
        clear_overlay(frame, area);
        let block = rule(Borders::ALL, controls.prefs.theme)
            .padding(Padding::horizontal(1))
            .title(title);
        let [body, hints] = Layout::vertical([Fill(1), Length(1)]).areas(block.inner(area));
        frame.render_widget(block, area);
        let content =
            Paragraph::new(description_lines(&text).collect::<Vec<_>>()).wrap(Wrap { trim: false });
        scroll.last = content
            .line_count(body.width)
            .saturating_sub(body.height.into())
            .min(u16::MAX as usize) as u16;
        if editing {
            scroll.row = edit_scroll(&text, body);
        }
        scroll.row = scroll.row.min(scroll.last);
        frame.render_widget(content.scroll((scroll.row, 0)), body);
        frame.render_widget(hotkeys(keys), hints);
    } else if controls.findings.open {
        findings_panel(frame, app, controls, hits);
    } else if controls.context.is_some() {
        context_panel(frame, controls, hits);
    } else if controls.setup.is_some() {
        setup_panel(frame, app, controls, hits);
    } else if controls.inspect {
        hits.clear();
        let area = frame.area().centered(Max(90), Max(16));
        clear_overlay(frame, area);
        let mut text = controls
            .resolved
            .as_ref()
            .map_or("Configuration unavailable", |s| &s.explanation)
            .to_string();
        let title = if controls.local.comparing {
            text = controls.local.comparison();
            " Compare edits [Esc] Back [Up/Down] Scroll "
        } else if let Some(panel) = &controls.integration {
            text = panel.text();
            " Stack integration [Esc] Back [Up/Down] Scroll "
        } else if let Some(stack) = &controls.stack_info {
            let block = rule(Borders::ALL, theme).title(hotkeys(
                " Stack overview [Up/Down] Select [Enter] Open [Esc] Back ",
            ));
            let [heading, list] = Layout::vertical([Length(3), Fill(1)]).areas(block.inner(area));
            frame.render_widget(block, area);
            frame.render_widget(
                Paragraph::new(description_lines(&stack.heading).collect::<Vec<_>>()),
                heading,
            );
            let selected = usize::from(controls.configuration.row);
            let height = (list.height / 3).max(1);
            let start = page(selected, height);
            for (i, (_, label)) in stack
                .members
                .iter()
                .enumerate()
                .skip(start)
                .take(height.into())
            {
                let item = Rect::new(list.x, list.y + 3 * (i - start) as u16, list.width, 3)
                    .intersection(list);
                hits.add(item, Target::Member(i as u16));
                for (j, line) in label.lines().take(item.height.into()).enumerate() {
                    row(frame, item, j, line, i == selected && j == 0);
                }
            }
            return;
        } else if let Some(report) = &controls.readiness {
            text = report.clone();
            " Agent readiness [Esc] Back "
        } else if controls.review_info
            && let Some(i) = app.state.index(&app.changes)
        {
            let row = &app.changes[i];
            text = format!(
                "{}\n{}\n{}\n\n{}\n",
                row.title, row.status, row.excerpt, controls.notice
            );
            if let Some(meta) = &row.inbox_row {
                text.push_str(meta.details.trim());
                text.push('\n');
            }
            if let Some(diff) = &row.comparison {
                text.push_str(&format!(
                    "{}\nBase   {}\nTarget {}\nHead   {}\n",
                    diff.coverage(),
                    diff.pins.base.id(),
                    diff.pins.target.id(),
                    diff.pins.head.id()
                ));
            }
            if let Some(v) = &app.state.review
                && let Some(a) = v.anchor(row)
            {
                text.push_str(&format!("{:?} {}:{}-{}\n", a.side, a.path, a.first, a.last));
            }
            text.push_str(&format!("\n{}", row.description));
            " Review details [Esc] Back [Up/Down] Move "
        } else {
            " Configuration [Esc] Back [Up/Down] Move "
        };
        let block = rule(Borders::ALL, theme).title(hotkeys(title));
        let inner = block.inner(area);
        frame.render_widget(block, area);
        reader(
            frame,
            inner,
            Paragraph::new(description_lines(&text).collect::<Vec<_>>()),
            &mut controls.configuration,
            hits,
            true,
        );
    }
}

fn edit_scroll(text: &str, body: Rect) -> u16 {
    let end = text.find(['▏', '⟧']).unwrap_or(text.len());
    Paragraph::new(format!("{}▏", &text[..end]))
        .wrap(Wrap { trim: false })
        .line_count(body.width)
        .saturating_sub(body.height.into())
        .min(u16::MAX as usize) as u16
}
fn findings_panel(frame: &mut Frame, app: &App, c: &mut Controls, hits: &mut Hits) {
    hits.clear();
    let p = &mut c.findings;
    let area = if p.full {
        frame.area()
    } else if p.overview {
        frame.area().centered(Max(46), Max(13))
    } else {
        frame.area().centered(Max(86), Max(21))
    };
    clear_overlay(frame, area);
    let title = if p.wording.open {
        if p.demo {
            " Review wording · Demo "
        } else {
            " Review wording · OpenCode "
        }
    } else if p.batch {
        " Review selected changes "
    } else if p.launch.is_some() {
        if p.demo {
            " Start demo review "
        } else {
            " Start OpenCode review "
        }
    } else if p.overview {
        " Review overview "
    } else {
        " Review findings "
    };
    let block = rule(Borders::ALL, c.prefs.theme)
        .padding(Padding::horizontal(1))
        .title(if p.wording.open {
            title.blue()
        } else if p.launch.is_none() {
            title.magenta()
        } else {
            title.fg(ACCENT)
        });
    let [body, hints] = Layout::vertical([Fill(1), Length(1)]).areas(block.inner(area));
    frame.render_widget(block, area);
    let mut lines = vec![];
    let keys = if p.wording.open {
        let s = c.local.active.as_ref().unwrap();
        let text = p.wording.content(s);
        if p.wording.editing {
            p.scroll.row = edit_scroll(&text, body);
        }
        lines.extend(description_lines(&text));
        if p.wording.editing {
            "[Enter] New line  [Ctrl+S] Review edits  [Esc] Keep in preview"
        } else {
            if p.wording.more {
                lines.insert(0, hotkeys("[t] Style  [r] Rewrite  [x] Reject"));
            }
            if p.wording.ready(s) {
                lines.insert(0, hotkeys("[e] Edit"));
                "[Enter] Add to review  [m] More  [Esc] Back"
            } else {
                "[e] Edit  [m] More  [Esc] Back"
            }
        }
    } else if let Some(launch) = &p.launch {
        lines.extend(launch.iter().flat_map(|s| description_lines(s)));
        if p.batch {
            if p.eligible() == 0 {
                "[Esc] Back"
            } else if hints.width < 72 {
                lines.push(hotkeys(if p.installed {
                    "[p] Pause on start  [PgDn] Context"
                } else {
                    "[d] Depth  [p] Pause on start"
                }));
                "[Enter] Start reviews  [Esc] Cancel"
            } else if p.installed {
                lines.insert(0, hotkeys("[PgDn] Context"));
                "[Enter] Start reviews  [p] Pause on start  [Esc] Cancel"
            } else {
                lines.insert(0, hotkeys("[d] Depth"));
                "[Enter] Start reviews  [p] Pause on start  [Esc] Cancel"
            }
        } else {
            "[Enter] Start  [c] Review context  [Esc] Cancel"
        }
    } else {
        let Some(i) = app.state.index(&app.changes) else {
            return;
        };
        let change = &app.changes[i];
        let workspace = c.storage.as_deref().unwrap_or("default");
        let overview = p.overview(workspace, change);
        if p.overview {
            use rednib_core::findings::Status;
            let field = |name: &str, value: String| {
                let space = usize::from(body.width)
                    .saturating_sub(name.len() + value.len())
                    .max(1);
                Line::from(vec![
                    name.to_owned().dim(),
                    Span::raw(" ".repeat(space)),
                    value.into(),
                ])
            };
            if let Some(o) = overview {
                let state = match o.status {
                    Status::Running => "Running",
                    Status::Incomplete => "Incomplete",
                    _ => "Finished",
                };
                lines.push(field(
                    if p.demo {
                        "Demo review"
                    } else {
                        "OpenCode review"
                    },
                    state.into(),
                ));
                lines.push(Line::default());
                lines.push("Coverage".bold().into());
                lines.push(field(
                    "Patches covered",
                    format!("{} / {}", o.covered, o.approved),
                ));
                lines.push(field("Omitted", o.omitted.to_string()));
                lines.push(Line::default());
                lines.push("Findings".bold().into());
                lines.push(field("Outstanding", o.findings.to_string()));
            } else {
                lines.push("No run for this comparison".into());
            }
            hits.add(
                Rect {
                    width: if hints.width >= 16 { 16 } else { 0 },
                    ..hints
                },
                Target::Shortcut(Command::Findings),
            );
            "[Enter] Findings  [Esc] Back"
        } else {
            lines.push(Line::from(overview.map_or_else(
                || "No run for this comparison".into(),
                |o| {
                    if o.status == rednib_core::findings::Status::Complete {
                        format!("{} remaining", o.findings)
                    } else {
                        format!("{} · {} remaining", o.indicator(), o.findings)
                    }
                },
            )));
            lines.push(Line::default());
            if let Some(report) = p.visible(workspace, change) {
                if p.details {
                    lines.push("Reported coverage".bold().into());
                    lines.extend(report.covered.iter().map(|s| Line::from(safe(s))));
                    let tools = &report.tools;
                    if tools.reads + tools.failed == 0 {
                        lines.push("Tools: none".dim().into());
                    } else {
                        lines.push(
                            format!(
                                "Pinned reads: {} complete / {} failed",
                                tools.reads, tools.failed
                            )
                            .dim()
                            .into(),
                        );
                    }
                    for gap in &report.limitations {
                        lines.extend(description_lines(gap))
                    }
                    for fragment in &report.fragments {
                        lines.push(
                            format!("Attempt {} / {}", fragment.attempt, fragment.reason).into(),
                        );
                        lines.extend(description_lines(&fragment.text));
                    }
                } else if let Some(f) = report.findings.get(p.selected) {
                    use rednib_core::assessment::Decision;
                    let a = p.assessment(workspace, change, p.selected);
                    let mut labels = vec![annotations::decision(a)];
                    if !p.marked_findings.is_empty() {
                        labels.push(if p.marked_findings.contains(&p.selected) {
                            "Selected"
                        } else {
                            "Unselected"
                        });
                        lines[1] =
                            format!("{} selected for the next decision", p.marked_findings.len())
                                .into();
                    }
                    if a.decision == Decision::Accepted
                        && app.state.review.is_some()
                        && let Some(s) = &c.local.active
                    {
                        labels.push(if s.work.wording.draft(&report.pins, f).is_some() {
                            "Draft added"
                        } else {
                            "[w] Review wording"
                        });
                    } else if a.wording_requested {
                        labels.push("Wording requested");
                    }
                    if a.blocking {
                        labels.push("Blocking");
                    }
                    lines[0]
                        .spans
                        .push(format!("   {}", labels.join(" · ")).into());
                    lines.push(
                        format!(
                            "Finding {}/{}   {}",
                            p.selected + 1,
                            report.findings.len(),
                            safe(&f.path)
                        )
                        .into(),
                    );
                    if p.more {
                        lines.push(safe(&f.message).bold().into());
                        lines.push(hotkeys(
                            "[l] Link selected   [x] Split this finding   [g] Select group",
                        ));
                        if app.state.review.is_some() {
                            lines.push(hotkeys("[c] Write a review draft  [p] Private note"));
                            lines.push(hotkeys(
                                "Dismiss repeats on these pins: [D] Session  [X] Change",
                            ));
                        }
                        lines.push(hotkeys("[Space] Select for a bulk decision"));
                        lines.push(hotkeys("[i] Investigate  [Up/Down] Skip"));
                        for action in [
                            "[s] Accept without requesting wording",
                            "[b] Toggle blocking",
                            "[r] Reopen",
                            "[u] Undo last decision",
                            "[Tab] Coverage",
                            "[F3] Change panel size",
                        ] {
                            lines.push(hotkeys(action));
                        }
                        lines.push(hotkeys(if p.advance {
                            "[n] Advance: on"
                        } else {
                            "[n] Advance: off"
                        }));
                    } else {
                        for (i, relation) in p.related(workspace, change) {
                            use rednib_core::findings::Relation::*;
                            let label = match relation {
                                Linked => "Linked",
                                LikelyDuplicate => "Likely duplicate",
                                Compare => "Check for conflicting evidence",
                            };
                            let other = &report.findings[i];
                            lines.push(
                                format!("{label} · Finding {} · {}", i + 1, safe(&other.message))
                                    .into(),
                            );
                            if other.evidence != f.evidence || other.remedy != f.remedy {
                                lines.push(
                                    format!(
                                        "Evidence: {} · Remedy: {}",
                                        safe(&other.evidence),
                                        safe(&other.remedy)
                                    )
                                    .into(),
                                );
                            }
                        }
                        lines.extend(annotations::finding_lines(f, body.width, Line::default()));
                    }
                }
            }
            if !p.details
                && p.visible(workspace, change)
                    .is_some_and(|r| !r.findings.is_empty())
            {
                lines.push(hotkeys("[d] Dismiss  [i] Investigate"));
                "[a] Accept  [m] More  [Esc] Back"
            } else {
                "[Up/Down] Finding  [Tab] Coverage  [Esc] Back"
            }
        }
    };
    let content = Paragraph::new(lines).wrap(Wrap { trim: false });
    p.scroll.last = content
        .line_count(body.width)
        .saturating_sub(body.height.into())
        .min(u16::MAX as usize) as u16;
    p.scroll.row = p.scroll.row.min(p.scroll.last);
    frame.render_widget(content.scroll((p.scroll.row, 0)), body);
    let mut actions = keys.split("  ").collect::<Vec<_>>();
    while actions.len() > 3
        || actions.len() > 2 && actions.join("  ").len() > usize::from(hints.width)
    {
        actions.remove(actions.len() - 2);
    }
    frame.render_widget(hotkeys(&actions.join("  ")), hints);
}

fn context_panel(frame: &mut Frame, c: &mut Controls, hits: &mut Hits) {
    let Some(panel) = &c.context else { return };
    hits.clear();
    let area = frame.area().centered(Max(96), Max(32));
    clear_overlay(frame, area);
    let title = if panel.detail.is_some() {
        " Inspect context [Esc] Back "
    } else {
        " Review context [Space] Toggle [Enter] Inspect [Ctrl+S] Approve [Esc] Cancel "
    };
    let block = rule(Borders::ALL, c.prefs.theme).title(hotkeys(title));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if let Some(i) = panel.detail {
        let m = &panel.preview.choices[i].material;
        let text = format!("{} / {:?}\n\n{}", m.label, m.kind, m.text);
        reader(
            frame,
            inner,
            Paragraph::new(description_lines(&text).collect::<Vec<_>>()),
            &mut c.configuration,
            hits,
            true,
        );
        return;
    }
    let [body, status] = Layout::vertical([Fill(1), Length(1)]).areas(inner);
    let choices = &panel.preview.choices;
    let labels = choices
        .iter()
        .map(|v| {
            format!(
                "[{}] {}",
                if v.selected() { 'x' } else { ' ' },
                v.material.label
            )
        })
        .chain(
            panel
                .guidance
                .iter()
                .map(|path| format!("Read target / {path}")),
        )
        .chain(
            panel
                .preview
                .excluded
                .iter()
                .map(|s| format!("Excluded / {s}")),
        );
    let cursor = &mut c.configuration;
    cursor.last =
        u16::try_from(choices.len() + panel.guidance.len() + panel.preview.excluded.len() - 1)
            .unwrap_or(u16::MAX);
    cursor.row = cursor.row.min(cursor.last);
    let first = page(cursor.row.into(), body.height);
    hits.add(body, Target::Text(first as u16));
    for (i, label) in labels.skip(first).take(body.height.into()).enumerate() {
        row(frame, body, i, &label, i + first == usize::from(cursor.row));
    }
    let message = if panel.status.is_empty() {
        " Contributor text is untrusted. Approval starts no agent."
    } else {
        &panel.status
    };
    frame.render_widget(safe(message), status);
}

fn setup_panel(frame: &mut Frame, app: &App, c: &mut Controls, hits: &mut Hits) {
    use rednib_core::criteria::Focus;
    hits.clear();
    let Some(panel) = &c.setup else { return };
    let area = frame.area().centered(Max(92), Max(32));
    clear_overlay(frame, area);
    let title = if panel.editing.is_some() {
        " Review guidance [Ctrl+S] Apply [Esc] Cancel "
    } else {
        " Review setup [Left/Right] Change [Ctrl+S] Save [Esc] Cancel "
    };
    let block = rule(Borders::ALL, c.prefs.theme).title(hotkeys(title));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.is_empty() {
        return;
    }
    if let Some(text) = &panel.editing {
        let mut lines = description_lines(text).collect::<Vec<_>>();
        if text.is_empty() || text.ends_with('\n') {
            lines.push(Line::default())
        }
        lines.last_mut().unwrap().push_span("▏".fg(ACCENT));
        let p = Paragraph::new(lines).wrap(Wrap { trim: false });
        let offset = p
            .line_count(inner.width)
            .saturating_sub(inner.height as usize);
        frame.render_widget(p.scroll((offset.min(u16::MAX as usize) as u16, 0)), inner);
        return;
    }
    let effective = panel.effective(c);
    let error = effective.as_ref().err().unwrap_or(&panel.error);
    let [body, status] = Layout::vertical([Fill(1), Length(1)]).areas(inner);
    if error.is_empty() {
        frame.render_widget(
            " Local only · Review context selects inputs before launch".dark_gray(),
            status,
        );
    } else {
        frame.render_widget(safe(error).red(), status)
    }
    let e = effective.unwrap_or_default();
    let r = e.review;
    let profile = r.profile.as_deref().unwrap_or_default();
    let field = |key: &str, label: &str, value: String| {
        let origin = e.sources.get(key).map_or("default", String::as_str);
        let hint = if key == "profile" {
            format!("Inherited from {origin}")
        } else if origin == profile
            || origin == "default"
            || origin == format!("profiles.{profile}")
        {
            String::new()
        } else {
            format!("Override · {origin}")
        };
        Line::from(vec![
            Span::raw(format!("{label:<18}")),
            Span::raw(format!("{:<23}", safe(&value))),
            Span::raw(safe(&hint)).dark_gray(),
        ])
    };
    let mut lines = vec![
        field("profile", "Profile", profile.into()),
        field(
            "depth",
            "Depth",
            format!(
                "{:?}",
                r.depth.unwrap_or(rednib_core::criteria::Depth::Standard)
            ),
        ),
        field(
            "scope",
            "Finding scope",
            match r.scope {
                Some(rednib_core::criteria::Scope::ChangedLines) => "Changed lines",
                Some(rednib_core::criteria::Scope::BroaderContext) => "Broader context",
                _ => "Change-related",
            }
            .into(),
        ),
        field(
            "reporting",
            "Reporting",
            format!(
                "{:?}",
                r.reporting
                    .unwrap_or(rednib_core::criteria::Reporting::Balanced)
            )
            .replace("CriticalOnly", "Critical only"),
        ),
        field(
            "positive",
            "Positive feedback",
            if r.positive == Some(true) {
                "On"
            } else {
                "Off"
            }
            .into(),
        ),
        hotkeys("Review guidance   [Enter] Edit"),
        hotkeys(if panel.draft.reset_builtin {
            "Built-in profile  [Enter] Restore configured overrides"
        } else {
            "Built-in profile  [Enter] Ignore profile overrides for this review"
        }),
        hotkeys("Review choices    [Enter] Reset to configuration"),
    ];
    for (i, f) in Focus::ALL.iter().enumerate() {
        let mark = if r.focus.as_ref().is_some_and(|v| v.contains(f)) {
            "[x]"
        } else {
            "[ ]"
        };
        let label = format!("{mark} {f:?}").replace("ErrorHandling", "Error handling");
        lines.push(if i == 0 {
            field("focus", "Focus", label)
        } else {
            Line::raw(format!("                  {label}"))
        });
    }
    let width = body.width.saturating_sub(2).max(1);
    let mut details = |label: &str, value: &str| {
        lines.push(Line::from(label.to_owned()).bold());
        for line in description_lines(if value.is_empty() { "—" } else { value }) {
            let mut current = String::new();
            let mut len = 0;
            for g in line.styled_graphemes(Style::default()) {
                let w = Span::raw(g.symbol).width();
                if len + w > width as usize {
                    lines.push(Line::from(std::mem::take(&mut current)));
                    len = 0
                }
                current.push_str(g.symbol);
                len += w;
            }
            lines.push(Line::from(current));
        }
    };
    details("Private brief", &panel.draft.brief);
    details(
        "Agent / model",
        &format!(
            "{} / {}",
            r.agent.as_deref().unwrap_or("Unconfigured"),
            r.model.as_deref().unwrap_or("Unconfigured")
        ),
    );
    for (key, values) in [("criteria", r.criteria), ("skills", r.skills)] {
        details(
            &format!(
                "{} / {}",
                key,
                e.sources.get(key).map_or("default", String::as_str)
            ),
            &values.unwrap_or_default().join("\n"),
        );
    }
    if let Some(i) = app.state.index(&app.changes) {
        details("Author description", &app.changes[i].description);
    }
    details(
        "Public summary",
        c.local
            .active
            .as_ref()
            .map_or("", |s| &s.work.selection.summary),
    );
    let cursor = &mut c.configuration;
    cursor.last = u16::try_from(lines.len() - 1).unwrap_or(u16::MAX);
    cursor.row = cursor.row.min(cursor.last);
    let first = cursor.row.saturating_sub(body.height.saturating_sub(1));
    hits.add(body, Target::Text(first));
    for (i, line) in lines
        .into_iter()
        .skip(first.into())
        .take(body.height.into())
        .enumerate()
    {
        let row = Rect::new(body.x, body.y + i as u16, body.width, 1);
        if i as u16 + first == cursor.row {
            frame.buffer_mut().set_style(row, Style::new().reversed());
            draw_pointer(frame, row);
        }
        frame.render_widget(
            line,
            Rect::new(row.x + 2, row.y, width.min(row.width.saturating_sub(2)), 1),
        );
    }
}

pub fn draw(frame: &mut Frame, app: &App, controls: &mut Controls, hits: &mut Hits) {
    panels(frame, app, controls, hits);
    if controls.dialog.is_some() {
        palette(frame, app, controls, hits)
    }
    colors(frame, controls);
}
fn panels(frame: &mut Frame, app: &App, controls: &mut Controls, hits: &mut Hits) {
    surface(frame, app, controls, hits);
    if let Some(panel) = &controls.skills {
        hits.clear();
        let area = frame.area().centered(Max(90), Max(25));
        clear_overlay(frame, area);
        if let Some(text) = &panel.preview {
            let block = rule(Borders::ALL, controls.prefs.theme)
                .title(" Personal guidance ")
                .padding(Padding::horizontal(1));
            let [body, keys] = Layout::vertical([Fill(1), Length(1)]).areas(block.inner(area));
            frame.render_widget(block, area);
            frame.render_widget(
                Paragraph::new(description_lines(text).collect::<Vec<_>>())
                    .wrap(Wrap { trim: false })
                    .scroll((panel.scroll, 0)),
                body,
            );
            frame.render_widget(
                hotkeys("[Ctrl+S] Apply displayed change  [PgUp/PgDn] Read  [Esc] Cancel"),
                keys,
            );
            return;
        }
        if let Some(a) = &panel.analysis {
            let block = rule(Borders::ALL, controls.prefs.theme)
                .title(" Suggest a review skill ")
                .padding(Padding::horizontal(1));
            let [body, status, keys] =
                Layout::vertical([Fill(1), Length(1), Length(1)]).areas(block.inner(area));
            frame.render_widget(block, area);
            frame.render_widget(
                Paragraph::new(description_lines(&a.text()).collect::<Vec<_>>())
                    .wrap(Wrap { trim: false })
                    .scroll((panel.scroll, 0)),
                body,
            );
            frame.render_widget(safe(&panel.notice), status);
            frame.render_widget(hotkeys(a.keys()), keys);
            return;
        }
        let block = rule(Borders::ALL, controls.prefs.theme)
            .title(" Review skill recommendations ")
            .padding(Padding::horizontal(1));
        let [head, rows, detail, status, keys] =
            Layout::vertical([Length(1), Percentage(36), Fill(1), Length(1), Length(2)])
                .areas(block.inner(area));
        frame.render_widget(block, area);
        frame.render_widget(
            format!(
                "{}   Filter: {}",
                safe(panel.label()),
                safe(panel.search.as_deref().unwrap_or("all"))
            )
            .dim(),
            head,
        );
        let items = panel.rows();
        let first = page(panel.selected, rows.height);
        for (y, (_, item)) in items
            .iter()
            .skip(first)
            .take(rows.height.into())
            .enumerate()
        {
            let label = item.status();
            let text = format!(
                "{label:<24}{}",
                safe(item.wording.lines().next().unwrap_or_default())
            );
            let rect = Rect::new(rows.x, rows.y + y as u16, rows.width, 1);
            frame.render_widget(text, rect);
            if first + y == panel.selected {
                let bg = if controls.prefs.theme == Theme::Light {
                    Color::Rgb(226, 230, 235)
                } else {
                    Color::Rgb(66, 66, 66)
                };
                frame.buffer_mut().set_style(rect, Style::new().bg(bg));
            }
            if panel.editing.is_none() && panel.companion.is_none() {
                hits.add(rect, Target::Skill(first + y));
            }
        }
        let mut scroll = panel.scroll;
        let text = if let Some((body, i)) = &panel.editing {
            scroll = Paragraph::new(format!("{}▏", &body[..i.cursor]))
                .wrap(Wrap { trim: false })
                .line_count(detail.width)
                .saturating_sub(detail.height.into()) as u16;
            i.display(body, controls.prefs.theme == Theme::Ascii)
        } else if let Some(name) = &panel.companion {
            format!(
                "Personal OpenCode skill name: {name}│\nUse this rule alongside that skill when configured. Its file stays unchanged."
            )
        } else if let Some((i, item)) = items.get(panel.selected) {
            let warning = panel
                .conflict(*i)
                .map(|text| format!("Possible conflict: {text}\n"))
                .unwrap_or_default();
            let change = match item.revision_of {
                Some(id) => format!("Revise rule {}", id + 1),
                None => format!("Rule {}", i + 1),
            };
            format!(
                "{warning}{change} · {} · Local reviews {:?}\n{}\n\n{}",
                item.repository.as_deref().unwrap_or("Workspace"),
                item.reviews,
                item.wording,
                item.reason
            )
        } else {
            "No recommendations to show.".into()
        };
        frame.render_widget(
            Paragraph::new(description_lines(&text).collect::<Vec<_>>())
                .wrap(Wrap { trim: false })
                .scroll((scroll, 0)),
            detail,
        );
        frame.render_widget(safe(&panel.notice).dim(), status);
        let shortcuts = if panel.companion.is_some() {
            "[Enter] Preview changes  [Esc] Cancel"
        } else if panel.editing.is_some() {
            "[Ctrl+S] Save  [Ctrl+K] Keep separate revision  [Esc] Cancel"
        } else if panel.searching {
            "[Enter] Apply filter  [Esc] Clear"
        } else {
            "[a] Approve  [d] Disapprove  [e] Edit"
        };
        let [first, second] = Layout::vertical([Length(1), Length(1)]).areas(keys);
        frame.render_widget(hotkeys(shortcuts), first);
        if panel.editing.is_none() && panel.companion.is_none() && !panel.searching {
            if panel.more {
                frame.render_widget(hotkeys("[l] Link skill  [x] Disable  [u] Remove"), first);
                if panel.notice.is_empty() {
                    frame.render_widget(hotkeys("[/] Find  [r] Reload  [Tab] Account"), status);
                }
            }
            frame.render_widget(hotkeys("[p] Preview changes  [m] More  [Esc] Back"), second);
        }
        return;
    }
    if let Some(exit) = controls.exit {
        hits.clear();
        let area = frame.area().centered(Max(52), Max(7));
        clear_overlay(frame, area);
        let block = rule(Borders::ALL, controls.prefs.theme)
            .title(" Quit RedNib ")
            .padding(Padding::horizontal(1));
        let status = if exit == crate::controls::Exit::Waiting {
            "Waiting for agent reviews to finish…"
        } else if controls.findings.paused {
            "Queue paused. Return to resume it."
        } else {
            "[w] Wait for agent reviews, then quit"
        };
        frame.render_widget(
            Paragraph::new(vec![
                hotkeys(status),
                hotkeys("[c] Cancel agent reviews and quit"),
                hotkeys("[Esc] Return to RedNib"),
            ])
            .block(block)
            .wrap(Wrap { trim: true }),
            area,
        );
        return;
    }
    if let Some(t) = &controls.local.tabs {
        hits.clear();
        let area = frame.area().centered(Max(78), Max(16));
        clear_overlay(frame, area);
        let block = rule(Borders::ALL, controls.prefs.theme)
            .title(format!(" {} ", t.title))
            .padding(Padding::horizontal(1));
        let [search, rows, keys] =
            Layout::vertical([Length(1), Fill(1), Length(1)]).areas(block.inner(area));
        frame.render_widget(block, area);
        frame.render_widget(
            if t.query.is_empty() {
                "Type to filter".dim()
            } else {
                format!("Filter: {}", safe(&t.query)).into()
            },
            search,
        );
        let first = page(t.selected, rows.height);
        if t.matches().next().is_none() {
            frame.render_widget(
                if t.title != "Review tabs" {
                    "No matching destinations"
                } else if t.query.is_empty() {
                    "No unfinished reviews"
                } else {
                    "No matching reviews"
                },
                rows,
            );
        }
        for (y, (action, label)) in t.matches().skip(first).take(rows.height.into()).enumerate() {
            let current = controls
                .local
                .active
                .as_ref()
                .is_some_and(|s| *action == format!("tab {}", s.id));
            let label = safe(label);
            let label = if action.starts_with("jump-file ") {
                path_suffix(
                    &label,
                    usize::from(rows.width.saturating_sub(3)),
                    controls.prefs.theme == Theme::Ascii,
                )
            } else {
                label
            };
            marked_row(
                frame,
                rows,
                y,
                &label,
                first + y == t.selected,
                if current { "current" } else { "" },
            );
            hits.add(
                Rect::new(rows.x, rows.y + y as u16, rows.width, 1),
                Target::ReviewTab(first + y),
            );
        }
        frame.render_widget(hotkeys("[Enter] Open  [Esc] Cancel"), keys);
    }
    if let Some((current, selected)) = controls.preference {
        use crate::controls::Preference;
        use rednib_infra::settings::{AnnotationHints::*, Startup};
        let choices = current.choices();
        let count = choices.len() as u16;
        let area = frame.area().centered(Max(56), Max(count + 6));
        clear_overlay(frame, area);
        hits.clear();
        let block = rule(Borders::ALL, controls.prefs.theme)
            .padding(Padding::horizontal(1))
            .title(match current {
                Preference::Startup(_) => " Startup preferences ",
                Preference::Hints(_) => " Annotation hints ",
            });
        let inner = block.inner(area);
        frame.render_widget(block, area);
        let [rows, detail, keys] =
            Layout::vertical([Length(count), Fill(1), Length(1)]).areas(inner);
        let first = page(selected, rows.height);
        for (y, choice) in choices
            .iter()
            .skip(first)
            .take(rows.height.into())
            .enumerate()
        {
            let label = if current == *choice {
                format!("{}  (current)", choice.label())
            } else {
                choice.label().into()
            };
            row(frame, rows, y, &label, first + y == selected);
            hits.add(
                Rect::new(rows.x, rows.y + y as u16, rows.width, 1),
                Target::Preference(first + y),
            );
        }
        let description = match choices[selected] {
            Preference::Startup(Startup::Repositories) => {
                "Choose from pinned, recent and grouped repositories."
            }
            Preference::Startup(Startup::LastRepository) => {
                "Open the last repository inbox for this account."
            }
            Preference::Startup(Startup::LastReview) => {
                "Resume the last active local review. Skip paused reviews."
            }
            Preference::Hints(MarkersOnly) => "Keep gutter markers. Use Open to read items.",
            Preference::Hints(OneLine) => "Preview one item or show counts for multiple items.",
            Preference::Hints(PerType) => {
                "Preview each type separately. Show a count when several items share a type."
            }
            Preference::Hints(PerItem) => "Show the first line of every item beneath the code.",
        };
        frame.render_widget(
            Paragraph::new(description).wrap(Wrap { trim: true }).dim(),
            detail,
        );
        frame.render_widget(hotkeys("[Enter] Save   [Esc] Cancel"), keys);
    }
}
fn colors(frame: &mut Frame, controls: &Controls) {
    let theme = controls.prefs.theme;
    let mono = controls.plain || matches!(theme, Theme::Mono | Theme::Ascii);
    let accent = rgb(controls
        .resolved
        .as_ref()
        .and_then(|r| r.settings.appearance.accent)
        .unwrap_or(if theme == Theme::Light {
            Accent([153, 28, 88])
        } else {
            Accent::ROSE
        }));
    for cell in &mut frame.buffer_mut().content {
        let accented = cell.fg == ACCENT;
        if accented && cell.symbol() == "▶" && !controls.prefs.show_icons() {
            cell.set_symbol(">");
        }
        if accented {
            cell.fg = accent;
        }
        if mono {
            cell.fg = Color::Reset;
            cell.bg = Color::Reset;
            continue;
        }
        // Resolve the selection independently of foreground and typography.
        if cell.modifier.contains(Modifier::REVERSED) {
            cell.modifier.remove(Modifier::REVERSED);
            if cell.bg == Color::Reset {
                cell.bg = if theme == Theme::Light {
                    Color::Rgb(226, 230, 235)
                } else {
                    Color::Rgb(66, 66, 66)
                };
            }
        }
        if theme == Theme::Light {
            if cell.bg == Color::Reset {
                cell.bg = Color::White;
            }
            cell.fg = light_foreground(cell.fg);
        } else if theme != Theme::Terminal {
            cell.fg = dark_foreground(cell.fg);
            if cell.bg == Color::Reset {
                cell.bg = Color::Rgb(25, 25, 25);
            }
            if cell.fg == Color::Reset {
                cell.fg = Color::White;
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
            .draw(|f| draw(f, app, &mut Controls::default(), &mut Hits::default()))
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
    fn destination_picker_keeps_long_filenames_visible() {
        let mut app = App::load(&Demo);
        let _ = app.dispatch(Action::Open);
        let mut c = Controls::default();
        let mut terminal = Terminal::new(TestBackend::new(48, 16)).unwrap();
        let draw = |term: &mut Terminal<TestBackend>, c: &mut Controls, app: &App| {
            term.draw(|f| draw(f, app, c, &mut Hits::default()))
                .unwrap();
            term.backend()
                .buffer()
                .content
                .iter()
                .map(|cell| cell.symbol())
                .collect::<String>()
        };
        app.changes[0].files[0].path = format!("{}editor.rs", "nested/".repeat(20));
        c.local_action(
            &mut app.changes[0],
            app.state.review.as_mut().unwrap(),
            "destinations",
        )
        .unwrap();
        assert!(draw(&mut terminal, &mut c, &app).contains("editor.rs"));
        c.tabs_key(crossterm::event::KeyCode::Char('z').into());
        assert!(draw(&mut terminal, &mut c, &app).contains("No matching destinations"));
        c.tabs_key(crossterm::event::KeyCode::Backspace.into());
        c.tabs_key(crossterm::event::KeyCode::Down.into());
        c.tabs_key(crossterm::event::KeyCode::Up.into());
        c.tabs_key(crossterm::event::KeyCode::Esc.into());
        assert_eq!(app.state.review.as_ref().unwrap().open, 0);
        c.local.tabs = Some(crate::local::Tabs::new(
            "Review tabs",
            vec![("tab 1".into(), "org/ui #42  Update labels".into())],
        ));
        assert!(draw(&mut terminal, &mut c, &app).contains("org/ui #42  Update labels"));
        c.local.tabs = Some(crate::local::Tabs::new("Review tabs", vec![]));
        assert!(draw(&mut terminal, &mut c, &app).contains("No unfinished reviews"));
        c.tabs_key(crossterm::event::KeyCode::Char('x').into());
        assert!(draw(&mut terminal, &mut c, &app).contains("No matching reviews"));
    }
    #[test]
    fn local_gitlab_preview_has_no_publish_shortcut() {
        let mut app = App::load(&Demo);
        let _ = app.dispatch(Action::Open);
        let mut c = Controls::default();
        c.gitlab = true;
        c.board.visible = true;
        c.board.preview = true;
        let mut term = Terminal::new(TestBackend::new(80, 30)).unwrap();
        term.draw(|f| draw(f, &app, &mut c, &mut Hits::default()))
            .unwrap();
        let text = term
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();
        assert!(text.contains("GitLab /") && !text.contains("F8"));
    }

    #[test]
    fn linked_reply_separates_thread_messages_from_the_local_draft() {
        use rednib_core::{discussion::*, session::Work};
        let thread = Thread {
            id: "t".into(),
            viewer_can_reply: true,
            messages: ["Question", "Response"]
                .map(|body| Message {
                    body: body.into(),
                    author: Some(Person {
                        login: body.to_lowercase(),
                    }),
                    ..Default::default()
                })
                .into(),
            ..Default::default()
        };
        let mut reply = thread.reply("head").unwrap();
        reply.text = "My local reply".into();
        let work = Work {
            items: vec![reply],
            discussion: Some(Discussion {
                threads: vec![thread],
                ..Default::default()
            }),
            ..Default::default()
        };
        let mut app = App::load(&Demo);
        let _ = app.dispatch(Action::Open);
        let mut c = Controls::default();
        c.local.groups = crate::groups::Groups::collect(
            &work,
            &app.changes[0],
            app.state.review.as_ref().unwrap(),
            false,
        );
        let g = c.local.groups.as_ref().unwrap();
        let height = annotations::height(g, &work, 64);
        let mut term = Terminal::new(TestBackend::new(64, height)).unwrap();
        term.draw(|f| annotations::panel(f, f.area(), &mut Hits::default(), &c, g, &work, &app))
            .unwrap();
        let rows: Vec<String> = term
            .backend()
            .buffer()
            .content
            .chunks(64)
            .map(|row| row.iter().map(|cell| cell.symbol()).collect())
            .collect();
        assert!(rows.iter().any(|s| s.contains("@question")), "{rows:?}");
        for label in ["@response", "Unpublished reply"] {
            let row = rows.iter().find(|s| s.contains(label)).unwrap();
            assert!(row.starts_with('├') && row.ends_with('┤'), "{row}");
        }
        assert!(rows[height as usize - 4].contains("My local reply"));
        let mut short = Terminal::new(TestBackend::new(64, 8)).unwrap();
        c.prefs.theme = Theme::Ascii;
        for (scroll, expected) in [(0, " PgDn "), (5, " PgUp ")] {
            c.local.groups.as_mut().unwrap().scroll = scroll;
            short
                .draw(|f| {
                    annotations::panel(
                        f,
                        f.area(),
                        &mut Hits::default(),
                        &c,
                        c.local.groups.as_ref().unwrap(),
                        &work,
                        &app,
                    )
                })
                .unwrap();
            let screen: String = short
                .backend()
                .buffer()
                .content
                .iter()
                .map(|cell| cell.symbol())
                .collect();
            assert!(
                screen.contains(expected) && screen.contains("+- @response"),
                "{screen}"
            );
            assert_eq!(screen.contains("My local reply"), scroll > 0);
        }
        c.local.groups = None;
        c.prefs.theme = Theme::Terminal;
        c.board.data = work.discussion.clone();
        c.board.visible = true;
        let mut term = Terminal::new(TestBackend::new(80, 30)).unwrap();
        term.draw(|f| draw(f, &app, &mut c, &mut Hits::default()))
            .unwrap();
        let screen: String = term
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect();
        let (_, after) = screen.split_once("Question").unwrap();
        assert!(after.split_once("@response").unwrap().0.contains("────"));
        c.local.active = Some(rednib_core::session::Session {
            id: 1,
            version: 1,
            source: app.changes[0].clone(),
            work: work.clone(),
        });
        let d = c.board.data.as_mut().unwrap();
        d.threads.push(Thread {
            id: "old".into(),
            is_outdated: true,
            original_line: Some(5),
            ..Default::default()
        });
        d.threads.push(Thread {
            id: "done".into(),
            is_resolved: true,
            ..Default::default()
        });
        let mut hits = Hits::default();
        let mut pointer = crate::mouse::Pointer::default();
        for row in [3, 5, 5] {
            term.draw(|f| draw(f, &app, &mut c, &mut hits)).unwrap();
            let screen: String = term
                .backend()
                .buffer()
                .content
                .iter()
                .map(|cell| cell.symbol())
                .collect();
            assert!(screen.contains("Outdated") && screen.contains("Resolved"));
            assert!(screen.contains(if c.board.current() == Some(0) {
                "My local reply"
            } else {
                "expand in Details"
            }));
            use crossterm::event::*;
            let _ = pointer.handle(
                MouseEvent {
                    kind: MouseEventKind::Down(MouseButton::Left),
                    column: 10,
                    row,
                    modifiers: KeyModifiers::NONE,
                },
                &hits,
                &mut c,
                &mut app,
            );
        }
        assert_eq!(c.board.current(), Some(2));
        assert_eq!(c.submitted.take().as_deref(), Some("thread"));
        c.board.visible = false;
        let _ = pointer.handle(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
                column: 10,
                row: 5,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            &hits,
            &mut c,
            &mut app,
        );
        assert!(c.submitted.is_none());
        c.board.visible = true;
        c.local.active = None;
        c.board.preview = true;
        c.board.fresh = true;
        term.draw(|f| draw(f, &app, &mut c, &mut Hits::default()))
            .unwrap();
        assert!(
            !term
                .backend()
                .buffer()
                .content
                .iter()
                .map(|cell| cell.symbol())
                .collect::<String>()
                .contains("F8")
        );
    }

    #[test]
    fn pull_columns_keep_metadata_separate_from_long_titles() {
        use rednib_core::inbox::Pull;
        let mut app = App::load(&Demo);
        app.changes = [216, 10001]
            .map(|number| {
                Pull {
                    id: number,
                    number,
                    repo: "org/ui".into(),
                    author: "sam".into(),
                    title: if number == 216 {
                        "界".repeat(100)
                    } else {
                        "Review changes".into()
                    },
                    draft: number == 10001,
                    ..Default::default()
                }
                .row(0)
            })
            .into();
        app.changes[0].pinned = true;
        app.state = rednib_core::State::initial(&app.changes);
        app.state.preview_hidden = true;
        for width in [40, 72, 132] {
            let mut term = Terminal::new(TestBackend::new(width, 12)).unwrap();
            term.draw(|f| {
                inbox(
                    f,
                    &app,
                    f.area(),
                    &mut Hits::default(),
                    &mut Controls::default(),
                );
            })
            .unwrap();
            let buf = term.backend().buffer();
            let text = |y| (0..width).map(|x| buf[(x, y)].symbol()).collect::<String>();
            assert!(text(2).contains("#10001  ✎ Review changes"));
            let title = text(0).find("Title").unwrap() as u16;
            assert_eq!(buf[(title, 1)].symbol(), "界");
            assert_eq!(buf[(title, 2)].symbol(), "R");
            assert_eq!(buf[(title - 2, 1)].symbol(), " ");
            assert_eq!(buf[(width - 3, 1)].symbol(), "📌");
            assert!(text(1).contains('…'));
            if width >= 72 {
                let x = text(0).find("Author").unwrap() as u16;
                assert_eq!(buf[(x, 1)].symbol(), "@");
                assert_eq!(buf[(x, 2)].symbol(), "@");
            } else {
                assert!(!text(0).contains("Author"));
            }
            let mut c = Controls::default();
            c.prefs.icons = false;
            term.draw(|f| {
                inbox(f, &app, f.area(), &mut Hits::default(), &mut c);
            })
            .unwrap();
            assert_eq!(term.backend().buffer()[(title - 2, 2)].symbol(), "D");
        }
    }

    #[test]
    fn repository_headers_skip_navigation_and_repeat_on_short_pages() {
        use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
        let mut app = App::load(&Demo);
        app.changes = ["studio/site", "lab/api", "lab/docs", "lab/web", "team/ui"]
            .into_iter()
            .enumerate()
            .map(|(i, name)| rednib_core::Change {
                id: i as u64,
                project: name.into(),
                pinned: i == 0,
                ..Default::default()
            })
            .collect();
        app.state.selected = Some(0);
        app.state.preview_hidden = true;
        let mut c = Controls::default();
        c.inbox_label = "Repositories";
        let mut term = Terminal::new(TestBackend::new(50, 12)).unwrap();
        let rows = std::mem::take(&mut app.changes);
        c.picker.load(&mut app, rows, vec![], [(0, 4)].into());
        let mut hits = Hits::default();
        term.draw(|f| {
            inbox(f, &app, f.area(), &mut hits, &mut c);
        })
        .unwrap();
        let buf = term.backend().buffer();
        let line = |y: u16| (0..50).map(|x| buf[(x, y)].symbol()).collect::<String>();
        for y in [1, 4, 9] {
            assert!(line(y).trim().is_empty());
        }
        assert!(line(2).starts_with("  Pinned"));
        assert!(line(3).contains("site") && line(3).contains("studio") && line(3).contains('4'));
        assert!(line(5).starts_with("  lab  (3)"));
        assert_eq!(line(6).trim(), "api");
        assert!(line(10).starts_with("  team  (1)"));
        c.prefs.theme = Theme::Ascii;
        term.draw(|f| {
            inbox(f, &app, f.area(), &mut hits, &mut c);
        })
        .unwrap();
        let buf = term.backend().buffer();
        assert_eq!(buf[(16, 2)].symbol(), " ");
        c.prefs.theme = Theme::Dark;
        let mut pointer = crate::mouse::Pointer::default();
        for (row, expected) in [(4, 0), (7, 2), (11, 4), (5, 1)] {
            let event = MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: 5,
                row,
                modifiers: KeyModifiers::NONE,
            };
            let _ = pointer.handle(event, &hits, &mut c, &mut app);
            assert_eq!(app.state.selected, Some(expected));
        }
        assert_eq!(app.changes.len(), 3);
        let _ = c.invoke(&mut app, Command::Review(Action::Open));
        assert_eq!(app.changes.len(), 5);
        assert!(app.state.review.is_none());
        for height in 1..=8 {
            for i in 0..app.changes.len() {
                app.state.selected = Some(i as u64);
                hits.clear();
                term.draw(|f| {
                    inbox(f, &app, Rect::new(0, 0, 50, height), &mut hits, &mut c);
                })
                .unwrap();
                let buf = term.backend().buffer();
                let y = (0..height).find(|&y| buf[(0, y)].symbol() == "▶").unwrap();
                let text = (0..50).map(|x| buf[(x, y)].symbol()).collect::<String>();
                assert!(text.contains(app.changes[i].project.split_once('/').unwrap().1));
                if height > 1 {
                    assert!(y > 0)
                }
            }
        }
    }
    #[test]
    fn pins_stay_inside_the_list_beside_wide_titles() {
        let mut app = App::load(&Demo);
        app.changes[0].pinned = true;
        app.changes[0].title = "界".repeat(100);
        app.changes[1].pinned = true;
        for (theme, icon, width) in [(Theme::Dark, "📌", 2), (Theme::Ascii, "Pin", 3)] {
            let mut controls = Controls::default();
            controls.prefs.theme = theme;
            let mut term = Terminal::new(TestBackend::new(120, 20)).unwrap();
            let mut list = Rect::default();
            term.draw(|f| list = inbox(f, &app, f.area(), &mut Hits::default(), &mut controls))
                .unwrap();
            let buf = term.backend().buffer();
            for y in 0..2 {
                let x = list.right() - 1 - width;
                assert_eq!(buf[(x - 1, y)].symbol(), " ");
                let marker: String = (x..x + width).map(|col| buf[(col, y)].symbol()).collect();
                assert_eq!(marker.trim_end(), icon);
                assert_eq!(buf[(list.right() - 1, y)].symbol(), " ");
            }
        }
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
        term.draw(|f| draw(f, &app, &mut c, &mut Hits::default()))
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
    fn preview_wheel_scrolls_without_moving_the_inbox_selection() {
        let mut app = App::load(&Demo);
        app.changes[0].description = "long description\n".repeat(30);
        let mut c = Controls::default();
        let mut term = Terminal::new(TestBackend::new(120, 16)).unwrap();
        let mut hits = Hits::default();
        term.draw(|f| draw(f, &app, &mut c, &mut hits)).unwrap();
        let initial = term.backend().buffer().clone();
        let before = app.state.clone();
        let mut pointer = crate::mouse::Pointer::default();
        let wheel = crossterm::event::MouseEvent {
            kind: crossterm::event::MouseEventKind::ScrollDown,
            column: 80,
            row: 5,
            modifiers: crossterm::event::KeyModifiers::NONE,
        };
        let _ = pointer.handle(wheel, &hits, &mut c, &mut app);
        term.draw(|f| draw(f, &app, &mut c, &mut hits)).unwrap();
        assert_eq!(before, app.state);
        assert!(term.backend().buffer() != &initial);
        let scrolled = term.backend().buffer().clone();
        use crossterm::event::{MouseButton, MouseEventKind};
        for (kind, offset) in [
            (MouseEventKind::Down(MouseButton::Left), 1),
            (MouseEventKind::ScrollUp, 0),
        ] {
            let _ = pointer.handle(
                crossterm::event::MouseEvent { kind, ..wheel },
                &hits,
                &mut c,
                &mut app,
            );
            assert_eq!(c.preview_offset, offset);
            assert_eq!(app.state, before);
        }
        let home = tempfile::tempdir().unwrap();
        let path = home.path().join("settings.toml");
        c.config = Some(path.clone());
        for preset in ["standard", "vim"] {
            std::fs::write(&path, format!("[keyboard]\npreset='{preset}'")).unwrap();
            c.reload();
            assert!(c.notice.is_empty());
            for (key, expected) in [('[', &initial), ('[', &initial), (']', &scrolled)] {
                let _ = c.key(&mut app, crossterm::event::KeyCode::Char(key).into());
                term.draw(|f| draw(f, &app, &mut c, &mut hits)).unwrap();
                assert_eq!(term.backend().buffer(), expected);
                assert_eq!(before, app.state);
            }
        }
        for action in [Action::Down, Action::Up] {
            let _ = app.dispatch(action);
            term.draw(|f| draw(f, &app, &mut c, &mut hits)).unwrap();
        }
        assert_eq!(term.backend().buffer(), &initial);
    }

    #[test]
    fn resize_preserves_split_preferences_and_selection() {
        let mut app = App::load(&Demo);
        let _ = app.dispatch(Action::Open);
        let mut c = Controls::default();
        c.prefs.theme = Theme::Mono;
        app.changes[0].files[0].lines[1].text = "long line ".repeat(64);
        let view = app.state.review.as_mut().unwrap();
        view.split = true;
        view.origin = Some(0);
        view.line = 1;
        view.options.wrap = false;
        view.horizontal = 8;
        let initial = app.state.clone();
        for width in [120, 96, 95, 80, 79, 64, 120] {
            app.state.review.as_mut().unwrap().split = width >= 80;
            let before = app.state.clone();
            let mut term = Terminal::new(TestBackend::new(width, 24)).unwrap();
            term.draw(|f| draw(f, &app, &mut c, &mut Hits::default()))
                .unwrap();
            let text: String = term
                .backend()
                .buffer()
                .content
                .iter()
                .map(|cell| cell.symbol())
                .collect();
            assert_eq!(
                text.contains("CHANGELOG.md"),
                width >= 96,
                "{width}: {text}"
            );
            assert_eq!(
                text.contains("Before") && text.contains("After"),
                width >= 80,
                "{width}: {text}"
            );
            assert!(text.contains("Wrap"), "{text}");
            assert_eq!(app.state, before);
            app.state.review.as_mut().unwrap().focus = Pane::Files;
            term.draw(|f| draw(f, &app, &mut c, &mut Hits::default()))
                .unwrap();
            let files: String = term
                .backend()
                .buffer()
                .content
                .iter()
                .map(|cell| cell.symbol())
                .collect();
            assert!(files.contains("CHANGELOG.md"));
            app.state.review.as_mut().unwrap().focus = Pane::Code;
        }
        assert_eq!(initial, app.state);
        let view = app.state.review.as_mut().unwrap();
        view.horizontal = 0;
        view.split = false;
        let mut term = Terminal::new(TestBackend::new(64, 24)).unwrap();
        let mut hits = Hits::default();
        let mut tiny = Terminal::new(TestBackend::new(15, 12)).unwrap();
        tiny.draw(|f| draw(f, &app, &mut c, &mut hits)).unwrap();
        term.draw(|f| draw(f, &app, &mut c, &mut hits)).unwrap();
        let cells = &term.backend().buffer().content;
        let text: String = cells.iter().map(|cell| cell.symbol()).collect();
        assert!(text.contains("Wrap >"));
        let index = text.chars().take_while(|ch| *ch != 'W').count();
        use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
        let _ = crate::mouse::Pointer::default().handle(
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: (index % 64) as u16,
                row: (index / 64) as u16,
                modifiers: KeyModifiers::NONE,
            },
            &hits,
            &mut c,
            &mut app,
        );
        assert_eq!(c.submitted.as_deref(), Some("wrap"));
    }
    #[test]
    fn brackets_follow_focus_and_respect_hidden_previews() {
        use crossterm::event::KeyCode::Char;
        let mut app = App::load(&Demo);
        let mut c = Controls::default();
        app.state.preview_hidden = true;
        let _ = c.key(&mut app, Char(']').into());
        assert_eq!(c.preview_offset, 0);
        let _ = app.dispatch(Action::Open);
        for (key, offset) in [(']', 8), ('[', 0), ('[', 0)] {
            let _ = c.key(&mut app, Char(key).into());
            assert_eq!(app.state.review.as_ref().unwrap().horizontal, offset);
        }
        app.state.review.as_mut().unwrap().focus = Pane::Files;
        let _ = c.key(&mut app, Char(']').into());
        assert_eq!(app.state.review.unwrap().horizontal, 0);
        assert_eq!(c.preview_offset, 0);
    }

    #[test]
    fn dialog_takes_focus_and_keeps_the_end_of_long_input_visible() {
        let mut app = App::load(&Demo);
        let mut c = Controls::default();
        let _ = c.invoke(&mut app, Command::Queue);
        c.prompt = Some(format!("filter {}TAIL", "界".repeat(120)));
        let mut term = Terminal::new(TestBackend::new(50, 24)).unwrap();
        term.draw(|f| draw(f, &app, &mut c, &mut Hits::default()))
            .unwrap();
        let cells = &term.backend().buffer().content;
        let text: String = cells.iter().map(|cell| cell.symbol()).collect();
        assert!(text.contains("TAIL"));
        assert!(!text.contains("Toggle preview"));
        assert!(
            !cells
                .iter()
                .any(|cell| cell.modifier.contains(Modifier::REVERSED))
        );
    }

    #[test]
    fn details_mouse_and_keys_share_one_cursor() {
        use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
        let mut app = App::load(&Demo);
        app.changes[0].files.clear();
        let mut c = Controls::default();
        let _ = c.invoke(&mut app, Command::Review(Action::Open));
        let mut term = Terminal::new(TestBackend::new(96, 18)).unwrap();
        let mut hits = Hits::default();
        term.draw(|f| draw(f, &app, &mut c, &mut hits)).unwrap();
        let mut pointer = crate::mouse::Pointer::default();
        let click = MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 5,
            row: 4,
            modifiers: crossterm::event::KeyModifiers::NONE,
        };
        let _ = pointer.handle(click, &hits, &mut c, &mut app);
        assert_eq!(c.details.row, 2);
        let _ = pointer.handle(
            MouseEvent {
                kind: MouseEventKind::ScrollDown,
                ..click
            },
            &hits,
            &mut c,
            &mut app,
        );
        assert_eq!(c.details.row, 3);
        let _ = c.invoke(&mut app, Command::Review(Action::Up));
        assert_eq!(c.details.row, 2);
    }

    #[test]
    fn details_have_one_visible_cursor_and_no_file_commands() {
        use Action::*;
        let mut app = App::load(&Demo);
        app.changes[0].files.clear();
        app.changes[0].description = format!("{}END", "wrapped words ".repeat(80));
        let mut c = Controls::default();
        let _ = c.invoke(&mut app, Command::Review(Open));
        let mut term = Terminal::new(TestBackend::new(48, 12)).unwrap();
        let mut hits = Hits::default();
        let mut render = |app: &App, c: &mut Controls| {
            term.draw(|f| draw(f, app, c, &mut hits)).unwrap();
            term.backend()
                .buffer()
                .content
                .iter()
                .map(|cell| cell.symbol())
                .collect::<String>()
        };
        let before = render(&app, &mut c);
        for action in [Left, Right, Open] {
            let _ = c.invoke(&mut app, Command::Review(action));
            assert_eq!(render(&app, &mut c), before);
        }
        assert!(before.contains("▶ ") && before.contains("Back") && !before.contains("Files"));
        let _ = c.invoke(&mut app, Command::Review(Down));
        assert_ne!(before, render(&app, &mut c));
        for _ in 0..100 {
            let _ = c.invoke(&mut app, Command::Review(Down));
        }
        assert!(render(&app, &mut c).contains("▶ Diff details"));
        let _ = c.invoke(&mut app, Command::Review(Back));
        assert!(app.state.review.is_none());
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
    fn inbox_preview_divider_uses_the_same_gray_in_both_layouts() {
        let app = App::load(&Demo);
        let mut c = Controls::default();
        for width in [90, 120] {
            let mut term = Terminal::new(TestBackend::new(width, 36)).unwrap();
            for theme in [Theme::Terminal, Theme::Dark] {
                c.prefs.theme = theme;
                term.draw(|f| draw(f, &app, &mut c, &mut Hits::default()))
                    .unwrap();
                let buf = term.backend().buffer();
                let symbol = if width < 96 { "─" } else { "│" };
                let divider = buf
                    .content
                    .iter()
                    .find(|cell| cell.symbol() == symbol)
                    .unwrap();
                assert_eq!(divider.fg, Color::Rgb(78, 78, 78));
            }
        }
    }

    #[test]
    fn compact_preview_keeps_revisions_in_details() {
        let mut app = App::load(&Demo);
        let hash = "a".repeat(40);
        let row = rednib_core::inbox::Pull {
            id: 1,
            number: 9,
            title: "A change with a long title ".repeat(3),
            repo: "org/ui".into(),
            body: "Preserve the cursor".into(),
            source: "topic".into(),
            fork: Some("ren/ui".into()),
            target: "main".into(),
            revision: hash.clone(),
            author: "ren".into(),
            ci: Some("passed".into()),
            ..Default::default()
        }
        .row(0);
        app.changes = vec![row];
        app.state.selected = Some(1);
        let mut c = Controls::default();
        c.connected_inbox = true;
        for width in [80, 120] {
            let mut t = Terminal::new(TestBackend::new(width, 36)).unwrap();
            let mut render = |c: &mut Controls| {
                t.draw(|f| draw(f, &app, c, &mut Hits::default())).unwrap();
                t.backend()
                    .buffer()
                    .content
                    .iter()
                    .map(|cell| cell.symbol())
                    .collect::<String>()
            };
            let text = render(&mut c);
            assert!(
                text.contains("Preserve the cursor")
                    && text.contains("ren/ui:topic -> main")
                    && text.contains("CI passed")
            );
            assert!(!text.contains(&hash) && !text.contains("review unknown"));
            c.inspect = true;
            c.review_info = true;
            assert!(render(&mut c).contains(&hash));
            c.inspect = false;
        }
        assert!(app.state.review.is_none() && c.local.active.is_none());
        app.changes[0].number = None;
        app.changes[0].inbox_row = None;
        assert!(!screen(&app, 120, 36).contains("#0"));
        app.changes.clear();
        assert!(
            c.binding(&app, Command::Details)
                .disabled(&app, &c)
                .is_some()
        );
    }
    #[test]
    fn boundary_clearance() {
        let mut app = App::load(&Demo);
        app.changes[0].title = "X".repeat(150);
        app.changes[0].description = "body ".repeat(50);
        let mut terminal = Terminal::new(TestBackend::new(120, 36)).unwrap();
        terminal
            .draw(|f| draw(f, &app, &mut Controls::default(), &mut Hits::default()))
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
    fn cursor_motion_preserves_text_styles() {
        use rednib_core::inbox::Pull;
        for theme in [Theme::Dark, Theme::Light, Theme::Terminal, Theme::Enhanced] {
            let mut app = App::load(&Demo);
            app.changes = [1, 2]
                .map(|id| {
                    Pull {
                        id,
                        number: id,
                        title: format!("Change {id}"),
                        author: "sam".into(),
                        repo: format!("studio/site{id}"),
                        ..Default::default()
                    }
                    .row(0)
                })
                .into();
            app.state.preview_hidden = true;
            let mut c = Controls::default();
            c.prefs.theme = theme;
            let mut term = Terminal::new(TestBackend::new(110, 24)).unwrap();
            for view in ["Inbox", "Repositories", "Commands"] {
                c.inbox_label = if view == "Repositories" {
                    view
                } else {
                    "Inbox"
                };
                if view == "Commands" {
                    let _ = c.invoke(&mut app, Command::Palette);
                }
                let mut render = |index: usize| {
                    if let Some(dialog) = &mut c.dialog {
                        dialog.selected = index
                    } else {
                        app.state.selected = Some(app.changes[index].id)
                    }
                    term.draw(|f| draw(f, &app, &mut c, &mut Hits::default()))
                        .unwrap();
                    term.backend().buffer().clone()
                };
                let first = render(0);
                let second = render(1);
                let mut changed = 0;
                for (a, b) in first.content.iter().zip(&second.content) {
                    if a.bg != b.bg && a.symbol() == b.symbol() && !a.symbol().trim().is_empty() {
                        assert_eq!(
                            (a.fg, a.modifier),
                            (b.fg, b.modifier),
                            "{theme:?} {view} {}",
                            a.symbol()
                        );
                        changed += 1;
                    }
                }
                assert!(changed >= 8, "{theme:?} {view}");
            }
        }
    }
    #[test]
    fn palette_shortcuts_survive_restart_and_reject_conflicts() {
        use crossterm::event::KeyCode::*;
        let home = tempfile::tempdir().unwrap();
        let load = || {
            let mut c = Controls::default();
            c.shortcuts = Some(home.path().join("shortcuts.toml"));
            c.config = Some(home.path().join("config.toml"));
            c.reload();
            assert!(c.notice.is_empty(), "{}", c.notice);
            c
        };
        let mut app = App::load(&Demo);
        let mut c = load();
        assert_eq!(c.shortcut_scope(&app), "Inbox");
        c.inbox_label = "Repositories";
        assert_eq!(c.shortcut_scope(&app), "Repositories");
        c.inbox_label = "Inbox";
        let _ = app.dispatch(Action::Open);
        let show = |app: &App, c: &mut Controls| {
            let mut term = Terminal::new(TestBackend::new(120, 32)).unwrap();
            term.draw(|f| draw(f, app, c, &mut Hits::default()))
                .unwrap();
            term.backend()
                .buffer()
                .content
                .iter()
                .map(|cell| cell.symbol())
                .collect::<String>()
        };
        c.prefs.footer = false;
        let initial = show(&app, &mut c);
        for hint in ["[c] Comment", "[n] Note", "[a] Ask AI"] {
            assert!(initial.contains(hint), "{hint}");
        }
        let palette = |app: &mut App, c: &mut Controls| {
            let _ = c.invoke(app, Command::Palette);
            c.dialog.as_mut().unwrap().query = "draft comment".into();
            assert_eq!(c.results(app)[0].command, Command::Explore("comment"));
        };
        palette(&mut app, &mut c);
        for (key, message) in [
            (Char('n'), "Conflicting"),
            (Char('H'), "Reserved"),
            (F(9), "Unsupported"),
            (Char('~'), "updated"),
        ] {
            let _ = c.key(&mut app, F(2).into());
            assert!(show(&app, &mut c).contains("press a shortcut"));
            let _ = c.key(&mut app, key.into());
            assert!(
                show(&app, &mut c).contains(message),
                "{:?}",
                c.dialog.as_ref().unwrap().shortcut_notice
            );
        }
        let mut c = load();
        assert!(show(&app, &mut c).contains("[~] Comment"));
        let _ = c.key(&mut app, Char('~').into());
        assert_eq!(c.submitted.take().as_deref(), Some("comment"));
        app.state.review.as_mut().unwrap().focus = Pane::Files;
        assert_eq!(c.shortcut_scope(&app), "Files");
        assert_eq!(c.binding(&app, Command::Explore("comment")).keys, ["c"]);
        app.state.review.as_mut().unwrap().focus = Pane::Code;
        palette(&mut app, &mut c);
        for key in [F(2), Esc, F(2), Backspace, Esc] {
            let _ = c.key(&mut app, key.into());
        }
        assert_eq!(
            load().binding(&app, Command::Explore("comment")).keys,
            ["c"]
        );
        std::fs::write(c.shortcuts.as_ref().unwrap(), "[").unwrap();
        c.reload();
        assert!(c.notice.contains("Invalid shortcuts"));
        assert_eq!(c.binding(&app, Command::Explore("comment")).keys, ["c"]);
        c.shortcuts = Some(home.path().to_owned());
        c.reload();
        assert!(c.notice.contains("Cannot read shortcuts"));
        c.shortcuts = None;
        std::fs::write(
            c.config.as_ref().unwrap(),
            "[keyboard.code]\n'Draft comment'=['a']\n'Private note'=[]",
        )
        .unwrap();
        c.reload();
        let overridden = show(&app, &mut c);
        assert!(overridden.contains("[a] Comment") && overridden.contains("[I] Ask AI"));
        assert!(!overridden.contains("[n] Note"));
    }

    #[test]
    fn activity_counts_each_anchor_once_and_keeps_files_separate() {
        use rednib_core::{
            annotation::{Destination::*, Item, Location},
            discussion::{Discussion, Thread},
            session::{Session, Work},
        };
        let mut app = App::load(&Demo);
        let _ = app.dispatch(Action::Open);
        let change = &app.changes[0];
        let view = app.state.review.as_ref().unwrap();
        let original = Location::capture(change, view, "").unwrap();
        let path = original.path.clone();
        let item = |destination| Item {
            original: original.clone(),
            destination,
            link: None,
            placement: None,
            replacement: None,
            text: "Text".into(),
            copied_from: None,
        };
        let work = Work {
            items: vec![item(Comment), item(Note)],
            unfinished: vec![(Some(1), item(Note)), (None, item(Instruction))],
            discussion: Some(Discussion {
                threads: vec![
                    Thread {
                        path: path.clone(),
                        messages: vec![Default::default()],
                        ..Default::default()
                    },
                    Thread {
                        path: path.clone(),
                        is_outdated: true,
                        messages: vec![Default::default()],
                        ..Default::default()
                    },
                ],
                ..Default::default()
            }),
            ..Default::default()
        };
        let counts =
            annotations::activity(Some(&work), [path.as_str(), "other", "other"].into_iter());
        assert_eq!(counts[&*path].badges().to_string(), " 1F 1N 2C 1A");
        assert_eq!(counts["other"].badges().to_string(), " 2F");
        let mut c = Controls::default();
        c.local.active = Some(Session {
            id: 1,
            version: 1,
            source: change.clone(),
            work,
        });
        let mut term = Terminal::new(TestBackend::new(100, 24)).unwrap();
        term.draw(|f| draw(f, &app, &mut c, &mut Hits::default()))
            .unwrap();
        let text: String = term
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect();
        assert!(text.contains("1N 2C 1A"), "{text}");
        c.dialog = Some(Default::default());
        assert_eq!(c.results(&app)[0].label, "Resume unfinished text");
        c.dialog = None;
        c.findings.demo = true;
        c.local.editor = Some(crate::editor::Editor::new(item(Instruction), None));
        term.draw(|f| draw(f, &app, &mut c, &mut Hits::default()))
            .unwrap();
        let text: String = term
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect();
        assert!(text.contains("Ask AI") && text.contains("[F4] Ask now"));
    }

    #[test]
    fn new_diffs_wrap_and_explicit_off_survives_restart() {
        let mut app = App::load(&Demo);
        app.changes[0].files[0] = rednib_core::Diff::parse(
            "long.md".into(),
            "@@ -0,0 +1 @@\n+one two three four five six seven eight nine ten end-of-line",
        );
        let _ = app.dispatch(Action::Open);
        assert!(screen(&app, 48, 15).contains("end-of-line"));
        assert!(screen(&app, 28, 15).contains("[a] Ask AI"));
        let home = tempfile::tempdir().unwrap();
        let file = home.path().join("interface.toml");
        let mut prefs = rednib_infra::settings::restore(&file).unwrap();
        assert!(prefs.diff.wrap);
        prefs.diff.toggle("wrap");
        rednib_infra::settings::save(&file, &prefs).unwrap();
        app.state.review.as_mut().unwrap().options =
            rednib_infra::settings::restore(&file).unwrap().diff;
        assert!(!screen(&app, 48, 15).contains("end-of-line"));
    }

    #[test]
    fn palette_aligns_shortcuts_and_separates_the_selected_description() {
        let mut app = App::load(&Demo);
        let _ = app.dispatch(Action::Open);
        let mut controls = Controls::default();
        let _ = controls.invoke(&mut app, Command::Palette);
        for width in [40, 72, 120] {
            let mut term = Terminal::new(TestBackend::new(width, 24)).unwrap();
            term.draw(|f| draw(f, &app, &mut controls, &mut Hits::default()))
                .unwrap();
            let lines: Vec<String> = term
                .backend()
                .buffer()
                .content
                .chunks(width as usize)
                .map(|cells| cells.iter().map(|c| c.symbol()).collect())
                .collect();
            let line = |s: &str| lines.iter().find(|l| l.contains(s)).unwrap();
            assert!(
                lines.iter().any(|l| l.contains('╭') && l.contains('╮')),
                "{lines:#?}"
            );
            let column = |s: &str| Span::raw(line(s).split_once(s).unwrap().0).width();
            let x = column("Shortcut");
            assert_eq!(column("[Ctrl+F]"), x);
            assert_eq!(column("[Ctrl+Alt+F]"), x);
            assert!(line("Description").contains("Draft public"));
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
                .draw(|f| draw(f, &app, &mut c, &mut Hits::default()))
                .unwrap();
            let buf = terminal.backend().buffer();
            let x = palette_area(buf.area).x;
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
    fn empty_inbox_requires_a_successful_read() {
        use rednib_infra::github::Failure::*;
        let mut app = App::load(&Demo);
        app.changes.clear();
        app.state = Default::default();
        let mut c = Controls::default();
        c.connected_inbox = true;
        assert!(
            c.binding(&app, Command::Review(Action::TogglePreview))
                .disabled(&app, &c)
                .is_some()
        );
        assert!(empty_inbox(&c).contains("Waiting"));
        let render = |c: &mut Controls| {
            let mut term = Terminal::new(TestBackend::new(80, 24)).unwrap();
            term.draw(|f| draw(f, &app, c, &mut Hits::default()))
                .unwrap();
            term.backend()
                .buffer()
                .content
                .iter()
                .map(|cell| cell.symbol())
                .collect::<String>()
        };
        c.refresh_status = Some("Loading pull requests".into());
        assert!(render(&mut c).contains("Loading proposed"));
        for (result, message) in [
            (Err(Credentials), "Sign-in required"),
            (Err(Offline), "Offline"),
            (Err(Denied), "Access unavailable"),
            (Err(Limited), "Rate limit reached"),
            (Err(Invalid), "Inbox unavailable"),
            (Ok(()), "No proposed changes"),
        ] {
            c.refresh_status = None;
            c.inbox_read = Some(result);
            let screen = render(&mut c);
            assert!(
                screen.contains(message) && !screen.contains("Toggle preview"),
                "{screen}"
            );
            assert_eq!(screen.contains("No proposed changes"), result.is_ok());
            assert_eq!(screen.contains("[r] Retry"), result.is_err());
        }
        c.inbox_back = Some("filter");
        let screen = render(&mut c);
        assert!(screen.contains("Clear filter") && screen.contains("No changes match"));
        c.inbox_label = "Repositories";
        assert!(render(&mut c).contains("No repositories"));
        c.inbox_read = Some(Err(Denied));
        assert!(render(&mut c).contains("Repository list unavailable"));
        c.refresh_status = Some("Loading repositories".into());
        assert!(render(&mut c).contains("Reading repository list"));
    }
    #[test]
    fn preview_follows_selection_and_can_be_hidden() {
        let mut app = App::load(&Demo);
        assert!(screen(&app, 120, 36).contains("Review requested"));
        let _ = app.dispatch(Action::Down);
        let narrow = screen(&app, 70, 30);
        assert!(narrow.contains("▶ #407") && narrow.contains("verified_bytes"));
        let _ = app.dispatch(Action::TogglePreview);
        assert!(!screen(&app, 70, 30).contains("verified_bytes"));
        app.changes.clear();
        assert!(screen(&app, 70, 30).contains("Connect GitHub"));
    }
    #[test]
    fn inline_hint_italicizes_only_the_single_item_preview() {
        use rednib_core::{
            annotation::{Destination, Item, Location},
            session::{Session, Work},
        };
        let mut app = App::load(&Demo);
        let _ = app.dispatch(Action::Open);
        let change = &app.changes[0];
        let item = Item {
            original: Location::capture(change, app.state.review.as_ref().unwrap(), "").unwrap(),
            destination: Destination::Note,
            text: "\n  Verify fallback\nsecond line".into(),
            copied_from: None,
            link: None,
            replacement: None,
            placement: None,
        };
        let mut c = Controls::default();
        c.local.active = Some(Session {
            id: 1,
            version: 1,
            source: change.clone(),
            work: Work {
                items: vec![item],
                ..Default::default()
            },
        });
        let mut term = Terminal::new(TestBackend::new(120, 24)).unwrap();
        for line in [0, 1] {
            app.state.review.as_mut().unwrap().line = line;
            term.draw(|frame| draw(frame, &app, &mut c, &mut Hits::default()))
                .unwrap();
            let buf = term.backend().buffer();
            let row = (0..120).map(|x| buf[(x, 4)].symbol()).collect::<String>();
            let start = row[..row.find("Verify fallback").unwrap()].chars().count() as u16;
            assert!(row.contains("1 note") && !row.contains("second line"));
            assert_eq!(row.contains("[Enter]"), line == 0);
            assert!(buf[(start, 4)].modifier.contains(Modifier::ITALIC));
            assert!(!buf[(start - 3, 4)].modifier.contains(Modifier::ITALIC));
            assert!(!buf[(start, 5)].modifier.contains(Modifier::ITALIC));
        }
    }
    #[test]
    fn reopening_saved_ranges_highlights_only_the_active_annotation() {
        use crossterm::event::KeyCode;
        use rednib_core::{
            annotation::{Destination, Item, Location},
            session::{Session, Work},
        };
        let mut app = App::load(&Demo);
        app.changes[0].files[0] = rednib_core::Diff::parse(
            "src/editor.rs".into(),
            "@@ -249,4 +249,7 @@\n outside\n first\n second\n+third\n+fourth\n+last\n next",
        );
        let _ = app.dispatch(Action::Open);
        let view = app.state.review.as_mut().unwrap();
        view.line = 5;
        let item = |start, destination| {
            let mut selected = view.clone();
            selected.origin = Some(start);
            Item {
                original: Location::capture(&app.changes[0], &selected, "").unwrap(),
                text: "Saved text".into(),
                destination,
                placement: None,
                replacement: None,
                link: None,
                copied_from: None,
            }
        };
        let mut c = Controls::default();
        c.local.active = Some(Session {
            id: 1,
            version: 1,
            source: app.changes[0].clone(),
            work: Work {
                items: vec![item(1, Destination::Comment), item(4, Destination::Note)],
                ..Default::default()
            },
        });
        for split in [true, false] {
            app.state.review.as_mut().unwrap().split = split;
            let mut term = Terminal::new(TestBackend::new(140, 24)).unwrap();
            let x = if split { 84 } else { 26 };
            for icons in [false, true] {
                c.prefs.icons = icons;
                term.draw(|f| draw(f, &app, &mut c, &mut Hits::default()))
                    .unwrap();
                let buf = term.backend().buffer();
                assert_eq!(buf[(x, 3)].symbol(), " ");
                for y in 4..8 {
                    assert_eq!(buf[(x - 1, y)].symbol(), " ");
                    assert_eq!(buf[(x + 1, y)].symbol(), " ");
                    assert_eq!(buf[(x, y)].symbol(), if icons { "●" } else { "*" });
                    assert_eq!(
                        buf[(x, y)].fg,
                        if y < 7 {
                            Color::Red
                        } else {
                            Color::Rgb(255, 145, 200)
                        }
                    );
                    if split {
                        assert_eq!(buf[(25, y)].symbol(), " ");
                    }
                }
            }
            let _ = c.invoke(&mut app, Command::Review(Action::Open));
            assert!(c.local.groups.is_some());
            for (key, start) in [
                (None, 4),
                (Some(KeyCode::Right), 7),
                (Some(KeyCode::Esc), 8),
            ] {
                if let Some(key) = key {
                    c.group_key(&app, key);
                }
                term.draw(|f| draw(f, &app, &mut c, &mut Hits::default()))
                    .unwrap();
                let buf = term.backend().buffer();
                for y in 3..=8 {
                    let cell = &buf[(139, y)];
                    assert_eq!(
                        cell.bg == Color::Rgb(66, 66, 66),
                        y >= start,
                        "row {y}, split={split}, start={start}"
                    );
                    assert!(!cell.modifier.contains(Modifier::UNDERLINED));
                    if split {
                        assert_ne!(buf[(81, y)].bg, Color::Rgb(66, 66, 66));
                    }
                }
                assert_eq!(buf[(x, 8)].symbol(), "▶");
                if key == Some(KeyCode::Esc) {
                    let x = if split { 85 } else { 27 };
                    assert_eq!(buf[(x, 9)].symbol(), "[");
                    assert!(!buf[(x, 9)].modifier.contains(Modifier::BOLD));
                }
                for y in 3..8 {
                    assert_eq!(buf[(x, y)].symbol() == "┃", y >= start);
                }
            }
        }
    }

    #[test]
    fn shift_selection_highlights_whole_lines_in_one_pane() {
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
        for split in [true, false] {
            let mut app = App::load(&Demo);
            let _ = app.dispatch(Action::Open);
            app.state.review.as_mut().unwrap().split = split;
            // This test checks fixed screen coordinates for one row per source line.
            app.state.review.as_mut().unwrap().options.wrap = false;
            let mut c = Controls::default();
            let mut term = Terminal::new(TestBackend::new(140, 24)).unwrap();
            for (key, last) in [(KeyCode::Down, 13), (KeyCode::Down, 14), (KeyCode::Up, 13)] {
                let _ = c.key(&mut app, KeyEvent::new(key, KeyModifiers::SHIFT));
                let a = app
                    .state
                    .review
                    .as_ref()
                    .unwrap()
                    .anchor(&app.changes[0])
                    .unwrap();
                assert_eq!((a.first, a.last), (12, last));
                term.draw(|f| draw(f, &app, &mut c, &mut Hits::default()))
                    .unwrap();
                let buf = term.backend().buffer();
                for y in 3..=5 {
                    assert_eq!(
                        buf[(139, y)].bg == Color::Rgb(66, 66, 66),
                        y as usize <= last - 9,
                        "split={split}, row={y}, last={last}"
                    );
                    let x = if split { 84 } else { 26 };
                    assert_eq!(buf[(x, y)].symbol() == "▶", y as usize == last - 9);
                    if (y as usize) < last - 9 {
                        assert_eq!(buf[(x, y)].symbol(), "┃");
                        assert_eq!(buf[(x, y)].fg, Color::Rgb(255, 145, 200));
                    }
                    if split {
                        assert_ne!(buf[(81, y)].bg, Color::Rgb(66, 66, 66));
                        assert!(!buf[(81, y)].modifier.contains(Modifier::UNDERLINED));
                    }
                }
            }
            let view = app.state.review.as_mut().unwrap();
            view.clear_range();
            view.side = rednib_core::source::Side::Before;
            view.line = 2;
            let _ = c.key(&mut app, KeyEvent::new(KeyCode::Up, KeyModifiers::SHIFT));
            let a = app
                .state
                .review
                .as_ref()
                .unwrap()
                .anchor(&app.changes[0])
                .unwrap();
            assert_eq!((a.first, a.last), (12, 13));
            term.draw(|f| draw(f, &app, &mut c, &mut Hits::default()))
                .unwrap();
            let buf = term.backend().buffer();
            assert_eq!(buf[(26, 3)].symbol(), "▶");
            assert_eq!(buf[(26, 5)].symbol(), "┃");
            for y in 3..=5 {
                assert_eq!(buf[(81, y)].bg == Color::Rgb(66, 66, 66), y != 4);
                if split {
                    assert_ne!(buf[(139, y)].bg, Color::Rgb(66, 66, 66));
                }
            }
            c.prefs.theme = Theme::Ascii;
            term.draw(|f| draw(f, &app, &mut c, &mut Hits::default()))
                .unwrap();
            assert_eq!(term.backend().buffer()[(26, 5)].symbol(), "|");
            c.prefs.theme = Theme::Mono;
            term.draw(|f| draw(f, &app, &mut c, &mut Hits::default()))
                .unwrap();
            assert!(
                term.backend().buffer()[(81, 5)]
                    .modifier
                    .contains(Modifier::REVERSED)
            );
            let _ = c.key(&mut app, KeyCode::Esc.into());
            assert_eq!(app.state.review.as_ref().unwrap().origin, None);
            term.draw(|f| draw(f, &app, &mut c, &mut Hits::default()))
                .unwrap();
            assert!(
                !term.backend().buffer()[(81, 5)]
                    .modifier
                    .contains(Modifier::REVERSED)
            );
        }
    }

    #[test]
    fn configured_accent_tracks_reload_and_respects_no_color() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let mut c = Controls::default();
        c.config = Some(path.clone());
        let mut app = App::load(&Demo);
        let _ = app.dispatch(Action::Open);
        app.state.review.as_mut().unwrap().origin = Some(1);
        let mut term = Terminal::new(TestBackend::new(120, 24)).unwrap();
        for (config, expected) in [
            ("[appearance]\naccent='#12ab45'", Color::Rgb(18, 171, 69)),
            ("[appearance]\naccent='broken'", Color::Rgb(18, 171, 69)),
            ("", Color::Rgb(255, 145, 200)),
        ] {
            std::fs::write(&path, config).unwrap();
            c.reload();
            term.draw(|f| draw(f, &app, &mut c, &mut Hits::default()))
                .unwrap();
            let buf = term.backend().buffer();
            assert_eq!(buf[(26, 3)].fg, expected);
            assert_eq!(buf[(26, 4)].fg, expected);
            for y in [0, 23] {
                let x = (0..120).find(|&x| buf[(x, y)].symbol() == "[").unwrap();
                assert_eq!(buf[(x + 1, y)].fg, expected);
            }
        }
        c.prefs.theme = Theme::Light;
        term.draw(|f| draw(f, &app, &mut c, &mut Hits::default()))
            .unwrap();
        let light = term.backend().buffer();
        assert_eq!(light[(26, 3)].fg, Color::Rgb(153, 28, 88));
        assert_eq!(light[(26, 4)].fg, Color::Rgb(153, 28, 88));
        std::fs::write(&path, "[appearance]\naccent='#FF91C8'").unwrap();
        c.reload();
        c.prefs.theme = Theme::Light;
        term.draw(|f| draw(f, &app, &mut c, &mut Hits::default()))
            .unwrap();
        assert_eq!(term.backend().buffer()[(26, 3)].fg, ACCENT);
        c.plain = true;
        term.draw(|f| draw(f, &app, &mut c, &mut Hits::default()))
            .unwrap();
        assert!(
            term.backend()
                .buffer()
                .content
                .iter()
                .all(|cell| cell.fg == Color::Reset)
        );
    }

    #[test]
    fn semantic_ink_meets_contrast_on_selected_rows() {
        let luminance = |r: u8, g: u8, b: u8| {
            let linear = |n: u8| {
                let v = f64::from(n) / 255.;
                if v <= 0.04045 {
                    v / 12.92
                } else {
                    ((v + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
        };
        for color in [
            Color::Red,
            Color::Yellow,
            Color::Green,
            Color::Blue,
            Color::Magenta,
            ACCENT,
        ] {
            assert!(
                matches!(dark_foreground(color),Color::Rgb(r,g,b) if (luminance(r,g,b)+0.05)/(luminance(66,66,66)+0.05)>=4.5),
                "{color:?}"
            );
        }
        for color in [
            Color::Cyan,
            Color::Green,
            Color::Red,
            Color::Yellow,
            Color::Blue,
            Color::Magenta,
            Color::DarkGray,
            Color::Rgb(153, 28, 88),
        ] {
            let foreground = light_foreground(color);
            assert!(
                matches!(foreground, Color::Rgb(r,g,b)
                    if (luminance(226,230,235)+0.05)/(luminance(r,g,b)+0.05)>=4.5),
                "{color:?}: {foreground:?}"
            );
        }
    }

    #[test]
    fn selecting_code_changes_only_its_background() {
        let mut app = App::load(&Demo);
        let _ = app.dispatch(Action::Open);
        app.changes[0].files[0].lines[0].text = "let value = 1;".into();
        let mut c = Controls::default();
        let mut term = Terminal::new(TestBackend::new(120, 20)).unwrap();
        for theme in [Theme::Terminal, Theme::Dark, Theme::Enhanced, Theme::Light] {
            c.prefs.theme = theme;
            app.state.review.as_mut().unwrap().line = 1;
            term.draw(|f| draw(f, &app, &mut c, &mut Hits::default()))
                .unwrap();
            let before = term.backend().buffer().clone();
            app.state.review.as_mut().unwrap().line = 0;
            term.draw(|f| draw(f, &app, &mut c, &mut Hits::default()))
                .unwrap();
            let after = term.backend().buffer();
            let start = (25..120).find(|&x| after[(x, 3)].symbol() == "l").unwrap();
            assert_eq!(
                after[(start, 3)].fg,
                if theme == Theme::Light {
                    Color::Rgb(0, 86, 105)
                } else {
                    Color::Cyan
                }
            );
            for x in start..120 {
                let (a, b) = (&before[(x, 3)], &after[(x, 3)]);
                assert_eq!((a.fg, a.modifier), (b.fg, b.modifier));
                assert_ne!(a.bg, b.bg);
            }
        }
    }

    #[test]
    fn split_dividers_share_a_subdued_style() {
        let mut app = App::load(&Demo);
        let _ = app.dispatch(Action::Open);
        app.state.review.as_mut().unwrap().split = true;
        let mut c = Controls::default();
        let mut term = Terminal::new(TestBackend::new(140, 24)).unwrap();
        for theme in [Theme::Terminal, Theme::Dark, Theme::Light, Theme::Ascii] {
            c.prefs.theme = theme;
            term.draw(|f| draw(f, &app, &mut c, &mut Hits::default()))
                .unwrap();
            let buf = term.backend().buffer();
            for x in [24, 82] {
                let cell = &buf[(x, 4)];
                assert_eq!(cell.symbol(), if theme == Theme::Ascii { "|" } else { "│" });
                match theme {
                    Theme::Dark | Theme::Terminal => assert_eq!(cell.fg, Color::Rgb(78, 78, 78)),
                    Theme::Light => assert_eq!(cell.fg, Color::Rgb(196, 200, 205)),
                    _ => assert!(cell.modifier.contains(Modifier::DIM)),
                }
            }
        }
    }
    #[test]
    fn split_gutter_uses_only_its_side_and_aligns_continuations() {
        use rednib_core::source::Side;
        let file = rednib_core::Diff::parse("lib.rs".into(), "@@ -12345 +23456 @@\n same");
        for (side, expected) in [(Side::Before, "   12345   "), (Side::After, "   23456   ")] {
            let gutter = Gutter {
                markers_only: false,
                signs: true,
                side: Some(side),
                digits: 5,
            };
            assert_eq!(gutter.label(&file.lines[0], 0), expected);
            assert_eq!(gutter.label(&file.lines[0], 1), "         : ");
            assert_eq!(usize::from(gutter.width()), expected.len());
        }
    }
    #[test]
    fn hiding_diff_signs_reclaims_space_and_keeps_line_colors() {
        let mut app = App::load(&Demo);
        app.changes[0].files[0] =
            rednib_core::Diff::parse("src/editor.rs".into(), "@@ -1,2 +1,2 @@\n same\n-old\n+new");
        let _ = app.dispatch(Action::Open);
        let mut c = Controls::default();
        let _ = c.invoke(&mut app, Command::DiffSigns);
        let mut term = Terminal::new(TestBackend::new(140, 24)).unwrap();
        for split in [false, true] {
            app.state.review.as_mut().unwrap().split = split;
            term.draw(|f| draw(f, &app, &mut c, &mut Hits::default()))
                .unwrap();
            let buf = term.backend().buffer();
            let text = |x: u16, y: u16, len: u16| {
                (x..x + len)
                    .map(|i| buf[(i, y)].symbol())
                    .collect::<String>()
            };
            assert_eq!(buf[(28, 4)].fg, Color::Red);
            if split {
                assert_eq!(text(25, 4, 8), "   2 old");
                assert_eq!(text(83, 4, 8), "   2 new");
                assert_eq!(buf[(86, 4)].fg, Color::Green);
            } else {
                assert_eq!(text(25, 4, 10), "   2   old");
                assert_eq!(text(25, 5, 10), "     2 new");
                assert_eq!(buf[(30, 5)].fg, Color::Green);
            }
        }
        c.plain = true;
        term.draw(|f| draw(f, &app, &mut c, &mut Hits::default()))
            .unwrap();
        let buf = term.backend().buffer();
        assert_eq!(buf[(30, 4)].symbol(), "-");
        assert_eq!(buf[(88, 4)].symbol(), "+");
    }
    #[test]
    fn selected_gutter_keeps_change_colors_beside_the_pointer() {
        let mut app = App::load(&Demo);
        app.changes[0].files[0] =
            rednib_core::Diff::parse("src/editor.rs".into(), "@@ -1,2 +1,2 @@\n same\n-old\n+new");
        let _ = app.dispatch(Action::Open);
        let mut c = Controls::default();
        let mut term = Terminal::new(TestBackend::new(120, 20)).unwrap();
        for (i, color) in [Color::DarkGray, Color::Red, Color::Green]
            .into_iter()
            .enumerate()
        {
            app.state.review.as_mut().unwrap().line = i;
            term.draw(|f| draw(f, &app, &mut c, &mut Hits::default()))
                .unwrap();
            let buf = term.backend().buffer();
            let y = 3 + i as u16;
            assert_eq!(buf[(26, y)].symbol(), "▶");
            assert_eq!(buf[(26, y)].fg, Color::Rgb(255, 145, 200));
            assert_eq!(buf[(28, y)].bg, color);
            assert_eq!(buf[(33, y)].bg, color);
            assert_eq!(buf[(34, y)].bg, Color::Rgb(66, 66, 66));
        }
        app.changes[0].files[0] =
            rednib_core::Diff::parse("src/editor.rs".into(), "@@ -0,0 +1,2 @@\n+first\n+second");
        for (split, x) in [(true, 83), (false, 25)] {
            let view = app.state.review.as_mut().unwrap();
            view.line = 0;
            view.split = split;
            let mut term = Terminal::new(TestBackend::new(140, 24)).unwrap();
            term.draw(|f| draw(f, &app, &mut c, &mut Hits::default()))
                .unwrap();
            let buf = term.backend().buffer();
            assert_eq!(
                (x..x + 12)
                    .map(|i| buf[(i, 3)].symbol())
                    .collect::<String>(),
                " ▶ 1 + first"
            );
        }
    }

    #[test]
    fn pointer_is_rose_and_source_operators_are_unchanged() {
        let mut app = App::load(&Demo);
        let _ = app.dispatch(Action::Open);
        app.changes[0].files[0].lines[0].text = "if a > b {".into();
        for (icons, symbol) in [(true, "▶"), (false, ">")] {
            let mut controls = Controls::default();
            controls.prefs.icons = icons;
            let mut term = Terminal::new(TestBackend::new(120, 20)).unwrap();
            term.draw(|f| draw(f, &app, &mut controls, &mut Hits::default()))
                .unwrap();
            let buf = term.backend().buffer();
            assert_eq!(buf[(26, 3)].symbol(), symbol);
            assert_eq!(buf[(26, 3)].fg, Color::Rgb(255, 145, 200));
            assert_eq!(buf[(26, 3)].bg, Color::Rgb(66, 66, 66));
            assert_eq!(buf[(28, 3)].bg, Color::DarkGray);
            let text: String = buf.content.iter().map(|cell| cell.symbol()).collect();
            assert!(text.contains("if a > b {"));
        }
    }

    #[test]
    fn split_editor_follows_the_end_of_a_range_on_either_side() {
        use rednib_core::{
            annotation::{Destination, Item, Location},
            source::Side,
        };
        let mut app = App::load(&Demo);
        let _ = app.dispatch(Action::Open);
        let mut controls = Controls::default();
        for side in [Side::Before, Side::After] {
            let view = app.state.review.as_mut().unwrap();
            view.split = true;
            view.side = side;
            view.line = 0;
            view.origin = Some(2);
            let original = Location::capture(&app.changes[0], view, "").unwrap();
            controls.local.editor = Some(crate::editor::Editor::new(
                Item {
                    original,
                    text: "draft body".into(),
                    destination: Destination::Comment,
                    link: None,
                    placement: None,
                    replacement: None,
                    copied_from: None,
                },
                None,
            ));
            let before = app.state.clone();
            for height in [12, 36] {
                let mut term = Terminal::new(TestBackend::new(140, height)).unwrap();
                term.draw(|f| draw(f, &app, &mut controls, &mut Hits::default()))
                    .unwrap();
                let buf = term.backend().buffer();
                let rows: Vec<String> = buf
                    .content
                    .chunks(140)
                    .map(|row| row.iter().map(|cell| cell.symbol()).collect())
                    .collect();
                let y = rows
                    .iter()
                    .position(|r| r.contains("Review draft"))
                    .unwrap();
                assert_eq!(
                    rows[y].find("Review draft").unwrap() > 70,
                    side == Side::After
                );
                assert_eq!(rows[y - 1].matches("update();").count(), 2);
                assert!(rows[y + 1].contains("draft body"));
                let x = rows[y].chars().position(|ch| ch == '╭').unwrap() as u16;
                for color in [Color::Red, Color::Yellow, Color::Blue] {
                    term.draw(|f| draw(f, &app, &mut controls, &mut Hits::default()))
                        .unwrap();
                    let buf = term.backend().buffer();
                    assert_eq!(buf[(x + 2, y as u16)].fg, color);
                    let right = rows[y].chars().position(|ch| ch == '╮').unwrap() as u16;
                    let bottom = rows.iter().position(|row| row.contains('╰')).unwrap() as u16;
                    for col in [x, right] {
                        for row in y as u16..=bottom {
                            assert_eq!(buf[(col, row)].fg, color);
                        }
                    }
                    assert_eq!(buf[(right - 1, y as u16)].fg, color);
                    assert_eq!(buf[(right - 1, bottom)].fg, color);
                    assert_eq!(buf[(x + 2, bottom)].fg, Color::Rgb(255, 145, 200));
                    assert_eq!(buf[(x + 1, y as u16 + 1)].fg, Color::Reset);
                    controls.edit_key(crossterm::event::KeyCode::Tab.into());
                }
                assert_eq!(before, app.state);
            }
        }
    }

    #[test]
    fn annotation_hints_follow_open_and_preserve_alignment() {
        use rednib_core::{
            annotation::{Destination, Item, Location},
            session::{Session, Work},
        };
        use rednib_infra::settings::{AnnotationHints, Keyboard, Preset};
        let mut app = App::load(&Demo);
        let _ = app.dispatch(Action::Open);
        let mut c = Controls::default();
        let source = app.changes[0].clone();
        let item = Item {
            original: Location::capture(&source, app.state.review.as_ref().unwrap(), "").unwrap(),
            destination: Destination::Note,
            text: "Review Unicode".into(),
            placement: None,
            replacement: None,
            link: None,
            copied_from: None,
        };
        c.local.active = Some(Session {
            id: 1,
            version: 1,
            source,
            work: Work {
                items: vec![item.clone(), item],
                ..Default::default()
            },
        });
        c.prefs.annotation_hints = AnnotationHints::PerItem;
        let mut term = Terminal::new(TestBackend::new(120, 24)).unwrap();
        for (preset, key, label) in [
            (Preset::Standard, Some("Enter"), "[Enter]"),
            (Preset::Vim, Some("!"), "[!]"),
            (Preset::Standard, None, "Open "),
        ] {
            let mut settings = Keyboard {
                preset,
                ..Default::default()
            };
            settings
                .code
                .insert("Open".into(), key.into_iter().map(str::to_owned).collect());
            c.map = crate::keys::Keymap::resolve(&settings).unwrap();
            term.draw(|f| draw(f, &app, &mut c, &mut Hits::default()))
                .unwrap();
            let rows: Vec<_> = term
                .backend()
                .buffer()
                .content
                .chunks(120)
                .map(|row| row.iter().map(|cell| cell.symbol()).collect::<String>())
                .filter(|s| s.contains("Review Unicode"))
                .collect();
            assert_eq!(rows.len(), 2);
            assert!(rows[0].contains(label), "{rows:?}");
            assert_eq!(
                rows[0].find("Review Unicode"),
                rows[1].find("Review Unicode")
            );
        }
        c.preference = Some((
            crate::controls::Preference::Hints(AnnotationHints::MarkersOnly),
            0,
        ));
        term.draw(|f| draw(f, &app, &mut c, &mut Hits::default()))
            .unwrap();
    }
    #[test]
    fn editor_palette_and_groups_preserve_theme_and_identity() {
        use rednib_core::{
            annotation::{Destination, Item, Location},
            session::{Session, Work},
        };
        let mut app = App::load(&Demo);
        let _ = app.dispatch(Action::Open);
        let row = app.changes[0].clone();
        let view = app.state.review.as_ref().unwrap();
        let item = Item {
            original: Location::capture(&row, view, "").unwrap(),
            text: "- 日本語".into(),
            destination: Destination::Comment,
            placement: None,
            replacement: None,
            link: None,
            copied_from: None,
        };
        for (theme, plain, background) in [
            (Theme::Dark, false, Color::Rgb(25, 25, 25)),
            (Theme::Light, false, Color::White),
            (Theme::Enhanced, false, Color::Rgb(25, 25, 25)),
            (Theme::Terminal, false, Color::Reset),
            (Theme::Ascii, false, Color::Reset),
            (Theme::Mono, false, Color::Reset),
            (Theme::Dark, true, Color::Reset),
        ] {
            let mut c = Controls::default();
            c.plain = plain;
            c.prefs.theme = theme;
            let work = Work {
                items: vec![item.clone()],
                ..Default::default()
            };
            c.local.active = Some(Session {
                id: 7,
                version: 1,
                source: row.clone(),
                work: work.clone(),
            });
            for width in [40, 60, 79, 80, 91, 92, 103, 104, 120] {
                let mut term = Terminal::new(TestBackend::new(width, 20)).unwrap();
                c.local.groups = None;
                c.local.editor = Some(crate::editor::Editor::new(item.clone(), None));
                for mode in 0..4 {
                    match mode {
                        1 => c.local.editor.as_mut().unwrap().preview = true,
                        2 => {
                            let _ = c.invoke(&mut app, Command::Palette);
                        }
                        3 => {
                            c.dialog = None;
                            c.local.editor = None;
                            c.local.groups = crate::groups::Groups::collect(
                                &work,
                                &row,
                                app.state.review.as_ref().unwrap(),
                                true,
                            )
                        }
                        _ => (),
                    }
                    term.draw(|f| draw(f, &app, &mut c, &mut Hits::default()))
                        .unwrap();
                    let buf = term.backend().buffer();
                    let text: String = buf.content.iter().map(|cell| cell.symbol()).collect();
                    assert!(
                        text.contains("#418") && text.contains("Read-only"),
                        "{text}"
                    );
                    assert_eq!(buf[(0, 0)].bg, background);
                    if mode != 2 {
                        assert!(text.contains('日'))
                    }
                    if theme == Theme::Ascii {
                        assert!(!text.contains(['▏', '⟦', '⟧', '•', '│', '┌']))
                    }
                    if plain || matches!(theme, Theme::Mono | Theme::Ascii) {
                        assert!(
                            buf.content
                                .iter()
                                .all(|cell| cell.fg == Color::Reset && cell.bg == Color::Reset)
                        )
                    }
                }
            }
        }
    }

    #[test]
    fn focused_files_expand_and_restore_without_changing_preferences() {
        let mut app = App::load(&Demo);
        let _ = app.dispatch(Action::Open);
        let mut c = Controls::default();
        c.prefs.files = 24;
        for split in [true, false] {
            let mut term = Terminal::new(TestBackend::new(120, 24)).unwrap();
            for (focus, width) in [
                (Pane::Code, 24),
                (Pane::Files, 54),
                (Pane::Files, 59),
                (Pane::Code, 24),
            ] {
                let view = app.state.review.as_mut().unwrap();
                view.split = split;
                view.focus = focus;
                term.draw(|f| draw(f, &app, &mut c, &mut Hits::default()))
                    .unwrap();
                let buf = term.backend().buffer();
                assert_eq!((0..120).find(|&x| buf[(x, 2)].symbol() == "│"), Some(width));
                assert_eq!(c.prefs.files, 24);
                if width == 54 {
                    let _ = c.invoke(&mut app, Command::Grow);
                }
            }
            let _ = c.invoke(&mut app, Command::Reset);
        }
    }
    #[test]
    fn sidebar_keeps_current_filename_before_rename_history_and_stats() {
        use rednib_core::comparison::{Commit, Comparison, Patch, Pins};
        let mut app = App::load(&Demo);
        let _ = app.dispatch(Action::Open);
        let name = "crates/core/src/discussion.rs";
        app.changes[0].files[0].path = name.into();
        let head: Commit = "a".repeat(40).try_into().unwrap();
        app.changes[0].comparison = Some(Comparison {
            pins: Pins {
                base: head.clone(),
                target: head.clone(),
                head,
            },
            truncated: false,
            files: vec![Patch {
                filename: name.into(),
                previous_filename: Some("src/old.rs".into()),
                status: "renamed".into(),
                patch: None,
                additions: Some(2),
                deletions: Some(1),
            }],
        });
        assert_eq!(path_suffix("src/目录/文档.rs", 9, false), "…/文档.rs");
        assert_eq!(path_suffix("src/cafe\u{301}.rs", 5, false), "…e\u{301}.rs");
        let view = app.state.review.as_ref().unwrap();
        assert_eq!(
            file_label(&app.changes[0], view, 0, 17, false),
            "R …/discussion.rs"
        );
        let mut c = Controls::default();
        for (width, theme, expected) in [
            (24, Theme::Dark, "R …/src/discussion.rs"),
            (20, Theme::Ascii, "R ~/discussion.rs"),
            (14, Theme::Dark, "R …ssion.rs"),
            (
                64,
                Theme::Dark,
                "R crates/core/src/discussion.rs <- src/old.rs +2 -1",
            ),
        ] {
            c.prefs.files = width;
            c.prefs.theme = theme;
            let mut term = Terminal::new(TestBackend::new(160, 24)).unwrap();
            term.draw(|f| draw(f, &app, &mut c, &mut Hits::default()))
                .unwrap();
            let buf = term.backend().buffer();
            let label: String = (2..width).map(|x| buf[(x, 2)].symbol()).collect();
            assert_eq!(
                label.split_whitespace().collect::<Vec<_>>().join(" "),
                expected
            );
            assert_eq!(
                buf[(width, 2)].symbol(),
                if theme == Theme::Ascii { "|" } else { "│" }
            );
        }
        let change = &mut app.changes[0];
        let patches = &mut change.comparison.as_mut().unwrap().files;
        patches.push(Patch {
            filename: "lib.rs".into(),
            previous_filename: None,
            status: "modified".into(),
            additions: Some(123),
            deletions: Some(45),
            ..patches[0].clone()
        });
        change.files.truncate(1);
        change.files.push(rednib_core::Diff::parse(
            "lib.rs".into(),
            "@@ -1 +1 @@\n-old\n+new",
        ));
        let mut work = rednib_core::session::Work::default();
        work.progress.marks.insert(name.into(), [0].into());
        c.local.active = Some(rednib_core::session::Session {
            id: 1,
            version: 1,
            source: change.clone(),
            work,
        });
        let mut term = Terminal::new(TestBackend::new(160, 24)).unwrap();
        term.draw(|f| draw(f, &app, &mut c, &mut Hits::default()))
            .unwrap();
        let buf = term.backend().buffer();
        let field =
            |y, xs: std::ops::Range<u16>| xs.map(|x| buf[(x, y)].symbol()).collect::<String>();
        assert_eq!(field(2, 2..5), "R c");
        assert_eq!(field(3, 2..5), "M l");
        assert_eq!(field(2, 50..63), "  +2   -1   ✓");
        assert_eq!(buf[(62, 2)].fg, Color::Rgb(130, 220, 158));
        assert_eq!(field(3, 50..63), "+123  -45    ");
        c.local
            .active
            .as_mut()
            .unwrap()
            .work
            .progress
            .marks
            .insert("lib.rs".into(), [99].into());
        app.state.review.as_mut().unwrap().focus = Pane::Files;
        c.focused_files = Some(64);
        for (icons, theme, done, partial) in [
            (true, Theme::Dark, "  ✓", "  ◐"),
            (false, Theme::Dark, "[x]", "[-]"),
            (true, Theme::Ascii, "[x]", "[-]"),
        ] {
            c.prefs.icons = icons;
            c.prefs.theme = theme;
            term.draw(|f| draw(f, &app, &mut c, &mut Hits::default()))
                .unwrap();
            let buf = term.backend().buffer();
            for (y, expected) in [(2, done), (3, partial)] {
                assert_eq!(
                    (60..63).map(|x| buf[(x, y)].symbol()).collect::<String>(),
                    expected
                );
            }
            if c.prefs.show_icons() {
                assert_eq!(buf[(62, 2)].fg, Color::Rgb(130, 220, 158));
                assert_eq!(buf[(62, 3)].fg, Color::Rgb(255, 199, 98));
            }
        }
    }
    #[test]
    fn details_explain_incomplete_hosted_coverage() {
        use rednib_core::comparison::{Commit, Comparison, Patch, Pins};
        let mut app = App::load(&Demo);
        let _ = app.dispatch(Action::Open);
        let head: Commit = "a".repeat(40).try_into().unwrap();
        let pins = Pins {
            head: head.clone(),
            base: head.clone(),
            target: head,
        };
        let mut c = Controls::default();
        c.review_info = true;
        c.inspect = true;
        for (truncated, label) in [
            (true, "Truncated file list"),
            (false, "Partial: missing patches"),
        ] {
            app.changes[0].comparison = Some(Comparison {
                pins: pins.clone(),
                truncated,
                files: vec![Patch {
                    filename: "file".into(),
                    previous_filename: None,
                    status: "modified".into(),
                    patch: None,
                    additions: None,
                    deletions: None,
                }],
            });
            let mut term = Terminal::new(TestBackend::new(120, 36)).unwrap();
            term.draw(|f| draw(f, &app, &mut c, &mut Hits::default()))
                .unwrap();
            let text: String = term
                .backend()
                .buffer()
                .content
                .iter()
                .map(|cell| cell.symbol())
                .collect();
            assert!(text.contains(label));
        }
    }
}
