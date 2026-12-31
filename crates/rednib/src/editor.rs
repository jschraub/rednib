use crate::Controls;
use crossterm::event::{KeyCode as Key, KeyEvent, KeyModifiers as Mod};
use rednib_core::annotation::Item;
pub struct Editor {
    pub item: Item,
    pub index: Option<usize>,
    pub cursor: usize,
}
impl Editor {
    pub fn new(item: Item, index: Option<usize>) -> Self {
        Self {
            cursor: item.text.len(),
            item,
            index,
        }
    }
    pub fn insert(&mut self, text: &str) {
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
    pub fn edit_key(&mut self, key: KeyEvent) {
        let Some(e) = self.local.editor.as_mut() else {
            return;
        };
        let ctrl = key.modifiers.contains(Mod::CONTROL);
        match key.code {
            Key::Esc => self.local.editor = None,
            Key::Tab => e.item.destination = e.item.destination.next(),
            Key::Char('s') if ctrl => {
                if e.item.text.trim().is_empty() {
                    self.notice = "Enter text first".into();
                    return;
                }
                let s = self.local.active.as_mut().unwrap();
                let mut next = s.work.clone();
                if let Some(i) = e.index {
                    next.items[i] = e.item.clone()
                } else {
                    next.items.push(e.item.clone())
                }
                let old = std::mem::replace(&mut s.work, next);
                if let Err(err) = self.local.db.as_mut().unwrap().save(s) {
                    s.work = old;
                    self.notice = format!("Unsaved: {err}");
                    return;
                }
                self.notice = format!(
                    "{} saved locally / item {}",
                    e.item.destination.label(),
                    e.index.map_or(s.work.items.len(), |i| i + 1)
                );
                self.local.editor = None;
            }
            Key::Enter => e.insert("\n"),
            Key::Char(ch) if !ctrl => e.insert(&ch.to_string()),
            Key::Backspace if e.cursor > 0 => {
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
