use super::*;
use KeyCode::*;
use std::{
    fs,
    io::{BufRead, BufReader},
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

fn until(mut ready: impl FnMut() -> bool) {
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
const CONFIG: &str = "[review]\nmodel='openai/fixture'\n";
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
        let mut cmd = Command::new(std::env::current_exe().unwrap());
        cmd.env_clear()
            .env("HOME", dir.path())
            .env("PATH", dir.path())
            .env("REDNIB_FAKE_CHILD", "1")
            .env("REDNIB_OPENCODE", "1");
        cmd.envs(std::env::vars_os().filter(|(k, _)| k == "LLVM_PROFILE_FILE"));
        let status = cmd
            .args([
                "--exact",
                "findings::installed_tests::installed_controls",
                "--nocapture",
            ])
            .status()
            .unwrap();
        drop(server.stdin.take());
        assert!(server.wait().unwrap().success());
        assert!(status.success());
        return;
    }
    let root = std::path::PathBuf::from(std::env::var_os("HOME").unwrap());
    let mode = |name: &str| fs::write(root.join("mode"), name).unwrap();
    mode("valid");
    assert!(crate::installed_enabled(false) && !crate::installed_enabled(true));
    let mut app = App::load(&Demo);
    let mut c = Controls::default();
    c.findings.installed = true;
    c.questions.installed = true;
    c.prepare_agent(&app);
    assert!(c.notice.contains("pinned"));
    app.changes[0] = Demo::pinned(&app.changes[0]).unwrap();
    let _ = app.dispatch(rednib_core::Action::Open);
    let file = root.join("config.toml");
    c.config = Some(file.clone());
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
    c.findings.overview = true;
    assert!(draw(&mut c, &app).contains("OpenCode review"));
    c.findings.overview = false;
    c.findings_key(&app, Char('a'));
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
    check_summary(&mut c, &root);
    check_recovery(&mut c, &app, &root);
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
    let before = requests();
    launch(c, "backoff");
    until(|| requests() > before);
    let start = Instant::now();
    c.queue_action(app, QueueAction::CancelAll);
    assert!(start.elapsed() < Duration::from_millis(100));
    until(|| root.join("disconnected").exists());
    launch(c, "backoff");
    until(|| requests() == before + 2);
    restore(c);
    assert!(!c.findings.running());
    assert_eq!(c.findings.runs[0].report.status, Status::Incomplete);
    c.queue_action(app, QueueAction::Discard);
    assert!(c.local.active.as_ref().unwrap().work.agent_report.is_none());
    assert_eq!(requests(), before + 2);
}
