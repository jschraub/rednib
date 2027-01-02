use super::*;
use rednib_core::inbox::Pull;
use rednib_infra::{
    github::{Failure, Github},
    managed::agents,
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc,
};

type Connect = Arc<dyn Fn() -> Result<Github, Failure> + Send + Sync>;
fn storage_error(e: std::io::Error) -> String {
    e.to_string()
}
pub(super) struct Target {
    stack: bool,
    change: Change,
    reviewer: String,
    previous: Option<i64>,
    verify: rednib_app::agents::Verify,
}
pub(super) struct Preparation {
    stack: Option<(rednib_infra::github::stacks::Stack, Connect)>,
    stop: Arc<AtomicBool>,
    result: mpsc::Receiver<Vec<Result<Target, String>>>,
}
impl Drop for Preparation {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}
pub(super) struct Run {
    id: i64,
    pub(super) generation: i64,
    project: String,
    proposal: u64,
}

fn unchanged(a: &Pull, b: &Pull) -> bool {
    a.id == b.id
        && a.repo_id == b.repo_id
        && a.number == b.number
        && a.repo == b.repo
        && a.revision == b.revision
        && a.target_revision == b.target_revision
        && a.target == b.target
        && a.title == b.title
        && a.body == b.body
        && b.outcome.is_none()
}

fn load(
    connect: Connect,
    pull: Pull,
    reviewer: String,
    stop: Arc<AtomicBool>,
) -> Result<Target, &'static str> {
    let mut api = connect().map_err(|e| e.advice())?;
    api.cancel_when(stop);
    let fresh = api.check_cached_pull(&pull).map_err(|e| e.advice())?;
    if !unchanged(&pull, &fresh) {
        return Err("PR changed or closed / refresh first");
    }
    let (diff, _) = api.open_comparison(&fresh).map_err(|e| e.advice())?;
    let mut change = fresh.row(crate::live::now());
    change.files = diff.files.iter().map(|p| p.diff()).collect();
    change.comparison = Some(diff);
    let verify = Box::new(move || {
        let latest = connect()
            .and_then(|api| api.check_cached_pull(&fresh))
            .map_err(|_| "Cannot verify GitHub PR / no inference requested")?;
        unchanged(&fresh, &latest)
            .then_some(())
            .ok_or("PR changed / no inference requested")
    });
    Ok(Target {
        stack: false,
        change,
        reviewer,
        verify,
        previous: None,
    })
}

fn attach_context(jobs: &mut [Job]) -> Result<(), &'static str> {
    let bytes: usize = jobs
        .iter()
        .flat_map(|j| {
            j.approval
                .patch_paths()
                .map(|p| j.approval.patch(p).unwrap().len() + p.len())
        })
        .sum();
    if bytes > 512 * 1024 || jobs.len() > 16 {
        return Err("Stack too large");
    }
    for index in 0..jobs.len() {
        let (before, rest) = jobs.split_at_mut(index);
        let (job, after) = rest.split_first_mut().unwrap();
        for peer in before.iter().chain(after.iter()) {
            job.approval.include_peer(
                peer.inbox.as_ref().unwrap().change.number.unwrap(),
                &peer.approval,
            )?;
        }
    }
    Ok(())
}

impl Controls {
    pub(crate) fn prepare_inbox(
        &mut self,
        pulls: Vec<Pull>,
        uid: u64,
        stack_mode: bool,
        connect: impl Fn() -> Result<Github, Failure> + Send + Sync + 'static,
    ) {
        let connect: Connect = Arc::new(connect);
        let stack = if stack_mode {
            let Some(stack) =
                rednib_infra::github::stacks::Stack::capture(&pulls.iter().collect::<Vec<_>>())
            else {
                self.notice = "Need the complete open stack / clear filters and refresh".into();
                return;
            };
            Some((stack, connect.clone()))
        } else {
            None
        };
        let (tx, result) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let p = &mut self.findings;
        p.preparing = Some(Preparation {
            stack,
            stop: stop.clone(),
            result,
        });
        p.batch = true;
        p.paused = false;
        p.proposed.clear();
        p.exclusions.clear();
        p.launch = Some(vec![
            format!("Checking {} GitHub comparisons…", pulls.len()),
            "No code sent to OpenCode.".into(),
        ]);
        p.show();
        std::thread::spawn(move || {
            let mut results = vec![];
            for pull in pulls {
                if stop.load(Ordering::Relaxed) {
                    return;
                }
                let label = format!("{} #{}", pull.repo, pull.number);
                results.push(
                    load(connect.clone(), pull, format!("github:{uid}"), stop.clone())
                        .map_err(|e| format!("{label} · {e}")),
                );
            }
            let _ = tx.send(results);
        });
    }

    fn inbox_job(&self, mut target: Target) -> Result<Job, String> {
        let change = &target.change;
        let workspace = self.storage.as_deref().unwrap_or("default");
        let db = crate::local::journal(workspace).map_err(storage_error)?;
        if let Some(id) = db
            .unfinished(&target.reviewer, change)
            .map_err(storage_error)?
        {
            let s = db.load(id).map_err(storage_error)?;
            if s.source.comparison != change.comparison
                || s.source.target != change.target
                || s.work.setup != Default::default()
                || s.work.paused
            {
                return Err("Open this local review to check its revision or setup".into());
            }
            target.previous = s.work.agent_report.map(|r| r.generation);
        }
        let mut review = self.installed_settings(change)?;
        review.personal = db.personal_guidance(&target.reviewer, &change.project, &review)?;
        let preview =
            rednib_core::context::Preview::new(workspace, change, &Default::default(), &review);
        let approval = preview.approve()?;
        if approval.patch_paths().next().is_none() {
            return Err("No eligible patches".into());
        }
        Ok(Job {
            workspace: workspace.into(),
            project: change.project.clone(),
            id: change.id,
            review,
            approval,
            account: None,
            inbox: Some(Box::new(target)),
        })
    }

    pub(crate) fn poll_inbox(&mut self) -> bool {
        let Some(preparing) = &self.findings.preparing else {
            return false;
        };
        let results = match preparing.result.try_recv() {
            Err(TryRecvError::Empty) => return false,
            Err(_) => vec![Err("Comparison checks interrupted".into())],
            Ok(v) => v,
        };
        let stack = self.findings.preparing.take().unwrap().stack.take();
        for result in results {
            let job = result.and_then(|mut target| {
                if let Some((stack, connect)) = stack.clone() {
                    target.stack = true;
                    let verify = target.verify;
                    target.verify = Box::new(move || {
                        verify()?;
                        connect()
                            .and_then(|api| stack.verify(&api))
                            .map_err(|_| "Stack changed / no inference requested")
                    });
                }
                let label = format!(
                    "{} #{}",
                    target.change.project,
                    target.change.number.unwrap()
                );
                self.inbox_job(target).map_err(|e| format!("{label} · {e}"))
            });
            match job {
                Ok(job) => self.findings.proposed.push(job),
                Err(e) => self.findings.exclusions.push(e),
            }
        }
        if stack.is_some() {
            let p = &mut self.findings;
            if !p.exclusions.is_empty() || attach_context(&mut p.proposed).is_err() {
                p.proposed.clear();
                p.exclusions
                    .push("Stack context unavailable / review individual changes instead".into());
            }
        }
        self.inbox_confirmation();
        true
    }

    pub(super) fn inbox_confirmation(&mut self) {
        if self.findings.preparing.is_some() {
            return;
        }
        let p = &mut self.findings;
        let state = if p.paused {
            "Start paused"
        } else {
            "Start immediately"
        };
        let mut lines = vec![
            format!(
                "OpenCode · {} eligible · {} skipped · Limit {} · {state}",
                p.proposed.len(),
                p.exclusions.len(),
                self.resolved.as_ref().map_or(3, limit)
            ),
            "Active subscription · account can change · no tools or OS sandbox".into(),
            "Title, description, review criteria and listed patches only.".into(),
            "No private notes, drafts or saved findings. Nothing is published.".into(),
            String::new(),
        ];
        if p.proposed
            .first()
            .is_some_and(|j| j.inbox.as_ref().unwrap().stack)
        {
            lines.push("Stack context: every review receives all listed patches.".into());
            for job in &p.proposed {
                let pins = job.approval.pins();
                lines.push(format!(
                    "#{} {} → {}",
                    job.inbox.as_ref().unwrap().change.number.unwrap(),
                    pins.target.id(),
                    pins.head.id()
                ));
            }
        }
        for job in &p.proposed {
            let target = job.inbox.as_ref().unwrap();
            let c = &target.change;
            lines.push(format!(
                "#{}  {}  {}  ·  {}/{} patches  ·  {}",
                c.number.unwrap(),
                job.project,
                &job.approval.pins().head.id()[..8],
                job.approval.patch_paths().count(),
                c.files.len(),
                job.review.model.as_deref().unwrap()
            ));
        }
        lines.extend(p.exclusions.iter().map(|e| format!("Skipped: {e}")));
        if p.proposed
            .iter()
            .any(|j| j.inbox.as_ref().unwrap().previous.is_some())
        {
            lines.push("Starting replaces previous agent results for these reviews.".into());
        }
        for job in &p.proposed {
            let c = &job.inbox.as_ref().unwrap().change;
            lines.push(String::new());
            lines.push(format!(
                "#{}  {} · {} guidance files · {} skills",
                c.number.unwrap(),
                c.title,
                job.review.criteria.iter().flatten().count(),
                job.review.skills.iter().flatten().count()
            ));
            lines.extend(
                job.review
                    .personal
                    .iter()
                    .map(|s| format!("Personal guidance: {s}")),
            );
            launch_details(&mut lines, &job.approval, &job.review);
        }
        p.launch = Some(lines);
    }

    pub(super) fn launch_inbox(&mut self, mut job: Job) {
        let target = *job.inbox.take().unwrap();
        let result = (|| -> Result<_, String> {
            let mut db = crate::local::journal(&job.workspace).map_err(storage_error)?;
            let mut session = db
                .start(&target.reviewer, &target.change, &Default::default())
                .map_err(storage_error)?;
            let mut settings = self.installed_settings_for(&target.change, &session.work.setup)?;
            settings.personal =
                db.personal_guidance(&target.reviewer, &target.change.project, &settings)?;
            if session.source.comparison != target.change.comparison
                || session.source.target != target.change.target
                || settings != job.review
            {
                return Err("Review or settings changed".into());
            }
            let feed = agents::checked_review(
                job.approval,
                &target.change,
                job.review,
                |feed| {
                    db.update(&mut session, |w, _, generation| {
                        if w.paused
                            || w.setup != Default::default()
                            || w.agent_report.as_ref().map(|r| r.generation) != target.previous
                        {
                            return Err("Review changed before launch");
                        }
                        w.agent_report = Some(feed.snapshot(generation));
                        Ok(())
                    })
                },
                target.verify,
            )
            .map_err(storage_error)?;
            Ok((feed, session.id, session.version))
        })();
        match result {
            Ok((feed, id, generation)) => {
                self.findings.background.push(Run {
                    id,
                    generation,
                    project: job.project,
                    proposal: job.id,
                });
                self.findings.follow(feed);
            }
            Err(e) => {
                self.notice = format!(
                    "Skipped {} #{}: {e}",
                    job.project,
                    target.change.number.unwrap()
                );
                self.findings
                    .skipped
                    .insert((job.workspace, job.project, job.id));
            }
        }
    }

    pub(super) fn save_background(&mut self) {
        let p = &mut self.findings;
        let workspace = self.storage.as_deref().unwrap_or("default");
        p.background.retain(|run| {
            let feed = p
                .runs
                .iter()
                .find(|f| {
                    f.project == run.project && f.id == run.proposal && f.workspace == workspace
                })
                .unwrap();
            if feed.report.status == Status::Running {
                return true;
            }
            let saved = crate::local::journal(workspace).and_then(|mut db| {
                let mut session = db.claim(run.id, false)?;
                db.update(&mut session, |work, _, _| {
                    if work.agent_report.as_ref().is_none_or(|r| {
                        r.generation != run.generation || r.pins != feed.report.pins
                    }) {
                        return Err("Agent review superseded");
                    }
                    work.agent_report = Some(feed.snapshot(run.generation));
                    Ok(())
                })
            });
            if let Err(e) = saved {
                self.notice = format!("Cannot save {} review: {e}", run.project)
            }
            false
        });
    }
}

#[cfg(all(test, target_os = "linux"))]
pub(super) fn check_failures(c: &mut Controls, app: &App) {
    use rednib_infra::github::ReadSession;
    let read = ReadSession::default();
    let port = std::env::var("REDNIB_TEST_PORT").unwrap().parse().unwrap();
    let connect: Connect = Arc::new(move || read.simulated(port));
    let pull = connect().unwrap().pull("org/ui", 9).unwrap();
    let mut moved = pull.clone();
    moved.target_revision = "f".repeat(40);
    assert!(matches!(
        load(
            connect.clone(),
            moved,
            "github:7".into(),
            Default::default()
        ),
        Err("PR changed or closed / refresh first")
    ));
    let fresh = || {
        load(
            connect.clone(),
            pull.clone(),
            "github:7".into(),
            Default::default(),
        )
        .unwrap()
    };
    let mut target = fresh();
    c.prepare_inbox(vec![pull.clone()], 7, true, || Err(Failure::Denied));
    assert!(c.notice.contains("complete open stack"));
    let mut oversized = (0..17)
        .map(|_| c.inbox_job(fresh()).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(attach_context(&mut oversized), Err("Stack too large"));
    let mut db = crate::local::journal(c.storage.as_deref().unwrap()).unwrap();
    let mut previous = target.change.clone();
    previous.id += 500;
    let id = db
        .start(&target.reviewer, &previous, &Default::default())
        .unwrap()
        .id;
    use rednib_core::skills::{Action, Decision};
    for (i, action) in [
        Action::Suggest {
            reviews: vec![id],
            repository: Some(previous.project.clone()),
            wording: "Check partial results".into(),
            reason: "Private reason".into(),
        },
        Action::Decide(0, Decision::Approved),
        Action::Apply(0, None),
    ]
    .into_iter()
    .enumerate()
    {
        db.change_recommendations(&target.reviewer, i as i64, action)
            .unwrap();
    }
    assert_eq!(
        c.inbox_job(fresh()).unwrap().review.personal,
        ["Check partial results"]
    );
    target.change.comparison.as_mut().unwrap().files[0].patch = None;
    assert!(matches!(c.inbox_job(target),Err(e) if e.contains("No eligible")));
    let fail = Arc::new(AtomicBool::new(false));
    let expired = fail.clone();
    let api = connect.clone();
    let checked = load(
        Arc::new(move || {
            if expired.load(Ordering::Relaxed) {
                Err(Failure::Denied)
            } else {
                api()
            }
        }),
        pull.clone(),
        "github:7".into(),
        Default::default(),
    )
    .unwrap();
    fail.store(true, Ordering::Relaxed);
    assert!((checked.verify)().unwrap_err().contains("no inference"));
    // A push after confirmation invalidates the journaled job before inference.
    let job = c.inbox_job(fresh()).unwrap();
    let target = job.inbox.unwrap();
    let (saved, intent) = mpsc::channel();
    let feed = agents::checked_review(
        job.approval,
        &target.change,
        job.review,
        |feed| {
            saved.send(feed.id).unwrap();
            Ok(())
        },
        Box::new(move || {
            assert_eq!(intent.try_recv().unwrap(), job.id);
            Err("PR changed / no inference requested")
        }),
    )
    .unwrap();
    let report = feed
        .updates
        .recv_timeout(std::time::Duration::from_secs(3))
        .unwrap();
    assert!(report.findings.is_empty());
    assert!(report.limitations.iter().any(|s| s.contains("PR changed")));
    let (tx, rx) = mpsc::channel();
    c.findings.preparing = Some(Preparation {
        stack: None,
        result: rx,
        stop: Default::default(),
    });
    c.inbox_confirmation();
    drop(tx);
    assert!(c.poll_inbox() && c.findings.exclusions[0].contains("interrupted"));
    c.findings.launch = None;
    let (tx, rx) = mpsc::channel();
    let (done, closed) = mpsc::channel::<()>();
    let barrier = Arc::new(std::sync::Barrier::new(2));
    let gate = barrier.clone();
    c.prepare_inbox(vec![pull.clone(), pull], 7, false, move || {
        tx.send(()).unwrap();
        gate.wait();
        let _ = &done;
        Err(Failure::Denied)
    });
    rx.recv_timeout(std::time::Duration::from_secs(2)).unwrap();
    c.findings_key(app, KeyCode::Esc);
    barrier.wait();
    assert_eq!(
        closed.recv_timeout(std::time::Duration::from_secs(2)),
        Err(mpsc::RecvTimeoutError::Disconnected)
    );
    assert!(!c.poll_inbox());
}
