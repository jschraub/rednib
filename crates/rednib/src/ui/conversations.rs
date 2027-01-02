use super::*;
use rednib_core::discussion::{Link, Message};

pub(super) fn byline(m: &Message, now: i64) -> String {
    let age = rednib_core::inbox::timestamp_age(&m.created_at, now).unwrap_or_default();
    let author = m.author.as_ref().map_or("deleted", |a| &a.login);
    safe(&format!("@{author}  {}  {age}", m.author_association))
}

pub(super) fn draw(frame: &mut Frame, area: Rect, c: &mut Controls, hits: &mut Hits) {
    let board = &c.board;
    let d = board.conversations().unwrap();
    let choices = board.choices();
    let view = &board.conversation;
    let thread = &d.threads[choices[view.selected]];
    clear_overlay(frame, area);
    let title = if view.inline {
        " [r] Reply  [i] Details  [Esc] List "
    } else {
        " [Up/Down] Select thread  [Enter] Jump  [r] Reply  [i] Details  [Esc] Back "
    };
    let host = if c.gitlab { " GitLab /" } else { " GitHub /" };
    let bar = Rect::new(area.x + 1, area.y, area.width.saturating_sub(2), 1);
    let heading = format!("{host}{title}");
    for (label, key) in [
        ("[Enter] Jump", KeyCode::Enter),
        ("[r] Reply", KeyCode::Char('r')),
        ("[i] Details", KeyCode::Char('i')),
        ("[Esc] List", KeyCode::Esc),
        ("[Esc] Back", KeyCode::Esc),
    ] {
        clickable(hits, bar, &heading, label, Target::Board(key));
    }
    let block = rule(Borders::ALL, c.prefs.theme)
        .title(host)
        .title(hotkeys(title));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let count = if view.inline {
        0
    } else {
        choices.len().min(usize::from(inner.height / 3)) as u16
    };
    let [list, body] = Layout::vertical([Length(count), Fill(1)]).areas(inner);
    let first = page(view.selected, count.max(1));
    for (i, &index) in choices.iter().enumerate().skip(first).take(count.into()) {
        let t = &d.threads[index];
        let state = if t.is_outdated {
            "Outdated"
        } else if t.is_resolved {
            "Resolved"
        } else {
            "Unresolved"
        };
        let location = t
            .line
            .or(t.original_line)
            .map(|n| format!(":{n}"))
            .unwrap_or_default();
        let author = t
            .messages
            .first()
            .and_then(|m| m.author.as_ref())
            .map_or("deleted", |a| &a.login);
        let text = safe(&format!(
            " {state}  {}{location}  @{author}  {}",
            t.path,
            t.messages.first().map_or("", |m| m.body.as_str())
        ));
        let row = Rect::new(list.x, list.y + (i - first) as u16, list.width, 1);
        frame.render_widget(Line::from(text), row);
        if i == view.selected {
            frame.buffer_mut().set_style(row, Style::new().reversed());
        }
        hits.add(row, Target::Conversation(i));
    }
    let now = crate::live::now();
    let mut lines = vec![];
    if !d.pending.is_empty() || d.drafts_unknown || !d.general.is_empty() || !d.reviews.is_empty() {
        lines.push(Line::from("More in Details · pending drafts and general feedback").dim());
    }
    if thread.is_resolved {
        lines.push(Line::from("Resolved · expand in Details"));
    } else {
        for m in &thread.messages {
            lines.push(Line::from("─".repeat(body.width.into())).dim());
            lines.push(Line::from(byline(m, now)).green());
            lines.extend(description_lines(&m.body));
        }
    }
    if let Some(s) = &c.local.active {
        for (i, item) in s.work.items.iter().enumerate() {
            if matches!(&item.link,Some(Link::Reply(id)) if id==&thread.id)
                && !s.work.published(i + 1)
            {
                lines.push(Line::from("Unpublished reply").yellow());
                lines.extend(description_lines(&item.text));
            }
        }
    }
    let content = Paragraph::new(lines).wrap(Wrap { trim: false });
    c.board.scroll = c.board.scroll.min(
        content
            .line_count(body.width)
            .saturating_sub(body.height.into())
            .min(65535) as u16,
    );
    frame.render_widget(content.scroll((c.board.scroll, 0)), body);
}
