use crate::Controls;
use rednib_app::App;
use rednib_core::{Change, Review, session::Session};
use rednib_infra::{sessions::Journal, settings};
use std::io::{self, Error};
#[derive(Default)]
pub struct Local {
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
        self.workspace = format!("Local review {id}");
        self.local = Local {
            active: Some(s),
            db: Some(db),
        };
        Ok(())
    }
    pub fn local_action(
        &mut self,
        c: &mut Change,
        v: &mut Review,
        action: &str,
    ) -> Result<String, String> {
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
            };
        }
        Ok(format!(
            "Local review {} / saved",
            self.local.active.as_ref().unwrap().id
        ))
    }
}
