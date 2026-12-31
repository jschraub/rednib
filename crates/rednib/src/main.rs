use crossterm::{
    cursor::Show,
    event::{self, Event, KeyCode, KeyEventKind, KeyModifiers},
    execute,
    terminal::{self, EnterAlternateScreen, LeaveAlternateScreen},
};
mod ui;
use ratatui::{Terminal, backend::CrosstermBackend};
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
        term.draw(|frame| ui::draw(frame, &app))?;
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
                KeyCode::Up => Action::Up,
                KeyCode::Down => Action::Down,
                KeyCode::Enter => Action::Open,
                KeyCode::Left | KeyCode::Tab | KeyCode::Char('e') => Action::Left,
                KeyCode::Right => Action::Right,
                KeyCode::Char('b') => Action::Back,
                KeyCode::Char('p') => Action::TogglePreview,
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
