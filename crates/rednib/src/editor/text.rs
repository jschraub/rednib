use super::{Key, KeyEvent, Mod};

#[test]
fn multiline_selection_is_one_undo_step() {
    use Key::*;
    let mut text = String::new();
    let mut edit = Text::default();
    assert!(!edit.key(&mut text, Delete.into(), 32));
    assert!(!edit.key(&mut text, Up.into(), 32));
    assert!(!edit.key(&mut text, Down.into(), 32));
    assert!(!edit.key(&mut text, KeyEvent::new(Char('z'), Mod::CONTROL), 32));
    assert!(edit.insert(&mut text, "é界\n🦀è", 32));
    for key in [Home, Right, Up, Left, End, Down, Home] {
        edit.key(&mut text, key.into(), 32);
    }
    edit.key(&mut text, KeyEvent::new(Up, Mod::SHIFT), 32);
    assert_eq!(edit.display(&text, false), "⟦é界\n⟧🦀è");
    assert_eq!(edit.display(&text, true), "[é界\n]🦀è");
    assert!(!edit.insert(&mut text, "overflow", 6));
    assert!(edit.insert(&mut text, "λ", 8));
    assert_eq!(text, "λ🦀è");
    for (key, expected) in [('z', "é界\n🦀è"), ('y', "λ🦀è")] {
        assert!(edit.key(&mut text, KeyEvent::new(Char(key), Mod::CONTROL), 32));
        assert_eq!(text, expected);
    }
    edit.key(&mut text, Delete.into(), 32);
    assert_eq!(edit.display(&text, true), "λ|è");
    for _ in 0..102 {
        edit.insert(&mut text, "x", 200);
    }
    assert_eq!(edit.undo.len(), 100);
    edit.key(&mut text, KeyEvent::new(Char('a'), Mod::CONTROL), 200);
    assert!(edit.key(&mut text, Backspace.into(), 200));
    assert!(text.is_empty());
}

#[derive(Default)]
pub struct Text {
    pub cursor: usize,
    pub selection: Option<usize>,
    undo: Vec<(String, usize)>,
    redo: Vec<(String, usize)>,
}
impl Text {
    pub fn end(text: &str) -> Self {
        Self {
            cursor: text.len(),
            ..Default::default()
        }
    }
    pub fn display(&self, body: &str, ascii: bool) -> String {
        let mut text = body.to_string();
        if let Some(a) = self.selection.filter(|a| *a != self.cursor) {
            text.insert(a.max(self.cursor), if ascii { ']' } else { '⟧' });
            text.insert(a.min(self.cursor), if ascii { '[' } else { '⟦' });
        } else {
            text.insert(self.cursor, if ascii { '|' } else { '▏' });
        }
        text
    }
    pub fn insert(&mut self, text: &mut String, value: &str, limit: usize) -> bool {
        let other = self.selection.unwrap_or(self.cursor);
        let range = other.min(self.cursor)..other.max(self.cursor);
        if text.len() - range.len() + value.len() > limit {
            return false;
        }
        self.undo.push((text.clone(), self.cursor));
        if self.undo.len() > 100
            || self.undo.iter().map(|(s, _)| s.len()).sum::<usize>() > 8_000_000
        {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.selection = None;
        self.cursor = range.start + value.len();
        text.replace_range(range, value);
        true
    }
    pub fn key(&mut self, text: &mut String, key: KeyEvent, limit: usize) -> bool {
        use Key::*;
        let ctrl = key.modifiers.contains(Mod::CONTROL);
        let before = &text[..self.cursor];
        let after = &text[self.cursor..];
        let left = || before.char_indices().next_back().map_or(0, |v| v.0);
        let right = || self.cursor + after.chars().next().map_or(0, char::len_utf8);
        let start = before.rfind('\n').map_or(0, |i| i + 1);
        let end = self.cursor + after.find('\n').unwrap_or(after.len());
        let next = match key.code {
            Char('z' | 'y') if ctrl => {
                let (from, to) = if key.code == Char('y') {
                    (&mut self.redo, &mut self.undo)
                } else {
                    (&mut self.undo, &mut self.redo)
                };
                let Some((old, position)) = from.pop() else {
                    return false;
                };
                to.push((std::mem::replace(text, old), self.cursor));
                self.cursor = position;
                self.selection = None;
                return true;
            }
            Char('a' | 'u') if ctrl => {
                self.selection = Some(0);
                self.cursor = text.len();
                return key.code == Char('u') && self.insert(text, "", limit);
            }
            Char(c) if !ctrl => return self.insert(text, &c.to_string(), limit),
            Enter => return self.insert(text, "\n", limit),
            Backspace | Delete => {
                if self.selection.is_none_or(|a| a == self.cursor) {
                    let boundary = if key.code == Backspace {
                        left()
                    } else {
                        right()
                    };
                    if boundary == self.cursor {
                        return false;
                    }
                    self.selection = Some(boundary);
                }
                return self.insert(text, "", limit);
            }
            Left => left(),
            Right => right(),
            Home => start,
            End => end,
            Up | Down => {
                let dest = if key.code == Up {
                    if start == 0 {
                        return false;
                    }
                    before[..start - 1].rfind('\n').map_or(0, |i| i + 1)
                } else {
                    if end == text.len() {
                        return false;
                    }
                    end + 1
                };
                dest + text[dest..]
                    .chars()
                    .take_while(|&ch| ch != '\n')
                    .take(before[start..].chars().count())
                    .map(char::len_utf8)
                    .sum::<usize>()
            }
            _ => return false,
        };
        if key.modifiers.contains(Mod::SHIFT) {
            self.selection.get_or_insert(self.cursor);
        } else {
            self.selection = None
        }
        self.cursor = next;
        false
    }
}
