use crate::Controls;
use rednib_app::App;
use rednib_core::{Change, Review, session::Session};
use rednib_infra::{sessions::Journal, settings};
use std::io::{self, Error};
#[derive(Default)]
pub struct Local {
    pub groups: Option<crate::groups::Groups>,
    pub reading: bool,
    pub failed: bool,
    pub editor: Option<crate::editor::Editor>,
    pub active: Option<Session>,
    pub db: Option<Journal>,
}
pub fn journal(id: &str) -> io::Result<Journal> {
    let root = settings::location("XDG_STATE_HOME", ".local/state")
        .ok_or(Error::other("No state directory"))?;
    Journal::open(&root.join(id))
}
impl Controls {
    pub fn resume(&mut self, app: &mut App, id: i64) -> io::Result<()> {
        let db = journal(
            self.storage
                .as_deref()
                .ok_or(Error::other("Select a workspace"))?,
        )?;
        let s = db.load(id)?;
        app.changes = vec![s.source.clone()];
        app.state = rednib_core::State::initial(&app.changes);
        app.state.review = Some(s.work.view.clone());
        if !s.work.unfinished.is_empty() {
            self.notice = format!("{} unfinished / :draft 1", s.work.unfinished.len())
        }
        self.workspace = format!("Local review {id}");
        self.local = Local {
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
        if name == "suggest" {
            self.local_action(c, v, "start")?;
            let original = Location::capture(c, v, "")?;
            let item = Item {
                destination: Destination::Comment,
                text: original.source.clone(),
                original,
                copied_from: None,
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
                "Local annotations"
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
                    copied_from: None,
                },
                None,
            ));
            return Ok("Local only".into());
        }
        if matches!(name, "edit" | "copy" | "convert") {
            let (num, target) = scope.split_once(' ').unwrap_or((scope, ""));
            let i = num
                .parse::<usize>()
                .ok()
                .and_then(|n| n.checked_sub(1))
                .ok_or("Specify item number")?;
            let mut item = self
                .local
                .active
                .as_ref()
                .and_then(|s| s.work.items.get(i))
                .ok_or("Unknown item")?
                .clone();
            if name != "edit" {
                item.replacement = None;
                item.destination =
                    Destination::parse(target).ok_or("Choose comment, instruction or note")?;
                item.copied_from = Some(i + 1);
            }
            self.local.editor = Some(crate::editor::Editor::new(
                item,
                (name != "copy").then_some(i),
            ));
            return Ok("Editing locally".into());
        }
        if matches!(
            action,
            "review file" | "review next" | "review hunk" | "undo mark"
        ) {
            self.local_action(c, v, "start")?;
            let label = self
                .local
                .active
                .as_mut()
                .unwrap()
                .work
                .progress
                .mark(c, v, action)?;
            self.local_action(c, v, "save")?;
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
            return Ok("Review saved locally".into());
        }
        if action != "start" {
            return self.explorer.action(c, v, action);
        }
        if self.local.active.is_none() {
            let reviewer = match &self.explorer.access {
                Some(a) if a.uid != 0 => format!("github:{}", a.uid),
                Some(a) => format!("offline:{}", a.login),
                None if self.storage.is_none() => "demo".into(),
                _ => return Err("Wait for a verified comparison".into()),
            };
            let mut db =
                journal(self.storage.as_deref().unwrap_or("default")).map_err(|e| e.to_string())?;
            let s = db.start(&reviewer, c, v).map_err(|e| e.to_string())?;
            *c = s.source.clone();
            *v = s.work.view.clone();
            self.local = Local {
                active: Some(s),
                db: Some(db),
                ..Default::default()
            };
        }
        Ok(format!(
            "Local review {} / saved",
            self.local.active.as_ref().unwrap().id
        ))
    }
}
