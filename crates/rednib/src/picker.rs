use rednib_app::App;
use rednib_core::Change;
use std::collections::HashMap;

#[derive(Default)]
pub struct Picker {
    rows: Vec<Change>,
    recent: Vec<u64>,
    folded: HashMap<String, usize>,
    pub pending: Option<(String, bool)>,
    pub counts: HashMap<u64, usize>,
    pub searching: bool,
    pub query: String,
    original: Option<u64>,
}

pub fn owner(row: &Change) -> &str {
    row.project.split_once('/').map_or("", |p| p.0)
}

#[test]
fn search_includes_folded_repositories_and_restores_selection() {
    use crate::controls::Controls;
    use crossterm::event::{KeyCode, KeyEvent};
    let mut app = App::load(&rednib_infra::Demo);
    let mut c = Controls::default();
    c.inbox_label = "Repositories";
    let rows = ["lab/site", "lab/api", "lab/cli", "team/cli"]
        .into_iter()
        .enumerate()
        .map(|(i, name)| Change {
            id: i as u64,
            project: name.into(),
            pinned: i == 0,
            ..Default::default()
        })
        .collect();
    c.picker.load(&mut app, rows, vec![3, 0], HashMap::new());
    assert!(!c.picker.removable(&app.changes[0]));
    assert!(c.picker.removable(&app.changes[1]));
    assert!(!c.picker.removable(&app.changes[2]));
    assert_eq!(
        app.changes.iter().map(|r| r.id).collect::<Vec<_>>(),
        [0, 3, 1, 2]
    );
    app.state.selected = Some(1);
    for code in [
        KeyCode::Left,
        KeyCode::Char('/'),
        KeyCode::Char('L'),
        KeyCode::Char('A'),
        KeyCode::Char('B'),
        KeyCode::Char('/'),
        KeyCode::Char('c'),
    ] {
        let _ = c.key(&mut app, KeyEvent::from(code));
    }
    assert_eq!(app.changes.len(), 1);
    assert_eq!(app.state.selected, Some(2));
    let _ = c.key(&mut app, KeyEvent::from(KeyCode::Esc));
    assert_eq!(app.changes.len(), 3);
    assert_eq!(app.state.selected, Some(1));
    let _ = c.key(&mut app, KeyEvent::from(KeyCode::Right));
    assert_eq!(app.changes.len(), 4);
    for id in [1, 3, 0] {
        app.state.selected = Some(id);
        let _ = c.key(&mut app, KeyEvent::from(KeyCode::Char(' ')));
    }
    assert_eq!(app.changes.len(), 3);
    assert!(app.changes.iter().all(|r| c.picker.collapsed(r).is_some()));
    assert!(!app.changes.iter().any(|r| c.picker.removable(r)));
    c.picker.append(&mut app, "cli");
    assert_eq!(app.changes.len(), 2);
    c.picker.erase(&mut app, true);
    assert_eq!(app.changes.len(), 3);
}

impl Picker {
    pub fn restore(&mut self, groups: Vec<String>) {
        self.folded = groups.into_iter().map(|key| (key, 0)).collect();
    }
    fn group(&self, row: &Change) -> String {
        match self.section(row) {
            Some(label) => format!("section:{label}"),
            None => owner(row).to_ascii_lowercase(),
        }
    }
    pub fn load(
        &mut self,
        app: &mut App,
        mut rows: Vec<Change>,
        recent: Vec<u64>,
        counts: HashMap<u64, usize>,
    ) {
        self.counts = counts;
        self.recent = recent;
        rows.sort_by_key(|r| {
            if r.pinned {
                0
            } else {
                self.recent
                    .iter()
                    .position(|v| *v == r.id)
                    .map_or(usize::MAX, |i| i + 1)
            }
        });
        self.folded.values_mut().for_each(|count| *count = 0);
        for row in &rows {
            let key = self.group(row);
            if let Some(count) = self.folded.get_mut(&key) {
                *count += 1;
            }
        }
        self.rows = rows;
        self.apply(app);
    }
    pub fn removable(&self, row: &Change) -> bool {
        !row.pinned && self.recent.contains(&row.id) && self.collapsed(row).is_none()
    }
    pub fn section(&self, row: &Change) -> Option<&'static str> {
        if row.pinned {
            Some("Pinned")
        } else if self.recent.contains(&row.id) {
            Some("Recently opened")
        } else {
            None
        }
    }
    pub fn collapsed(&self, row: &Change) -> Option<usize> {
        if self.query.is_empty() && !self.folded.is_empty() {
            self.folded.get(&self.group(row)).copied()
        } else {
            None
        }
    }
    pub fn toggle(&mut self, app: &mut App, index: usize) {
        let Some(row) = app.changes.get(index) else {
            return;
        };
        if !self.query.is_empty() {
            return;
        }
        let group = self.group(row);
        let collapse = self.folded.remove(&group).is_none();
        if collapse {
            let mut members = app.changes.iter().filter(|r| self.group(r) == group);
            app.state.selected = members.next().map(|r| r.id);
            let count = 1 + members.count();
            self.folded.insert(group.clone(), count);
        } else {
            app.state.selected = Some(row.id)
        }
        self.pending = Some((group, collapse));
        self.apply(app);
    }
    fn apply(&self, app: &mut App) {
        let query = self.query.to_ascii_lowercase();
        app.changes.clear();
        for row in &self.rows {
            if !query.is_empty() && !row.project.to_ascii_lowercase().contains(&query) {
                continue;
            }
            if self.collapsed(row).is_some()
                && app
                    .changes
                    .last()
                    .is_some_and(|prev| self.group(prev) == self.group(row))
            {
                continue;
            }
            app.changes.push(row.clone());
        }
        if app.state.index(&app.changes).is_none() {
            app.state.selected = app.changes.first().map(|r| r.id);
        }
    }
    pub fn append(&mut self, app: &mut App, text: &str) {
        if !self.searching {
            self.original = app.state.selected
        }
        self.searching = true;
        self.query.extend(
            text.chars()
                .filter(|c| c.is_ascii_graphic())
                .take(160usize.saturating_sub(self.query.len())),
        );
        self.apply(app);
    }
    pub fn erase(&mut self, app: &mut App, cancel: bool) {
        if cancel {
            self.query.clear();
            self.searching = false;
            app.state.selected = self.original.take();
        } else {
            self.query.pop();
        }
        self.apply(app);
    }
}
