use super::*;
#[cfg(all(test, target_os = "linux"))]
pub(super) fn exercise_selection(c: &mut Controls) {
    use KeyCode::*;
    use rednib_core::{
        annotation::{Item, Location},
        publication::{ChangeRequest, Kind},
    };
    let s = c.local.active.as_mut().unwrap();
    let initial = s.work.clone();
    let mut work = initial.clone();
    work.selection.verdict = None;
    work.selection.summary = "Long review\n".repeat(80);
    for (text, destination, scope) in [
        ("secret", Destination::Note, "change"),
        ("general concern", Destination::Comment, "change"),
        ("file concern", Destination::Comment, "file"),
    ] {
        work.items.push(Item {
            original: Location::capture(&s.source, &Review::default(), scope).unwrap(),
            text: text.into(),
            destination,
            link: None,
            placement: Some(rednib_core::reconcile::Placement::General),
            replacement: None,
            copied_from: None,
        });
    }
    c.local.db.as_mut().unwrap().save_work(s, work).unwrap();
    assert!(c.board_text("").contains("Needs attention"));
    assert!(!c.board_title().contains("F8"));
    assert!(c.preview_header().join("\n").contains("Choose a verdict"));
    let mut app = rednib_app::App::load(&rednib_infra::Demo);
    let _ = app.dispatch(rednib_core::Action::Open);
    let mut term = ratatui::Terminal::new(ratatui::backend::TestBackend::new(80, 24)).unwrap();
    for key in [Home, End] {
        c.board_key(key);
        term.draw(|frame| crate::ui::draw(frame, &app, c, &mut crate::mouse::Hits::default()))
            .unwrap();
        let screen: String = term
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect();
        assert!(
            screen.contains("github.com/org/ui #9") && screen.contains("Choose a verdict"),
            "{screen}"
        );
        assert!(!screen.contains("F8") && !screen.contains("secret"));
        assert_eq!(screen.contains("Needs attention"), key == Home);
    }
    c.board_key(F(8));
    assert!(!c.sending());
    c.board_key(Char('r'));
    assert!(c.preview_header()[1].contains("Request changes"));
    c.board_key(Char('c'));
    c.board_key(Tab);
    assert!(c.preview_header()[3].contains("Item 3"));
    c.board_key(BackTab);
    assert!(c.preview_header()[3].contains("General"));
    c.board_key(Enter);
    assert!(c.preview_header()[3].contains("Include"));
    let text = c.board_text("");
    assert!(!text.contains("secret") && !text.contains("general concern"));
    assert!(text.contains("1 excluded") && text.contains("1 private"));
    c.board_key(Char(' '));
    c.board_key(Char('v'));
    assert!(
        c.board_text("")
            .contains(&c.board.data.as_ref().unwrap().head)
    );
    c.board_key(Char('v'));
    c.readiness("block", "2").unwrap();
    c.board_key(Char('a'));
    assert!(c.preview_header()[1].contains("Approve"));
    assert!(c.board_text("").contains("[k]"));
    assert!(!c.board_title().contains("F8"));
    c.board_key(Char('k'));
    assert!(c.board_text("").contains("Reviewer blockers"));
    assert!(
        c.board_title().contains("Publish review"),
        "{}",
        c.board_text("")
    );
    c.board_key(Enter);
    assert!(c.board_text("").contains("[k]"));
    assert!(!c.board_title().contains("F8"));
    for (intent, label) in [
        (
            Intent::One {
                item: 2,
                resolve: false,
            },
            "Post comment",
        ),
        (
            Intent::One {
                item: 2,
                resolve: true,
            },
            "Reply and resolve",
        ),
        (
            Intent::Resolution {
                thread: "t".into(),
                resolve: true,
            },
            "Resolve thread",
        ),
        (
            Intent::Resolution {
                thread: "t".into(),
                resolve: false,
            },
            "Reopen thread",
        ),
    ] {
        c.board.intent = intent;
        assert!(c.preview_header()[1].contains(label));
        assert!(c.board_text("").contains("Single action"));
    }
    c.local.active.as_mut().unwrap().work.items[1].link = Some(Link::Reply("t".into()));
    c.board.intent = Intent::One {
        item: 2,
        resolve: false,
    };
    assert_eq!(c.action_name(), "Post reply");
    for (action, label) in [
        (Correction::Delete, "Delete permanently"),
        (Correction::Edit("edit".into()), "Publish edit"),
        (Correction::Withdraw("why".into()), "Withdraw approval"),
    ] {
        c.board.intent = Intent::Correct(ChangeRequest {
            kind: Kind::General,
            id: "1".into(),
            before: "old".into(),
            updated: "now".into(),
            action,
        });
        assert_eq!(c.action_name(), label);
    }
    c.board.intent = Intent::Review;
    c.local
        .db
        .as_mut()
        .unwrap()
        .save_work(c.local.active.as_mut().unwrap(), initial)
        .unwrap();
    c.board_key(Tab);
    c.gitlab = true;
    assert!(!c.preview_header()[2].contains("Request changes"));
    c.gitlab = false;
    let active = c.local.active.take();
    assert!(!c.preview_key(Tab));
    c.local.active = active;
    c.board.preview = false;
    assert!(!c.preview_key(Tab));
    c.board.preview = true;
    let db = c.local.db.take();
    assert!(!c.preview_key(Char('c')));
    c.local.db = db;
    assert!(c.board_text("").contains("Reviewed"));
}
use rednib_core::{
    annotation::Destination,
    discussion::Link,
    publication::{Correction, Selection, Verdict},
    session::FileProgress,
};

fn candidates(s: &Session) -> Vec<usize> {
    s.work
        .items
        .iter()
        .enumerate()
        .filter(|(i, item)| Selection::selectable(&s.work, i + 1, item))
        .map(|(i, _)| i + 1)
        .collect()
}

impl Controls {
    fn action_name(&self) -> &'static str {
        match &self.board.intent {
            Intent::Review => "Publish review",
            Intent::One { resolve: true, .. } => "Reply and resolve",
            Intent::One { item, .. } => {
                if self
                    .local
                    .active
                    .as_ref()
                    .and_then(|s| s.work.items.get(item.saturating_sub(1)))
                    .is_some_and(|i| matches!(i.link, Some(Link::Reply(_))))
                {
                    "Post reply"
                } else {
                    "Post comment"
                }
            }
            Intent::Resolution { resolve: true, .. } => "Resolve thread",
            Intent::Resolution { resolve: false, .. } => "Reopen thread",
            Intent::Correct(change) => match change.action {
                Correction::Delete => "Delete permanently",
                Correction::Edit(_) => "Publish edit",
                Correction::Withdraw(_) => "Withdraw approval",
            },
        }
    }

    pub fn board_title(&self) -> String {
        if self.board.preview && !self.board.positions && self.board.data.is_some() {
            let mut title = String::from(" Submission preview  [Esc] Back ");
            if self.board.rendered.is_some() || self.gitlab_ready() {
                title += &format!(" [F8] {} ", self.action_name());
            }
            title
        } else if self.gitlab {
            " GitLab / [Esc] Back ".into()
        } else {
            " GitHub / [Esc] Back ".into()
        }
    }

    pub fn preview_header(&self) -> Vec<String> {
        let mut lines = Vec::new();
        if !self.board.preview || self.board.positions || self.sending() {
            return lines;
        }
        let (Some(s), Some(d)) = (&self.local.active, &self.board.data) else {
            return lines;
        };
        let (host, sign) = if self.gitlab {
            ("gitlab.com", '!')
        } else {
            ("github.com", '#')
        };
        let source = &s.source;
        lines.push(format!(
            "{host}/{} {sign}{} · @{}",
            source.project,
            source.number.unwrap_or_default(),
            d.login
        ));
        let verdict = match s.work.selection.verdict {
            None => "Choose a verdict",
            Some(Verdict::Comment) => "Comment only",
            Some(Verdict::Changes) => "Request changes",
            Some(Verdict::Approve) => "Approve",
        };
        let review = self.board.intent == Intent::Review;
        lines.push(format!(
            "{}  [v] Revision · Target {}",
            if review { verdict } else { self.action_name() },
            source.target
        ));
        if review {
            lines.push(if self.gitlab {
                "[c] Comment only   [a] Approve".into()
            } else {
                "[c] Comment only   [r] Request changes   [a] Approve".into()
            });
            let items = candidates(s);
            if let Some(&n) = items.get(self.board.focus.min(items.len().saturating_sub(1))) {
                let loc = s.work.items[n - 1].location();
                let action = if s.work.selection.excluded.contains(&n) {
                    "Include"
                } else {
                    "Exclude"
                };
                let place = if loc.path.is_empty() {
                    "General".into()
                } else {
                    format!("{} {:?} {}-{}", loc.path, loc.side, loc.first, loc.last)
                };
                lines.push(format!(
                    "[Tab] Item {n}  [Space] {action} · {place} · {}",
                    s.work.items[n - 1].text.lines().next().unwrap_or_default()
                ));
            }
        }
        lines
    }

    pub(super) fn preview_body(
        &self,
        s: &Session,
        d: &Discussion,
        problems: &[String],
        outgoing: String,
        needs_ack: bool,
    ) -> String {
        let mut out = String::new();
        if self.board.revisions
            && let Some(diff) = &s.source.comparison
        {
            let pins = &diff.pins;
            out += &format!(
                "Head    {}\nTarget  {}\nBase    {}\n\n",
                pins.head.id(),
                pins.target.id(),
                pins.base.id()
            );
        }
        let work = &s.work;
        let sel = &work.selection;
        let mut attention = problems.to_vec();
        if !self.board.fresh {
            attention.push("Preview only · refresh before publishing".into());
        }
        if needs_ack {
            attention.retain(|p| !p.starts_with("Acknowledge blocking"));
            attention.push("[k] Acknowledge blockers to approve this version".into());
        }
        if !attention.is_empty() {
            out += &format!("Needs attention\n{}\n\n", attention.join("\n"));
        }
        if self.board.intent == Intent::Review {
            if !sel.blocking.is_empty() {
                let numbers = sel
                    .blocking
                    .iter()
                    .map(usize::to_string)
                    .collect::<Vec<_>>()
                    .join(", ");
                out += &format!("Reviewer blockers · items {numbers}\n");
            }
            let unread = s
                .source
                .files
                .iter()
                .filter(|f| work.progress.status(f) != FileProgress::Reviewed)
                .count();
            if unread > 0 {
                out += &format!("Advisory · Files not reviewed: {unread}\n");
            }
            if self.gitlab {
                if sel.verdict == Some(Verdict::Comment) {
                    out += "Comment only does not block merging\n";
                }
                let left = d
                    .merge_access
                    .as_ref()
                    .and_then(|a| a.approvals_left)
                    .map_or("unknown".into(), |n| n.to_string());
                out += &format!(
                    "Approvals remaining  {left} · GitLab drafts: {} untouched\n",
                    d.pending.len()
                );
            }
        } else {
            out += "Single action · review stays open\n";
        }
        let count = |dest| work.items.iter().filter(|i| i.destination == dest).count();
        let excluded = candidates(s)
            .into_iter()
            .filter(|n| sel.excluded.contains(n))
            .count();
        out += &format!(
            "\nStays local\n{} private notes · {} instructions · {} unfinished · {excluded} excluded\n\nSending\n",
            count(Destination::Note),
            count(Destination::Instruction),
            work.unfinished.len()
        );
        if outgoing.trim().is_empty() {
            out += "No outgoing text";
        } else {
            out += outgoing.trim_start_matches('\n');
        }
        out
    }

    pub(super) fn preview_key(&mut self, key: KeyCode) -> bool {
        use KeyCode::*;
        if !self.board.preview || self.board.positions {
            return false;
        }
        if key == Char('v') {
            self.board.revisions = !self.board.revisions;
            self.board.scroll = 0;
            return true;
        }
        if self.board.intent != Intent::Review || self.local.db.is_none() {
            return false;
        }
        let Some(s) = &self.local.active else {
            return false;
        };
        let sel = &s.work.selection;
        let result = match key {
            Char('c') => self.readiness("comment-only", ""),
            Char('r') if !self.gitlab => self.readiness("changes", ""),
            Char('a') => self.readiness("approve", ""),
            Char('k') if sel.verdict == Some(Verdict::Approve) && !sel.blocking.is_empty() => {
                self.readiness("acknowledge", "")
            }
            Tab | BackTab | Char(' ') | Enter => {
                let items = candidates(s);
                if items.is_empty() {
                    return true;
                }
                let i = self.board.focus.min(items.len() - 1);
                if matches!(key, Tab | BackTab) {
                    self.board.focus = if key == Tab {
                        (i + 1) % items.len()
                    } else {
                        (i + items.len() - 1) % items.len()
                    };
                    return true;
                }
                let n = items[i];
                let action = if sel.excluded.contains(&n) {
                    "include"
                } else {
                    "exclude"
                };
                self.select_item(action, &n.to_string())
            }
            _ => return false,
        };
        self.board.scroll = 0;
        self.notice = result.unwrap_or_else(|e| e);
        true
    }
}
