use crate::local::Local;
use crossterm::event::KeyCode;
use rednib_app::agents::Text;
use rednib_core::{
    annotation::Location,
    comparison::Pins,
    findings::Finding,
    session::Session,
    writing::{Proposal, Style, overlaps},
};
use rednib_infra::managed::agents::Reply;
use std::time::{Duration, Instant};

struct Entry {
    session: i64,
    pins: Pins,
    finding: Finding,
    prose: Proposal,
    due: Instant,
    reply: Option<Reply>,
    failure: Option<&'static str>,
}
#[derive(Default)]
pub struct Writer {
    pub settings: Option<rednib_core::criteria::Review>,
    entries: Vec<Entry>,
    current: usize,
    pub open: bool,
    pub more: bool,
    pub editing: bool,
    edit: crate::editor::Text,
    pub message: String,
}
impl Writer {
    fn index(&self, s: &Session, pins: &Pins, f: &Finding) -> Option<usize> {
        self.entries
            .iter()
            .position(|e| e.session == s.id && e.pins == *pins && e.finding == *f)
    }
    pub fn request(&mut self, s: &Session, pins: &Pins, f: &Finding) {
        if self.index(s, pins, f).is_some() || s.work.wording.draft(pins, f).is_some() {
            return;
        }
        let mut prose = Proposal::default();
        prose.request(Style::Direct);
        self.entries.push(Entry {
            session: s.id,
            pins: pins.clone(),
            finding: f.clone(),
            prose,
            reply: self.settings.clone().map(|r| {
                Reply::start(
                    r,
                    Text::Wording(rednib_core::writing::Request {
                        evidence: f,
                        style: Style::Direct,
                    }),
                )
            }),
            failure: None,
            due: Instant::now() + Duration::from_millis(350),
        });
    }
    pub fn poll(&mut self, now: Instant) -> bool {
        let mut changed = false;
        for e in &mut self.entries {
            if e.prose.waiting() && now >= e.due {
                if let Some(reply) = &e.reply {
                    let Some(result) = reply.poll() else { continue };
                    e.reply = None;
                    match result {
                        Ok(text) => e.prose.finish(text),
                        Err(reason) => {
                            e.failure = Some(reason);
                            e.prose.edit(String::new())
                        }
                    }
                } else {
                    e.prose.finish_demo(&e.finding);
                }
                changed = true;
            }
        }
        changed
    }
    pub fn show(&mut self, s: &Session, pins: &Pins, f: &Finding) {
        self.request(s, pins, f);
        let Some(i) = self.index(s, pins, f) else {
            return;
        };
        self.current = i;
        self.open = true;
        self.more = false;
        self.message.clear();
    }
    pub fn content(&self, s: &Session) -> String {
        let e = &self.entries[self.current];
        let f = &e.finding;
        let status = if let Some(reason) = e.failure {
            reason
        } else if e.prose.waiting() {
            "Writing…"
        } else if self.editing {
            "Editing"
        } else {
            "Proposed wording"
        };
        let mut wording = e.prose.text().to_owned();
        if self.editing {
            wording = self.edit.display(&wording, false);
        }
        let mut text = format!(
            "{} · {:?} {}–{}\n{}\nEvidence: {}\n\n{status} · {:?}\n{wording}\n",
            f.path,
            f.side,
            f.first,
            f.last,
            f.message,
            f.evidence,
            e.prose.style(),
        );
        for item in overlaps(&s.work, f).filter(|_| !self.editing && e.prose.validate().is_ok()) {
            text.push_str(&format!(
                "\nOverlapping draft · [Shift+S] Add separately and keep both\n{}\n",
                item.text
            ));
        }
        if !self.message.is_empty() {
            text.push_str(&self.message)
        }
        text
    }
    pub fn ready(&self, s: &Session) -> bool {
        let e = &self.entries[self.current];
        e.prose.validate().is_ok() && overlaps(&s.work, &e.finding).next().is_none()
    }
    pub fn paste(&mut self, value: &str) {
        let e = &mut self.entries[self.current];
        let mut text = e.prose.text().to_owned();
        self.edit.insert(
            &mut text,
            &value.replace("\r\n", "\n").replace('\r', "\n"),
            usize::MAX,
        );
        e.prose.edit(text);
    }
    pub fn edit_key(&mut self, key: crossterm::event::KeyEvent) {
        if key.code == KeyCode::Esc
            || key.code == KeyCode::Char('s')
                && key
                    .modifiers
                    .contains(crossterm::event::KeyModifiers::CONTROL)
        {
            self.editing = false;
            return;
        }
        let e = &mut self.entries[self.current];
        let mut text = e.prose.text().to_owned();
        if self.edit.key(&mut text, key, usize::MAX) {
            e.prose.edit(text)
        }
    }
    pub fn key(&mut self, key: KeyCode, local: &mut Local) {
        use KeyCode::*;
        if self.editing {
            self.edit_key(key.into());
            return;
        }
        let e = &mut self.entries[self.current];
        self.message.clear();
        match key {
            Esc => self.open = false,
            Char('m') => self.more = !self.more,
            Char('x') => {
                self.entries.remove(self.current);
                self.open = false;
            }
            Char('e') => {
                e.reply = None;
                e.failure = None;
                self.editing = true;
                self.edit = crate::editor::Text::end(e.prose.text());
                e.prose.edit(e.prose.text().to_owned());
            }
            Char('t' | 'r') if e.reply.is_none() => {
                let style = e.prose.style();
                e.prose.request(if key == Char('t') {
                    style.next()
                } else {
                    style
                });
                e.due = Instant::now() + Duration::from_millis(350);
                e.failure = None;
                e.reply = self.settings.clone().map(|r| {
                    Reply::start(
                        r,
                        Text::Wording(rednib_core::writing::Request {
                            evidence: &e.finding,
                            style: e.prose.style(),
                        }),
                    )
                });
            }
            Enter | Char('S') => match e.add(local, key == Char('S')) {
                Ok(_) => {
                    self.entries.remove(self.current);
                    self.open = false;
                }
                Err(error) => self.message = error,
            },
            _ => (),
        }
    }
}

#[test]
fn stale_writer_cannot_add_to_changed_comparison() {
    use rednib_app::Inbox;
    use rednib_infra::{Demo, managed::results::simulate, sessions::Journal};
    let home = tempfile::tempdir().unwrap();
    let mut db = Journal::shared(home.path()).unwrap();
    let change = &Demo.changes()[0];
    let s = db.start("demo", change, &Default::default()).unwrap();
    let pinned = Demo::pinned(change).unwrap();
    let approval = rednib_core::context::Preview::new(
        "default",
        &pinned,
        &Default::default(),
        &Default::default(),
    )
    .approve()
    .unwrap();
    let feed = simulate(approval);
    let report = feed.updates.recv_timeout(Duration::from_secs(5)).unwrap();
    let mut writer = Writer::default();
    writer.show(&s, &report.pins, &report.findings[0]);
    writer.edit = crate::editor::Text::end(writer.entries[0].prose.text());
    writer.editing = true;
    writer.paste("é界\r\n🦀è");
    writer.edit_key(KeyCode::Home.into());
    writer.edit_key(crossterm::event::KeyEvent::new(
        KeyCode::Right,
        crossterm::event::KeyModifiers::SHIFT,
    ));
    assert!(writer.content(&s).contains("é界\n⟦🦀⟧è"));
    writer.edit_key(crossterm::event::KeyEvent::new(
        KeyCode::Char('s'),
        crossterm::event::KeyModifiers::CONTROL,
    ));
    assert!(!writer.editing);
    writer.entries[0].pins.head = "f".repeat(40).try_into().unwrap();
    let mut local = Local {
        active: Some(s),
        db: Some(db),
        ..Default::default()
    };
    writer.key(KeyCode::Enter, &mut local);
    assert_eq!(writer.message, "Review changed");
    assert!(local.active.unwrap().work.items.is_empty());
}
impl Entry {
    fn add(&self, local: &mut Local, separate: bool) -> Result<usize, String> {
        let s = local
            .active
            .as_mut()
            .filter(|s| s.id == self.session)
            .ok_or("Reopen the original review")?;
        let db = local.db.as_mut().ok_or("Local storage unavailable")?;
        let pinned = if s.source.comparison.is_some() {
            s.source.clone()
        } else {
            rednib_infra::Demo::pinned(&s.source).ok_or("Source unavailable")?
        };
        if pinned.comparison.as_ref().unwrap().pins != self.pins {
            return Err("Review changed".into());
        }
        let view = self.finding.view(&s.source, &s.work.view)?;
        let location = Location::capture(&s.source, &view, "")?;
        db.update(s, |work, shown, _| {
            self.prose
                .add(work, shown, &self.pins, &self.finding, location, separate)
        })
        .map_err(|e| e.to_string())
    }
}
