use crate::Controls;
use crossterm::event::{KeyCode as Key, KeyEvent, KeyModifiers as Mod};
use rednib_core::annotation::Item;
pub struct Editor {
    pub dirty: Option<std::time::Instant>,
    pub slot: Option<usize>,
    pub item: Item,
    pub index: Option<usize>,
    pub cursor: usize,
}
impl Editor {
    pub fn new(item: Item, index: Option<usize>) -> Self {
        Self {
            dirty: None,
            slot: None,
            cursor: item.text.len(),
            item,
            index,
        }
    }
    pub fn insert(&mut self, text: &str) {
        self.dirty = Some(std::time::Instant::now());
        self.item.text.insert_str(self.cursor, text);
        self.cursor += text.len()
    }
    pub fn display(&self) -> String {
        let mut text = self.item.text.clone();
        text.insert(self.cursor, '▏');
        text
    }
}
impl Controls {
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
        let old = s.work.unfinished.clone();
        let i = e.slot.unwrap_or(old.len());
        let value = (e.index, e.item.clone());
        if i == old.len() {
            s.work.unfinished.push(value)
        } else {
            s.work.unfinished[i] = value
        }
        if let Err(err) = self.local.db.as_mut().unwrap().save(s) {
            s.work.unfinished = old;
            self.notice = format!("Unsaved: {err} / Ctrl+S retry / Ctrl+X rescue");
            self.local.failed = true;
        } else {
            self.notice = "Unfinished text saved locally".into();
            e.slot = Some(i);
            self.local.failed = false
        }
        true
    }
    pub fn edit_key(&mut self, key: KeyEvent) {
        let Some(e) = self.local.editor.as_mut() else {
            return;
        };
        let ctrl = key.modifiers.contains(Mod::CONTROL);
        match key.code {
            Key::Esc => {
                self.flush_editor(true);
                if !self.local.failed {
                    self.local.editor = None
                }
            }
            Key::Char('x') if ctrl => {
                use std::{io::Write, os::unix::fs::OpenOptionsExt};
                let path = std::env::var_os("HOME")
                    .map(std::path::PathBuf::from)
                    .unwrap_or_default()
                    .join(format!(
                        "rednib-rescue-{}-{}.txt",
                        std::process::id(),
                        crate::live::now()
                    ));
                match std::fs::File::options()
                    .create_new(true)
                    .write(true)
                    .mode(0o600)
                    .open(&path)
                    .and_then(|mut f| {
                        f.write_all(e.item.text.as_bytes())?;
                        f.sync_all()
                    }) {
                    Ok(()) => {
                        self.notice = format!("Rescued to {}", path.display());
                        if self.local.failed {
                            self.local.editor = None;
                            self.local.failed = false
                        }
                    }
                    Err(_) => self.notice = "Rescue failed / text retained".into(),
                }
            }
            Key::Tab => {
                e.item.destination = e.item.destination.next();
                e.dirty = Some(std::time::Instant::now())
            }
            Key::Char('s') if ctrl => {
                if e.item.text.trim().is_empty() {
                    self.notice = "Enter text first".into();
                    return;
                }
                let s = self.local.active.as_mut().unwrap();
                let mut next = s.work.clone();
                if let Some(i) = e.slot {
                    next.unfinished.remove(i);
                }
                if let Some(i) = e.index {
                    next.items[i] = e.item.clone()
                } else {
                    next.items.push(e.item.clone())
                }
                let old = std::mem::replace(&mut s.work, next);
                if let Err(err) = self.local.db.as_mut().unwrap().save(s) {
                    s.work = old;
                    self.local.failed = true;
                    self.notice = format!("Unsaved: {err} / Ctrl+S retry / Ctrl+X rescue");
                    return;
                }
                self.notice = format!(
                    "{} saved locally / item {}",
                    e.item.destination.label(),
                    e.index.map_or(s.work.items.len(), |i| i + 1)
                );
                self.local.editor = None;
                self.local.failed = false;
            }
            Key::Enter => e.insert("\n"),
            Key::Char(ch) if !ctrl => e.insert(&ch.to_string()),
            Key::Backspace if e.cursor > 0 => {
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
