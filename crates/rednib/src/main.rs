use crossterm::{
    cursor::Show,
    event::{self, Event, KeyEventKind},
    execute,
    terminal::{self, EnterAlternateScreen, LeaveAlternateScreen},
};
mod cli;
mod live;
mod mouse;
mod ui;
use ratatui::{Terminal, backend::CrosstermBackend};
use rednib_app::App;
mod controls;
mod keys;
use controls::Controls;
use rednib_infra::{Demo, settings};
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
        let restored = terminal::disable_raw_mode();
        let _ = execute!(
            io::stdout(),
            event::DisableMouseCapture,
            event::DisableBracketedPaste,
            LeaveAlternateScreen,
            Show
        );
        if restored.is_err() {
            eprintln!("Could not restore input mode. Run stty sane.");
        }
    }
}

fn main() -> io::Result<()> {
    if cli::Options::read()?.offline()? {
        return Ok(());
    }
    run(|term, app, controls, hits| {
        term.draw(|frame| ui::draw(frame, app, controls, hits))?;
        Ok(())
    })
}

type ScreenTerminal = Terminal<CrosstermBackend<io::Stdout>>;
fn run(
    mut draw: impl FnMut(&mut ScreenTerminal, &App, &Controls, &mut mouse::Hits) -> io::Result<()>,
) -> io::Result<()> {
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Err(io::Error::other("RedNib needs an interactive terminal"));
    }
    let stop = Arc::new(AtomicBool::new(false));
    for signal in [SIGINT, SIGTERM, SIGHUP] {
        flag::register(signal, stop.clone())?;
    }
    let mut options = cli::Options::read()?;
    'workspace: loop {
        let mut app = App::load(&Demo);
        let mut controls = Controls::default();
        controls.config = Some(options.file.clone());
        controls.selected = options.workspace.clone();
        controls.repository = options.args.get(2).cloned();
        controls.reload();
        let mut path = settings::location("XDG_STATE_HOME", ".local/state").map(|p| {
            if let Some(s) = &controls.resolved
                && (s.workspace.github.is_some() || options.workspace.is_some())
            {
                p.join(s.workspace.id.as_ref().unwrap_or(&s.label))
                    .join("interface.toml")
            } else {
                p.join("interface.toml")
            }
        });
        let loaded = path.as_ref().map(|p| settings::restore(p)).transpose();
        if let Ok(Some(prefs)) = loaded {
            controls.prefs = prefs;
        }
        controls.plain = std::env::var_os("NO_COLOR").is_some();
        controls.reload();
        let mut live = live::Live::start(&mut app, &mut controls, options.args.clone())?;
        if loaded.is_err() {
            controls.notice = "Cannot load interface preferences. Saving disabled.".into();
            path = None;
        }
        app.state.preview_hidden = controls.prefs.preview_hidden;
        let mut saved = controls.prefs;
        terminal::enable_raw_mode()?;
        let _screen = Screen;
        execute!(
            io::stdout(),
            EnterAlternateScreen,
            event::EnableBracketedPaste
        )?;
        let mut term = Terminal::new(CrosstermBackend::new(io::stdout()))?;
        let mut pointer = mouse::Pointer::default();
        let mut captured = false;
        loop {
            if let Some(live) = &mut live {
                if let Some(action) = controls.submitted.take() {
                    live.action(&action, &mut app, &mut controls);
                }
                live.after_input(&mut app, &mut controls);
                live.poll(&mut app, &mut controls);
            }
            controls.prefs.preview_hidden = app.state.preview_hidden;
            if saved != controls.prefs
                && let Some(file) = &path
            {
                if settings::save(file, &controls.prefs).is_err() {
                    controls.notice = "Could not save interface preferences".into();
                }
                saved = controls.prefs;
            }
            if controls.prefs.mouse != captured {
                if controls.prefs.mouse {
                    execute!(io::stdout(), event::EnableMouseCapture)?;
                } else {
                    execute!(io::stdout(), event::DisableMouseCapture)?;
                }
                captured = controls.prefs.mouse;
            }
            let mut hits = mouse::Hits::default();
            draw(&mut term, &app, &controls, &mut hits)?;
            while !event::poll(Duration::from_millis(50))? {
                if stop.load(Ordering::Relaxed) {
                    return Ok(());
                }
                if live
                    .as_mut()
                    .is_some_and(|l| l.poll(&mut app, &mut controls))
                {
                    break;
                }
            }
            if stop.load(Ordering::Relaxed) {
                return Ok(());
            }
            if !event::poll(Duration::ZERO)? {
                continue;
            }
            match event::read()? {
                Event::Mouse(event) if captured => {
                    if term.size()? != term.get_frame().area().as_size() {
                        pointer = mouse::Pointer::default();
                        continue;
                    }
                    if pointer
                        .handle(event, &hits, &mut controls, &mut app)
                        .is_break()
                    {
                        return Ok(());
                    }
                }
                Event::Key(key) if key.kind != KeyEventKind::Release => {
                    if controls.prompt.is_some() || controls.inspect {
                        let _ = controls.key(&mut app, key);
                        continue;
                    }
                    if controls.dialog.is_none()
                        && !controls.inspect
                        && key.code == event::KeyCode::Char('w')
                        && let Some(s) = &controls.resolved
                        && s.settings.workspaces.len() > 1
                    {
                        let names: Vec<_> = s.settings.workspaces.keys().collect();
                        let current = names.iter().position(|k| **k == s.label).unwrap_or(0);
                        options.workspace = Some(names[(current + 1) % names.len()].clone());
                        options.args.clear();
                        continue 'workspace;
                    }
                    if controls.dialog.is_none()
                        && let Some(l) = &mut live
                        && key.code == event::KeyCode::Esc
                    {
                        l.cancel(&mut controls);
                    }
                    if controls.dialog.is_none()
                        && let Some(l) = &mut live
                        && key.code == event::KeyCode::Char('r')
                    {
                        l.refresh(&mut controls);
                        continue;
                    }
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
}

#[test]
#[ignore = "run inside checks/terminal.py with a disposable PTY"]
fn failed_draw() {
    let err = run(|_, _, _, _| Err(io::Error::other("render failed"))).unwrap_err();
    assert_eq!(err.to_string(), "render failed");
}
