use crate::controls::Reader;
use crossterm::event::KeyCode;
use rednib_core::{
    annotation::{Destination, Item},
    session::Session,
};
use std::time::{Duration, Instant};

fn saved(s: &Session) -> impl Iterator<Item = (usize, &Item)> {
    s.work
        .items
        .iter()
        .enumerate()
        .filter(|(_, i)| i.destination == Destination::Instruction && i.can_replace())
}
pub fn available(s: &Session) -> bool {
    saved(s).next().is_some()
}

#[derive(Default)]
pub struct Panel {
    pub origin: Option<rednib_core::Review>,
    invalid: bool,
    pub open: bool,
    identity: Option<(String, i64, String, u64)>,
    rows: Vec<Question>,
    cursor: usize,
    pub scroll: Reader,
}
struct Question {
    index: usize,
    item: Item,
    marked: bool,
    due: Option<Instant>,
    answers: Vec<String>,
}
impl Question {
    fn state(&self) -> &'static str {
        if self.due.is_some() {
            "Investigating"
        } else if self.answers.is_empty() {
            "Pending"
        } else {
            "Answered"
        }
    }
}
impl Panel {
    pub fn show(&mut self, workspace: &str, s: &Session) {
        let identity = (
            workspace.to_owned(),
            s.id,
            s.source.project.clone(),
            s.source.id,
        );
        if self.identity.as_ref() != Some(&identity) {
            self.rows.clear();
            self.identity = Some(identity);
        }
        // An edit or relocation invalidates this simulated answer. Never apply
        // a delayed response to a different instruction occupying the same slot.
        self.rows
            .retain(|q| s.work.items.get(q.index) == Some(&q.item));
        for (index, item) in saved(s) {
            if !self.rows.iter().any(|q| q.index == index) {
                self.rows.push(Question {
                    index,
                    item: item.clone(),
                    marked: false,
                    due: None,
                    answers: vec![],
                });
            }
        }
        self.open = !self.rows.is_empty();
        self.invalid = false;
        self.cursor = 0;
        self.scroll = Reader::default();
    }
    pub fn poll(&mut self, now: Instant) -> bool {
        let mut changed = false;
        for q in &mut self.rows {
            if q.due.is_some_and(|due| now >= due) {
                let loc = q.item.location();
                q.answers.push(format!("Inconclusive · Simulated answer. I can identify the selected range in {} ({:?}), but this demo cannot verify its behavior.",loc.path,loc.side));
                q.due = None;
                changed = true;
            }
        }
        changed
    }
    pub fn navigate(&mut self, app: &mut rednib_app::App, key: KeyCode) {
        if self.origin.is_some() {
            if key == KeyCode::Esc {
                app.state.review = self.origin.take();
            }
            return;
        }
        if key != KeyCode::Char('g') {
            self.key(key);
            return;
        }
        let loc = self.rows[self.cursor].item.location();
        let (Some(index), Some(mut view)) =
            (app.state.index(&app.changes), app.state.review.clone())
        else {
            self.open = false;
            return;
        };
        let change = &app.changes[index];
        view.side = loc.side;
        view.focus = rednib_core::Pane::Code;
        view.horizontal = 0;
        view.folds.clear();
        for (index, file) in change.files.iter().enumerate() {
            view.open = index;
            view.highlighted = index;
            let Some(line) = file
                .lines
                .iter()
                .position(|l| l.number(loc.side) == Some(loc.last))
            else {
                continue;
            };
            view.line = line;
            view.origin = file
                .lines
                .iter()
                .position(|l| l.number(loc.side) == Some(loc.first));
            if rednib_core::annotation::Location::capture(change, &view, "").as_ref() == Ok(loc) {
                self.origin = app.state.review.replace(view);
                self.invalid = false;
                return;
            }
        }
        self.invalid = true;
        self.scroll = Reader::default();
    }
    fn key(&mut self, key: KeyCode) {
        use KeyCode::*;
        let n = self.rows.len();
        let current = self.cursor;
        match key {
            Esc => {
                self.open = false;
                for q in &mut self.rows {
                    q.marked = false;
                }
            }
            PageDown => return self.scroll.move_by(5),
            PageUp => return self.scroll.move_by(-5),
            Up | Down | Char('J' | 'K') => {
                self.invalid = false;
                self.cursor = (current
                    + if matches!(key, Down | Char('J')) {
                        1
                    } else {
                        n - 1
                    })
                    % n;
                if matches!(key, Char(_)) {
                    self.rows.swap(current, self.cursor);
                }
            }
            Char(' ') if self.rows[current].due.is_none() => self.rows[current].marked ^= true,
            Enter => {
                let marked = self.rows.iter().any(|q| q.marked);
                for (i, q) in self.rows.iter_mut().enumerate() {
                    if q.due.is_none() && (q.marked || (!marked && i == current)) {
                        q.due = Some(Instant::now() + Duration::from_millis(500));
                        q.marked = false;
                    }
                }
            }
            _ => return,
        }
        self.scroll = Reader::default();
    }
    pub fn text(&self) -> String {
        let q = &self.rows[self.cursor];
        let loc = q.item.location();
        let selected = self.rows.iter().filter(|q| q.marked).count();
        let mut text = format!(
            "Question {} of {}   {}   {} selected\n{} {:?} {}–{}\n\n{}\n\n{}\n\n",
            self.cursor + 1,
            self.rows.len(),
            q.state(),
            selected,
            loc.path,
            loc.side,
            loc.first,
            loc.last,
            q.item.text,
            loc.source
        );
        if q.marked {
            text.push_str("Selected for this batch\n");
        }
        if self.invalid {
            text.insert_str(
                0,
                "Cannot verify this reference against the current comparison.\n",
            );
        }
        for (i, other) in self.rows.iter().enumerate().filter(|(_, row)| row.marked) {
            text.push_str(&format!("  {} · {}\n", i + 1, other.item.location().path));
        }
        for (i, answer) in q.answers.iter().enumerate() {
            text.push_str(&format!("Answer {} · {answer}\n\n", i + 1));
        }
        text.push_str("Enter asks the selected questions, or just this one if none are selected.\nShift+J/K reorders questions. Answers last until you change reviews or exit.");
        text
    }
}

#[test]
fn explicit_questions_keep_their_own_answers_and_reject_edited_inputs() {
    use crate::{Controls, controls::Command};
    use KeyCode::*;
    use rednib_app::App;
    use rednib_core::{Action, annotation::Location, source::Side};
    use rednib_infra::Demo;
    let mut app = App::load(&Demo);
    let _ = app.dispatch(Action::Open);
    let mut c = Controls::default();
    let _ = c.invoke(&mut app, Command::Questions);
    assert!(!c.questions.open);
    c.findings.demo = true;
    let change = app.changes[0].clone();
    let first = Item {
        destination: Destination::Instruction,
        original: Location {
            path: "src/old.rs".into(),
            revision: Some("old".into()),
            side: Side::Before,
            first: 2,
            last: 2,
            source: "return old;".into(),
        },
        text: "Who called this?".into(),
        link: None,
        placement: None,
        replacement: None,
        copied_from: None,
    };
    let mut second = first.clone();
    second.original.path = "src/new.rs".into();
    second.original.side = Side::After;
    second.text = "What changed?".into();
    let note = Item {
        destination: Destination::Note,
        text: "private".into(),
        ..first.clone()
    };
    let mut s = Session {
        id: 1,
        version: 1,
        source: change,
        work: Default::default(),
    };
    s.work.items = vec![first, second, note];
    c.local.active = Some(s.clone());
    let _ = c.invoke(&mut app, Command::Questions);
    assert!(c.blocks_review_refresh());
    assert!(!c.poll_findings(&app));
    let _ = c.key(&mut app, Down.into());
    let _ = c.key(&mut app, Up.into());
    let mut term = ratatui::Terminal::new(ratatui::backend::TestBackend::new(90, 24)).unwrap();
    term.draw(|f| crate::ui::draw(f, &app, &mut c, &mut crate::mouse::Hits::default()))
        .unwrap();
    let p = &mut c.questions;
    assert!(p.text().contains("Before 2") && p.text().contains("Pending"));
    assert_eq!(p.rows.len(), 2);
    for k in [
        PageDown,
        PageUp,
        Char('J'),
        Char('K'),
        Char(' '),
        Down,
        Up,
        Char('x'),
    ] {
        p.key(k);
    }
    assert!(p.text().contains("Selected for this batch"));
    let later = || Instant::now() + Duration::from_secs(2);
    assert!(!p.poll(later()));
    p.key(Enter);
    assert!(p.text().contains("Investigating"));
    p.key(Enter);
    p.key(Esc);
    assert!(p.poll(later()) && !p.open);
    p.show("default", &s);
    assert!(p.text().contains("Answer 1") && !p.text().contains("Answer 2"));
    p.key(Char(' '));
    p.key(Down);
    assert!(p.text().contains("Pending"));
    p.key(Char(' '));
    p.key(Enter);
    s.work.items[1].text = "Edited question".into();
    p.show("default", &s);
    assert!(p.poll(later()) && p.text().contains("Answer 2"));
    p.key(Down);
    assert!(p.text().contains("Edited question") && p.text().contains("Pending"));
    p.show("another", &s);
    assert!(p.text().contains("Pending"));
    p.navigate(&mut app, Char('g'));
    assert!(p.text().contains("Cannot verify"));
    let original = app.state.review.clone();
    let mut source = original.clone().unwrap();
    source.line += 1;
    s.work.items[0].original = Location::capture(&s.source, &source, "").unwrap();
    p.show("another", &s);
    p.key(Down);
    p.navigate(&mut app, Char('g'));
    assert_eq!(app.state.review.as_ref().unwrap().line, source.line);
    term.draw(|f| crate::ui::draw(f, &app, &mut c, &mut crate::mouse::Hits::default()))
        .unwrap();
    c.questions.navigate(&mut app, Enter);
    assert!(c.questions.origin.is_some());
    assert!(!c.questions.poll(later()));
    c.questions.navigate(&mut app, Esc);
    assert_eq!(app.state.review, original);
    assert!(c.questions.open);
    app.state.review = None;
    c.questions.navigate(&mut app, Char('g'));
    assert!(!c.questions.open);
    assert!(c.submitted.is_none() && !c.findings.running());
}
