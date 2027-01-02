use crate::{Controls, controls::Reader};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use rednib_core::publication::{Verdict, summary::Draft};
use std::time::{Duration, Instant};

pub struct Panel {
    reply: Option<rednib_infra::managed::agents::Reply>,
    draft: Draft,
    text: String,
    candidate: Option<String>,
    due: Option<Instant>,
    pub editing: Option<crate::editor::Text>,
    status: String,
    pub scroll: Reader,
}
impl Panel {
    pub fn keys(&self) -> &'static str {
        if self.editing.is_some() {
            "[Enter] New line  [Ctrl+S] Review edits  [Esc] Keep in preview"
        } else {
            "[e] Edit  [Ctrl+S] Approve locally  [Esc] Cancel"
        }
    }
    pub fn text(&self) -> String {
        let r = &self.draft.request;
        let mut text = self.text.clone();
        if let Some(edit) = &self.editing {
            text = edit.display(&text, false)
        }
        format!(
            "{} · Selected comments: {}\n{}\n\nSummary to approve\n{}\n\n{}Writer input · {}{}\n{}\n{}",
            r.verdict.event(),
            r.comments.len(),
            self.status,
            text,
            self.candidate.as_ref().map_or(String::new(), |v| format!(
                "Alternative · [Tab] Swap  [d] Drop alternative\n{v}\n\n"
            )),
            r.template.unwrap_or("No template"),
            if self.candidate.is_none() && self.editing.is_none() && self.due.is_none() {
                "  [g] Generate"
            } else {
                ""
            },
            r.comments.join("\n"),
            r.extra
                .as_deref()
                .unwrap_or("Paste to include additional context")
        )
    }
    pub fn paste(&mut self, value: &str) {
        self.reply = None;
        self.due = None;
        let value = value.replace("\r\n", "\n").replace('\r', "\n");
        if let Some(edit) = &mut self.editing {
            edit.insert(&mut self.text, &value, usize::MAX);
        } else {
            self.draft.request.extra = Some(value);
            self.status = "Extra context included · x removes it".into();
        }
    }
    pub fn poll(&mut self, now: Instant) -> bool {
        if self.due.is_none_or(|t| now < t) {
            return false;
        }
        let generated = if let Some(reply) = &self.reply {
            let Some(result) = reply.poll() else {
                return false;
            };
            self.reply = None;
            match result {
                Ok(text) => Some(text),
                Err(reason) => {
                    self.due = None;
                    self.status = reason.into();
                    return true;
                }
            }
        } else {
            None
        };
        self.due = None;
        let r = &self.draft.request;
        let lead = match r.verdict {
            Verdict::Approve => "I approve this change.",
            Verdict::Changes => "Please address the following before merging.",
            Verdict::Comment => "I have feedback on this change.",
        };
        let mut output = lead.to_string();
        if let Some(first) = r.comments.first() {
            output += &format!("\n\n{first}")
        }
        if let Some(extra) = &r.extra {
            output += &format!("\n\n{extra}")
        }
        if let Some((title, rest)) = r.template.and_then(|s| s.split_once("\n\n")) {
            output = format!("{title}\n\n{output}\n\n{rest}");
        }
        let live = generated.is_some();
        let output = generated.unwrap_or(output);
        if self.text.is_empty() || r.template == Some(self.text.as_str()) {
            self.text = output;
        } else {
            self.candidate = Some(output);
        }
        self.status = if live {
            "OpenCode wording ready · check before approval"
        } else {
            "Simulated wording ready · check the text before approval"
        }
        .into();
        true
    }
}
impl Controls {
    pub fn poll_summary(&mut self, now: Instant) -> bool {
        self.summary.as_mut().is_some_and(|s| s.poll(now))
    }
    pub fn summary_paste(&mut self, event: &crossterm::event::Event) -> bool {
        if let (Some(panel), crossterm::event::Event::Paste(text)) = (&mut self.summary, event) {
            panel.paste(text);
            true
        } else {
            false
        }
    }
    pub fn open_summary(&mut self) {
        let work = &self.local.active.as_ref().unwrap().work;
        match Draft::prepare(work, None) {
            Err(e) => self.notice = e.into(),
            Ok(draft) => self.summary = Some(Panel {
                reply: None,
                draft,
                text: work.selection.summary.clone(),
                candidate: None,
                due: None,
                editing: None,
                status: if self.findings.installed {
                    "g sends writer input to OpenCode · active account can change · no OS sandbox"
                } else if work.selection.outdated() {
                    "Verdict changed · check existing text or generate an alternative"
                } else {
                    "Inspect the input, then press g to simulate wording"
                }
                .into(),
                scroll: Reader::default(),
            }),
        }
    }
    pub fn summary_key(&mut self, key: KeyEvent) {
        use KeyCode::*;
        let settings = if self.findings.installed
            && key.code == Char('g')
            && self
                .summary
                .as_ref()
                .is_some_and(|p| p.editing.is_none() && p.due.is_none())
        {
            let Some(s) = self.local.active.as_ref() else {
                return;
            };
            match self.writer_settings(&s.source) {
                Ok(r) => Some(r),
                Err(e) => {
                    self.summary.as_mut().unwrap().status = e;
                    return;
                }
            }
        } else {
            None
        };
        let p = self.summary.as_mut().unwrap();
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        if let Some(edit) = &mut p.editing {
            match key.code {
                Esc => p.editing = None,
                Char('s') if ctrl => p.editing = None,
                PageDown => p.scroll.move_by(5),
                PageUp => p.scroll.move_by(-5),
                _ => {
                    edit.key(&mut p.text, key, usize::MAX);
                }
            }
            return;
        }
        match key.code {
            Esc => self.summary = None,
            PageDown => p.scroll.move_by(5),
            PageUp => p.scroll.move_by(-5),
            Char('g') if p.candidate.is_none() && p.due.is_none() => {
                p.reply = settings.map(|r| {
                    rednib_infra::managed::agents::Reply::start(
                        r,
                        rednib_app::agents::Text::Summary(&p.draft.request),
                    )
                });
                p.due = Some(Instant::now() + Duration::from_millis(350));
                p.status = "Generating · editing cancels the request".into();
            }
            Char('x') => {
                p.reply = None;
                p.due = None;
                p.draft.request.extra = None;
                p.status = "Extra context removed".into()
            }
            Char('d') => p.candidate = None,
            Char('e') => {
                p.reply = None;
                p.due = None;
                p.editing = Some(crate::editor::Text::end(&p.text));
                p.status = "Review the edited summary before saving".into()
            }
            Tab => {
                if let Some(alt) = &mut p.candidate {
                    std::mem::swap(&mut p.text, alt)
                }
            }
            Char('s') if ctrl && p.due.is_none() => {
                let session = self.local.active.as_mut().unwrap();
                match self
                    .local
                    .db
                    .as_mut()
                    .unwrap()
                    .update(session, |w, _, _| p.draft.approve(w, &p.text))
                {
                    Ok(()) => {
                        self.summary = None;
                        self.notice = "Summary saved locally".into()
                    }
                    Err(e) => p.status = e.to_string(),
                }
            }
            _ => (),
        }
    }
}

#[test]
fn simulated_summary_preserves_manual_edits_and_requires_approval() {
    use crate::controls::Command;
    use KeyCode::*;
    use rednib_app::App;
    use rednib_infra::{Demo, sessions::Journal};
    let mut app = App::load(&Demo);
    let _ = app.dispatch(rednib_core::Action::Open);
    let mut c = Controls::default();
    assert!(
        c.binding(&app, Command::Summary)
            .disabled(&app, &c)
            .is_some()
    );
    c.findings.demo = true;
    let home = tempfile::tempdir().unwrap();
    let mut db = Journal::shared(home.path()).unwrap();
    let mut source = app.changes[0].clone();
    let mut view = app.state.review.clone().unwrap();
    let session = db.start("demo", &source, &view).unwrap();
    c.local.active = Some(session);
    c.local.db = Some(db);
    let bindings = crate::controls::bindings(false, false);
    assert!(
        bindings
            .iter()
            .find(|b| b.label == "Comment only")
            .unwrap()
            .disabled(&app, &c)
            .is_none()
    );
    let _ = c.invoke(&mut app, Command::Summary);
    assert!(c.notice.contains("Choose a verdict"));
    let mut action = |c: &mut Controls, name| {
        c.board_action(&mut source, &mut view, name)
            .unwrap()
            .unwrap()
    };
    action(&mut c, "comment-only");
    action(&mut c, "template review");
    action(&mut c, "template changes");
    let _ = c.invoke(&mut app, Command::Summary);
    assert!(c.overlay());
    let ctrl = |ch| KeyEvent::new(Char(ch), KeyModifiers::CONTROL);
    let mut term = ratatui::Terminal::new(ratatui::backend::TestBackend::new(120, 36)).unwrap();
    term.draw(|frame| crate::ui::draw(frame, &app, &mut c, &mut crate::mouse::Hits::default()))
        .unwrap();
    let _ = c.key(&mut app, Char('g').into());
    c.summary_key(Tab.into());
    let later = || Instant::now() + Duration::from_secs(1);
    let p = c.summary.as_mut().unwrap();
    p.draft.request.comments.push("Avoid indexing".into());
    assert!(!p.poll(Instant::now()));
    assert!(c.poll_summary(later()));
    let p = c.summary.as_mut().unwrap();
    assert!(p.text.contains("Avoid indexing"));
    p.draft.request.comments.clear();
    assert!(p.text().contains("## Requested changes\n\nI have feedback"));
    c.summary_key(Char('g').into());
    c.summary_key(Char('e').into());
    assert!(c.summary.as_ref().unwrap().keys().contains("Review edits"));
    for key in ["Ctrl+U", "Ctrl+K"] {
        let mut settings = rednib_infra::settings::Keyboard::default();
        settings.code.insert("Commands".into(), vec![key.into()]);
        c.map = crate::keys::Keymap::resolve(&settings).unwrap();
        assert_eq!(c.palette_keys(&app), ["Ctrl+P"]);
    }
    let mut term = ratatui::Terminal::new(ratatui::backend::TestBackend::new(80, 24)).unwrap();
    term.draw(|f| crate::ui::draw(f, &app, &mut c, &mut Default::default()))
        .unwrap();
    assert!(c.modal_actions().iter().any(|a| a.label == "Review edits"));
    c.findings.installed = true;
    term.draw(|f| crate::ui::draw(f, &app, &mut c, &mut Default::default()))
        .unwrap();
    assert!(
        term.backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>()
            .contains("Draft summary · OpenCode")
    );
    c.findings.installed = false;
    c.summary_key(ctrl('u'));
    c.summary_key(ctrl('s'));
    assert!(c.summary.as_ref().unwrap().editing.is_none());
    c.summary_key(Char('e').into());
    for key in [Char('é'), Left, Right, Backspace, Enter, PageUp, PageDown] {
        c.summary_key(key.into());
    }
    assert!(!c.summary_paste(&crossterm::event::Event::FocusGained));
    assert!(c.summary_paste(&crossterm::event::Event::Paste("Kept\r\nedit".into())));
    let p = c.summary.as_mut().unwrap();
    assert!(!p.poll(later()));
    assert!(p.text().contains("Kept\nedit▏"));
    c.summary_key(Esc.into());
    c.summary_key(ctrl('s'));
    assert!(c.summary.is_none());
    assert!(action(&mut c, "changes").contains("Verdict changed"));
    c.open_summary();
    let p = c.summary.as_mut().unwrap();
    assert!(p.text().contains("Verdict changed"));
    p.paste("Extra");
    for key in [Char('x'), PageUp, PageDown, Left, Char('g')] {
        c.summary_key(key.into())
    }
    let p = c.summary.as_mut().unwrap();
    assert!(p.poll(later()));
    assert!(p.text().contains("[Tab] Swap"));
    assert!(p.text().contains("Please address") && !p.text().contains("Extra"));
    c.summary_key(Tab.into());
    assert!(
        c.summary
            .as_ref()
            .unwrap()
            .text
            .starts_with("Please address")
    );
    c.summary_key(Tab.into());
    c.summary_key(Char('d').into());
    c.summary_key(Esc.into());
    assert_eq!(
        c.local.active.as_ref().unwrap().work.selection.summary,
        "\nKept\nedit"
    );
    action(&mut c, "summary");
    action(&mut c, "approve");
    c.open_summary();
    c.summary.as_mut().unwrap().paste("Tests passed");
    c.summary_key(Char('g').into());
    let p = c.summary.as_mut().unwrap();
    assert!(p.poll(later()));
    assert_eq!(p.text, "I approve this change.\n\nTests passed");
    action(&mut c, "summary Concurrent edit");
    c.summary_key(ctrl('s'));
    assert!(
        c.summary
            .as_ref()
            .unwrap()
            .status
            .contains("Selection changed")
    );
    assert!(c.local.active.unwrap().work.records.is_empty());
}
