use super::*;
use KeyCode::*;
use std::{
    fs,
    io::{BufRead, BufReader},
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

pub(super) fn until(mut ready: impl FnMut() -> bool) {
    let start = Instant::now();
    while !ready() {
        assert!(start.elapsed() < Duration::from_secs(6));
        std::thread::sleep(Duration::from_millis(5));
    }
}
fn draw(c: &mut Controls, app: &App) -> String {
    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(120, 36)).unwrap();
    terminal
        .draw(|f| crate::ui::draw(f, app, c, &mut crate::mouse::Hits::default()))
        .unwrap();
    terminal
        .backend()
        .buffer()
        .content
        .iter()
        .map(|cell| cell.symbol())
        .collect()
}
const CONFIG: &str = "[review]\nagent='opencode'\nmodel='openai/fixture'\n";
#[test]
fn installed_controls() {
    // Give the adapter a disposable service registration and CLI. The child
    // process never inherits a real sign-in, proxy or user configuration.
    if std::env::var_os("REDNIB_FAKE_CHILD").is_none() {
        let dir = tempfile::tempdir().unwrap();
        let mut server = Command::new("python3")
            .arg("../../checks/fake_opencode.py")
            .env("HOME", dir.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut line = String::new();
        BufReader::new(server.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        assert_eq!(line, "ready\n");
        let mut github=Command::new("python3").current_dir("../../checks")
            .args(["-c","from publication import recording_host\nwith recording_host('agent-stack') as host:\n print(host.server_port,flush=True)\n import sys; sys.stdin.read()\n assert not host.writes"])
            .stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        let mut port = String::new();
        BufReader::new(github.stdout.take().unwrap())
            .read_line(&mut port)
            .unwrap();
        let mut cmd = Command::new(std::env::current_exe().unwrap());
        cmd.env_clear()
            .env("HOME", dir.path())
            .env("PATH", dir.path())
            .env("REDNIB_FAKE_CHILD", "1")
            .env("REDNIB_TEST_PORT", port.trim());
        cmd.envs(
            std::env::vars_os()
                .filter(|(k, _)| k == "LLVM_PROFILE_FILE" || k == "REDNIB_CANCEL_BUDGET"),
        );
        let status = cmd
            .args([
                "--exact",
                "findings::installed_tests::installed_controls",
                "--nocapture",
            ])
            .status()
            .unwrap();
        drop(server.stdin.take());
        drop(github.stdin.take());
        assert!(github.wait().unwrap().success());
        assert!(server.wait().unwrap().success());
        assert!(status.success());
        return;
    }
    let root = std::path::PathBuf::from(std::env::var_os("HOME").unwrap());
    let mode = |name: &str| fs::write(root.join("mode"), name).unwrap();
    mode("valid");
    let mut app = App::load(&Demo);
    let mut c = Controls::default();
    let file = root.join("config.toml");
    c.config = Some(file.clone());
    fs::write(&file, CONFIG).unwrap();
    c.reload();
    crate::configure_assistance(&mut c);
    assert!(c.findings.installed && c.questions.installed);
    c.prepare_agent(&app);
    assert!(c.notice.contains("pinned"));
    app.changes[0] = Demo::pinned(&app.changes[0]).unwrap();
    let _ = app.dispatch(rednib_core::Action::Open);
    fs::write(&file, "[review]\nmodel='openai/fixture'").unwrap();
    c.reload();
    c.prepare_agent(&app);
    assert!(c.notice.contains("review.model"), "{}", c.notice);
    fs::write(&file, CONFIG).unwrap();
    c.reload();
    for (state, expected) in [("expired", "OAuth connection"), ("valid", "no tools")] {
        mode(state);
        let _ = c.invoke(&mut app, crate::controls::Command::Readiness);
        until(|| c.readiness_poll());
        assert!(c.readiness.take().unwrap().contains(expected));
        c.inspect = false;
    }
    check_blockers(&mut c, &mut app, &file);
    c.prepare_agent(&app);
    assert!(draw(&mut c, &app).contains("Start OpenCode"));
    assert!(!root.join("requests").exists());
    c.findings_key(&app, Enter);
    until(|| {
        c.poll_findings(&app);
        !c.findings.running()
    });
    c.show_findings(&app);
    let screen = draw(&mut c, &app);
    assert!(screen.contains("Possible panic"));
    let tab = |c: &Controls| {
        let s = c.local.active.as_ref().unwrap();
        c.local
            .db
            .as_ref()
            .unwrap()
            .tabs(Some(s.id), None)
            .unwrap()
            .into_iter()
            .find(|(id, _)| *id == s.id)
            .unwrap()
            .1
    };
    assert!(tab(&c).contains("1 to assess") && !tab(&c).contains("Possible panic"));
    c.findings.overview = true;
    assert!(draw(&mut c, &app).contains("OpenCode review"));
    c.findings.overview = false;
    c.findings_key(&app, Char('a'));
    assert!(!tab(&c).contains("to assess"));
    c.findings_key(&app, Char('w'));
    let later = || Instant::now() + Duration::from_secs(1);
    until(|| c.findings.wording.poll(later()));
    assert!(draw(&mut c, &app).contains("checked lookup"));
    mode("429");
    c.findings_key(&app, Char('r'));
    until(|| c.findings.wording.poll(later()));
    assert!(draw(&mut c, &app).contains("quota"));
    mode("valid");
    c.findings_key(&app, Char('t'));
    until(|| c.findings.wording.poll(later()));
    assert!(c.local.active.as_ref().unwrap().work.items.is_empty());
    c.findings_key(&app, Enter);
    assert_eq!(c.local.active.as_ref().unwrap().work.items.len(), 1);
    c.findings_key(&app, Esc);
    check_questions(&mut c, &mut app, &root);
    check_skill(&mut c, &mut app, &root);
    check_summary(&mut c, &root);
    check_recovery(&mut c, &app, &root);
    check_inbox(&root);
    check_integration(&root);
}

fn check_integration(root: &Path) {
    use crate::controls::Command::{Integration, StackDiff};
    let mut c = Controls::default();
    let file = root.join("integration.toml");
    fs::write(&file, CONFIG).unwrap();
    fs::write(root.join("mode"), "valid").unwrap();
    c.config = Some(file.clone());
    c.reload();
    c.storage = Some("integration".into());
    c.connected_inbox = true;
    crate::configure_assistance(&mut c);
    let mut app = App::load(&Demo);
    let mut live = crate::live::Live::start(
        &mut app,
        &mut c,
        ["--github", "sam", "org/ui"].map(String::from).to_vec(),
    )
    .unwrap()
    .unwrap();
    until(|| {
        live.poll(&mut app, &mut c);
        app.changes.len() == 2
    });
    assert_eq!(
        c.binding(&app, crate::controls::Command::StackSubmission)
            .disabled(&app, &c),
        Some("Open a pinned stack member first")
    );
    let _ = app.dispatch(rednib_core::Action::Open);
    live.after_input(&mut app, &mut c);
    let i = app.state.index(&app.changes).unwrap();
    until(|| {
        live.poll(&mut app, &mut c);
        app.changes[i].comparison.is_some()
    });
    assert!(
        c.binding(&app, Integration)
            .disabled(&app, &c)
            .unwrap()
            .contains("Start")
    );
    c.local_action(
        &mut app.changes[i],
        app.state.review.as_mut().unwrap(),
        "start",
    )
    .unwrap();
    assert!(
        c.binding(&app, Integration)
            .disabled(&app, &c)
            .unwrap()
            .contains("combined")
    );
    let _ = c.invoke(&mut app, StackDiff);
    live.after_input(&mut app, &mut c);
    until(|| c.explorer.poll(&mut app).is_some());
    assert!(c.explorer.can_identify());
    assert!(
        c.binding(&app, crate::controls::Command::StackSubmission)
            .disabled(&app, &c)
            .is_some()
    );
    let requests = || fs::read_to_string(root.join("requests")).unwrap();
    c.explorer
        .access
        .as_mut()
        .unwrap()
        .policy
        .collapse
        .push("example.rs".into());
    let _ = c.invoke(&mut app, Integration);
    assert!(c.integration.is_none());
    c.explorer.access.as_mut().unwrap().policy.collapse.pop();
    let _ = c.invoke(&mut app, Integration);
    app.changes[i].title.push('!');
    let _ = c.key(&mut app, Enter.into());
    assert!(c.notice.contains("inspect again"));
    app.changes[i].title.pop();
    let _ = c.invoke(&mut app, Integration);
    c.explorer.stack_changed = true;
    assert!(c.poll_integration());
    c.explorer.stack_changed = false;
    let _ = c.invoke(&mut app, Integration);
    c.local.active.as_mut().unwrap().work.paused = true;
    let _ = c.key(&mut app, Enter.into());
    assert!(c.notice.contains("before launch"), "{}", c.notice);
    c.local.active.as_mut().unwrap().work.paused = false;
    let previous = requests();
    super::integration::check_failures(&mut c, &mut app);
    assert_eq!(previous, requests());
    fs::write(root.join("mode"), "backoff").unwrap();
    let _ = c.invoke(&mut app, Integration);
    let _ = c.key(&mut app, Char('r').into());
    let pending = requests();
    let _ = c.key(&mut app, Enter.into());
    until(|| requests() != pending);
    let _ = c.key(&mut app, Esc.into());
    let _ = c.invoke(&mut app, Integration);
    assert!(
        c.integration
            .as_ref()
            .unwrap()
            .text()
            .contains("Incomplete")
    );
    let _ = c.key(&mut app, Char('r').into());
    fs::write(root.join("mode"), "valid").unwrap();
    let before = requests();
    assert!(
        draw(&mut c, &app).contains("Enter Start one combined"),
        "{}",
        c.notice
    );
    let text = c.integration.as_ref().unwrap().text();
    assert!(text.contains("#9 ") && text.contains("#10 ") && text.contains("example.rs"));
    let _ = c.key(&mut app, Esc.into());
    assert_eq!(before, requests());
    let _ = c.invoke(&mut app, Integration);
    let _ = c.key(&mut app, Char('r').into());
    fs::write(&file, "[review]\nmodel='openai/other'").unwrap();
    let _ = c.key(&mut app, Enter.into());
    assert!(c.integration.is_none());
    assert_eq!(before, requests());
    fs::write(&file, CONFIG).unwrap();
    let _ = c.invoke(&mut app, Integration);
    let _ = c.key(&mut app, Char('r').into());
    let _ = c.key(&mut app, Enter.into());
    assert!(c.integration.is_some(), "{}", c.notice);
    until(|| {
        c.poll_findings(&app);
        let text = c.integration.as_ref().unwrap().text();
        text.contains("Total: 1")
    });
    let after = requests();
    assert!(after[before.len()..].contains("Review interactions across"));
    assert!(c.local.active.as_ref().unwrap().work.agent_report.is_none());
    let _ = c.key(&mut app, Esc.into());
    let _ = c.invoke(&mut app, Integration);
    assert!(draw(&mut c, &app).contains("Cross-PR findings"));
    for key in [Left, Right, Char('r')] {
        let _ = c.key(&mut app, key.into());
    }
    assert!(c.integration.as_ref().unwrap().text().contains("Replaces"));
    let _ = c.key(&mut app, Esc.into());
    let _ = c.invoke(&mut app, Integration);
    let _ = c.key(&mut app, Char('n').into());
    let item = &c.local.editor.as_ref().unwrap().item;
    assert!(item.stack_note() && !item.text.is_empty());
    assert_eq!(requests(), after);
    c.edit_key(crossterm::event::KeyEvent::new(
        Char('s'),
        crossterm::event::KeyModifiers::CONTROL,
    ));
    let _ = c.invoke(&mut app, crate::controls::Command::StackSubmission);
    live.after_input(&mut app, &mut c);
    assert!(c.board.visible && c.board.preview, "{}", c.notice);
    c.board_key(F(8));
    assert!(c.notice.contains("Wait for current stack"));
    until(|| {
        c.board_poll();
        c.board.fresh && c.board_text("").contains("No local review")
    });
    let text = c.board_text("");
    assert!(
        text.contains("F8 only confirms #9") && text.contains("#10  No local review"),
        "{text}"
    );
    assert!(!text.contains("Possible panic"));
    c.explorer.stack_changed = true;
    c.board_key(F(8));
    assert!(!c.sending());
    c.board_key(Esc);
    assert!(!c.board.visible);
    c.board.load_stack(
        "\0".into(),
        "github:7".into(),
        vec![Default::default()],
        "Stack".into(),
        false,
    );
    until(|| c.board_poll());
    assert!(c.board_text("").contains("Local status unavailable"));
}

fn check_inbox(root: &Path) {
    let mut c = Controls::default();
    c.config = Some(root.join("batch.toml"));
    let config = format!("max_reviews=1\n{CONFIG}");
    fs::write(c.config.as_ref().unwrap(), &config).unwrap();
    fs::write(root.join("mode"), "valid").unwrap();
    c.reload();
    c.storage = Some("batch".into());
    c.connected_inbox = true;
    crate::configure_assistance(&mut c);
    let mut app = App::load(&Demo);
    let mut live = crate::live::Live::start(
        &mut app,
        &mut c,
        ["--github", "sam", "org/ui"].map(String::from).to_vec(),
    )
    .unwrap()
    .unwrap();
    until(|| {
        live.poll(&mut app, &mut c);
        app.changes.len() == 2
    });
    c.gitlab = true;
    assert_eq!(
        c.binding(&app, crate::controls::Command::StartAgent)
            .disabled(&app, &c),
        Some("Open a GitLab diff first")
    );
    c.gitlab = false;
    super::inbox::check_failures(&mut c, &app);
    let stack = |c: &mut Controls, app: &mut App, live: &mut crate::live::Live| {
        let _ = c.invoke(app, crate::controls::Command::StackAgent);
        live.action(&c.submitted.take().unwrap(), app, c);
        until(|| c.poll_inbox());
    };
    let prior = fs::read_to_string(root.join("requests")).unwrap();
    let i = app.state.index(&app.changes).unwrap();
    let original = app.changes[i].inbox_row.take();
    live.action("prepare stack agent", &mut app, &mut c);
    assert!(c.notice.contains("Refresh the stack"));
    app.changes[i].inbox_row = original;
    stack(&mut c, &mut app, &mut live);
    assert!(draw(&mut c, &app).contains("Stack context: every review"));
    c.findings_key(&app, Esc);
    assert_eq!(fs::read_to_string(root.join("requests")).unwrap(), prior);
    let prepare = |c: &mut Controls, app: &mut App, live: &mut crate::live::Live| {
        c.prepare_agent(app);
        let action = c.submitted.take().unwrap();
        live.action(&action, app, c);
        until(|| c.poll_inbox());
    };
    prepare(&mut c, &mut app, &mut live);
    assert_eq!(c.findings.eligible(), 1);
    c.findings_key(&app, Esc);
    c.findings.marks.insert(("hidden".into(), 1));
    live.action("prepare agent inbox", &mut app, &mut c);
    assert!(c.notice.contains("hidden"));
    c.findings.marks.clear();
    c.findings.toggle(&app.changes[0]);
    assert!(draw(&mut c, &app).contains("[ ]"));
    c.findings.marks.clear();
    for row in &app.changes {
        c.findings.toggle(row)
    }
    assert!(draw(&mut c, &app).contains("[x]"));
    prepare(&mut c, &mut app, &mut live);
    assert!(draw(&mut c, &app).contains("2 eligible"));
    c.findings_key(&app, Char('p'));
    assert!(draw(&mut c, &app).contains("Start paused"));
    c.findings_key(&app, Enter);
    assert_eq!(c.findings.queued.len(), 2);
    c.queue_action(&app, QueueAction::Resume);
    assert_eq!(c.findings.active_count(), 1);
    c.save_installed();
    assert_eq!(c.findings.background.len(), 1);
    let mut narrow = ratatui::Terminal::new(ratatui::backend::TestBackend::new(58, 36)).unwrap();
    narrow
        .draw(|f| crate::ui::draw(f, &app, &mut c, &mut crate::mouse::Hits::default()))
        .unwrap();
    assert!(
        narrow
            .backend()
            .buffer()
            .content
            .iter()
            .map(|v| v.symbol())
            .collect::<String>()
            .contains("Queued")
    );
    assert!(draw(&mut c, &app).contains("Queued"));
    until(|| {
        c.poll_findings(&app);
        !c.findings.running()
    });
    assert_eq!(draw(&mut c, &app).matches("1 finding").count(), 2);
    stack(&mut c, &mut app, &mut live);
    c.findings_key(&app, Enter);
    until(|| {
        c.poll_findings(&app);
        !c.findings.running()
    });
    let requests = fs::read_to_string(root.join("requests")).unwrap();
    let peers: Vec<_> = requests
        .lines()
        .filter(|line| line.contains("Stack context only / #"))
        .collect();
    assert_eq!(peers.len(), 2);
    assert!(peers.iter().any(|line| line.contains("#9 @")
        && line.contains("SecondReview")
        && !line.contains("TestReview")));
    assert!(peers.iter().any(|line| line.contains("#10 @")
        && line.contains("TestReview")
        && !line.contains("SecondReview")));
    prepare(&mut c, &mut app, &mut live);
    assert!(draw(&mut c, &app).contains("replaces previous"));
    fs::write(c.config.as_ref().unwrap(), "[review]\nmodel='openai/other'").unwrap();
    c.findings_key(&app, Enter);
    assert!(c.notice.contains("Skipped"));
    fs::write(c.config.as_ref().unwrap(), config).unwrap();
    prepare(&mut c, &mut app, &mut live);
    c.findings_key(&app, Enter);
    c.findings.background[0].generation += 1;
    until(|| {
        c.poll_findings(&app);
        !c.findings.running()
    });
    assert!(c.notice.contains("superseded"));
    prepare(&mut c, &mut app, &mut live);
    let mut db = crate::local::journal("batch").unwrap();
    let id = db
        .unfinished(
            "github:7",
            &app.changes[app.state.index(&app.changes).unwrap()],
        )
        .unwrap()
        .unwrap();
    let mut s = db.claim(id, false).unwrap();
    db.update(&mut s, |w, _, _| {
        w.agent_report = None;
        Ok(())
    })
    .unwrap();
    c.findings_key(&app, Enter);
    assert!(c.notice.contains("changed before launch"));
    prepare(&mut c, &mut app, &mut live);
    db.update(&mut s, |w, _, _| {
        w.setup.review.depth = Some(Depth::Quick);
        Ok(())
    })
    .unwrap();
    c.findings_key(&app, Enter);
    assert!(c.notice.contains("settings changed"));
    prepare(&mut c, &mut app, &mut live);
    assert!(draw(&mut c, &app).contains("Open this local review"));
    assert_eq!(c.findings.eligible(), 0);
    c.findings_key(&app, Esc);
    let before = fs::read(root.join("requests")).unwrap();
    for change in &app.changes {
        c.findings.toggle(change);
    }
    prepare(&mut c, &mut app, &mut live);
    for width in [80, 120] {
        let mut term =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(width, 24)).unwrap();
        term.draw(|f| crate::ui::draw(f, &app, &mut c, &mut crate::mouse::Hits::default()))
            .unwrap();
        let text = term
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();
        assert!(
            text.contains("1 eligible · 1 skipped") && text.contains("Open this local review"),
            "{text}"
        );
    }
    c.findings_key(&app, Esc);
    c.findings.marks.clear();
    assert_eq!(before, fs::read(root.join("requests")).unwrap());
    stack(&mut c, &mut app, &mut live);
    assert_eq!(c.findings.eligible(), 0);
    assert!(draw(&mut c, &app).contains("Stack context unavailable"));
    c.findings_key(&app, Esc);
    drop(db);
    let i = app.state.index(&app.changes).unwrap();
    let metadata = app.changes[i].inbox_row.clone().unwrap();
    let _ = app.dispatch(rednib_core::Action::Open);
    live.after_input(&mut app, &mut c);
    until(|| {
        live.poll(&mut app, &mut c);
        app.state.review.is_some()
    });
    assert_eq!(c.local.active.as_ref().unwrap().id, id);
    assert_eq!(app.changes[i].inbox_row.as_ref(), Some(&metadata));
}

fn check_blockers(c: &mut Controls, app: &mut App, file: &Path) {
    c.prepare_agent(app);
    let view = app.state.review.take();
    c.findings_key(app, Enter);
    app.state.review = view;
    c.storage = Some("other".into());
    c.findings_key(app, Enter);
    assert!(!c.findings.running());
    c.storage = None;
    fs::write(file, format!("{CONFIG}[writing]\nstyle='missing.md'\n")).unwrap();
    assert!(c.writer_settings(&app.changes[0]).is_err());
    c.reload();
    assert!(c.writer_settings(&app.changes[0]).is_err());
    fs::write(file, CONFIG).unwrap();
    c.reload();
    c.prepare_agent(app);
    let changes = std::mem::take(&mut app.changes);
    c.findings_key(app, Char('a'));
    app.changes = changes;
    fs::write(file, "[").unwrap();
    c.findings_key(app, Char('w'));
    assert!(!c.findings.open);
    c.gitlab = true;
    fs::write(file, format!("{CONFIG}[workspace]\ngitlab='sam'\n")).unwrap();
    c.reload();
    assert!(c.installed_settings(&app.changes[0]).is_ok());
    for setting in [
        "gitlab='other'",
        "gitlab='sam'\ngitlab_token_env='OTHER_TOKEN'",
    ] {
        fs::write(file, format!("{CONFIG}[workspace]\n{setting}\n")).unwrap();
        assert_eq!(
            c.installed_settings(&app.changes[0]).unwrap_err(),
            "Workspace changed / reopen review"
        );
    }
    c.gitlab = false;
    fs::write(file, "[workspace]\nid='another'").unwrap();
    assert!(c.installed_settings(&app.changes[0]).is_err());
    c.resolved = None;
    assert!(c.installed_settings(&app.changes[0]).is_err());
    fs::write(file, CONFIG).unwrap();
    c.reload();
    c.open_context(app);
    let mut panel = c.context.take().unwrap();
    for choice in &mut panel.preview.choices {
        if choice.material.label.starts_with("Diff /") {
            choice.toggle().unwrap()
        }
    }
    c.local.approval = Some(panel.preview.approve().unwrap());
    c.prepare_agent(app);
    assert!(c.notice.contains("patches only"));
}

fn check_questions(c: &mut Controls, app: &mut App, root: &Path) {
    use rednib_core::annotation::Destination;
    let s = c.local.active.as_mut().unwrap();
    let mut item = s.work.items[0].clone();
    item.destination = Destination::Instruction;
    item.text = "Check bounds".into();
    s.work.items.push(item);
    c.local.db.as_mut().unwrap().save(s).unwrap();
    c.questions.show("default", s);
    c.question_key(app, Down);
    assert!(c.questions.text().contains("no OS sandbox"));
    let later = || Instant::now() + Duration::from_secs(1);
    fs::write(root.join("config.toml"), "").unwrap();
    c.question_key(app, Enter);
    assert!(c.questions.text().contains("settings changed"));
    fs::write(root.join("config.toml"), CONFIG).unwrap();
    fs::write(root.join("mode"), "401").unwrap();
    c.question_key(app, Char('r'));
    until(|| c.questions.poll(later()));
    assert!(c.questions.text().contains("permissions"));
    fs::write(root.join("mode"), "valid").unwrap();
    c.question_key(app, Char('r'));
    until(|| c.questions.poll(later()));
    c.questions.save("default", &mut c.local).unwrap();
    for key in [Char('f'), Char('?'), Enter] {
        c.question_key(app, key)
    }
    until(|| c.questions.poll(later()));
    c.questions.save("default", &mut c.local).unwrap();
    assert_eq!(c.local.active.as_ref().unwrap().work.answers.len(), 2);
    let mut answer = c.local.active.as_ref().unwrap().work.answers[0].clone();
    fs::write(root.join("mode"), "renew").unwrap();
    let settings = c.installed_settings(&app.changes[0]).unwrap();
    let requests = [false, true].map(|independent| {
        answer.independent = independent;
        rednib_infra::managed::installed::Reply::question(settings.clone(), &answer, None)
    });
    for reply in requests {
        until(|| reply.poll().is_some_and(|result| result.is_ok()));
    }
    assert!(root.join("renewal").is_file());
    answer.question.original.path = ".env".into();
    let reply =
        rednib_infra::managed::installed::Reply::question(Default::default(), &answer, None);
    until(|| reply.poll() == Some(Err("Excluded question source")));
    c.question_key(app, Esc);
}

fn check_skill(c: &mut Controls, app: &mut App, root: &Path) {
    use crate::controls::Command;
    use crossterm::event::{KeyEvent, KeyModifiers};
    let send = KeyEvent::new(Char('g'), KeyModifiers::CONTROL);
    let file = root.join("config.toml");
    fs::write(&file, "").unwrap();
    let _ = c.invoke(app, Command::AnalyzeSkills);
    assert!(c.skills.is_none());
    fs::write(&file, CONFIG).unwrap();
    let prior = fs::read(root.join("requests")).unwrap();
    let saved = c.local.active.as_ref().unwrap().work.clone();
    let work = &mut c.local.active.as_mut().unwrap().work;
    work.answers.clear();
    work.items.truncate(1);
    work.items[0].original.path = ".env".into();
    c.analyze_skills();
    assert!(draw(c, app).contains("Save a comment"));
    c.skill_key(Char('r').into());
    assert!(draw(c, app).contains("No other reviews"));
    c.skill_key(Esc.into());
    c.local.active.as_mut().unwrap().work = saved;
    let db = c.local.db.take();
    c.storage = Some("\0".into());
    c.analyze_skills();
    assert!(c.skills.is_none());
    c.storage = None;
    c.local.db = db;
    let owner = c.reviewer().unwrap();
    let original = c.local.active.as_ref().unwrap();
    let mut other = original.source.clone();
    other.id += 10000;
    let mut note = original.work.items[0].clone();
    note.destination = rednib_core::annotation::Destination::Note;
    note.text = "Check indexing on empty input".into();
    let db = c.local.db.as_mut().unwrap();
    let mut second = db.start(&owner, &other, &Default::default()).unwrap();
    second.work.items.push(note.clone());
    note.text = "Never include this note".into();
    second.work.items.push(note);
    db.save(&mut second).unwrap();
    db.start("gitlab:999", &other, &Default::default()).unwrap();
    let _ = c.invoke(app, Command::AnalyzeSkills);
    assert!(draw(c, app).contains("0 selected"));
    for key in [Enter, PageDown, PageUp, Down, Up, Down, Char(' '), Enter] {
        c.skill_key(key.into());
    }
    assert!(draw(c, app).contains("Questions alone"));
    for key in [Char('r'), Char(' '), Char('r'), Char('w'), Enter, Enter] {
        c.skill_key(key.into());
    }
    let screen = draw(c, app);
    assert!(
        screen.contains("Workspace")
            && screen.contains("Check indexing on empty input")
            && !screen.contains("Never include this note"),
        "{screen}"
    );
    assert!(
        screen.contains("Check bounds") && screen.contains("Send to agent"),
        "{screen}"
    );
    fs::write(&file, "").unwrap();
    c.skill_key(send);
    assert!(draw(c, app).contains("reopen analysis"));
    assert_eq!(fs::read(root.join("requests")).unwrap(), prior);
    fs::write(file, CONFIG).unwrap();
    c.skill_key(Esc.into());
    c.skill_key(Enter.into());
    fs::write(root.join("mode"), "429").unwrap();
    c.skill_key(send);
    c.skill_key(Down.into());
    assert!(draw(c, app).contains("Analyzing selected"));
    until(|| c.poll_skill());
    assert!(draw(c, app).contains("quota"));
    fs::write(root.join("mode"), "valid").unwrap();
    c.skill_key(send);
    until(|| c.poll_skill());
    let screen = draw(c, app);
    assert!(
        screen.contains("Check bounds before indexing.") && screen.contains("Pending"),
        "{screen}"
    );
    assert!(!c.poll_skill());
    let (_, list) = c
        .local
        .db
        .as_ref()
        .unwrap()
        .recommendations(&owner)
        .unwrap();
    assert_eq!(
        list.items()[0].reviews,
        [c.local.active.as_ref().unwrap().id, second.id]
    );
    assert!(list.items()[0].repository.is_none());
    c.skill_key(Esc.into());
    c.analyze_skills();
    for key in [Down, Char(' '), Char('r'), Char(' '), Enter] {
        c.skill_key(key.into());
    }
    c.skill_key(send);
    let db = c.local.db.as_mut().unwrap();
    second = db.claim(second.id, false).unwrap();
    db.save(&mut second).unwrap();
    db.claim(c.local.active.as_ref().unwrap().id, false)
        .unwrap();
    until(|| c.poll_skill());
    assert!(draw(c, app).contains("Sources changed"));
    c.skill_key(send);
    assert!(draw(c, app).contains("reopen analysis"));
    c.skill_key(Esc.into());
    c.skill_key(Esc.into());
    assert!(c.skills.is_none());
    check_personal_guidance(c, app, root);
}

fn check_personal_guidance(c: &mut Controls, app: &mut App, root: &Path) {
    use crossterm::event::{KeyEvent, KeyModifiers};
    let confirm = KeyEvent::new(Char('s'), KeyModifiers::CONTROL);
    c.open_skills();
    let press = |c: &mut Controls, k: KeyCode| c.skill_key(k.into());
    press(c, Char('p'));
    assert!(draw(c, app).contains("Approve the recommendation first"));
    press(c, Char('a'));
    assert!(draw(c, app).contains("Approved · not applied"));
    let path = root.join(".config/opencode/skills/personal/SKILL.md");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, "Keep existing guidance.").unwrap();
    press(c, Char('l'));
    press(c, Down);
    c.skills.as_mut().unwrap().paste("../blocked");
    press(c, Char('z'));
    press(c, Enter);
    assert!(draw(c, app).contains("instruction-only"));
    press(c, Backspace);
    c.skills.as_mut().unwrap().paste("personal");
    assert!(draw(c, app).contains("personal"));
    press(c, Enter);
    assert!(draw(c, app).contains("file stays unchanged"));
    c.skills.as_mut().unwrap().paste("ignored");
    fs::write(&path, "Updated elsewhere.").unwrap();
    c.skill_key(confirm);
    assert!(draw(c, app).contains("Personal skill changed"));
    press(c, Char('l'));
    press(c, Esc);
    press(c, Char('p'));
    let preview = draw(c, app);
    assert!(preview.contains("RedNib review skill") && !preview.contains("Bounds feedback."));
    for key in [PageDown, PageUp, Enter, Esc, Char('p')] {
        press(c, key);
    }
    c.skill_key(confirm);
    press(c, Char('r'));
    assert!(draw(c, app).contains("Applied"));
    press(c, Esc);
    c.prepare_agent(app);
    assert!(draw(c, app).contains("Personal guidance: Check bounds before indexing."));
    c.findings_key(app, Enter);
    until(|| {
        c.poll_findings(app);
        !c.findings.running()
    });
    let requests = fs::read_to_string(root.join("requests")).unwrap();
    let last = requests.lines().last().unwrap();
    assert!(
        last.contains("Check bounds before indexing.")
            && !last.contains("Bounds feedback.")
            && !last.contains("Check indexing on empty input"),
        "{last}"
    );
    c.open_skills();
    press(c, Char('x'));
    c.skill_key(confirm);
    assert!(draw(c, app).contains("Disabled"));
    press(c, Char('u'));
    assert!(draw(c, app).contains("Keep the recommendation"));
    c.skill_key(confirm);
    press(c, Char('u'));
    assert!(draw(c, app).contains("No applied guidance"));
    press(c, Esc);
    assert!(
        c.review_settings(&app.changes[0])
            .unwrap()
            .personal
            .is_empty()
    );
    assert_eq!(fs::read_to_string(path).unwrap(), "Updated elsewhere.");
}

fn check_summary(c: &mut Controls, root: &Path) {
    let s = c.local.active.as_mut().unwrap();
    s.work.selection.verdict = Some(rednib_core::publication::Verdict::Comment);
    c.open_summary();
    let later = || Instant::now() + Duration::from_secs(1);
    let saved = c.local.active.take();
    c.summary_key(Char('g').into());
    c.local.active = saved;
    fs::write(root.join("config.toml"), "").unwrap();
    c.summary_key(Char('g').into());
    assert!(
        c.summary
            .as_ref()
            .unwrap()
            .text()
            .contains("settings changed")
    );
    fs::write(root.join("config.toml"), CONFIG).unwrap();
    c.summary.as_mut().unwrap().paste(&"x".repeat(512 * 1024));
    c.summary_key(Char('g').into());
    until(|| c.poll_summary(later()));
    assert!(c.summary.as_ref().unwrap().text().contains("512 KiB"));
    c.summary_key(Char('x').into());
    for (mode, text) in [
        ("large", "too large"),
        ("503", "unknown"),
        ("empty", "Invalid"),
        ("valid", "checked lookup"),
    ] {
        fs::write(root.join("mode"), mode).unwrap();
        c.summary_key(Char('g').into());
        until(|| c.poll_summary(later()));
        assert!(c.summary.as_ref().unwrap().text().contains(text));
    }
    c.summary_key(Esc.into());
}

fn check_recovery(c: &mut Controls, app: &App, root: &Path) {
    let requests = || {
        fs::read_to_string(root.join("requests"))
            .unwrap()
            .lines()
            .count()
    };
    let launch = |c: &mut Controls, mode: &str| {
        fs::write(root.join("mode"), mode).unwrap();
        c.prepare_agent(app);
        c.findings_key(app, Enter);
        assert!(c.findings.running(), "{}", c.notice);
    };
    let finish = |c: &mut Controls| {
        until(|| {
            c.poll_findings(app);
            !c.findings.running()
        })
    };
    let restore = |c: &mut Controls| {
        c.findings = Panel::default();
        c.findings.installed = true;
        let id = c.local.active.as_ref().unwrap().id;
        c.local.active = Some(c.local.db.as_ref().unwrap().load(id).unwrap());
        c.restore_decisions();
    };
    restore(c);
    assert_eq!(c.findings.runs[0].report.status, Status::Complete);
    let db = c.local.db.take();
    c.prepare_agent(app);
    c.findings_key(app, Enter);
    assert!(!c.findings.running());
    c.local.db = db;
    c.prepare_agent(app);
    c.local.active.as_mut().unwrap().source.id += 1;
    c.findings_key(app, Enter);
    assert!(c.notice.contains("matching"));
    restore(c);
    c.prepare_agent(app);
    let s = c.local.active.as_mut().unwrap();
    let mut peer = s.clone();
    c.local
        .db
        .as_mut()
        .unwrap()
        .update(&mut peer, |w, _, _| {
            w.agent_report = None;
            Ok(())
        })
        .unwrap();
    c.findings_key(app, Enter);
    assert!(c.notice.contains("changed"));
    restore(c);
    launch(c, "valid");
    c.findings.active_run.as_mut().unwrap().1 += 1;
    finish(c);
    assert!(c.notice.contains("superseded"));
    restore(c);
    let db = c.local.db.take();
    c.queue_action(app, QueueAction::Discard);
    c.findings.active_run = Some((peer.id, 0));
    c.save_installed();
    c.findings.active_run = None;
    c.local.db = db;
    c.local
        .db
        .as_mut()
        .unwrap()
        .update(&mut peer, |w, _, _| {
            w.agent_report = None;
            Ok(())
        })
        .unwrap();
    c.queue_action(app, QueueAction::Discard);
    assert!(c.notice.contains("changed"));
    restore(c);
    let prior = requests();
    for mode in ["expired", "duplicate", "restart"] {
        launch(c, mode);
        finish(c);
        assert_eq!(c.findings.runs[0].report.status, Status::Incomplete);
    }
    assert_eq!(requests(), prior);
    launch(c, "partial");
    finish(c);
    restore(c);
    assert_eq!(c.findings.runs[0].report.findings.len(), 1);
    assert_eq!(c.findings.runs[0].report.status, Status::Incomplete);
    launch(c, "signin");
    until(|| root.join("probing").exists());
    c.save_installed();
    c.queue_action(app, QueueAction::Cancel);
    assert!(!c.findings.running());
    let pid = fs::read_to_string(root.join("probing")).unwrap();
    until(|| !Path::new("/proc").join(pid.trim()).exists());
    let samples = cancellation_samples(std::env::var_os("REDNIB_CANCEL_BUDGET").is_some());
    let mut acknowledgement = Vec::new();
    let mut disconnect = Vec::new();
    for _ in 0..samples {
        let before = requests();
        launch(c, "backoff");
        until(|| requests() > before);
        let start = Instant::now();
        c.queue_action(app, QueueAction::CancelAll);
        acknowledgement.push(start.elapsed());
        assert!(!c.findings.running());
        until(|| root.join("disconnected").exists());
        disconnect.push(start.elapsed());
        fs::remove_file(root.join("disconnected")).unwrap();
        assert_eq!(requests(), before + 1);
    }
    for (label, values) in [
        ("acknowledgement", &mut acknowledgement),
        ("disconnect", &mut disconnect),
    ] {
        values.sort_unstable();
        eprintln!(
            "{label} n={samples} median={:?} p95={:?} max={:?}",
            (values[(samples - 1) / 2] + values[samples / 2]) / 2,
            values[(95 * samples).div_ceil(100) - 1],
            values[samples - 1]
        );
    }
    assert!(acknowledgement[samples - 1] < Duration::from_millis(100));
    let before = requests();
    launch(c, "backoff");
    until(|| requests() == before + 1);
    restore(c);
    assert!(!c.findings.running());
    assert_eq!(c.findings.runs[0].report.status, Status::Incomplete);
    c.queue_action(app, QueueAction::Discard);
    assert!(c.local.active.as_ref().unwrap().work.agent_report.is_none());
    assert_eq!(requests(), before + 1);
}

fn cancellation_samples(benchmark: bool) -> usize {
    if benchmark { 100 } else { 1 }
}

#[test]
fn cancellation_distribution_is_opt_in() {
    assert_eq!(cancellation_samples(false), 1);
    assert_eq!(cancellation_samples(true), 100);
}
