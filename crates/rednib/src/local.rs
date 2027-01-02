use crate::Controls;
use rednib_app::App;
use rednib_core::{Change, Review, session::Session};
use rednib_infra::{sessions::Journal, settings};
use std::io::{self, Error};
pub struct Tabs {
    pub title: &'static str,
    entries: Vec<(String, String)>,
    pub query: String,
    pub selected: usize,
}
impl Tabs {
    pub fn new(title: &'static str, entries: Vec<(String, String)>) -> Self {
        Self {
            title,
            entries,
            query: String::new(),
            selected: 0,
        }
    }
    pub fn matches(&self) -> impl Iterator<Item = &(String, String)> {
        let q = self.query.to_lowercase();
        self.entries
            .iter()
            .filter(move |(_, label)| q.is_empty() || label.to_lowercase().contains(&q))
    }
}
#[derive(Default)]
pub struct Local {
    pub comparing: bool,
    pub closed: Option<&'static str>,
    pub tabs: Option<Tabs>,
    pub approval: Option<rednib_core::context::Approval>,
    pub seen_version: Option<i64>,
    pub other_revision: Option<i64>,
    pub observed: Option<std::time::Instant>,
    pub renewed: Option<std::time::Instant>,
    pub changed: Option<std::time::Instant>,
    pub groups: Option<crate::groups::Groups>,
    pub reading: bool,
    pub failed: bool,
    pub editor: Option<crate::editor::Editor>,
    pub active: Option<Session>,
    pub db: Option<Journal>,
}
impl Local {
    pub fn status(&self, s: &Session) -> &'static str {
        if self.failed {
            return "Save failed";
        }
        if let Some(label) = self.closed {
            return label;
        }
        if !s.work.conflicts.is_empty() {
            return "Conflict / Compare edits";
        }
        if self.editor.as_ref().is_some_and(|e| e.dirty.is_some()) {
            return "Unsaved";
        }
        if !s.work.unfinished.is_empty() {
            return "Unfinished";
        }
        if s.work
            .items
            .iter()
            .enumerate()
            .any(|(i, _)| !s.work.published(i + 1))
            || !s.work.selection.summary.is_empty()
        {
            return "Unpublished";
        }
        ""
    }
    pub fn comparison(&self) -> String {
        let mut text = String::new();
        if let Some(s) = &self.active {
            for (slot, (_, draft)) in s.work.unfinished.iter().enumerate() {
                let Some((&i, saved)) = s
                    .work
                    .conflicts
                    .get(&s.work.draft_id(slot))
                    .and_then(|i| s.work.items.get(*i).map(|item| (i, item)))
                else {
                    continue;
                };
                for (label, n, item) in [
                    ("Saved item", i + 1, saved),
                    ("Unfinished draft", slot + 1, draft),
                ] {
                    let a = item.location();
                    text += &format!(
                        "{label} {n} / {} / {} {:?} {}-{}\n{}\n\n",
                        item.destination.label(),
                        a.path,
                        a.side,
                        a.first,
                        a.last,
                        item.text
                    );
                }
            }
        }
        text + "Resume unfinished text in Commands. Save separately with Ctrl+S or discard the unfinished version with Ctrl+D."
    }
}
pub fn journal(id: &str) -> io::Result<Journal> {
    let root = settings::location("XDG_STATE_HOME", ".local/state")
        .ok_or(Error::other("No state directory"))?;
    Journal::shared(&root.join(id))
}
impl Controls {
    pub(crate) fn reviewer(&self) -> Option<String> {
        match &self.explorer.access {
            Some(a) if a.uid != 0 => Some(a.reviewer()),
            Some(a) => Some(format!("offline:{}", a.login)),
            None if self.storage.is_none() => Some("demo".into()),
            _ => None,
        }
    }
    pub fn observe_review(&mut self, app: &App) -> bool {
        let Some(view) = &app.state.review else {
            return false;
        };
        if self.blocks_review_refresh()
            || self.sending()
            || self.local.failed
            || self.explorer.preview.is_some()
            || self
                .local
                .observed
                .is_some_and(|t| t.elapsed().as_millis() < 100)
        {
            return false;
        }
        self.local.observed = Some(std::time::Instant::now());
        let Some(row) = app.state.index(&app.changes).map(|i| &app.changes[i]) else {
            return false;
        };
        if row.files.is_empty() {
            return false;
        }
        if let Some(s) = &mut self.local.active {
            let Some(db) = &mut self.local.db else {
                return false;
            };
            let before = db.writable(s.id);
            let Ok((version, status)) = db.observe(s.id) else {
                return false;
            };
            let changed = before != db.writable(s.id);
            if changed {
                self.local.closed = db.closed_label(s.id).ok().flatten();
                self.notice = status.unwrap_or("Local editing available").into();
            }
            if s.source.id != row.id
                || version == s.version
                || self.local.seen_version == Some(version)
            {
                return changed;
            }
            let Ok(mut next) = db.load(s.id) else {
                return false;
            };
            if next.source != s.source {
                db.detach();
                self.local.seen_version = Some(next.version);
                self.notice = "Review revision changed / reopen to refresh".into();
                return true;
            }
            next.work.view = s.work.view.clone();
            next.work.context = s.work.context.clone();
            if let Some(groups) = &self.local.groups {
                self.local.groups = groups.refresh(&s.work, &next.work, row, view);
            }
            *s = next;
            return true;
        }
        let Some(reviewer) = self.reviewer() else {
            return false;
        };
        if self.local.db.is_none() {
            let id = self.storage.as_deref().unwrap_or("default");
            if !settings::location("XDG_STATE_HOME", ".local/state")
                .is_some_and(|root| root.join(id).join("reviews.sqlite").is_file())
            {
                return false;
            }
            self.local.db = journal(id).ok();
        }
        let Some(db) = &mut self.local.db else {
            return false;
        };
        let Ok(Some(id)) = db.unfinished(&reviewer, row) else {
            return false;
        };
        if self.local.other_revision == Some(id) {
            return false;
        }
        let Ok(mut s) = db.claim(id, false) else {
            return false;
        };
        if s.source.comparison.as_ref().map(|d| &d.pins) != row.comparison.as_ref().map(|d| &d.pins)
            || s.source.target != row.target
        {
            db.detach();
            self.local.other_revision = Some(id);
            self.notice = "Local review uses another revision / reopen to resume".into();
            return true;
        }
        self.local.seen_version = None;
        s.work.view = view.clone();
        s.work.context = None;
        self.local.active = Some(s);
        true
    }
    pub fn heartbeat(&mut self) {
        if self
            .local
            .renewed
            .is_some_and(|t| t.elapsed().as_secs() < 4)
        {
            return;
        }
        self.local.renewed = Some(std::time::Instant::now());
        if let Some(db) = &mut self.local.db
            && let Err(e) = db.renew()
        {
            self.notice = e.to_string()
        }
    }
    pub fn save_position(&mut self, app: &App) -> bool {
        if self.explorer.preview.is_some() {
            return true;
        }
        let Some(s) = &mut self.local.active else {
            return true;
        };
        if self.local.db.as_ref().is_some_and(|db| !db.writable(s.id)) {
            return !self.local.failed;
        }
        if self.local.failed {
            return false;
        }
        self.local.changed = None;
        if let Some(v) = &app.state.review
            && let Some(i) = app.state.index(&app.changes)
        {
            let c = &app.changes[i];
            if c.id != s.source.id {
                return false;
            }
            if c.tree_revision.is_none() && s.work.view == *v && s.work.context.is_none() {
                return true;
            }
            if let Err(e) = self.local.db.as_mut().unwrap().update(s, |next, _, _| {
                if c.tree_revision.is_none() {
                    next.view = v.clone();
                    next.context = None
                } else {
                    next.context = Some((c.clone(), v.clone()))
                }
                Ok(())
            }) {
                self.notice = format!("Position unsaved: {e}");
                return false;
            }
        }
        true
    }
    pub fn choose_tab(&mut self, index: usize) {
        let Some(t) = &self.local.tabs else { return };
        let Some((action, _)) = t.matches().nth(index) else {
            return;
        };
        let action = action.clone();
        self.local.tabs = None;
        if self
            .local
            .active
            .as_ref()
            .is_none_or(|s| format!("tab {}", s.id) != action)
        {
            self.submitted = Some(action);
        }
    }
    pub fn tabs_key(&mut self, key: crossterm::event::KeyEvent) {
        use crossterm::event::{KeyCode::*, KeyModifiers};
        let Some(t) = &mut self.local.tabs else {
            return;
        };
        let n = t.matches().count().max(1);
        let i = t.selected;
        match key.code {
            Esc => self.local.tabs = None,
            Enter => self.choose_tab(i),
            Down => t.selected = (i + 1) % n,
            Up => t.selected = (i + n - 1) % n,
            Backspace => {
                t.query.pop();
                t.selected = 0;
            }
            Char('u') if key.modifiers == KeyModifiers::CONTROL => {
                t.query.clear();
                t.selected = 0;
            }
            Char(ch) if (key.modifiers - KeyModifiers::SHIFT).is_empty() => {
                t.query.push(ch);
                t.selected = 0;
            }
            _ => (),
        }
    }
    pub fn tab(&mut self, app: &App, action: &str) -> Result<Option<i64>, String> {
        let query = action.strip_prefix("tabs").map(str::trim);
        if query.is_none() && !self.save_position(app) {
            return Err("Switch blocked by failed save".into());
        }
        let active = self.local.active.as_ref().map(|s| s.id);
        let reviewer = self.reviewer();
        let storage = self.storage.as_deref().unwrap_or("default");
        if self.local.db.is_none()
            && settings::location("XDG_STATE_HOME", ".local/state")
                .is_some_and(|root| root.join(storage).join("reviews.sqlite").is_file())
        {
            self.local.db = Some(journal(storage).map_err(|e| e.to_string())?);
        }
        let tabs = match &self.local.db {
            Some(db) => db
                .tabs(active, reviewer.as_deref())
                .map_err(|e| e.to_string())?,
            None => vec![],
        };
        if let Some(query) = query {
            let mut picker = Tabs::new(
                "Review tabs",
                tabs.into_iter()
                    .map(|(id, label)| (format!("tab {id}"), format!("{id:>3}  {label}")))
                    .collect(),
            );
            picker.query = query.into();
            let selected = picker
                .matches()
                .position(|(action, _)| active.is_some_and(|id| *action == format!("tab {id}")))
                .unwrap_or_default();
            picker.selected = selected;
            self.local.tabs = Some(picker);
            return Ok(None);
        }
        if let Some(value) = action.strip_prefix("tab ")
            && let Ok(id) = value.parse::<i64>()
        {
            return tabs
                .iter()
                .any(|(i, _)| *i == id)
                .then_some(Some(id))
                .ok_or_else(|| "No matching tab".into());
        }
        let db = self.local.db.as_mut().ok_or("Start a session first")?;
        let s = self.local.active.as_mut().ok_or("No session")?;
        let at = tabs
            .iter()
            .position(|(id, _)| *id == s.id)
            .ok_or("Session unavailable")?;
        match action {
            "tab next" | "tab previous" if tabs.len() == 1 => {
                Err("Only one unfinished review".into())
            }
            "tab next" => Ok(Some(tabs[(at + 1) % tabs.len()].0)),
            "tab previous" => Ok(Some(tabs[(at + tabs.len() - 1) % tabs.len()].0)),
            "tab first" | "tab last" | "pause" => {
                let old = (s.work.paused, s.work.tab);
                if action == "pause" {
                    s.work.paused = true
                } else {
                    s.work.tab = crate::live::now() * if action == "tab first" { -1 } else { 1 }
                }
                if let Err(e) = db.save(s) {
                    (s.work.paused, s.work.tab) = old;
                    return Err(e.to_string());
                }
                self.confirm_action("Review saved");
                Ok(None)
            }
            _ => Err("Choose a tab ID".into()),
        }
    }
    pub fn resume(&mut self, app: &mut App, id: i64) -> io::Result<()> {
        let mut db = journal(
            self.storage
                .as_deref()
                .ok_or(Error::other("Select a workspace"))?,
        )?;
        let mut s = db.claim(id, false)?;
        self.gitlab = db.gitlab_review(id)?;
        self.explorer.gitlab = self.gitlab;
        if s.work.paused && db.writable(id) {
            s.work.paused = false;
            db.save(&mut s)?
        }
        app.changes = vec![s.work.context.as_ref().map_or(&s.source, |p| &p.0).clone()];
        app.state = rednib_core::State::initial(&app.changes);
        app.state.review = Some(
            s.work
                .context
                .as_ref()
                .map_or(&s.work.view, |p| &p.1)
                .clone(),
        );
        if s.work.context.is_some() {
            self.explorer.origin(s.source.clone(), s.work.view.clone())
        }
        if !s.work.unfinished.is_empty() {
            self.notice = format!(
                "{} unfinished / Resume unfinished text",
                s.work.unfinished.len()
            )
        }
        self.workspace = format!("Local review {id}");
        if s.work.records.iter().any(|r| r.needs_check()) {
            self.notice =
                "Verification required / reopen from connected inbox / Publication receipts".into()
        }
        let closed = db.closed_label(id)?;
        if !db.writable(id) && closed.is_none() {
            self.notice = "Read-only / Take over local review to edit".into()
        }
        self.local = Local {
            closed,
            active: Some(s),
            db: Some(db),
            ..Default::default()
        };
        Ok(())
    }
    pub fn local_action(
        &mut self,
        c: &mut Change,
        v: &mut Review,
        action: &str,
    ) -> Result<String, String> {
        use rednib_core::annotation::{Destination, Item, Location};
        let (name, scope) = action.split_once(' ').unwrap_or((action, ""));
        if action == "destinations" {
            let mut entries = c
                .files
                .iter()
                .map(|f| (format!("jump-file {}", f.path), f.path.clone()))
                .collect::<Vec<_>>();
            if self.explorer.preview.is_none() && c.tree_revision.is_none() {
                let history = self
                    .local
                    .active
                    .iter()
                    .flat_map(|s| s.work.history.iter())
                    .enumerate()
                    .map(|(i, (row, _))| (format!("prior {}", i + 1), row));
                for (action, row) in history.chain(
                    self.explorer
                        .pending
                        .iter()
                        .map(|(row, _)| ("latest".into(), row)),
                ) {
                    if let Some(diff) = &row.comparison {
                        entries.push((
                            action.clone(),
                            format!("Revision {action} · {}", diff.pins.head.id()),
                        ));
                    }
                }
            }
            self.local.tabs = Some(Tabs::new("Files and revisions", entries));
            return Ok(String::new());
        }
        if name == "jump-file" {
            v.open_file(c, scope)?;
            return Ok(String::new());
        }
        if action == "compare edits" {
            if !self
                .local
                .active
                .as_ref()
                .is_some_and(|s| !s.work.conflicts.is_empty())
            {
                return Err("No conflicting edits".into());
            }
            self.local.comparing = true;
            self.configuration = Default::default();
            self.inspect = true;
            return Ok(String::new());
        }
        if matches!(name, "finding-note" | "finding-comment") {
            let f = self
                .findings
                .visible(self.storage.as_deref().unwrap_or("default"), c)
                .and_then(|r| r.findings.get(self.findings.selected))
                .ok_or("Reopen the finding")?;
            let mut view = f.view(c, v)?;
            let target = if name == "finding-note" {
                "note"
            } else {
                "comment"
            };
            let result = self.local_action(c, &mut view, target)?;
            *v = view;
            return Ok(result);
        }
        if action == "storage status" || action == "storage clean --dry-run" {
            let dir = settings::location("XDG_STATE_HOME", ".local/state")
                .ok_or("Missing state directory")?
                .join(self.storage.as_deref().unwrap_or("default"));
            return rednib_infra::storage::maintain(
                &dir,
                Some(&c.project),
                crate::live::now(),
                false,
            )
            .map(|p| p.summary())
            .map_err(|e| e.to_string());
        }
        if matches!(name, "complete" | "discard") {
            if self.explorer.preview.is_some() {
                return Err("Return to the pinned review".into());
            }
            if scope != "--confirm" {
                return Err(format!("Local only / :{name} --confirm"));
            }
            let s = self.local.active.as_mut().ok_or("Start a session first")?;
            if c.tree_revision.is_none() {
                s.work.view = v.clone()
            }
            self.local
                .db
                .as_mut()
                .unwrap()
                .finish(s, name == "discard")
                .map_err(|e| e.to_string())?;
            self.local.closed = self
                .local
                .db
                .as_ref()
                .unwrap()
                .closed_label(s.id)
                .ok()
                .flatten();
            return Ok(format!(
                "Review {} {} locally / host unchanged",
                s.id,
                if name == "discard" {
                    "discarded"
                } else {
                    "completed"
                }
            ));
        }
        use rednib_core::reconcile::Placement;
        if matches!(name, "prior" | "latest")
            && self.explorer.preview.is_none()
            && c.tree_revision.is_none()
        {
            let (next, progress) = if name == "latest" {
                (
                    self.explorer
                        .pending
                        .as_ref()
                        .map(|(row, _)| row.clone())
                        .ok_or("Check new revisions first")?,
                    None,
                )
            } else {
                let history = &self
                    .local
                    .active
                    .as_ref()
                    .ok_or("Open a review")?
                    .work
                    .history;
                let index = if scope.is_empty() {
                    history.len()
                } else {
                    scope.parse().map_err(|_| "Use prior N")?
                };
                let (old, marks) = index
                    .checked_sub(1)
                    .and_then(|i| history.get(i))
                    .ok_or("No such earlier revision")?;
                (old.clone(), Some(marks.clone()))
            };
            if next.files.is_empty() {
                return Err("No changes to show".into());
            }
            let label = next
                .comparison
                .as_ref()
                .map(|d| d.pins.label())
                .unwrap_or_default();
            self.explorer.preview_revision(c, v, next, progress);
            return Ok(format!("Read-only / Esc Return / {label}"));
        }
        if matches!(name, "impact" | "update")
            && self.explorer.preview.is_none()
            && c.tree_revision.is_none()
        {
            let s = self.local.active.as_ref().ok_or("Start the review first")?;
            let (pending, pull) = self
                .explorer
                .pending
                .as_ref()
                .ok_or("Check new revisions first")?;
            let mut next = s.reconcile(pending, name == "impact" || scope == "--retarget")?;
            let uncertain = next
                .work
                .items
                .iter()
                .filter(|it| it.placement == Some(Placement::Uncertain))
                .count();
            let label = format!(
                "{} -> {} / {} files retain progress / {uncertain} uncertain items",
                s.source.target,
                pending.target,
                next.work.progress.marks.len()
            );
            if name == "impact" {
                return Ok(label);
            }
            self.local
                .db
                .as_mut()
                .unwrap()
                .replace_comparison(&mut next)
                .map_err(|e| e.to_string())?;
            *c = next.source.clone();
            *v = next.work.view.clone();
            self.local.active = Some(next);
            if let Some(a) = &mut self.explorer.access {
                a.pull = pull.clone()
            }
            self.explorer.reset_view();
            return Ok(format!("Updated / {label}"));
        }
        if matches!(name, "relocate" | "general" | "addressed" | "discard-item")
            && self.explorer.preview.is_none()
        {
            let i = scope
                .parse::<usize>()
                .ok()
                .and_then(|n| n.checked_sub(1))
                .ok_or("Specify item number")?;
            let s = self.local.active.as_mut().ok_or("No local review")?;
            let mut next = s.clone();
            if next.work.unfinished.iter().any(|(id, _)| *id == Some(i)) {
                return Err("Finish or cancel the unfinished edit before moving this item".into());
            }
            if s.work.published(i + 1) {
                return Err("Published item / open Publication receipts".into());
            }
            let item = next.work.items.get_mut(i).ok_or("Unknown item")?;
            if item.stack_note() && matches!(name, "general" | "relocate") {
                return Err("Choose a member line and use Place stack note".into());
            }
            item.placement = Some(match name {
                "relocate" => Placement::At(Location::capture(c, v, "")?),
                "general" => Placement::General,
                "addressed" => Placement::Addressed,
                _ => Placement::Discarded,
            });
            if item.replacement.is_some() {
                item.replacement = Some(false)
            }
            self.local
                .db
                .as_mut()
                .unwrap()
                .save(&mut next)
                .map_err(|e| e.to_string())?;
            *s = next;
            return Ok("Item updated / original retained".into());
        }
        if let Some(s) = &self.local.active {
            self.explorer.original_head = s
                .work
                .history
                .first()
                .and_then(|(c, _)| c.comparison.as_ref())
                .map(|d| d.pins.head.clone())
        }
        if matches!(name, "stack-note" | "stack-place") {
            return self.stack_feedback(c, v, name, scope);
        }
        if self.explorer.preview.is_some()
            && !matches!(
                name,
                "find" | "change" | "next" | "previous" | "fold" | "link"
            )
        {
            return Err("Read-only comparison / Esc Return".into());
        }
        if let Some(result) = self.board_action(c, v, action) {
            return result;
        }
        if action == "takeover" {
            let id = self.local.active.as_ref().ok_or("Open a review")?.id;
            let db = self.local.db.as_mut().ok_or("Missing review database")?;
            let s = db.claim(id, true).map_err(|e| e.to_string())?;
            if !db.writable(id) {
                return Err("Review unavailable or submission active".into());
            }
            *c = s.source.clone();
            *v = s.work.view.clone();
            self.local.active = Some(s);
            self.local.seen_version = None;
            self.explorer.reset_view();
            return Ok("Ownership transferred / latest saved state loaded".into());
        }
        if let Some(s) = &self.local.active
            && self.local.db.as_ref().is_some_and(|db| !db.writable(s.id))
            && matches!(
                name,
                "start" | "edit" | "copy" | "convert" | "draft" | "save"
            )
        {
            return Err("Read-only / Take over local review to edit".into());
        }
        if name == "suggest" {
            self.local_action(c, v, "start")?;
            let original = Location::capture(c, v, "")?;
            let item = Item {
                destination: Destination::Comment,
                text: original.source.clone(),
                original,
                link: None,
                copied_from: None,
                placement: None,
                replacement: Some(false),
            };
            self.local.editor = Some(crate::editor::Editor::new(item, None));
            return Ok("Replacement / Ctrl+A select / F2 preview / Ctrl+S keep excluded".into());
        }
        if action == "reading" {
            self.local.reading = !self.local.reading;
            return Ok(if self.local.reading {
                "Annotations hidden"
            } else {
                "Annotations visible"
            }
            .into());
        }
        if matches!(action, "items" | "covered") {
            self.local.groups = self
                .local
                .active
                .as_ref()
                .and_then(|s| crate::groups::Groups::collect(&s.work, c, v, action == "items"));
            return Ok(if self.local.groups.is_some() {
                ""
            } else {
                "No annotations"
            }
            .into());
        }
        if name == "draft" {
            let i = scope
                .parse::<usize>()
                .unwrap_or(1)
                .checked_sub(1)
                .ok_or("Choose a draft number")?;
            let (index, item) = self
                .local
                .active
                .as_ref()
                .and_then(|s| s.work.unfinished.get(i))
                .ok_or("No unfinished text here")?
                .clone();
            let mut editor = crate::editor::Editor::new(item, index);
            editor.slot = Some(i);
            self.local.editor = Some(editor);
            return Ok("Recovered unfinished text".into());
        }
        if let Some(destination) = Destination::parse(name) {
            self.local_action(c, v, "start")?;
            let original = Location::capture(c, v, scope)?;
            if let Some(i) = self
                .local
                .active
                .as_ref()
                .unwrap()
                .work
                .unfinished
                .iter()
                .position(|(index, item)| {
                    index.is_none() && item.original == original && item.destination == destination
                })
            {
                return self.local_action(c, v, &format!("draft {}", i + 1));
            }
            self.local.editor = Some(crate::editor::Editor::new(
                Item {
                    replacement: None,
                    destination,
                    original,
                    text: String::new(),
                    link: None,
                    copied_from: None,
                    placement: None,
                },
                None,
            ));
            return Ok(String::new());
        }
        if matches!(name, "edit" | "copy" | "convert") {
            let (num, target) = scope.split_once(' ').unwrap_or((scope, ""));
            let i = num
                .parse::<usize>()
                .ok()
                .and_then(|n| n.checked_sub(1))
                .ok_or("Specify item number")?;
            if name != "copy"
                && self
                    .local
                    .active
                    .as_ref()
                    .is_some_and(|s| s.work.published(i + 1))
            {
                return Err("Already published / edit the host object separately".into());
            }
            // Saved items are append-only. A pending edit owns its item number until
            // explicitly saved or cancelled, even across destination changes.
            if name != "copy"
                && let Some(slot) = self
                    .local
                    .active
                    .as_ref()
                    .and_then(|s| s.work.unfinished.iter().position(|(id, _)| *id == Some(i)))
            {
                if name == "convert" {
                    return Err(format!("Finish draft {} before converting", slot + 1));
                }
                return self.local_action(c, v, &format!("draft {}", slot + 1));
            }
            let mut item = self
                .local
                .active
                .as_ref()
                .and_then(|s| s.work.items.get(i))
                .ok_or("Unknown item")?
                .clone();
            if name != "edit" {
                if item.stack_note() {
                    return Err("Choose a member line and use Place stack note".into());
                }
                item.replacement = None;
                item.destination =
                    Destination::parse(target).ok_or("Choose comment, instruction or note")?;
                item.copied_from = Some(i + 1);
            }
            self.local.editor = Some(crate::editor::Editor::new(
                item,
                (name != "copy").then_some(i),
            ));
            return Ok(String::new());
        }
        if matches!(
            action,
            "review file" | "review next" | "review hunk" | "undo mark"
        ) {
            self.local_action(c, v, "start")?;
            let s = self.local.active.as_mut().unwrap();
            let mut view = v.clone();
            let label = self
                .local
                .db
                .as_mut()
                .unwrap()
                .update(s, |next, base, _| {
                    if action == "undo mark" && base.progress != next.progress {
                        return Err("Progress changed / check marks before undo");
                    }
                    let label = next.progress.mark(c, &mut view, action)?;
                    next.view = view.clone();
                    Ok(label)
                })
                .map_err(|e| e.to_string())?;
            *v = view;
            return Ok(label);
        }
        if action == "save" {
            let s = self.local.active.as_mut().ok_or("Start a review first")?;
            if c.tree_revision.is_none() {
                s.work.view = v.clone()
            }
            self.local
                .db
                .as_mut()
                .ok_or("No review database")?
                .save(s)
                .map_err(|e| e.to_string())?;
            self.confirm_action("Review saved");
            return Ok(String::new());
        }
        if action != "start" {
            return self.explorer.workspace_action(
                c,
                v,
                action,
                self.storage.as_deref().unwrap_or("default"),
            );
        }
        if self.local.active.is_none() {
            let reviewer = self.reviewer().ok_or("Wait for a verified comparison")?;
            let mut db =
                journal(self.storage.as_deref().unwrap_or("default")).map_err(|e| e.to_string())?;
            let mut s = if c.tree_revision.is_some() {
                let (source, view) = self
                    .explorer
                    .pinned(c)
                    .ok_or("Return to the comparison first")?;
                db.start(&reviewer, &source, &view)
            } else {
                db.start(&reviewer, c, v)
            }
            .map_err(|e| e.to_string())?;
            let different = s.source.comparison.as_ref().map(|d| &d.pins)
                != c.comparison.as_ref().map(|d| &d.pins);
            if different {
                self.diff = s.work.view.options;
                *c = s.source.clone();
                *v = s.work.view.clone();
                self.explorer.reset_view();
            } else if c.tree_revision.is_none() {
                s.work.view = v.clone()
            } else {
                s.work.context = Some((c.clone(), v.clone()))
            }
            self.local = Local {
                active: Some(s),
                db: Some(db),
                ..Default::default()
            };
            if different {
                return Err(
                    "Restored earlier revision / select the original source before editing".into(),
                );
            }
        }
        if !self
            .local
            .db
            .as_ref()
            .unwrap()
            .writable(self.local.active.as_ref().unwrap().id)
        {
            return Err("Read-only / Take over local review to edit".into());
        }
        Ok(String::new())
    }

    fn stack_feedback(
        &mut self,
        c: &mut Change,
        v: &mut Review,
        name: &str,
        scope: &str,
    ) -> Result<String, String> {
        use rednib_core::{
            annotation::{Destination, Item, Location},
            inbox::StackOrigin,
            publication::Inline,
            reconcile::Placement,
        };
        let access = self
            .explorer
            .access
            .as_ref()
            .filter(|a| {
                !self.explorer.stack_changed
                    && a.uid != 0
                    && !a.store.is_gitlab()
                    && a.archive.is_none()
                    && a.pull.id == c.id
                    && a.repo == c.project
                    && a.pull.outcome.is_none()
            })
            .ok_or("Refresh the connected stack member")?;
        let stack = access
            .pull
            .stack
            .as_ref()
            .filter(|m| m.origin == StackOrigin::Native)
            .ok_or("Open a native stack member")?
            .id;
        let mut item = Item {
            original: Location::capture(c, v, "")?,
            destination: Destination::Note,
            placement: Some(Placement::Stack(stack)),
            text: String::new(),
            replacement: None,
            copied_from: None,
            link: None,
        };
        let note = name == "stack-note";
        if note {
            if !self.explorer.can_identify() {
                return Err("Open a current combined stack diff first".into());
            }
            (*c, *v) = self.explorer.preview.take().unwrap();
            self.explorer.reset_view();
        } else {
            let diff = c
                .comparison
                .as_ref()
                .filter(|d| {
                    self.explorer.preview.is_none()
                        && c.tree_revision.is_none()
                        && c.number == Some(access.pull.number)
                        && c.target == access.pull.target
                        && d.pins.head.id() == access.pull.revision
                        && d.pins.target.id() == access.pull.target_revision
                })
                .ok_or("Select a line on the current pinned member")?;
            item.destination = Destination::Comment;
            item.placement = None;
            let (review, number) = scope.split_once(' ').ok_or("Choose review and item")?;
            let id = review.parse().map_err(|_| "Choose a local review ID")?;
            let index = number
                .parse::<usize>()
                .ok()
                .and_then(|n| n.checked_sub(1))
                .ok_or("Choose a note number")?;
            let db =
                journal(self.storage.as_deref().unwrap_or("default")).map_err(|e| e.to_string())?;
            let source = db
                .stack_note(&access.reviewer(), &c.project, stack, id, index)
                .map_err(|e| e.to_string())?;
            item.text = source;
            Inline::map(diff, &item, false)?;
        }
        self.local_action(c, v, "start")?;
        self.local.editor = Some(crate::editor::Editor::new(item, None));
        Ok(if note {
            "Private / choose a member line and use Place stack note"
        } else {
            "Check the new anchor and wording / Ctrl+S saves a local draft"
        }
        .into())
    }
}

#[test]
fn update_then_prepare_and_reopen_offline() {
    use rednib_core::{
        comparison::{Comparison, Pins},
        inbox::Pull,
    };
    use rednib_infra::{offline::Archive, repository::Store};
    let home = tempfile::tempdir().unwrap();
    let store = Store::new(home.path(), "one", "sam", "org/ui").unwrap();
    let mut db = Journal::open(&home.path().join("one")).unwrap();
    let mut row = App::load(&rednib_infra::Demo).changes.remove(0);
    row.project = "org/ui".into();
    let mut view = Review::default();
    let pull = Pull {
        repo: row.project.clone(),
        number: row.number.unwrap(),
        id: row.id,
        revision: "a".repeat(40),
        ..Default::default()
    };
    let mut c = Controls::default();
    c.local.active = Some(db.start("github:7", &row, &view).unwrap());
    c.local.db = Some(db);
    c.explorer.access = Some(crate::explore::Access {
        gitlab_token_env: None,
        reads: Default::default(),
        archive: None,
        pull: pull.clone(),
        store: store.clone(),
        policy: Default::default(),
        login: "sam".into(),
        uid: 7,
        credential: Default::default(),
        repo: row.project.clone(),
    });
    let mut next = row.clone();
    assert_eq!(c.reviewer().as_deref(), Some("github:7"));
    let head: rednib_core::comparison::Commit = "b".repeat(40).try_into().unwrap();
    let base: rednib_core::comparison::Commit = pull.revision.clone().try_into().unwrap();
    next.comparison = Some(Comparison {
        pins: Pins {
            head: head.clone(),
            base: base.clone(),
            target: base,
        },
        files: vec![],
        truncated: false,
    });
    let fresh = Pull {
        revision: head.id().into(),
        ..pull.clone()
    };
    c.explorer.pending = Some((next, fresh.clone()));
    c.local
        .active
        .as_mut()
        .unwrap()
        .work
        .history
        .push((row.clone(), Default::default()));
    let original = view.clone();
    c.local_action(&mut row, &mut view, "destinations").unwrap();
    use crossterm::event::KeyCode;
    c.tabs_key(KeyCode::Esc.into());
    assert_eq!(original, view);
    c.local_action(&mut row, &mut view, "destinations").unwrap();
    for ch in "latest".chars() {
        c.tabs_key(KeyCode::Char(ch).into());
    }
    c.tabs_key(KeyCode::Enter.into());
    assert_eq!(c.submitted.take().as_deref(), Some("latest"));
    c.local.active.as_mut().unwrap().work.history.clear();
    c.local_action(&mut row, &mut view, "destinations").unwrap();
    c.choose_tab(0);
    let action = c.submitted.take().unwrap();
    view.tree
        .collapsed
        .insert(row.files[0].path.rsplit_once('/').unwrap().0.to_string());
    view.open = 1;
    c.local_action(&mut row, &mut view, &action).unwrap();
    assert_eq!(view.open, 0);
    assert!(view.tree.collapsed.is_empty());
    c.local_action(&mut row, &mut view, &action).unwrap();
    c.explorer.preview = Some((row.clone(), view.clone()));
    c.local_action(&mut row, &mut view, "destinations").unwrap();
    assert_eq!(
        c.local.tabs.take().unwrap().matches().count(),
        row.files.len()
    );
    c.explorer.preview = None;
    let app = App::load(&rednib_infra::Demo);
    c.tab(&app, "tabs").unwrap();
    assert!(
        c.local
            .tabs
            .as_ref()
            .unwrap()
            .matches()
            .next()
            .unwrap()
            .1
            .contains("org/ui")
    );
    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(60, 16)).unwrap();
    terminal
        .draw(|f| crate::ui::draw(f, &app, &mut c, &mut Default::default()))
        .unwrap();
    assert!(
        terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>()
            .contains("current")
    );
    c.choose_tab(0);
    assert!(c.submitted.is_none());
    assert!(
        c.local_action(&mut row, &mut view, "jump-file missing")
            .is_err()
    );
    view = original;
    c.local_action(&mut row, &mut view, "impact").unwrap();
    assert_eq!(c.explorer.access.as_ref().unwrap().pull, pull);
    c.local_action(&mut row, &mut view, "update").unwrap();
    let access = c.explorer.access.unwrap();
    access
        .prepare(row.comparison.unwrap(), vec![], Default::default())
        .unwrap();
    assert_eq!(
        Archive::reopen(&store, pull.number, &head).unwrap().pull,
        fresh
    );
}
