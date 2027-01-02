use crate::Controls;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use rednib_core::skills::{Action, Decision, List, Recommendation};
use rednib_infra::sessions::Journal;
use std::io;
mod analysis;

#[derive(Default)]
pub struct Panel {
    pub more: bool,
    pub preview: Option<String>,
    change: Option<Action>,
    pub companion: Option<String>,
    snapshot: Option<String>,
    workspace: String,
    pub analysis: Option<analysis::Analysis>,
    owners: Vec<String>,
    owner: usize,
    list: List,
    version: i64,
    pub selected: usize,
    pub search: Option<String>,
    pub searching: bool,
    pub editing: Option<(String, crate::editor::Text)>,
    pub scroll: u16,
    pub notice: String,
}

impl Panel {
    pub fn conflict(&self, index: usize) -> Option<&str> {
        self.list
            .conflict(index)
            .map(|i| self.list.items()[i].wording.as_str())
    }
    fn preview_change(&mut self, i: usize, action: Action) {
        let mut next = self.list.clone();
        if let Err(e) = next.apply(action.clone()) {
            self.notice = e.into();
            return;
        }
        let before = &self.list.items()[i];
        let after = &next.items()[i];
        let destination = |r: &Recommendation| {
            r.applied
                .as_ref()
                .and_then(|a| a.companion.clone())
                .unwrap_or_else(|| "RedNib review skill".into())
        };
        let mut text = format!(
            "Preview changes · {} · {}\nScope: {}\n",
            self.workspace,
            self.label(),
            before.repository.as_deref().unwrap_or("Workspace")
        );
        if before.applied.is_some() {
            text += &format!(
                "\n− {} · {}\n{}\n",
                destination(before),
                before.status(),
                before.wording
            );
        }
        self.snapshot = None;
        if let Some(a) = &after.applied {
            if let Some(name) = &a.companion
                && a.enabled
            {
                let Some(contents) = rednib_infra::managed::personal_skill(name) else {
                    self.notice = "Choose an available instruction-only OpenCode skill".into();
                    return;
                };
                self.snapshot = Some(contents);
                text += "\nUsed only with this configured skill. Its file stays unchanged.\n";
            }
            text += &format!(
                "\n+ {} · {}\n{}\n",
                destination(after),
                after.status(),
                after.wording
            );
        } else {
            text += "\nRemove guidance. Keep the recommendation.\n";
        }
        self.notice.clear();
        self.companion = None;
        self.preview = Some(text);
        self.change = Some(action);
        self.scroll = 0;
    }
    pub fn label(&self) -> &str {
        self.owners
            .get(self.owner)
            .map_or("This workspace", String::as_str)
    }
    fn load(&mut self, db: &Journal, owner: usize) -> io::Result<()> {
        if let Some(name) = self.owners.get(owner) {
            (self.version, self.list) = db.recommendations(name)?;
        }
        self.owner = owner;
        self.selected = 0;
        self.scroll = 0;
        self.notice.clear();
        Ok(())
    }
    pub fn rows(&self) -> Vec<(usize, &Recommendation)> {
        let query = self.search.as_deref().unwrap_or_default().to_lowercase();
        let mut rows: Vec<_> = self
            .list
            .items()
            .iter()
            .enumerate()
            .filter(|(_, r)| {
                [
                    &r.wording,
                    &r.reason,
                    r.repository.as_deref().unwrap_or_default(),
                ]
                .iter()
                .any(|text| text.to_lowercase().contains(&query))
            })
            .collect();
        rows.sort_by_key(|(_, r)| r.decision != Decision::Pending);
        rows
    }
    pub fn paste(&mut self, text: &str) {
        if self.preview.is_some() {
            return;
        }
        if let Some(name) = &mut self.companion {
            if name.len() + text.len() <= 128
                && text
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
            {
                name.push_str(text)
            }
            return;
        }
        if let Some((body, i)) = &mut self.editing {
            let value = text.replace("\r\n", "\n").replace('\r', "\n");
            if !i.insert(body, &value, 4096) {
                self.notice = "Limit: 4096 bytes".into();
            }
        } else if let Some(query) = &mut self.search {
            query.push_str(text);
            self.selected = 0;
        }
    }
    fn save(&mut self, db: &mut Journal, action: Action) {
        let current = self.rows().get(self.selected).map(|row| row.0);
        match db.change_recommendations(self.label(), self.version, action) {
            Ok((version, list)) => {
                self.version = version;
                self.list = list;
                self.selected = self
                    .rows()
                    .iter()
                    .position(|(i, _)| Some(*i) == current)
                    .unwrap_or(0);
                self.editing = None;
                self.scroll = 0;
                self.notice = "Saved locally".into();
            }
            Err(e) => self.notice = e.to_string(),
        }
    }
    fn keep_copy(&mut self, db: &mut Journal, index: usize, text: String) -> io::Result<()> {
        let (latest, _) = db.recommendations(self.label())?;
        let (version, list) =
            db.change_recommendations(self.label(), latest, Action::KeepCopy(index, text))?;
        self.version = version;
        self.list = list;
        self.search = None;
        self.selected = self
            .rows()
            .iter()
            .position(|(i, _)| i + 1 == self.list.items().len())
            .unwrap();
        self.editing = None;
        self.notice = "Saved separately / compare both versions before approval".into();
        Ok(())
    }
    fn key(&mut self, db: &mut Journal, key: KeyEvent) -> bool {
        use KeyCode::*;
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let index = self.rows().get(self.selected).map(|(i, _)| *i);
        if self.preview.is_some() {
            match key.code {
                PageDown => self.scroll = self.scroll.saturating_add(5),
                PageUp => self.scroll = self.scroll.saturating_sub(5),
                Esc | Char('s') if key.code == Esc || ctrl => {
                    self.preview = None;
                    self.scroll = 0;
                    let action = self.change.take().unwrap();
                    if key.code != Esc {
                        if let Action::Apply(_, Some(name)) = &action
                            && self.snapshot != rednib_infra::managed::personal_skill(name)
                        {
                            self.notice = "Personal skill changed / preview again".into();
                        } else {
                            self.save(db, action);
                        }
                    }
                    self.snapshot = None;
                }
                _ => (),
            }
            return true;
        }
        if let Some(name) = &mut self.companion {
            match key.code {
                Esc => self.companion = None,
                Backspace => {
                    name.pop();
                }
                Char(c) if !ctrl => self.paste(&c.to_string()),
                Enter if let Some(i) = index => {
                    let name = name.clone();
                    self.preview_change(i, Action::Apply(i, Some(name)));
                }
                _ => (),
            }
            return true;
        }
        if let Some((text, i)) = &mut self.editing {
            match key.code {
                Esc => {
                    self.editing = None;
                    self.notice.clear();
                }
                Char('s') if ctrl => {
                    let text = text.clone();
                    self.save(db, Action::Edit(index.unwrap(), text));
                }
                Char('k') if ctrl => {
                    let text = text.clone();
                    if let Err(e) = self.keep_copy(db, index.unwrap(), text) {
                        self.notice = e.to_string()
                    }
                }
                _ => {
                    if !i.key(text, key, 4096) && !ctrl && matches!(key.code, Char(_) | Enter) {
                        self.notice = "Limit: 4096 bytes".into();
                    }
                }
            }
            return true;
        }
        if self.searching
            && let Some(query) = &mut self.search
        {
            match key.code {
                Esc => {
                    self.search = None;
                    self.searching = false;
                }
                Backspace => {
                    query.pop();
                }
                Char(c) if !ctrl => query.push(c),
                Enter => {
                    self.searching = false;
                    return true;
                }
                _ => return self.navigate(db, key, index),
            }
            self.selected = 0;
            self.scroll = 0;
            return true;
        }
        self.navigate(db, key, index)
    }
    fn navigate(&mut self, db: &mut Journal, key: KeyEvent, index: Option<usize>) -> bool {
        use KeyCode::*;
        match key.code {
            Char('m') => {
                self.more = !self.more;
                return true;
            }
            Esc => return false,
            PageUp => {
                self.scroll = self.scroll.saturating_sub(4);
                return true;
            }
            PageDown => {
                self.scroll = self.scroll.saturating_add(4);
                return true;
            }
            Up => self.selected = self.selected.saturating_sub(1),
            Down => self.selected = (self.selected + 1).min(self.rows().len().saturating_sub(1)),
            Char('/') => {
                self.search = Some(String::new());
                self.searching = true;
            }
            Tab | Char('r') => {
                let next = (self.owner + usize::from(key.code == Tab)) % self.owners.len().max(1);
                if let Err(e) = self.load(db, next) {
                    self.notice = e.to_string()
                }
            }
            Char('e') if let Some(i) = index => {
                let text = self.list.items()[i].wording.clone();
                let end = crate::editor::Text::end(&text);
                self.editing = Some((text, end));
            }
            Char('p' | 'x' | 'u' | 'l') if let Some(i) = index => {
                let item = &self.list.items()[i];
                match key.code {
                    Char('l') => self.companion = Some(String::new()),
                    Char('x') => self.preview_change(i, Action::Disable(i)),
                    Char('u') if item.applied.is_some() => {
                        self.preview_change(i, Action::Remove(i))
                    }
                    Char('p') => self.preview_change(i, Action::Apply(i, None)),
                    _ => self.notice = "No applied guidance to remove".into(),
                }
            }
            Char('a' | 'd') if let Some(i) = index => {
                let decision = if key.code == Char('a') {
                    Decision::Approved
                } else {
                    Decision::Disapproved
                };
                self.save(db, Action::Decide(i, decision));
            }
            _ => (),
        }
        self.scroll = 0;
        true
    }
}

impl Controls {
    pub fn open_skills(&mut self) {
        let mut panel = Panel {
            workspace: self.storage.as_deref().unwrap_or("default").into(),
            ..Default::default()
        };
        let result = (|| -> io::Result<()> {
            let owner = self.reviewer();
            if self.local.db.is_none() {
                self.local.db = Some(crate::local::journal(
                    self.storage.as_deref().unwrap_or("default"),
                )?);
            }
            let db = self.local.db.as_ref().unwrap();
            panel.owners = match owner {
                Some(name) => vec![name],
                None => db.recommendation_owners()?,
            };
            panel.load(db, 0)
        })();
        match result {
            Ok(()) => self.skills = Some(panel),
            Err(e) => self.notice = e.to_string(),
        }
    }
    pub fn skill_key(&mut self, key: KeyEvent) {
        if self.skills.as_ref().is_some_and(|p| p.analysis.is_some()) {
            self.analysis_key(key);
            return;
        }
        if let (Some(panel), Some(db)) = (&mut self.skills, &mut self.local.db)
            && !panel.key(db, key)
        {
            self.skills = None
        }
    }
}

#[test]
fn personal_rules_remain_editable_without_an_open_diff() {
    use crate::{
        controls::Command,
        mouse::{Hits, Pointer},
        ui,
    };
    use KeyCode::*;
    use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
    use ratatui::{Terminal, backend::TestBackend};
    use rednib_app::{App, Inbox};
    use rednib_infra::Demo;
    let home = tempfile::tempdir().unwrap();
    let mut db = Journal::shared(home.path()).unwrap();
    Panel::default().load(&db, 0).unwrap();
    let source = Demo::pinned(&Demo.changes()[0]).unwrap();
    for owner in ["demo", "github:7"] {
        let id = db.start(owner, &source, &Default::default()).unwrap().id;
        for (i, rule) in ["Check empty files", "Check missing paths"]
            .iter()
            .enumerate()
        {
            db.change_recommendations(
                owner,
                i as i64,
                Action::Suggest {
                    reviews: vec![id],
                    repository: None,
                    wording: rule.to_string(),
                    reason: "Repeated review feedback".into(),
                },
            )
            .unwrap();
        }
    }
    let mut c = Controls::default();
    c.local.db = Some(db);
    c.inbox_label = "Repositories";
    let mut app = App::load(&Demo);
    let _ = c.invoke(&mut app, Command::Skills);
    assert!(c.overlay());
    let mut hits = Hits::default();
    let mut term = Terminal::new(TestBackend::new(90, 25)).unwrap();
    let mut draw = |c: &mut Controls, app: &App, hits: &mut Hits| {
        term.draw(|f| ui::draw(f, app, c, hits)).unwrap();
        term.backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>()
    };
    assert!(draw(&mut c, &app, &mut hits).contains("Repeated review feedback"));
    c.skill_key(Char('m').into());
    assert!(draw(&mut c, &app, &mut hits).contains("Link skill"));
    c.skills.as_mut().unwrap().notice = "Storage unavailable".into();
    assert!(draw(&mut c, &app, &mut hits).contains("Storage unavailable"));
    c.skills.as_mut().unwrap().notice.clear();
    c.skill_key(Char('m').into());
    let id = c.skills.as_ref().unwrap().list.items()[0].reviews[0];
    let mut peer = Journal::shared(home.path()).unwrap();
    let propose = || Action::Suggest {
        reviews: vec![id],
        repository: None,
        wording: "Never check empty files".into(),
        reason: "Overlapping guidance".into(),
    };
    let panel = c.skills.as_mut().unwrap();
    panel.list.apply(propose()).unwrap();
    assert!(draw(&mut c, &app, &mut hits).contains("Possible conflict"));
    c.skill_key(Char('r').into());
    c.skill_key(Char('a').into());
    c.skill_key(Char('p').into());
    let panel = c.skills.as_ref().unwrap();
    assert!(panel.preview.is_some());
    peer.change_recommendations("demo", panel.version, Action::Decide(0, Decision::Pending))
        .unwrap();
    c.skill_key(KeyEvent::new(Char('s'), KeyModifiers::CONTROL));
    assert!(draw(&mut c, &app, &mut hits).contains("Recommendations changed"));
    c.skill_key(Char('r').into());
    assert!(draw(&mut c, &app, &mut hits).contains("Pending"));
    let click = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: 5,
        row: 3,
        modifiers: KeyModifiers::NONE,
    };
    let _ = Pointer::default().handle(click, &hits, &mut c, &mut app);
    assert_eq!(c.skills.as_ref().unwrap().selected, 1);
    let press = |c: &mut Controls, k: KeyCode| c.skill_key(k.into());
    for k in [
        Up,
        Down,
        PageDown,
        PageUp,
        Char('a'),
        Char('r'),
        Char('d'),
        Char('/'),
        Char('z'),
    ] {
        press(&mut c, k)
    }
    assert!(draw(&mut c, &app, &mut hits).contains("No recommendations"));
    for k in [Backspace, Down, Esc, Char('/')] {
        press(&mut c, k)
    }
    c.skills.as_mut().unwrap().paste("missing");
    for k in [
        Enter,
        Char('e'),
        Home,
        Right,
        Left,
        End,
        Backspace,
        Char('s'),
        Enter,
        Up,
    ] {
        press(&mut c, k)
    }
    let ctrl = |c: &mut Controls, k| c.skill_key(KeyEvent::new(Char(k), KeyModifiers::CONTROL));
    assert!(c.editing_panel());
    let _ = c.invoke(&mut app, crate::controls::Command::Palette);
    assert!(
        c.results(&app)
            .iter()
            .any(|b| b.label == "Keep separate revision")
    );
    assert!(draw(&mut c, &app, &mut hits).contains("Undo"));
    let _ = c.key(&mut app, Esc.into());
    assert!(c.editing_panel());
    ctrl(&mut c, 'u');
    c.skills.as_mut().unwrap().paste(&"a".repeat(4096));
    press(&mut c, Enter);
    assert!(c.skills.as_ref().unwrap().notice.contains("4096"));
    ctrl(&mut c, 'u');
    c.skills.as_mut().unwrap().paste(&"a".repeat(4097));
    assert!(draw(&mut c, &app, &mut hits).contains("4096"));
    ctrl(&mut c, 's');
    assert!(c.skills.as_ref().unwrap().editing.is_some());
    c.skills
        .as_mut()
        .unwrap()
        .paste("Check missing paths\r\nInclude é");
    ctrl(&mut c, 's');
    assert!(draw(&mut c, &app, &mut hits).contains("Include é"));
    for k in [Char('e'), Esc, Esc] {
        press(&mut c, k)
    }
    assert!(c.skills.is_none());
    hits.add(
        ratatui::layout::Rect::new(5, 3, 1, 1),
        crate::mouse::Target::Skill(1),
    );
    let _ = Pointer::default().handle(click, &hits, &mut c, &mut app);
    c.storage = Some("test".into());
    c.open_skills();
    c.prefs.theme = rednib_infra::settings::Theme::Light;
    assert!(draw(&mut c, &app, &mut hits).contains("Disapproved"));
    press(&mut c, Tab);
    assert!(draw(&mut c, &app, &mut hits).contains("github:7"));
    press(&mut c, Char('e'));
    ctrl(&mut c, 'k');
    assert!(draw(&mut c, &app, &mut hits).contains("already saved"));
    ctrl(&mut c, 'u');
    c.skills
        .as_mut()
        .unwrap()
        .paste("Test truncated files\nwith Unicode paths");
    let version = c.skills.as_ref().unwrap().version;
    peer.change_recommendations(
        "github:7",
        version,
        Action::Edit(0, "Check unreadable files".into()),
    )
    .unwrap();
    ctrl(&mut c, 's');
    assert!(draw(&mut c, &app, &mut hits).contains("Recommendations changed"));
    ctrl(&mut c, 'k');
    let text = draw(&mut c, &app, &mut hits);
    assert!(
        text.contains("Revise rule 1")
            && text.contains("Check unreadable files")
            && text.contains("with Unicode paths"),
        "{text}"
    );
    let (_, saved) = peer.recommendations("github:7").unwrap();
    assert_eq!(saved.items()[0].wording, "Check unreadable files");
    assert_eq!(saved.items()[2].decision, Decision::Pending);
    assert!(saved.items()[2].applied.is_none());
    press(&mut c, Char('x'));
    c.skills.as_mut().unwrap().owners[1].clear();
    press(&mut c, Char('r'));
    assert!(!c.skills.as_ref().unwrap().notice.is_empty());
    press(&mut c, Esc);
    c.local.db = None;
    c.storage = Some("\0".into());
    c.open_skills();
    assert!(c.skills.is_none());
}
