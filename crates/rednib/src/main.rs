use crossterm::{
    cursor::Show,
    event::{self, Event, KeyEventKind},
    execute,
    terminal::{self, EnterAlternateScreen, LeaveAlternateScreen},
};
mod mouse;
mod ui;
use ratatui::{Terminal, backend::CrosstermBackend};
use rednib_app::App;
mod controls;
mod keys;
use controls::Controls;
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
        let _ = execute!(
            io::stdout(),
            event::DisableMouseCapture,
            LeaveAlternateScreen,
            Show
        );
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
    let mut controls = Controls::default();
    controls.reload();
    terminal::enable_raw_mode()?;
    let _screen = Screen;
    execute!(io::stdout(), EnterAlternateScreen)?;
    let mut term = Terminal::new(CrosstermBackend::new(io::stdout()))?;
    let mut pointer = mouse::Pointer::default();
    let mut captured = false;
    loop {
        if controls.mouse != captured {
            if controls.mouse {
                execute!(io::stdout(), event::EnableMouseCapture)?;
            } else {
                execute!(io::stdout(), event::DisableMouseCapture)?;
            }
            captured = controls.mouse;
        }
        let mut hits = mouse::Hits::default();
        term.draw(|frame| ui::draw(frame, &app, &controls, &mut hits))?;
        while !event::poll(Duration::from_millis(50))? {
            if stop.load(Ordering::Relaxed) {
                return Ok(());
            }
        }
        if stop.load(Ordering::Relaxed) {
            return Ok(());
        }
        match event::read()? {
            Event::Mouse(event) if captured => {
                if pointer
                    .handle(event, &hits, &mut controls, &mut app)
                    .is_break()
                {
                    return Ok(());
                }
            }
            Event::Key(key) if key.kind != KeyEventKind::Release => {
                pointer = mouse::Pointer::default();
                if controls.key(&mut app, key).is_break() {
                    return Ok(());
                }
            }
            Event::Resize(..) => pointer = mouse::Pointer::default(),
            _ => (),
        }
    }
}
