use crate::Controls;
use rednib_app::App;
use rednib_core::{Change, State, inbox::Pull};
use rednib_infra::github::{Failure, Github, Repo, name, repository};
use std::{
    io,
    sync::mpsc::{self, Receiver},
    thread,
    time::{SystemTime, UNIX_EPOCH},
};

pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}
enum Page {
    Repositories(Vec<Repo>),
    Pulls(Vec<Pull>),
}
#[derive(Clone)]
struct Source {
    login: String,
    repo: Option<String>,
}
impl Source {
    fn read(&self) -> Result<Page, Failure> {
        let api = Github::connect(&self.login)?;
        match &self.repo {
            Some(repo) => api.pulls(repo).map(Page::Pulls),
            None => api.repositories().map(Page::Repositories),
        }
    }
}
pub struct Live {
    source: Source,
    pending: Option<Receiver<Result<Page, Failure>>>,
    pulls: Vec<Pull>,
}
impl Live {
    pub fn start(app: &mut App, c: &mut Controls) -> io::Result<Option<Self>> {
        let args: Vec<_> = std::env::args().skip(1).collect();
        if args.is_empty() || args == ["--demo"] || cfg!(test) {
            return Ok(None);
        }
        if !(2..=3).contains(&args.len())
            || args[0] != "--github"
            || !name(&args[1])
            || args.get(2).is_some_and(|s| !repository(s))
        {
            return Err(io::Error::other("Expected --github LOGIN [OWNER/REPO]"));
        }
        app.changes.clear();
        app.state = Default::default();
        let source = Source {
            login: args[1].clone(),
            repo: args.get(2).cloned(),
        };
        let mut live = Self {
            source,
            pending: None,
            pulls: vec![],
        };
        live.refresh(c);
        Ok(Some(live))
    }
    pub fn refresh(&mut self, c: &mut Controls) {
        if self.pending.is_some() {
            return;
        }
        let source = self.source.clone();
        c.workspace = format!("default / loading @{} [Esc] Cancel", source.login);
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        thread::spawn(move || {
            let _ = tx.send(source.read());
        });
    }
    pub fn after_input(&mut self, app: &mut App, c: &mut Controls) {
        if self.source.repo.is_none()
            && app.state.review.is_some()
            && let Some(i) = app.state.index(&app.changes)
        {
            self.source.repo = Some(app.changes[i].project.clone());
            app.state = Default::default();
            app.changes.clear();
            self.pending = None;
            self.refresh(c);
        }
    }
    pub fn cancel(&mut self, c: &mut Controls) {
        if self.pending.take().is_some() {
            c.workspace = "Cancelled [r] Retry".into();
        }
    }
    pub fn poll(&mut self, app: &mut App, c: &mut Controls) -> bool {
        if app.state.review.is_some() || c.dialog.is_some() {
            return false;
        }
        let Some(rx) = &self.pending else {
            return false;
        };
        let result = match rx.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return false,
            Err(_) => Err(Failure::Offline),
            Ok(r) => r,
        };
        self.pending = None;
        let label = self.source.repo.as_deref().unwrap_or("Choose repository");
        c.workspace = format!("default / @{} / {label}", self.source.login);
        match result {
            Ok(Page::Repositories(repos)) => {
                app.changes = repos
                    .into_iter()
                    .map(|r| Change {
                        id: r.id,
                        project: r.full_name.clone(),
                        title: r.full_name,
                        status: "Enter to browse pull requests".into(),
                        ..Default::default()
                    })
                    .collect()
            }
            Ok(Page::Pulls(pulls)) => {
                self.pulls = pulls;
                app.changes = self.pulls.iter().map(|p| p.row(now())).collect();
            }
            Err(e) => {
                c.workspace = format!("Incomplete: {} [r] Retry", e.advice());
                return true;
            }
        }
        if app.state.index(&app.changes).is_none() {
            app.state.selected = State::initial(&app.changes).selected;
        }
        true
    }
}
