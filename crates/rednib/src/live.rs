use crate::Controls;
use rednib_app::App;
use rednib_infra::github::{Failure, Github, name};
use std::{
    io,
    sync::mpsc::{self, Receiver},
    thread,
};

pub struct Live {
    login: String,
    pending: Option<Receiver<Result<Github, Failure>>>,
}
impl Live {
    pub fn start(app: &mut App, c: &mut Controls) -> io::Result<Option<Self>> {
        let args: Vec<_> = std::env::args().skip(1).collect();
        if args.is_empty() || args == ["--demo"] || cfg!(test) {
            return Ok(None);
        }
        let [flag, login] = args.as_slice() else {
            return Err(io::Error::other("Use --github LOGIN or --demo"));
        };
        if flag != "--github" || !name(login) {
            return Err(io::Error::other("Expected --github LOGIN"));
        }
        app.changes.clear();
        app.state = Default::default();
        let mut live = Self {
            login: login.clone(),
            pending: None,
        };
        live.refresh(c);
        Ok(Some(live))
    }
    pub fn refresh(&mut self, c: &mut Controls) {
        if self.pending.is_some() {
            return;
        }
        let login = self.login.clone();
        c.workspace = format!("default / checking @{login}");
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        thread::spawn(move || {
            let _ = tx.send(Github::connect(&login));
        });
    }
    pub fn poll(&mut self, c: &mut Controls) -> bool {
        let Some(rx) = &self.pending else {
            return false;
        };
        let result = match rx.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return false,
            Err(_) => Err(Failure::Offline),
            Ok(r) => r,
        };
        self.pending = None;
        c.workspace = match result {
            Ok(api) => format!("default / github.com @{}", api.account.login),
            Err(error) => format!("{} [r] Retry", error.advice()),
        };
        true
    }
}
