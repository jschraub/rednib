use crate::Controls;
use crossterm::event::{KeyCode as Key, KeyEvent, KeyModifiers as Mod};
use rednib_core::annotation::{Destination, Item};
use rednib_core::session::{Edit, Edited};
pub struct Editor {
    pub scroll: u16,
    undo: Vec<(String, usize)>,
    redo: Vec<(String, usize)>,
    pub preview: bool,
    pub expanded: bool,
    pub normal: bool,
    selection: Option<usize>,
    pub dirty: Option<std::time::Instant>,
    pub slot: Option<usize>,
    pub item: Item,
    pub index: Option<usize>,
    pub cursor: usize,
}
impl Editor {
    pub fn selectable(&self) -> bool {
        self.index.is_none()
            && !self.preview
            && !self.normal
            && self.item.replacement.is_none()
            && !self.item.stack_note()
    }
    pub fn paste(&mut self, text: &str) {
        if !self.preview && !self.normal {
            self.insert(text)
        }
    }
    fn rescue(&self) -> std::io::Result<std::path::PathBuf> {
        use std::{
            io::{Error, Write},
            os::unix::fs::OpenOptionsExt,
        };
        let home = std::env::var_os("HOME")
            .map(std::path::PathBuf::from)
            .filter(|p| p.is_absolute())
            .ok_or(Error::other("No private rescue directory"))?;
        let file = home.join(format!(
            "rednib-rescue-{}-{}.txt",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let mut f = std::fs::File::options()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&file)?;
        f.write_all(self.item.text.as_bytes())?;
        f.sync_all()?;
        Ok(file)
    }
    pub fn replace(&mut self, text: &str) {
        self.selection = Some(0);
        self.cursor = self.item.text.len();
        self.insert(text)
    }
    pub fn new(item: Item, index: Option<usize>) -> Self {
        Self {
            scroll: 0,
            undo: vec![],
            redo: vec![],
            preview: false,
            expanded: false,
            normal: false,
            selection: None,
            dirty: None,
            slot: None,
            cursor: item.text.len(),
            item,
            index,
        }
    }
    pub fn insert(&mut self, text: &str) {
        self.checkpoint();
        if let Some(a) = self.selection.take() {
            self.item.text.drain(a.min(self.cursor)..a.max(self.cursor));
            self.cursor = a.min(self.cursor)
        }
        self.dirty = Some(std::time::Instant::now());
        self.item.text.insert_str(self.cursor, text);
        self.cursor += text.len()
    }
    fn checkpoint(&mut self) {
        if self.item.replacement.is_some() {
            self.item.replacement = Some(false)
        }
        self.redo.clear();
        self.undo.push((self.item.text.clone(), self.cursor));
        if self.undo.len() > 100
            || self.undo.iter().map(|(s, _)| s.len()).sum::<usize>() > 8_000_000
        {
            self.undo.remove(0);
        }
        self.dirty = Some(std::time::Instant::now());
    }
    fn history(&mut self, redo: bool) {
        let (from, to) = if redo {
            (&mut self.redo, &mut self.undo)
        } else {
            (&mut self.undo, &mut self.redo)
        };
        if let Some((text, cursor)) = from.pop() {
            if self.item.replacement.is_some() {
                self.item.replacement = Some(false)
            }
            to.push((std::mem::replace(&mut self.item.text, text), self.cursor));
            self.cursor = cursor;
            self.selection = None;
            self.dirty = Some(std::time::Instant::now());
        }
    }
    pub fn display(&self, ascii: bool) -> String {
        let mut text = self.item.text.clone();
        if self.preview {
            if self.item.replacement.is_some() {
                return self.item.preview();
            }
            return text;
        }
        if let Some(a) = self.selection {
            text.insert(a.max(self.cursor), if ascii { ']' } else { '⟧' });
            text.insert(a.min(self.cursor), if ascii { '[' } else { '⟦' });
            return text;
        }
        text.insert(self.cursor, if ascii { '|' } else { '▏' });
        text
    }
}
impl Controls {
    pub fn private_conversion(&self) -> bool {
        let (Some(e), Some(s)) = (&self.local.editor, &self.local.active) else {
            return false;
        };
        e.item.destination == Destination::Comment
            && e.index
                .or_else(|| e.item.copied_from?.checked_sub(1))
                .and_then(|i| s.work.items.get(i))
                .is_some_and(|original| original.destination != Destination::Comment)
    }
    pub fn shutdown(&mut self, app: &rednib_app::App) -> std::io::Result<()> {
        if self.sending() {
            self.board_key(Key::Esc);
            return Ok(());
        }
        self.flush_editor(true);
        if self.local.failed
            && let Some(e) = &self.local.editor
        {
            let path = e.rescue().map_err(|_| {
                std::io::Error::other("Shutdown save and private rescue both failed")
            })?;
            eprintln!("Unsaved text rescued to {}", path.display());
            return Ok(());
        }
        if !self.save_position(app) {
            return Err(std::io::Error::other("Could not save review position"));
        }
        Ok(())
    }
    pub fn flush_editor(&mut self, force: bool) -> bool {
        let Some(e) = self.local.editor.as_mut() else {
            return false;
        };
        if !e
            .dirty
            .is_some_and(|t| force || t.elapsed().as_millis() >= 500)
        {
            return false;
        }
        e.dirty = None;
        let s = self.local.active.as_mut().unwrap();
        let result = self
            .local
            .db
            .as_mut()
            .unwrap()
            .update(s, |w, base, version| {
                w.apply_edit(base, e.index, e.slot, Edit::Keep(&e.item), version)
            });
        let retry = self.local.failed;
        self.local.failed = result.is_err();
        match result {
            Err(err) => self.notice = format!("Unsaved: {err} / Ctrl+S retry / Ctrl+X rescue"),
            Ok(Edited::Kept(i)) => {
                if retry {
                    self.notice.clear();
                }
                e.slot = Some(i);
            }
            Ok(Edited::Conflict(i)) => {
                self.notice = format!(
                    "Conflict / draft {} kept / Esc then Commands > Compare edits",
                    i + 1
                );
                e.index = None;
                e.slot = Some(i);
            }
            _ => unreachable!(),
        }
        true
    }
    pub fn edit_key(&mut self, key: KeyEvent) {
        let conversion = self.private_conversion();
        let Some(e) = self.local.editor.as_mut() else {
            return;
        };
        let ctrl = key.modifiers.contains(Mod::CONTROL);
        if conversion && ctrl && key.code == Key::Char('s') {
            if !e.preview {
                e.preview = true;
                e.scroll = 0;
                self.notice = "Private text → review draft / inspect before saving locally".into();
                return;
            }
            if key.kind != crossterm::event::KeyEventKind::Press {
                return;
            }
            e.preview = false;
        }
        if key.code == Key::F(2) {
            e.scroll = 0;
            e.preview = !e.preview;
            return;
        }
        if key.code == Key::F(3) {
            e.expanded = !e.expanded;
            return;
        }
        if e.preview {
            match key.code {
                Key::Down => e.scroll = e.scroll.saturating_add(1),
                Key::Up => e.scroll = e.scroll.saturating_sub(1),
                Key::PageDown => e.scroll = e.scroll.saturating_add(5),
                Key::PageUp => e.scroll = e.scroll.saturating_sub(5),
                _ => (),
            }
            if key.code == Key::Char('a')
                && e.item.can_replace()
                && let Some(approved) = &mut e.item.replacement
            {
                *approved = !*approved;
                e.dirty = Some(std::time::Instant::now());
                self.notice = if *approved {
                    "Included locally / F2 then Ctrl+S to save"
                } else {
                    "Replacement excluded"
                }
                .into();
                return;
            }
            if key.code == Key::Esc {
                e.preview = false
            }
            return;
        }
        let mut code = key.code;
        if self.map.vim && !ctrl {
            if e.normal {
                code = match code {
                    Key::Char('i') => {
                        e.normal = false;
                        return;
                    }
                    Key::Char('u') => {
                        e.history(false);
                        return;
                    }
                    Key::Char('h') => Key::Left,
                    Key::Char('l') => Key::Right,
                    Key::Char('j') => Key::Down,
                    Key::Char('k') => Key::Up,
                    Key::Esc => Key::Esc,
                    _ => return,
                }
            } else if code == Key::Esc {
                e.normal = true;
                return;
            }
        }
        if matches!(
            code,
            Key::Left | Key::Right | Key::Up | Key::Down | Key::Home | Key::End
        ) {
            if key.modifiers.contains(Mod::SHIFT) {
                e.selection.get_or_insert(e.cursor);
            } else {
                e.selection = None;
            }
        }
        match code {
            Key::Char('d') if ctrl && !self.local.failed => {
                if let Some(index) = e.slot {
                    let s = self.local.active.as_mut().unwrap();
                    if let Err(err) =
                        self.local
                            .db
                            .as_mut()
                            .unwrap()
                            .update(s, |w, base, version| {
                                w.apply_edit(base, e.index, Some(index), Edit::Cancel, version)
                            })
                    {
                        self.notice = format!("Cancel failed / {err}");
                        return;
                    }
                }
                self.local.editor = None;
                self.notice.clear();
                self.confirm_action("Edit cancelled");
            }
            Key::Char('z') if ctrl => e.history(false),
            Key::Char('y') if ctrl => e.history(true),
            Key::Char('a') if ctrl => {
                e.selection = Some(0);
                e.cursor = e.item.text.len()
            }
            Key::Char('t') if ctrl => e.insert("    "),
            Key::Char('g') if ctrl => e.insert(&e.item.location().source.clone()),
            Key::Char('f') if ctrl => e.insert("```\n\n```"),
            Key::Backspace | Key::Delete if e.selection.is_some() => e.insert(""),
            Key::Delete if e.cursor < e.item.text.len() => {
                e.checkpoint();
                e.item.text.remove(e.cursor);
            }
            Key::Home => e.cursor = e.item.text[..e.cursor].rfind('\n').map_or(0, |n| n + 1),
            Key::End => {
                e.cursor += e.item.text[e.cursor..]
                    .find('\n')
                    .unwrap_or(e.item.text.len() - e.cursor)
            }
            Key::Up | Key::Down => {
                let before = &e.item.text[..e.cursor];
                let start = before.rfind('\n').map_or(0, |i| i + 1);
                let col = before[start..].chars().count();
                let dest = if code == Key::Up {
                    if start == 0 {
                        return;
                    }
                    before[..start - 1].rfind('\n').map_or(0, |i| i + 1)
                } else {
                    let Some(n) = e.item.text[e.cursor..].find('\n') else {
                        return;
                    };
                    e.cursor + n + 1
                };
                e.cursor = dest
                    + e.item.text[dest..]
                        .chars()
                        .take_while(|&ch| ch != '\n')
                        .take(col)
                        .map(char::len_utf8)
                        .sum::<usize>();
            }
            Key::Esc => {
                self.flush_editor(true);
                if !self.local.failed {
                    self.local.editor = None
                }
            }
            Key::Char('x') if ctrl => match e.rescue() {
                Ok(path) => {
                    self.notice = format!("Rescued to {}", path.display());
                    if self.local.failed {
                        self.local.editor = None;
                        self.local.failed = false
                    }
                }
                Err(_) => self.notice = "Rescue failed / text retained".into(),
            },
            Key::Tab | Key::BackTab if e.selectable() => {
                e.item.destination = e.item.destination.next();
                if code == Key::BackTab {
                    e.item.destination = e.item.destination.next();
                }
                e.dirty = Some(std::time::Instant::now())
            }
            Key::Char('s') | Key::F(4)
                if (ctrl && code == Key::Char('s'))
                    || (code == Key::F(4)
                        && self.findings.enabled()
                        && e.item.destination
                            == rednib_core::annotation::Destination::Instruction
                        && e.item.can_replace()) =>
            {
                if e.item.text.trim().is_empty() && e.item.replacement.is_none() {
                    self.notice = "Enter text first".into();
                    return;
                }
                let s = self.local.active.as_mut().unwrap();
                self.notice = match self
                    .local
                    .db
                    .as_mut()
                    .unwrap()
                    .update(s, |w, base, version| {
                        w.apply_edit(base, e.index, e.slot, Edit::Save(&e.item), version)
                    }) {
                    Err(err) => {
                        self.local.failed = true;
                        self.notice = format!("Unsaved: {err} / Ctrl+S retry / Ctrl+X rescue");
                        return;
                    }
                    Ok(Edited::Saved(index)) => {
                        use rednib_core::annotation::Destination::*;
                        let message = match e.item.destination {
                            Note => "Note saved",
                            Comment => "Draft saved",
                            Instruction => "Instruction saved",
                        };
                        if code == Key::F(4) {
                            self.questions.ask_saved(
                                self.storage.as_deref().unwrap_or("default"),
                                s,
                                index,
                            );
                        }
                        self.confirm_action(message);
                        String::new()
                    }
                    Ok(Edited::Conflict(i)) => {
                        format!("Conflict / draft {} kept / Commands > Compare edits", i + 1)
                    }
                    _ => unreachable!(),
                };
                self.local.editor = None;
                self.local.failed = false;
                if code == Key::F(4) && self.questions.open && self.findings.demo {
                    self.checkpoint_questions()
                }
            }
            Key::Enter => e.insert("\n"),
            Key::Char(ch) if !ctrl => e.insert(&ch.to_string()),
            Key::Backspace if e.cursor > 0 => {
                e.checkpoint();
                e.dirty = Some(std::time::Instant::now());
                let i = e.item.text[..e.cursor]
                    .char_indices()
                    .next_back()
                    .unwrap()
                    .0;
                e.item.text.drain(i..e.cursor);
                e.cursor = i;
            }
            Key::Left => {
                e.cursor = e.item.text[..e.cursor]
                    .char_indices()
                    .next_back()
                    .map_or(0, |p| p.0)
            }
            Key::Right => {
                e.cursor += e.item.text[e.cursor..]
                    .chars()
                    .next()
                    .map_or(0, char::len_utf8)
            }
            _ => (),
        }
    }
}
#[test]
fn private_conversion_requires_inspection_before_replacing_a_note() {
    use rednib_core::{Review, annotation::Location};
    let mut source = rednib_app::App::load(&rednib_infra::Demo).changes.remove(0);
    source.number = Some(418);
    let mut c = Controls::default();
    let dir = tempfile::tempdir().unwrap();
    let mut db = rednib_infra::sessions::Journal::shared(dir.path()).unwrap();
    let mut s = db.start("github:7", &source, &Review::default()).unwrap();
    let item = Item {
        original: Location::capture(&source, &Review::default(), "").unwrap(),
        destination: Destination::Note,
        text: "first\nsecond".into(),
        link: None,
        placement: None,
        replacement: None,
        copied_from: None,
    };
    let mut work = s.work.clone();
    work.items.push(item.clone());
    db.save_work(&mut s, work).unwrap();
    c.local.active = Some(s);
    c.local.db = Some(db);
    c.local.editor = Some(Editor::new(item.clone(), Some(0)));
    c.edit_key(Key::Tab.into());
    assert_eq!(c.local.editor.as_ref().unwrap().item, item);
    c.local.editor = Some(Editor::new(item.clone(), None));
    assert!(c.modal_actions()[0].description().contains("private"));
    c.edit_key(Key::Tab.into());
    assert!(
        c.modal_actions()[0]
            .description()
            .contains("without sending")
    );
    c.edit_key(Key::BackTab.into());
    c.edit_key(KeyEvent::new(Key::Left, Mod::SHIFT));
    c.edit_key(Key::BackTab.into());
    c.edit_key(Key::F(3).into());
    let e = c.local.editor.as_ref().unwrap();
    assert!(e.expanded && e.selection.is_some());
    assert_eq!(e.item.original, item.original);
    assert_eq!(e.item.text, item.text);
    assert_eq!(e.item.destination, Destination::Comment);
    c.local_action(&mut source, &mut Review::default(), "convert 1 comment")
        .unwrap();
    assert_eq!(c.modal_actions()[0].label, "Preview draft");
    let actions = c.modal_actions();
    assert!(actions[0].description().contains("private text"));
    assert!(actions[1].description().contains("unfinished"));
    c.local.failed = true;
    c.map.vim = true;
    let actions = c.modal_actions();
    assert_eq!(actions[0].label, "Retry");
    assert_eq!(actions[1].label, "Normal");
    c.local.failed = false;
    c.map.vim = false;
    let save = KeyEvent::new(Key::Char('s'), Mod::CONTROL);
    c.edit_key(save);
    assert!(c.local.editor.as_ref().unwrap().preview);
    assert_eq!(c.modal_actions()[1].label, "Save draft");
    assert!(c.modal_actions()[1].description().contains("locally"));
    c.edit_key(KeyEvent {
        kind: crossterm::event::KeyEventKind::Repeat,
        ..save
    });
    c.edit_key(Key::Esc.into());
    assert_eq!(c.local.active.as_ref().unwrap().work.items[0], item);
    c.edit_key(save);
    c.edit_key(save);
    assert_eq!(
        c.local.active.as_ref().unwrap().work.items[0].destination,
        Destination::Comment
    );
    assert!(!c.sending() && !c.questions.open);
}

#[test]
fn editing_invalidates_replacement_approval() {
    use rednib_core::{
        annotation::{Destination, Location},
        source::Side,
    };
    let mut e = Editor::new(
        Item {
            original: Location {
                source: "old\ncode".into(),
                first: 1,
                last: 2,
                side: Side::Before,
                path: "src/lib.rs".into(),
                revision: None,
            },
            text: "new".into(),
            destination: Destination::Comment,
            link: None,
            copied_from: None,
            placement: None,
            replacement: Some(true),
        },
        None,
    );
    e.insert("\ntext");
    assert_eq!(e.item.replacement, Some(false));
    assert_eq!(e.item.preview(), "- old\n- code\n+ new\n+ text");
    e.normal = true;
    e.paste("ignored");
    assert_eq!(e.item.text, "new\ntext");
    e.item.placement = Some(rednib_core::reconcile::Placement::Uncertain);
    assert!(!e.item.can_replace());
    e.item.placement = Some(rednib_core::reconcile::Placement::General);
    assert!(!e.item.can_replace());
}

#[test]
fn compare_shared_edits_after_reopening() {
    use crossterm::event::{KeyCode, KeyModifiers};
    use ratatui::{Terminal, backend::TestBackend};
    use rednib_infra::{Demo, sessions::Journal};
    let home = tempfile::tempdir().unwrap();
    let mut app = rednib_app::App::load(&Demo);
    let _ = app.dispatch(rednib_core::Action::Open);
    let mut view = app.state.review.clone().unwrap();
    let mut row = app.changes[0].clone();
    let open = || {
        let mut c = crate::Controls::default();
        let mut db = Journal::shared(home.path()).unwrap();
        c.local.active = Some(
            db.start("sam", &app.changes[0], app.state.review.as_ref().unwrap())
                .unwrap(),
        );
        c.local.db = Some(db);
        c
    };
    let status = |c: &crate::Controls| c.local.status(c.local.active.as_ref().unwrap());
    let save = KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL);
    let mut a = open();
    assert!(
        !crate::Controls::default()
            .local
            .comparison()
            .contains("Saved item")
    );
    assert_eq!(status(&a), "");
    assert!(
        a.local_action(&mut row, &mut view, "compare edits")
            .is_err()
    );
    a.local_action(&mut row, &mut view, "comment").unwrap();
    a.local.editor.as_mut().unwrap().insert("original");
    assert_eq!(status(&a), "Unsaved");
    a.flush_editor(true);
    assert_eq!(status(&a), "Unfinished");
    a.edit_key(save);
    assert_eq!(status(&a), "Unpublished");
    let mut b = open();
    let mut peer = open();
    for (c, text) in [(&mut a, "first"), (&mut b, "second"), (&mut peer, "third")] {
        c.local_action(&mut row, &mut view, "edit 1").unwrap();
        c.local.editor.as_mut().unwrap().replace(text);
    }
    a.edit_key(save);
    peer.edit_key(save);
    assert!(peer.notice.contains("Compare edits"));
    peer.local_action(&mut row, &mut view, "draft 1").unwrap();
    peer.edit_key(KeyEvent::new(KeyCode::Char('d'), KeyModifiers::CONTROL));
    b.flush_editor(true);
    assert!(b.notice.contains("Compare edits"));
    drop(b);
    let mut b = open();
    assert!(status(&b).contains("Conflict"));
    let mut tiny = Terminal::new(TestBackend::new(20, 20)).unwrap();
    tiny.draw(|f| crate::ui::draw(f, &app, &mut b, &mut crate::mouse::Hits::default()))
        .unwrap();
    let w = &mut b.local.active.as_mut().unwrap().work;
    w.unfinished.push((None, w.items[0].clone()));
    assert_eq!(b.local.comparison().matches("Saved item").count(), 1);
    b.local.active.as_mut().unwrap().work.unfinished.pop();
    b.local_action(&mut row, &mut view, "compare edits")
        .unwrap();
    let mut term = Terminal::new(TestBackend::new(80, 24)).unwrap();
    term.draw(|f| crate::ui::draw(f, &app, &mut b, &mut crate::mouse::Hits::default()))
        .unwrap();
    let text = term
        .backend()
        .buffer()
        .content
        .iter()
        .map(|v| v.symbol())
        .collect::<String>();
    assert!(
        text.contains("first") && text.contains("second") && text.contains("Compare edits"),
        "{text}"
    );
    let _ = b.key(&mut app, KeyCode::Esc.into());
    assert!(!b.local.comparing);
    b.local.failed = true;
    assert_eq!(status(&b), "Save failed");
    assert!(b.tab(&app, "tab next").is_err());
    b.local.failed = false;
    b.local_action(&mut row, &mut view, "draft 1").unwrap();
    b.edit_key(save);
    assert_eq!(status(&b), "Unpublished");
    let work = &b.local.active.as_ref().unwrap().work;
    assert_eq!(work.items[0].original, work.items[1].original);
    b.local_action(&mut row, &mut view, "complete --confirm")
        .unwrap();
    assert_eq!(status(&b), "Completed");
    assert!(a.observe_review(&app));
    assert_eq!(status(&a), "Completed");
    assert!(!b.local.db.as_ref().unwrap().writable(1));
}
