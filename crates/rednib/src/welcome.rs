use crate::{Controls, ScreenTerminal};
use crossterm::event::{self, Event, KeyCode, KeyEventKind, MouseButton, MouseEventKind};
use ratatui::{
    Frame,
    layout::{Constraint::Max, Rect},
    style::Stylize,
    widgets::{Paragraph, Wrap},
};
use rednib_infra::{
    github::{Failure, name},
    gitlab,
};
use std::{
    io,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Duration,
};

#[derive(Default)]
enum Step {
    #[default]
    Choose,
    Login,
    Project,
    Checking(mpsc::Receiver<Result<(), Failure>>),
    Verified,
}

#[derive(Default)]
struct Welcome {
    step: Step,
    selected: usize,
    login: String,
    project: String,
    message: &'static str,
}

const OPTIONS: [&str; 3] = ["Connect GitHub", "Connect GitLab", "Explore demo"];
impl Welcome {
    fn draw(&self, f: &mut Frame) -> Vec<Rect> {
        let area = f.area().centered(Max(56), Max(12));
        let row = |i| Rect::new(area.x, area.y + i, area.width, 1).intersection(area);
        f.render_widget("RedNib".bold(), row(0));
        let mut hits = vec![];
        let mut choice = |i: u16, text: String| {
            let rect = row(2 + i * 2);
            f.render_widget(text, rect);
            hits.push(rect);
        };
        let host = OPTIONS[self.selected];
        match self.step {
            Step::Choose => {
                for (i, label) in OPTIONS.iter().enumerate() {
                    choice(
                        i as u16,
                        format!("{} {label}", if i == self.selected { ">" } else { " " }),
                    );
                }
            }
            Step::Login | Step::Project => {
                let (label, value) = if matches!(self.step, Step::Project) {
                    ("Group/project", &self.project)
                } else {
                    ("Login", &self.login)
                };
                choice(0, format!("{host} / {label}"));
                let start = value
                    .len()
                    .saturating_sub(usize::from(area.width.saturating_sub(4)));
                choice(1, format!("> {}_", &value[start..]));
                choice(
                    2,
                    if self.selected == 1 && matches!(self.step, Step::Login) {
                        "[Enter] Next"
                    } else {
                        "[Enter] Verify account"
                    }
                    .into(),
                );
            }
            Step::Checking(_) => choice(0, format!("Checking @{}...", self.login)),
            Step::Verified => {
                choice(
                    0,
                    format!(
                        "Verified: {} @{}",
                        host.trim_start_matches("Connect "),
                        self.login
                    ),
                );
                choice(
                    1,
                    if self.selected == 0 {
                        "[Enter] Open repositories".into()
                    } else {
                        format!("[Enter] Open {}", self.project)
                    },
                );
            }
        }
        let help = if !self.message.is_empty() {
            self.message
        } else if matches!(self.step, Step::Choose) {
            [
                "Use an existing GitHub.com sign-in.",
                "Use glab and a GitLab.com project.",
                "Synthetic reviews. No host or agent connection.",
            ][self.selected]
        } else if matches!(self.step, Step::Project) {
            "Enter a project path, for example studio/tools/editor."
        } else {
            "Enter your username, never a token."
        };
        if !matches!(self.step, Step::Verified | Step::Checking(_)) {
            f.render_widget(
                Paragraph::new(help).wrap(Wrap { trim: false }),
                Rect::new(area.x, area.y + 8, area.width, 3).intersection(area),
            );
        }
        f.render_widget(
            if matches!(self.step, Step::Choose) {
                "[Up/Down] Choose  [Enter] Open  [Esc] Quit"
            } else {
                "[Esc] Back"
            },
            row(11),
        );
        hits
    }
    fn poll(&mut self) -> bool {
        let Step::Checking(rx) = &self.step else {
            return false;
        };
        let result = match rx.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return false,
            other => other.unwrap_or(Err(Failure::Offline)),
        };
        match result {
            Ok(()) => self.step = Step::Verified,
            Err(error) => {
                self.message = if self.selected == 0 {
                    error.advice()
                } else {
                    match error {
                        Failure::MissingTool => "Install glab to connect to GitLab.com.",
                        Failure::Mismatch => "GitLab account mismatch. Check your username.",
                        _ => "Cannot verify GitLab. Check glab auth status and retry.",
                    }
                };
                self.step = Step::Login;
            }
        }
        true
    }
    fn input(&mut self, event: Event, hits: &[Rect], c: &Controls) -> Option<Vec<String>> {
        use KeyCode::*;
        let key = match event {
            Event::Key(k) if k.kind != KeyEventKind::Release => k.code,
            Event::Mouse(m)
                if c.prefs.mouse && m.kind == MouseEventKind::Down(MouseButton::Left) =>
            {
                let pos = hits
                    .iter()
                    .position(|r| r.contains((m.column, m.row).into()))?;
                if matches!(self.step, Step::Choose) {
                    self.selected = pos;
                } else if pos + 1 != hits.len() {
                    return None;
                }
                Enter
            }
            Event::Paste(value) => {
                if value.is_ascii() && !value.contains(char::is_control) && value.len() <= 512 {
                    match self.step {
                        Step::Login => self.login = value,
                        Step::Project => self.project = value,
                        _ => (),
                    }
                }
                return None;
            }
            _ => return None,
        };
        self.message = "";
        match (&self.step, key) {
            (Step::Choose, Esc | Char('q')) => return Some(vec![]),
            (Step::Project, Esc) => self.step = Step::Login,
            (_, Esc) => self.step = Step::Choose,
            (Step::Choose, Up | BackTab) => self.selected = (self.selected + 2) % 3,
            (Step::Choose, Down | Tab) => self.selected = (self.selected + 1) % 3,
            (Step::Choose, Enter) if self.selected == 2 => return Some(vec!["--demo".into()]),
            (Step::Choose, Enter) if c.resolved.is_none() => {
                self.message = "Check configuration and select a valid workspace."
            }
            (Step::Choose, Enter) => self.step = Step::Login,
            (Step::Login, Enter) if !name(&self.login) => self.message = "Enter a valid username.",
            (Step::Login, Enter) if self.selected == 1 => self.step = Step::Project,
            (Step::Project, Enter) if !gitlab::project(&self.project) => {
                self.message = "Enter a GitLab group/project path."
            }
            (Step::Login | Step::Project, Enter) => {
                let (tx, rx) = mpsc::channel();
                let login = self.login.clone();
                let github = self.selected == 0;
                let credential = c.resolved.as_ref()?.workspace.credential_for(&login);
                self.step = Step::Checking(rx);
                std::thread::spawn(move || {
                    let result = if github {
                        crate::authenticate(&Default::default(), &login, &credential).map(|_| ())
                    } else {
                        gitlab::check_login(&login)
                    };
                    let _ = tx.send(result);
                });
            }
            (Step::Verified, Enter) => {
                return Some(if self.selected == 0 {
                    vec!["--github".into(), self.login.clone()]
                } else {
                    vec!["--gitlab".into(), self.login.clone(), self.project.clone()]
                });
            }
            (Step::Login | Step::Project, _) => {
                let value = if matches!(self.step, Step::Login) {
                    &mut self.login
                } else {
                    &mut self.project
                };
                match key {
                    Backspace => {
                        value.pop();
                    }
                    Char(ch) if ch.is_ascii_graphic() && value.len() < 512 => value.push(ch),
                    _ => (),
                }
            }
            _ => (),
        }
        None
    }
}

pub fn choose(
    term: &mut ScreenTerminal,
    c: &Controls,
    stop: &AtomicBool,
) -> io::Result<Option<Vec<String>>> {
    let mut welcome = Welcome::default();
    let mut hits = vec![];
    loop {
        term.draw(|f| hits = welcome.draw(f))?;
        while !event::poll(Duration::from_millis(50))?
            && !welcome.poll()
            && !stop.load(Ordering::Relaxed)
        {}
        if stop.load(Ordering::Relaxed) {
            return Ok(None);
        }
        if event::poll(Duration::ZERO)?
            && let Some(args) = welcome.input(event::read()?, &hits, c)
        {
            return Ok((!args.is_empty()).then_some(args));
        }
    }
}

#[test]
fn changing_hosts_drops_pending_checks_and_requires_confirmation() {
    use KeyCode::*;
    use event::{KeyModifiers, MouseEvent};
    let mut w = Welcome::default();
    let mut c = Controls::default();
    let key = |code: KeyCode| Event::Key(code.into());
    let press = |w: &mut Welcome, k| w.input(key(k), &[], &c);
    assert_eq!(press(&mut w, Esc), Some(vec![]));
    press(&mut w, Enter);
    assert!(w.message.contains("workspace"));
    press(&mut w, Up);
    assert_eq!(press(&mut w, Enter).unwrap(), ["--demo"]);
    let home = tempfile::tempdir().unwrap();
    c.config = Some(home.path().join("config.toml"));
    c.reload();
    let press = |w: &mut Welcome, k| w.input(key(k), &[], &c);
    press(&mut w, Up);
    press(&mut w, Enter);
    press(&mut w, Enter);
    assert!(w.message.contains("username"));
    for k in [
        Char('a'),
        Char('b'),
        Backspace,
        Left,
        Enter,
        Char('x'),
        Enter,
    ] {
        press(&mut w, k);
    }
    assert!(w.message.contains("project"));
    press(&mut w, Esc);
    assert!(matches!(w.step, Step::Login));
    let click = |y| {
        Event::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 1,
            row: y,
            modifiers: KeyModifiers::NONE,
        })
    };
    let hits = [Rect::new(0, 0, 5, 1), Rect::new(0, 1, 5, 1)];
    w.input(click(0), &hits, &c);
    assert!(matches!(w.step, Step::Login));
    w.input(click(1), &hits, &c);
    assert!(matches!(w.step, Step::Project));
    for (error, hint) in [
        (Failure::MissingTool, "Install glab"),
        (Failure::Mismatch, "mismatch"),
        (Failure::Rejected, "Cannot verify"),
    ] {
        let (tx, rx) = mpsc::channel();
        w.step = Step::Checking(rx);
        assert!(!w.poll());
        tx.send(Err(error)).unwrap();
        assert!(w.poll() && w.message.contains(hint));
    }
    let (tx, rx) = mpsc::channel();
    w.step = Step::Checking(rx);
    press(&mut w, Esc);
    assert!(tx.send(Ok(())).is_err() && !w.poll());
    w.input(Event::Paste("sam".into()), &[], &c);
    press(&mut w, Left);
    press(&mut w, Enter);
    w.input(Event::Paste("sam\nother".into()), &[], &c);
    assert_eq!(w.login, "a");
    w.input(Event::Resize(80, 24), &[], &c);
}
