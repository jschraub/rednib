use rednib_app::App;
use rednib_core::Change;
use std::collections::HashMap;

#[derive(Default)]
pub struct Picker {
    rows: Vec<Change>,
    recent: Vec<u64>,
    folded: HashMap<String, usize>,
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
}

impl Picker {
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
        for (name, count) in &mut self.folded {
            *count = rows
                .iter()
                .filter(|r| {
                    !r.pinned && !self.recent.contains(&r.id) && owner(r).eq_ignore_ascii_case(name)
                })
                .count();
        }
        self.rows = rows;
        self.apply(app);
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
        if self.query.is_empty() && self.section(row).is_none() {
            self.folded.get(&owner(row).to_ascii_lowercase()).copied()
        } else {
            None
        }
    }
    pub fn toggle(&mut self, app: &mut App, index: usize) {
        let Some(row) = app.changes.get(index) else {
            return;
        };
        if self.section(row).is_some() || !self.query.is_empty() {
            return;
        }
        let group = owner(row).to_ascii_lowercase();
        if self.folded.remove(&group).is_none() {
            let mut members = app
                .changes
                .iter()
                .filter(|r| self.section(r).is_none() && owner(r).eq_ignore_ascii_case(&group));
            app.state.selected = members.next().map(|r| r.id);
            let count = 1 + members.count();
            self.folded.insert(group, count);
        } else {
            app.state.selected = Some(row.id)
        }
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
                && app.changes.last().is_some_and(|prev| {
                    self.section(prev).is_none() && owner(prev).eq_ignore_ascii_case(owner(row))
                })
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
