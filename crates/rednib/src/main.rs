use crossterm::{
    cursor::Show,
    event::{self, Event, KeyEventKind},
    execute,
    terminal::{self, EnterAlternateScreen, LeaveAlternateScreen},
};
mod actions;
mod board;
mod cli;
mod editor;
mod explore;
mod feedback;
mod groups;
mod live;
mod local;
mod mouse;
mod picker;
mod questions;
mod setup;
mod skills;
mod summary;
mod ui;
mod welcome;
use ratatui::{Terminal, backend::CrosstermBackend};
use rednib_app::App;
mod context;
mod controls;
mod findings;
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

fn authenticate(
    reads: &rednib_infra::github::ReadSession,
    login: &str,
    source: &rednib_infra::config::Credential,
) -> Result<rednib_infra::github::Github, rednib_infra::github::Failure> {
    #[cfg(test)]
    if let Ok(port) = std::env::var("REDNIB_TEST_PORT") {
        return reads.simulated(port.parse().unwrap());
    }
    reads.authenticate(login, source)
}
fn repeated_confirmation(key: event::KeyEvent) -> bool {
    use event::KeyCode::*;
    key.kind == KeyEventKind::Repeat
        && (matches!(key.code, Esc | Enter)
            || key.code == Char('s') && key.modifiers.contains(event::KeyModifiers::CONTROL))
}
#[test]
fn held_save_cannot_approve_the_next_dialog() {
    use event::KeyCode::*;
    for code in [Esc, Enter, Char('s'), Left] {
        let mut key = event::KeyEvent::new(code, event::KeyModifiers::CONTROL);
        assert!(!repeated_confirmation(key));
        key.kind = KeyEventKind::Repeat;
        assert_eq!(repeated_confirmation(key), code != Left);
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
fn change_url(url: &str) -> Option<(&'static str, String, u64)> {
    rednib_infra::gitlab::parse_url(url)
        .map(|(repo, n)| ("--gitlab", repo, n))
        .or_else(|| rednib_infra::github::parse_url(url).map(|(repo, n)| ("--github", repo, n)))
}
fn repository_arg(args: &[String]) -> Option<String> {
    match args.first().map(String::as_str) {
        Some("--github" | "--gitlab") => args.get(2).cloned(),
        Some("open" | "follow") => args
            .get(1)
            .and_then(|url| change_url(url))
            .map(|(_, repo, _)| repo),
        _ => None,
    }
}

fn interface_path(
    root: std::path::PathBuf,
    controls: &Controls,
    options: &cli::Options,
) -> std::path::PathBuf {
    if let Some(id) = &controls.storage
        && (controls
            .resolved
            .as_ref()
            .is_some_and(|s| s.workspace.github.is_some() || s.workspace.gitlab.is_some())
            || options.workspace.is_some()
            || !options.args.is_empty())
    {
        root.join(id).join("interface.toml")
    } else {
        root.join("interface.toml")
    }
}

fn allow_resume(controls: &Controls, args: &[String], login: Option<&str>) -> bool {
    login.is_some()
        || (args.is_empty()
            && !controls
                .resolved
                .as_ref()
                .is_some_and(|s| s.workspace.gitlab.is_some()))
}

#[test]
fn gitlab_startup_uses_workspace_preferences_and_skips_github_resume() {
    let home = tempfile::tempdir().unwrap();
    let file = home.path().join("config.toml");
    std::fs::write(
        &file,
        "[workspace]\ngitlab='sam'\ngitlab_project='team/api'",
    )
    .unwrap();
    let mut options = cli::Options {
        file: file.clone(),
        workspace: None,
        args: vec![],
    };
    let mut c = Controls::default();
    c.config = Some(file);
    c.storage = Some("personal".into());
    c.reload();
    assert_eq!(
        interface_path(home.path().into(), &c, &options),
        home.path().join("personal/interface.toml")
    );
    assert!(!allow_resume(&c, &[], None));
    assert!(allow_resume(&c, &[], Some("sam")));
    c.resolved = None;
    assert_eq!(
        interface_path(home.path().into(), &c, &options),
        home.path().join("interface.toml")
    );
    options.args = vec!["--gitlab".into(), "sam".into(), "team/api".into()];
    assert_eq!(
        interface_path(home.path().into(), &c, &options),
        home.path().join("personal/interface.toml")
    );
    assert_eq!(repository_arg(&[]), None);
    for flag in ["--github", "--gitlab"] {
        let args = [flag.into(), "sam".into(), "team/api".into()];
        assert_eq!(repository_arg(&args).as_deref(), Some("team/api"));
        assert!(!allow_resume(&c, &args, None));
    }
    assert_eq!(
        repository_arg(&["open".into(), "https://github.com/team/api/pull/1".into()]).as_deref(),
        Some("team/api")
    );
}
fn configure_assistance(controls: &mut Controls) {
    let enabled = cfg!(target_os = "linux")
        && !controls.findings.demo
        && controls
            .resolved
            .as_ref()
            .is_some_and(|cfg| cfg.opencode_enabled());
    controls.findings.installed = enabled;
    controls.questions.installed = enabled;
}

#[test]
fn live_assistance_requires_explicit_workspace_or_global_settings() {
    let home = tempfile::tempdir().unwrap();
    let file = home.path().join("config.toml");
    let enabled = "[review]\nagent='opencode'\nmodel='openai/fixture'";
    let mut c = Controls::default();
    c.config = Some(file.clone());
    c.repository = Some("org/ui".into());
    for (config, expected) in [
        ("", false),
        ("[review]\nagent='opencode'", false),
        ("[review]\nmodel='openai/fixture'", false),
        ("[review]\nagent='claude'\nmodel='openai/fixture'", false),
        ("[review]\nagent='opencode'\nmodel='other/fixture'", false),
        ("[review]\nagent='opencode'\nmodel='openai/'", false),
        (
            "[workspace.overrides.\"org/ui\".review]\nagent='opencode'\nmodel='openai/fixture'",
            false,
        ),
        (
            "[profiles.test]\nagent='opencode'\nmodel='openai/fixture'\n[review]\nprofile='test'",
            false,
        ),
        (enabled, true),
        (
            "[workspace.review]\nagent='opencode'\nmodel='openai/fixture'",
            true,
        ),
        (
            "[review]\nagent='opencode'\nmodel='openai/fixture'\n[workspace.review]\nagent='claude'",
            false,
        ),
        (
            "[review]\nagent='opencode'\nmodel='openai/fixture'\n[workspace.review]\nmodel=''",
            false,
        ),
    ] {
        std::fs::write(&file, config).unwrap();
        c.reload();
        assert!(c.notice.is_empty(), "{}", c.notice);
        assert_eq!(
            c.resolved.as_ref().unwrap().opencode_enabled(),
            expected,
            "{config}"
        );
        configure_assistance(&mut c);
        assert_eq!(c.findings.installed, expected && cfg!(target_os = "linux"));
        assert_eq!(c.questions.installed, c.findings.installed);
    }
    std::fs::write(&file, enabled).unwrap();
    c.reload();
    c.findings.demo = true;
    configure_assistance(&mut c);
    assert!(!c.findings.installed && !c.questions.installed);
}
fn leave_review(controls: &mut Controls, offline: bool, resume: bool) {
    controls.board = Default::default();
    if !resume && controls.skills.is_none() {
        controls.local = Default::default();
    }
    if offline {
        controls.explorer.reset_view();
    } else {
        controls.explorer = Default::default();
    }
}

fn run(
    mut draw: impl FnMut(&mut ScreenTerminal, &App, &mut Controls, &mut mouse::Hits) -> io::Result<()>,
) -> io::Result<()> {
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Err(io::Error::other("RedNib needs an interactive terminal"));
    }
    let stop = Arc::new(AtomicBool::new(false));
    for signal in [SIGINT, SIGTERM, SIGHUP] {
        flag::register(signal, stop.clone())?;
    }
    let mut options = cli::Options::read()?;
    #[cfg(test)]
    if std::env::var("REDNIB_EXIT_TEST").as_deref() == Ok("welcome") {
        options.args.clear();
    } else if std::env::var_os("REDNIB_TEST_PORT").is_some() {
        options.args = vec!["--github".into(), "sam".into(), "org/ui".into()]
    } else {
        options.args = vec!["--demo".into()];
    }
    let mut back_to_picker = false;
    'workspace: loop {
        let mut app = App::load(&Demo);
        let mut controls = Controls::default();
        controls.demo = options.args == ["--demo"];
        controls.findings.demo = controls.demo;
        controls.config = Some(options.file.clone());
        controls.selected = options.workspace.clone();
        controls.repository = repository_arg(&options.args);
        controls.reload();
        configure_assistance(&mut controls);
        if options.args != ["--demo"]
            && let Some(s) = &controls.resolved
            && let Some(root) = settings::location("XDG_STATE_HOME", ".local/state")
        {
            controls.storage = Some(rednib_infra::workspaces::storage(&root, &options.file, s)?);
        }
        let _usage = if let Some(root) = settings::location("XDG_STATE_HOME", ".local/state") {
            use std::os::unix::fs::DirBuilderExt;
            let dir = root.join(controls.storage.as_deref().unwrap_or("default"));
            std::fs::DirBuilder::new()
                .mode(0o700)
                .recursive(true)
                .create(&dir)?;
            if controls.findings.demo
                && controls
                    .findings
                    .recover(
                        &dir,
                        options.workspace.as_deref().unwrap_or("default"),
                        &app,
                    )
                    .is_err()
            {
                controls.findings.demo = false;
                controls.notice = "Demo queue busy or unreadable / manual review available".into();
            }
            Some(rednib_infra::storage::guard(&dir, false)?)
        } else {
            None
        };
        let mut path = settings::location("XDG_STATE_HOME", ".local/state")
            .map(|p| interface_path(p, &controls, &options));
        let loaded = path.as_ref().map(|p| settings::restore(p)).transpose();
        controls.shortcuts = path.as_ref().map(|p| p.with_file_name("shortcuts.toml"));
        if let Ok(Some(prefs)) = loaded {
            controls.prefs = prefs;
        }
        controls.plain = std::env::var_os("NO_COLOR").is_some();
        controls.reload();
        let login = match options.args.as_slice() {
            [] => controls
                .resolved
                .as_ref()
                .and_then(|s| s.workspace.github.clone()),
            [flag, login] if flag == "--github" && rednib_infra::github::name(login) => {
                Some(login.clone())
            }
            _ => None,
        };
        let mut automatic = None;
        if !std::mem::take(&mut back_to_picker)
            && allow_resume(&controls, &options.args, login.as_deref())
            && controls.startup() == settings::Startup::LastReview
            && let Some(id) = controls.storage.as_deref()
            && let Some(root) = settings::location("XDG_STATE_HOME", ".local/state")
            && root.join(id).join("reviews.sqlite").is_file()
        {
            let db = local::journal(id)?;
            automatic = if let Some(login) = &login {
                let cache = rednib_infra::cache::Cache::open(&root.join(id), login)?;
                if let Some((uid, _)) = cache.identity().map_err(io::Error::other)? {
                    db.last_review(Some(&format!("github:{uid}")))?
                } else {
                    None
                }
            } else if controls.prefs.startup.is_none() {
                db.latest_open()?
            } else {
                db.last_review(Some("demo"))?
            };
        }
        let resume = automatic.is_some() || options.args.first().is_some_and(|a| a == "resume");
        let offline = resume || options.args.first().is_some_and(|a| a == "offline");
        let mut live = if resume {
            controls.resume(
                &mut app,
                automatic
                    .or_else(|| options.args.get(1).and_then(|s| s.parse().ok()))
                    .ok_or(io::Error::other("Use resume ID"))?,
            )?;
            None
        } else if offline {
            explore::reopen(&options.args, &mut app, &mut controls)?;
            None
        } else {
            live::Live::start(&mut app, &mut controls, options.args.clone())?
        };
        let first_use = live.is_none() && !offline && options.args.is_empty();
        if loaded.is_err() {
            controls.notice = "Cannot load interface preferences. Saving disabled.".into();
            path = None;
        }
        app.state.preview_hidden = controls.prefs.preview_hidden;
        controls.diff = app
            .state
            .review
            .as_ref()
            .map_or(controls.prefs.diff, |v| v.options);
        let mut saved = controls.prefs;
        terminal::enable_raw_mode()?;
        let _screen = Screen;
        execute!(
            io::stdout(),
            EnterAlternateScreen,
            event::EnableBracketedPaste
        )?;
        let mut term = Terminal::new(CrosstermBackend::new(io::stdout()))?;
        if first_use {
            if controls.prefs.mouse {
                execute!(io::stdout(), event::EnableMouseCapture)?;
            }
            let Some(args) = welcome::choose(&mut term, &controls, &stop)? else {
                return Ok(());
            };
            options.args = args;
            continue 'workspace;
        }
        let mut pointer = mouse::Pointer::default();
        let mut captured = false;
        let mut visited = None;
        'frames: loop {
            controls.heartbeat();
            controls.board_poll();
            if controls.submitted.as_deref() == Some("refresh")
                && let Some(l) = &mut live
            {
                controls.submitted = None;
                l.retry(&mut controls);
            }
            if controls
                .submitted
                .as_ref()
                .is_some_and(|a| a.starts_with("tab ") || a.starts_with("tabs") || a == "pause")
            {
                let cmd = controls.submitted.take().unwrap();
                match controls.tab(&app, &cmd) {
                    Ok(Some(id)) => {
                        options.args = vec!["resume".into(), id.to_string()];
                        continue 'workspace;
                    }
                    Ok(None) if cmd == "pause" => app.state.review = None,
                    Ok(None) => (),
                    Err(err) => controls.notice = err,
                }
            }
            if let Some(index) = app.state.index(&app.changes)
                && let Some(v) = &mut app.state.review
                && let Some(action) = controls.submitted.take()
            {
                if action == "remember" {
                    controls.prefs.diff = controls.diff;
                    controls.confirm_action("Diff preferences saved");
                } else if !controls.diff.toggle(&action) {
                    controls.notice = controls
                        .local_action(&mut app.changes[index], v, &action)
                        .unwrap_or_else(|e| e);
                }
            }
            if controls.local.editor.is_some()
                && let Some(v) = &app.state.review
                && let Some(s) = &mut controls.local.active
                && let Some(i) = app.state.index(&app.changes)
                && app.changes[i].tree_revision.is_none()
            {
                s.work.view = v.clone();
                s.work.context = None;
            }
            if let Some(action) = controls.submitted.as_deref()
                && let Some(login) = action.strip_prefix("connect ")
            {
                if options.args == ["--demo"] || offline {
                    controls.notice = "Restart in connected mode to connect".into();
                } else if rednib_infra::github::name(login) && controls.resolved.is_some() {
                    options.args = vec!["--github".into(), login.into()];
                    continue 'workspace;
                } else {
                    controls.notice = "Check the login and select a valid workspace".into();
                }
                controls.submitted = None;
            }
            if live.is_none() && controls.submitted.take().is_some() {
                controls.notice = "Choose Connect GitHub account in Commands".into();
            }
            if let Some(live) = &mut live {
                if let Some(action) = controls.submitted.take() {
                    live.action(&action, &mut app, &mut controls);
                }
                live.after_input(&mut app, &mut controls);
                live.poll(&mut app, &mut controls);
            }
            if app.state.review.is_none() {
                if automatic.is_some() && login.is_some() {
                    back_to_picker = true;
                    continue 'workspace;
                }
                leave_review(&mut controls, offline, resume);
            } else if !controls.overlay()
                && let Some(note) = controls.explorer.poll(&mut app)
            {
                controls.notice = note;
            }
            controls.observe_review(&app);
            let active = controls.local.active.as_ref().map(|s| s.id);
            if active != visited
                && let (Some(id), Some(db)) = (active, &controls.local.db)
                && db.remember_open(id).is_err()
            {
                controls.notice = "Cannot remember the last review".into();
            }
            visited = active;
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
            if let Some(v) = &mut app.state.review {
                // A restored session can predate the user's latest layout choice.
                controls.diff.split = controls.prefs.diff.split;
                v.options = controls.diff;
                v.split = controls.diff.split
                    && term.size()?.width >= 80
                    && app
                        .changes
                        .iter()
                        .find(|c| Some(c.id) == app.state.selected)
                        .is_some_and(|c| c.tree_revision.is_none());
            }
            controls.connected_inbox = live.is_some();
            controls.selected_pin = live.as_ref().and_then(|l| l.selected_pin(&app));
            controls.refresh_status = live.as_ref().and_then(live::Live::refresh_status);
            controls.poll_findings(&app);
            if controls.ready_to_exit() {
                return controls.shutdown(&app);
            }
            controls.expire_confirmation();
            draw(&mut term, &app, &mut controls, &mut hits)?;
            while !event::poll(Duration::from_millis(50))? {
                controls.heartbeat();
                if controls.expire_confirmation()
                    || controls.poll_summary(std::time::Instant::now())
                    || controls.poll_findings(&app)
                    || controls.readiness_poll()
                    || controls.poll_skill()
                    || controls.context_poll()
                    || controls.board_poll()
                    || controls.observe_review(&app)
                {
                    break;
                }
                if !controls.overlay()
                    && controls
                        .local
                        .changed
                        .is_some_and(|t| t.elapsed().as_millis() >= 500)
                {
                    controls.save_position(&app);
                }
                if controls.flush_editor(false) {
                    break;
                }
                if stop.load(Ordering::Relaxed) {
                    return controls.shutdown(&app);
                }
                if !controls.overlay()
                    && let Some(note) = controls.explorer.poll(&mut app)
                {
                    controls.notice = note;
                    break;
                }
                if live
                    .as_mut()
                    .is_some_and(|l| l.poll(&mut app, &mut controls))
                {
                    break;
                }
            }
            if stop.load(Ordering::Relaxed) {
                return controls.shutdown(&app);
            }
            if !event::poll(Duration::ZERO)? {
                continue;
            }
            if controls.local.active.is_some() {
                controls.local.changed = Some(std::time::Instant::now())
            }
            let mut event = event::read()?;
            loop {
                match event {
                    Event::Key(key)
                        if controls.exit.is_some() && key.kind != KeyEventKind::Release =>
                    {
                        controls.exit_key(&app, key.code)
                    }
                    _ if controls.exit.is_some() => (),
                    Event::Key(key) if repeated_confirmation(key) => continue 'frames,
                    Event::Key(key)
                        if controls.dialog.is_some() && key.kind != KeyEventKind::Release =>
                    {
                        let _ = controls.key(&mut app, key);
                    }
                    Event::Paste(text) if let Some(dialog) = &mut controls.dialog => {
                        dialog
                            .query
                            .push_str(&text.split_whitespace().collect::<Vec<_>>().join(" "));
                        dialog.selected = 0;
                        dialog.focused = None;
                    }
                    Event::Key(key)
                        if key.kind == KeyEventKind::Press
                            && controls.editing_panel()
                            && controls.modal_palette(&app, key) =>
                    {
                        let _ = controls.invoke(&mut app, controls::Command::Palette);
                    }
                    Event::Paste(text) if controls.findings.wording.editing => {
                        controls.findings.wording.paste(&text)
                    }
                    Event::Key(key)
                        if controls.findings.wording.editing
                            && key.kind != KeyEventKind::Release =>
                    {
                        controls.findings.wording.edit_key(key);
                    }
                    Event::Key(key)
                        if controls.skills.is_some() && key.kind != KeyEventKind::Release =>
                    {
                        controls.skill_key(key)
                    }
                    Event::Paste(text) if let Some(panel) = &mut controls.skills => {
                        panel.paste(&text)
                    }
                    Event::Key(key)
                        if controls.local.tabs.is_some() && key.kind != KeyEventKind::Release =>
                    {
                        controls.tabs_key(key)
                    }
                    Event::Key(key)
                        if controls.findings.open && key.kind != KeyEventKind::Release =>
                    {
                        controls.findings_key(&app, key.code)
                    }
                    Event::Key(key)
                        if controls.preference.is_some() && key.kind != KeyEventKind::Release =>
                    {
                        let _ = controls.key(&mut app, key);
                    }
                    Event::Key(key) if controls.sending() => controls.board_key(key.code),
                    _ if controls.sending() => (),
                    Event::Key(key)
                        if controls.board.visible
                            && controls.dialog.is_none()
                            && controls.prompt.is_none()
                            && controls.local.editor.is_none()
                            && key.kind == KeyEventKind::Press
                            && controls.modal_palette(&app, key) =>
                    {
                        let _ = controls.invoke(&mut app, controls::Command::Palette);
                    }
                    Event::Key(key)
                        if controls.board.visible
                            && controls.prompt.is_none()
                            && controls.local.editor.is_none()
                            && controls.local.groups.is_none()
                            && controls.dialog.is_none()
                            && key.kind != KeyEventKind::Release =>
                    {
                        controls.board_key(key.code)
                    }
                    _ if controls.summary_paste(&event) => (),
                    Event::Paste(text)
                        if let Some(brief) =
                            controls.setup.as_mut().and_then(|s| s.editing.as_mut()) =>
                    {
                        brief.push_str(&text.replace("\r\n", "\n").replace('\r', "\n"));
                    }
                    Event::Paste(text) if let Some(panel) = &mut controls.context => {
                        if panel.detail.is_none() {
                            panel.status = match panel.preview.attach_excerpt(&text) {
                                Ok(()) => {
                                    controls.configuration.row =
                                        (panel.preview.choices.len() - 1) as u16;
                                    "Excerpt excluded / Space to include".into()
                                }
                                Err(e) => e.into(),
                            };
                        }
                    }
                    Event::Paste(text)
                        if controls.inbox_label == "Repositories" && !controls.overlay() =>
                    {
                        controls.picker.append(&mut app, &text);
                    }
                    Event::Paste(text) if controls.argument.is_some() => {
                        if let Some(query) = &mut controls.prompt {
                            query.extend(text.chars().filter(|ch| !ch.is_control()));
                        }
                    }
                    Event::Key(key)
                        if (controls.local.groups.is_some() || controls.local.editor.is_some())
                            && key.kind != KeyEventKind::Release
                            && controls.modal_palette(&app, key) =>
                    {
                        let _ = controls.invoke(&mut app, controls::Command::Palette);
                    }
                    Event::Key(key)
                        if controls.local.groups.is_some() && key.kind != KeyEventKind::Release =>
                    {
                        controls.group_key(&app, key.code)
                    }
                    Event::Paste(text) if controls.local.editor.is_some() => {
                        controls.local.editor.as_mut().unwrap().paste(&text)
                    }
                    Event::Key(key)
                        if controls.local.editor.is_some() && key.kind != KeyEventKind::Release =>
                    {
                        if matches!(key.code, event::KeyCode::Char('n' | 'b'))
                            && key.modifiers.contains(event::KeyModifiers::CONTROL)
                        {
                            controls.flush_editor(true);
                            if !controls.local.failed {
                                controls.submitted = Some(
                                    if key.code == event::KeyCode::Char('n') {
                                        "tab next"
                                    } else {
                                        "tab previous"
                                    }
                                    .into(),
                                )
                            }
                        } else if !controls.local.editor.as_ref().unwrap().preview
                            && key.code == event::KeyCode::Char('e')
                            && key.modifiers.contains(event::KeyModifiers::CONTROL)
                        {
                            controls.flush_editor(true);
                            if controls.local.failed {
                                continue 'frames;
                            }
                            let mut argv = controls
                                .resolved
                                .as_ref()
                                .map(|s| s.workspace.draft_editor.clone())
                                .unwrap_or_default();
                            if argv.is_empty() {
                                argv = std::env::var("VISUAL")
                                    .or_else(|_| std::env::var("EDITOR"))
                                    .unwrap_or_default()
                                    .split_whitespace()
                                    .map(str::to_owned)
                                    .collect()
                            }
                            let original =
                                controls.local.editor.as_ref().unwrap().item.text.clone();
                            execute!(
                                io::stdout(),
                                event::DisableMouseCapture,
                                event::DisableBracketedPaste,
                                LeaveAlternateScreen,
                                Show
                            )?;
                            terminal::disable_raw_mode()?;
                            let result =
                                rednib_infra::compose::while_editing(&argv, &original, || {
                                    controls.heartbeat()
                                });
                            terminal::enable_raw_mode()?;
                            execute!(
                                io::stdout(),
                                EnterAlternateScreen,
                                event::EnableBracketedPaste
                            )?;
                            captured = false;
                            // A fresh full-screen buffer avoids a terminal cursor query over SSH.
                            term = Terminal::new(CrosstermBackend::new(io::stdout()))?;
                            let e = controls.local.editor.as_mut().unwrap();
                            match result {
                                Ok(text) if text != e.item.text => e.replace(&text),
                                Ok(_) => (),
                                Err(_) => {
                                    controls.notice = "Editor failed / original retained".into()
                                }
                            }
                        } else {
                            controls.edit_key(key)
                        }
                    }
                    Event::Mouse(event) if captured => {
                        if term.size()? != term.get_frame().area().as_size() {
                            pointer = mouse::Pointer::default();
                            continue 'frames;
                        }
                        if pointer
                            .handle(event, &hits, &mut controls, &mut app)
                            .is_break()
                        {
                            return Ok(());
                        }
                    }
                    Event::Key(key) if key.kind != KeyEventKind::Release => {
                        if controls.prompt.is_some()
                            || controls.inspect
                            || (controls.inbox_label == "Repositories"
                                && controls.picker.searching
                                && controls.dialog.is_none()
                                && matches!(
                                    key.code,
                                    event::KeyCode::Esc | event::KeyCode::Char('w')
                                ))
                        {
                            let _ = controls.key(&mut app, key);
                            continue 'frames;
                        }
                        if controls.dialog.is_none()
                            && !controls.inspect
                            && options.args != ["--demo"]
                            && !offline
                            && key.code == event::KeyCode::Char('w')
                            && let Some(s) = &controls.resolved
                            && s.settings.workspaces.len() > 1
                        {
                            let names: Vec<_> = s.settings.workspaces.keys().cloned().collect();
                            let current = names.iter().position(|k| *k == s.label).unwrap_or(0);
                            if !controls.save_position(&app) {
                                continue 'frames;
                            }
                            options.workspace = Some(names[(current + 1) % names.len()].clone());
                            options.args.clear();
                            continue 'workspace;
                        }
                        if controls.dialog.is_none()
                            && let Some(l) = &mut live
                            && key.code == event::KeyCode::Esc
                            && app.state.review.is_none()
                            && controls.inbox_back.is_none()
                        {
                            l.cancel(&mut controls);
                        }
                        pointer = mouse::Pointer::default();
                        if controls.key(&mut app, key).is_break() {
                            return Ok(());
                        }
                    }
                    Event::Resize(..) => pointer = mouse::Pointer::default(),
                    _ => (),
                }
                let Some(key) = controls.modal_key.take() else {
                    break;
                };
                event = Event::Key(key);
            }
        }
    }
}

#[test]
fn quit_with_active_review() {
    if std::env::var_os("REDNIB_EXIT_TEST").is_some() {
        main().unwrap();
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let status = std::process::Command::new("python3")
        .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../../checks"))
        .args([
            "-c",
            "import sys, terminal; terminal.exit_test_process(*sys.argv[1:]); terminal.first_use(*sys.argv[1:],harness=True)",
        ])
        .arg(std::env::current_exe().unwrap())
        .arg(home.path())
        .status()
        .unwrap();
    assert!(status.success());
}
#[test]
#[ignore = "run inside checks/terminal.py with a disposable PTY"]
fn failed_draw() {
    let err = run(|_, _, _, _| Err(io::Error::other("render failed"))).unwrap_err();
    assert_eq!(err.to_string(), "render failed");
}
#[test]
#[ignore = "PTY with a loopback recording service"]
fn manual_review() {
    assert!(std::env::var_os("REDNIB_TEST_PORT").is_some());
    run(|term, app, c, hits| {
        term.draw(|f| ui::draw(f, app, c, hits))?;
        Ok(())
    })
    .unwrap()
}
