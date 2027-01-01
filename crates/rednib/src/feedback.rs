use crate::{Controls, controls::Reader};
use crossterm::event::KeyCode;
use rednib_core::{
    reconcile::{Choice, Feedback},
    session::Session,
};

pub struct Panel {
    rows: Vec<Feedback>,
    cursor: usize,
    uncovered: String,
    pub scroll: Reader,
}
impl Panel {
    pub fn new(s: &Session) -> Self {
        Self {
            rows: s.feedback(),
            cursor: 0,
            uncovered: s.uncovered().join("\n"),
            scroll: Reader::default(),
        }
    }
    pub fn text(&self) -> String {
        let mut text = if let Some(row) = self.rows.get(self.cursor) {
            let state = match row.choice {
                None => "No follow-up selected",
                Some(Choice::Independent) => "Reassessment requested · independent",
                Some(Choice::Informed) => "Reassessment requested · include this evidence",
                Some(Choice::Addressed) => "Marked addressed by reviewer",
            };
            format!(
                "{} of {} · {} · {:?}\n{} · {}\n\n{}\n\n{state}\n[Enter] Preview follow-up context · No agent starts or host thread changes.\n\n",
                self.cursor + 1,
                self.rows.len(),
                row.kind,
                row.impact,
                row.path,
                row.revision.as_deref().unwrap_or("Local source"),
                row.text
            )
        } else {
            "No earlier feedback in this review.\n\n".into()
        };
        if !self.uncovered.is_empty() {
            text.push_str(&format!(
                "Files still needing manual review\n{}",
                self.uncovered
            ))
        }
        text
    }
}
impl Controls {
    pub fn preview_follow_up(&mut self, app: &rednib_app::App) {
        let panel = self.feedback.take().unwrap();
        let Some(row) = panel.rows.get(panel.cursor) else {
            return;
        };
        self.open_context(app);
        if let Some(context) = &mut self.context {
            if let Err(reason) = context.preview.follow_up(row) {
                self.context = None;
                self.inspect = false;
                self.notice = reason.into();
            } else {
                context.status = "Follow-up · inspect the selected patch before approval".into();
            }
        }
    }
    pub fn feedback_key(&mut self, key: KeyCode) {
        use KeyCode::*;
        let p = self.feedback.as_mut().unwrap();
        match key {
            Esc => self.feedback = None,
            PageUp => p.scroll.move_by(-5),
            PageDown => p.scroll.move_by(5),
            Up | Down if !p.rows.is_empty() => {
                let n = p.rows.len();
                p.cursor = (p.cursor + if key == Up { n - 1 } else { 1 }) % n;
                p.scroll = Reader::default();
            }
            Char(k @ ('a' | 'u' | 'f' | 'i')) if !p.rows.is_empty() => {
                let choice = match k {
                    'a' => Some(Choice::Addressed),
                    'i' => Some(Choice::Independent),
                    'f' => Some(Choice::Informed),
                    _ => None,
                };
                let row = &mut p.rows[p.cursor];
                let s = self.local.active.as_mut().unwrap();
                if let Err(e) = self.local.db.as_mut().unwrap().update(s, |work, shown, _| {
                    if work.items != shown.items
                        || work.answers != shown.answers
                        || work.assessments != shown.assessments
                    {
                        return Err("Feedback changed / reopen review");
                    }
                    row.choose(&mut work.followups, choice)
                }) {
                    self.notice = e.to_string();
                    self.feedback = None;
                } else {
                    row.choice = choice;
                }
            }
            _ => (),
        }
    }
}

#[test]
fn followups_do_not_start_inference_or_touch_publication() {
    use crate::controls::Command;
    use crossterm::event::KeyCode::*;
    use rednib_app::App;
    use rednib_core::annotation::{Destination, Item, Location};
    use rednib_infra::{Demo, sessions::Journal};
    let mut c = Controls::default();
    let mut app = App::load(&Demo);
    let _ = app.dispatch(rednib_core::Action::Open);
    assert!(
        c.binding(&app, Command::Feedback)
            .disabled(&app, &c)
            .is_some()
    );
    let home = tempfile::tempdir().unwrap();
    let mut db = Journal::shared(home.path()).unwrap();
    let source = &app.changes[0];
    let view = app.state.review.as_ref().unwrap();
    let mut s = db.start("demo", source, view).unwrap();
    assert!(Panel::new(&s).text().contains("No earlier feedback"));
    c.feedback = Some(Panel::new(&s));
    c.preview_follow_up(&app);
    assert!(c.context.is_none());
    let mut reviewed = s.clone();
    reviewed.source.files.clear();
    assert!(!Panel::new(&reviewed).text().contains("Files still"));
    let item = Item {
        original: Location::capture(source, view, "file").unwrap(),
        text: "Check all callers".into(),
        destination: Destination::Instruction,
        link: None,
        placement: None,
        replacement: None,
        copied_from: None,
    };
    db.update(&mut s, |w, _, _| {
        w.items.push(item.clone());
        Ok(())
    })
    .unwrap();
    let mut peer = Journal::shared(home.path()).unwrap();
    let mut other = peer.claim(s.id, false).unwrap();
    c.local.active = Some(s);
    c.local.db = Some(db);
    c.feedback = Some(Panel::new(c.local.active.as_ref().unwrap()));
    c.preview_follow_up(&app);
    assert!(c.notice.contains("Check configuration"));
    c.findings.demo = true;
    c.config = Some(home.path().join("config.toml"));
    c.reload();
    let pinned = Demo::pinned(source).unwrap();
    for key in [None, Some('i'), Some('f')] {
        let _ = c.invoke(&mut app, Command::Feedback);
        if let Some(k) = key {
            c.feedback_key(Char(k));
        }
        let _ = c.key(&mut app, Enter.into());
        assert!(!c.findings.running() && c.local.approval.is_none());
        if key.is_none() {
            assert!(c.context.is_none() && c.notice.contains("Choose independent"));
        } else {
            let context = c.context.take().unwrap();
            let approval = context.preview.approve().unwrap();
            assert_eq!(approval.patch_paths().count(), 1);
            assert!(approval.files().is_empty() && !approval.allows_history());
            let material = approval.material("default", &pinned).unwrap();
            assert_eq!(
                material.iter().any(|m| m.text == item.text),
                key == Some('f')
            );
            assert_eq!(material.len(), if key == Some('f') { 3 } else { 2 });
            c.inspect = false;
        }
    }
    let mut row = c.local.active.as_ref().unwrap().feedback().remove(0);
    let mut preview = rednib_core::context::Preview::new(
        "default",
        &pinned,
        &Default::default(),
        &Default::default(),
    );
    row.text = "x".repeat(65537);
    assert!(preview.follow_up(&row).is_err());
    row.path = ".env".into();
    assert!(preview.follow_up(&row).is_err());
    let _ = c.invoke(&mut app, Command::Feedback);
    c.feedback_key(Char('u'));
    let mut term = ratatui::Terminal::new(ratatui::backend::TestBackend::new(120, 36)).unwrap();
    term.draw(|frame| crate::ui::draw(frame, &app, &mut c, &mut crate::mouse::Hits::default()))
        .unwrap();
    assert!(c.overlay());
    for key in [
        Up,
        Down,
        PageDown,
        PageUp,
        Left,
        Char('i'),
        Char('f'),
        Char('a'),
        Char('u'),
    ] {
        let _ = c.key(&mut app, key.into());
        let text = c.feedback.as_ref().unwrap().text();
        assert!(text.contains("Check all callers"));
        match key {
            Char('i') => assert!(text.contains("independent")),
            Char('f') => assert!(text.contains("include this evidence")),
            Char('a') => assert!(text.contains("Marked addressed")),
            _ => assert!(text.contains("No follow-up selected")),
        }
    }
    c.feedback_key(Esc);
    assert!(c.feedback.is_none());
    let _ = c.invoke(&mut app, Command::Feedback);
    peer.update(&mut other, |w, _, _| {
        w.items[0].text = "Changed".into();
        Ok(())
    })
    .unwrap();
    c.feedback_key(Char('a'));
    assert!(c.notice.contains("Feedback changed"));
    assert!(!c.findings.running());
    assert!(other.work.records.is_empty());
}
