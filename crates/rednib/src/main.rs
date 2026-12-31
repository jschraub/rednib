use crossterm::{
    cursor::Show,
    event::{self, Event, KeyCode, KeyEventKind, KeyModifiers},
    execute,
    terminal::{self, EnterAlternateScreen, LeaveAlternateScreen},
};
use ratatui::{Frame, Terminal, backend::CrosstermBackend, widgets::Paragraph};
use rednib_app::App;
use rednib_core::Action;
use rednib_infra::Demo;
use signal_hook::{
    consts::{SIGHUP, SIGINT, SIGTERM},
    flag,
};
use std::{
    io::{self, IsTerminal},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

struct Screen;

impl Drop for Screen {
    fn drop(&mut self) {
        let _ = execute!(io::stdout(), LeaveAlternateScreen, Show);
        let _ = terminal::disable_raw_mode();
    }
}

fn draw(frame: &mut Frame, app: &App) {
    let mut lines = vec!["RedNib   Synthetic workspace   /   Inbox     [q] Quit".into()];
    for change in &app.changes {
        lines.push(format!("#{}  {}", change.id, change.title).into());
    }
    frame.render_widget(Paragraph::new(lines), frame.area());
}

fn main() -> io::Result<()> {
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Err(io::Error::other("RedNib needs an interactive terminal"));
    }
    let stop = Arc::new(AtomicBool::new(false));
    for signal in [SIGINT, SIGTERM, SIGHUP] {
        flag::register(signal, stop.clone())?;
    }
    let mut app = App::load(&Demo);
    terminal::enable_raw_mode()?;
    let _screen = Screen;
    execute!(io::stdout(), EnterAlternateScreen)?;
    let mut term = Terminal::new(CrosstermBackend::new(io::stdout()))?;
    loop {
        term.draw(|frame| draw(frame, &app))?;
        while !event::poll(Duration::from_millis(50))? {
            if stop.load(Ordering::Relaxed) {
                return Ok(());
            }
        }
        if stop.load(Ordering::Relaxed) {
            return Ok(());
        }
        if let Event::Key(key) = event::read()?
            && key.kind != KeyEventKind::Release
        {
            let action = match key.code {
                KeyCode::Char('q') => Action::Quit,
                KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => Action::Quit,
                KeyCode::Esc => Action::Back,
                _ => continue,
            };
            if app.dispatch(action).is_break() {
                return Ok(());
            }
        }
    }
}
