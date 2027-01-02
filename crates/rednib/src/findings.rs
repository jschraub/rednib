use crate::{Controls, controls::Reader};
mod inbox;
#[cfg(all(test, target_os = "linux"))]
mod installed_tests;
pub(crate) mod integration;
mod wording;
use crossterm::event::KeyCode;
use rednib_app::App;
use rednib_core::{
    Change,
    assessment::{Action, Assessment, Decisions},
    context::Approval,
    criteria::{Depth, Review},
    findings::{Report, Status},
};
use rednib_infra::{
    Demo,
    config::Resolved,
    managed::results::{Feed, simulate},
};
use std::{
    collections::{BTreeSet, VecDeque},
    sync::mpsc::TryRecvError,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QueueAction {
    Discard,
    Pause,
    Resume,
    First,
    Last,
    Cancel,
    CancelAll,
}

fn launch_details(lines: &mut Vec<String>, approval: &Approval, review: &Review) {
    let pins = approval.pins();
    lines.push(format!(
        "Target {} → Head {}\nBase {}",
        pins.target.id(),
        pins.head.id(),
        pins.base.id()
    ));
    lines.extend(approval.patch_paths().map(|s| format!("  {s}")));
    if let Ok(texts) = rednib_infra::managed::preview_guidance(review) {
        for (name, text) in review
            .criteria
            .iter()
            .flatten()
            .chain(review.skills.iter().flatten())
            .zip(texts)
        {
            lines.push(format!("Guidance · {name}\n{text}"));
        }
    } else {
        lines.push("Guidance unavailable · recheck settings before launch".into());
    }
}

#[test]
fn setup_distinguishes_overrides_and_shows_launch_inputs() {
    let mut app = App::load(&Demo);
    let _ = app.dispatch(rednib_core::Action::Open);
    let mut c = Controls::default();
    c.open_setup(&app);
    c.setup.as_mut().unwrap().draft.review.depth = Some(Depth::Quick);
    let mut term = ratatui::Terminal::new(ratatui::backend::TestBackend::new(80, 24)).unwrap();
    term.draw(|f| crate::ui::draw(f, &app, &mut c, &mut crate::mouse::Hits::default()))
        .unwrap();
    let text = term
        .backend()
        .buffer()
        .content
        .iter()
        .map(|cell| cell.symbol())
        .collect::<String>();
    assert_eq!(text.matches("Focus").count(), 1);
    assert!(text.contains("Override · review") && text.contains("Quick"));
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("criteria.md");
    let review = Review {
        criteria: Some(vec![path.display().to_string()]),
        ..Default::default()
    };
    let pinned = Demo::pinned(&app.changes[0]).unwrap();
    let approval =
        rednib_core::context::Preview::new("default", &pinned, &Default::default(), &review)
            .approve()
            .unwrap();
    let mut lines = vec![];
    launch_details(&mut lines, &approval, &review);
    assert!(lines.last().unwrap().contains("unavailable"));
    std::fs::write(path, "Check the parser").unwrap();
    launch_details(&mut lines, &approval, &review);
    assert!(lines.last().unwrap().contains("Check the parser"));
    assert!(lines.join("\n").contains(approval.pins().head.id()));
}

fn limit(config: &Resolved) -> usize {
    // The demo process has one workspace and one supported agent.
    let global = config.settings.max_reviews.map_or(3, usize::from);
    let workspace = config.workspace.max_reviews.map_or(global, usize::from);
    let agent = config
        .settings
        .agent_limits
        .get("opencode")
        .map_or(global, |v| v.get());
    global.min(workspace).min(agent)
}

struct Job {
    inbox: Option<Box<inbox::Target>>,
    workspace: String,
    project: String,
    id: u64,
    approval: Approval,
    review: Review,
    account: Option<String>,
}
impl Job {
    fn matches(&self, workspace: &str, c: &Change) -> bool {
        self.workspace == workspace && self.project == c.project && self.id == c.id
    }
}

#[derive(Default)]
pub struct Panel {
    preparing: Option<inbox::Preparation>,
    exclusions: Vec<String>,
    background: Vec<inbox::Run>,
    pub wording: wording::Writer,
    recovery: Option<rednib_infra::managed::recovery::Recovery>,
    pub demo: bool,
    pub installed: bool,
    launch_settings: Option<Review>,
    active_run: Option<(i64, i64)>,
    pub open: bool,
    pub overview: bool,
    from_overview: bool,
    pub full: bool,
    pub details: bool,
    pub selected: usize,
    pub scroll: Reader,
    pub launch: Option<Vec<String>>,
    pending: Option<Approval>,
    pub marks: BTreeSet<(String, u64)>,
    pub batch: bool,
    pub paused: bool,
    depth: Option<Depth>,
    proposed: Vec<Job>,
    queued: VecDeque<Job>,
    skipped: BTreeSet<(String, String, u64)>,
    runs: Vec<Feed>,
    decisions: std::collections::BTreeMap<(String, String, u64), Decisions>,
    pub advance: bool,
    pub more: bool,
    pub marked_findings: BTreeSet<usize>,
    links: std::collections::BTreeMap<(String, String, u64), Links>,
    restored: Option<(i64, i64)>,
}
#[derive(Default)]
struct Links {
    groups: Vec<BTreeSet<usize>>,
    split: BTreeSet<usize>,
}
impl Links {
    fn separate(&mut self, index: usize) {
        self.split.insert(index);
        for group in &mut self.groups {
            group.remove(&index);
        }
        self.groups.retain(|g| g.len() > 1);
    }
}
impl Panel {
    pub fn enabled(&self) -> bool {
        self.demo || self.installed
    }
    fn pinned(&self, c: &Change) -> Option<Change> {
        if self.demo {
            Demo::pinned(c)
        } else {
            c.comparison
                .as_ref()
                .filter(|_| c.tree_revision.is_none())
                .map(|_| c.clone())
        }
    }
    pub fn related(
        &self,
        workspace: &str,
        c: &Change,
    ) -> Vec<(usize, rednib_core::findings::Relation)> {
        use rednib_core::findings::Relation;
        let Some(report) = self.visible(workspace, c) else {
            return vec![];
        };
        let Some(f) = report.findings.get(self.selected) else {
            return vec![];
        };
        let links = self.links.get(&(workspace.into(), c.project.clone(), c.id));
        let group = links.and_then(|l| l.groups.iter().find(|g| g.contains(&self.selected)));
        report
            .findings
            .iter()
            .enumerate()
            .filter_map(|(i, other)| {
                if i == self.selected {
                    return None;
                }
                if group.is_some_and(|g| g.contains(&i)) {
                    return Some((i, Relation::Linked));
                }
                if links.is_some_and(|l| l.split.contains(&self.selected) || l.split.contains(&i)) {
                    return None;
                }
                Some((i, f.relation(other)?))
            })
            .collect()
    }
    pub fn queue_action_available(&self, action: QueueAction, workspace: &str, c: &Change) -> bool {
        use QueueAction::*;
        let waiting = self.queued(workspace, c);
        let owns_queue = self
            .queued
            .front()
            .is_some_and(|job| job.workspace == workspace);
        self.enabled()
            && match action {
                Discard => {
                    !waiting
                        && self
                            .current(workspace, c)
                            .is_some_and(|r| r.report.status == Status::Incomplete)
                }
                Pause => !self.paused && owns_queue,
                Resume => self.paused && owns_queue,
                First | Last => waiting && self.queued.len() > 1,
                Cancel => {
                    waiting
                        || self
                            .current(workspace, c)
                            .is_some_and(|r| r.report.status == Status::Running)
                }
                CancelAll => {
                    owns_queue
                        || self
                            .runs
                            .iter()
                            .any(|r| r.workspace == workspace && r.report.status == Status::Running)
                }
            }
    }
    fn adjust(&mut self, action: QueueAction, workspace: &str, c: &Change) {
        use QueueAction::*;
        match action {
            Discard => {
                // Discard only the visible interruption. A paused rerun can
                // have an earlier partial report for the same target.
                if let Some(index) = self.current_index(workspace, c)
                    && self.runs[index].report.status == Status::Incomplete
                {
                    self.runs.remove(index);
                    self.restored = None;
                }
            }
            Pause => self.paused = true,
            Resume => self.paused = false,
            First | Last => {
                if let Some(index) = self.queued.iter().position(|j| j.matches(workspace, c)) {
                    let job = self.queued.remove(index).unwrap();
                    if action == First {
                        self.queued.push_front(job)
                    } else {
                        self.queued.push_back(job)
                    }
                }
            }
            Cancel | CancelAll => {
                self.queued.retain(|j| {
                    j.workspace != workspace || (action != CancelAll && !j.matches(workspace, c))
                });
                for r in &mut self.runs {
                    if r.workspace == workspace
                        && r.report.status == Status::Running
                        && (action == CancelAll || (r.project == c.project && r.id == c.id))
                    {
                        r.cancel();
                    }
                }
                self.paused &= !self.queued.is_empty();
            }
        }
    }
    pub fn waiting_label(&self, workspace: &str, c: &Change) -> Option<String> {
        if self
            .skipped
            .contains(&(workspace.into(), c.project.clone(), c.id))
        {
            return Some("Skipped".into());
        }
        let index = self.queued.iter().position(|j| j.matches(workspace, c))?;
        Some(if self.paused {
            format!("Paused · {}", index + 1)
        } else if self.queued.len() > 1 {
            format!("Queued · {}", index + 1)
        } else {
            "Queued".into()
        })
    }
    pub fn marked(&self, c: &Change) -> bool {
        self.marks.contains(&(c.project.clone(), c.id))
    }
    pub fn toggle(&mut self, c: &Change) {
        let key = (c.project.clone(), c.id);
        if !self.marks.remove(&key) {
            self.marks.insert(key);
        }
    }
    pub fn queued(&self, workspace: &str, c: &Change) -> bool {
        self.queued.iter().any(|j| j.matches(workspace, c))
    }
    pub fn eligible(&self) -> usize {
        self.proposed.len()
    }
    pub fn recover(
        &mut self,
        root: &std::path::Path,
        label: &str,
        app: &App,
    ) -> std::io::Result<()> {
        let db = rednib_infra::managed::recovery::Recovery::open(root, label)?;
        self.runs = db.restore(&app.changes)?;
        self.recovery = Some(db);
        Ok(())
    }
    pub(crate) fn checkpoint(&self) -> std::io::Result<()> {
        if let Some(db) = &self.recovery {
            db.save(&self.runs, self.queued.iter().map(|j| &j.approval))?;
        }
        Ok(())
    }
    fn active_count(&self) -> usize {
        self.runs
            .iter()
            .filter(|r| r.report.status == Status::Running)
            .count()
    }
    pub fn running(&self) -> bool {
        !self.queued.is_empty() || self.active_count() > 0
    }
    fn follow(&mut self, feed: Feed) {
        self.links
            .remove(&(feed.workspace.clone(), feed.project.clone(), feed.id));
        self.restored = None;
        self.decisions
            .remove(&(feed.workspace.clone(), feed.project.clone(), feed.id));
        self.runs.retain(|r| {
            r.workspace != feed.workspace || r.project != feed.project || r.id != feed.id
        });
        self.runs.push(feed);
    }
    pub fn show(&mut self) {
        self.marked_findings.clear();
        self.open = true;
        self.scroll = Reader::default();
    }
    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        for run in self
            .runs
            .iter_mut()
            .filter(|r| r.report.status == Status::Running)
        {
            match run.updates.try_recv() {
                Ok(report) if report.pins == run.report.pins => run.report = report,
                Err(TryRecvError::Empty) => continue,
                _ => run.report.status = Status::Incomplete,
            }
            if run.report.status != Status::Running {
                self.restored = None;
            }
            changed = true;
        }
        changed
    }
    fn current(&self, workspace: &str, c: &Change) -> Option<&Feed> {
        self.runs.get(self.current_index(workspace, c)?)
    }
    fn current_index(&self, workspace: &str, c: &Change) -> Option<usize> {
        self.runs.iter().position(|r| {
            r.workspace == workspace
                && r.project == c.project
                && r.id == c.id
                && c.tree_revision.is_none()
                && c.comparison
                    .as_ref()
                    .is_none_or(|d| d.pins == r.report.pins)
        })
    }
    pub fn visible(&self, workspace: &str, c: &Change) -> Option<&Report> {
        Some(&self.current(workspace, c)?.report)
    }
    pub fn assessment(&self, workspace: &str, c: &Change, index: usize) -> Assessment {
        self.visible(workspace, c)
            .and_then(|report| report.findings.get(index))
            .and_then(|finding| {
                self.decisions
                    .get(&(workspace.into(), c.project.clone(), c.id))
                    .map(|d| d.get(finding))
            })
            .unwrap_or_default()
    }
    fn assess(
        &mut self,
        workspace: &str,
        c: &Change,
        key: KeyCode,
        local: &mut crate::local::Local,
        request_wording: bool,
    ) -> Result<(), String> {
        use KeyCode::Char;
        let action = match key {
            Char('l' | 'x' | 'g')
                if self
                    .visible(workspace, c)
                    .is_some_and(|r| self.selected < r.findings.len()) =>
            {
                if key == Char('g') {
                    self.marked_findings = self
                        .related(workspace, c)
                        .into_iter()
                        .filter(|(_, relation)| {
                            *relation != rednib_core::findings::Relation::Compare
                        })
                        .map(|(i, _)| i)
                        .collect();
                    self.marked_findings.insert(self.selected);
                } else {
                    let links = self
                        .links
                        .entry((workspace.into(), c.project.clone(), c.id))
                        .or_default();
                    if key == Char('x') {
                        links.separate(self.selected);
                        self.marked_findings.clear();
                    } else if self.marked_findings.len() > 1 {
                        for &i in &self.marked_findings {
                            links.separate(i);
                        }
                        links.groups.push(std::mem::take(&mut self.marked_findings));
                    }
                }
                return Ok(());
            }
            Char(' ') => {
                if self
                    .visible(workspace, c)
                    .is_some_and(|r| self.selected < r.findings.len())
                    && !self.marked_findings.insert(self.selected)
                {
                    self.marked_findings.remove(&self.selected);
                }
                return Ok(());
            }
            Char('m') => {
                self.more = !self.more;
                self.scroll = Reader::default();
                return Ok(());
            }
            Char('a') | Char('s') => Action::Accept {
                request_wording: key == Char('a') && request_wording,
            },
            Char('d') => Action::Dismiss,
            Char('D') => Action::DismissSimilar(rednib_core::assessment::Scope::Session),
            Char('X') => Action::DismissSimilar(rednib_core::assessment::Scope::Change),
            Char('i') => Action::Investigate,
            Char('r') => Action::Reopen,
            Char('b') => Action::ToggleBlocking,
            Char('u') => Action::Undo,
            Char('n') => {
                self.advance = !self.advance;
                return Ok(());
            }
            _ => return Ok(()),
        };
        let Some(report) = self.visible(workspace, c) else {
            return Ok(());
        };
        let Some(f) = report.findings.get(self.selected) else {
            return Ok(());
        };
        let targets = if self.marked_findings.is_empty() {
            vec![f.clone()]
        } else {
            self.marked_findings
                .iter()
                .map(|&i| report.findings[i].clone())
                .collect()
        };
        let count = report.findings.len();
        let pins = report.pins.clone();
        let decisions = self
            .decisions
            .entry((workspace.into(), c.project.clone(), c.id))
            .or_default();
        if let (Some(s), Some(db)) = (&mut local.active, &mut local.db) {
            if s.source.id != c.id || s.source.project != c.project {
                return Err("Reopen the matching local review".into());
            }
            *decisions = db
                .update(s, |work, _, _| {
                    for f in &targets {
                        if work
                            .assessments
                            .at(&pins)
                            .map(|d| d.get(f))
                            .unwrap_or_default()
                            != decisions.get(f)
                        {
                            return Err("Finding changed in another terminal / reopen Findings");
                        }
                    }
                    for f in &targets {
                        work.assessments.update(&pins, f, action);
                    }
                    Ok(work.assessments.at(&pins).unwrap().clone())
                })
                .map_err(|e| e.to_string())?;
        } else {
            for f in &targets {
                decisions.record(f, action);
            }
        }
        if self.enabled()
            && let Some(s) = &local.active
        {
            for f in targets {
                if matches!(
                    action,
                    Action::Accept {
                        request_wording: true
                    }
                ) {
                    self.wording.request(s, &pins, &f);
                }
            }
        }
        self.marked_findings.clear();
        if self.advance
            && matches!(
                action,
                Action::Accept { .. }
                    | Action::Dismiss
                    | Action::DismissSimilar(_)
                    | Action::Investigate
            )
        {
            self.selected = (self.selected + 1) % count;
        }
        self.scroll = Reader::default();
        Ok(())
    }
    pub fn overview(&self, workspace: &str, c: &Change) -> Option<Overview> {
        let r = self.current(workspace, c)?;
        Some(Overview {
            status: r.report.status,
            findings: (0..r.report.findings.len())
                .filter(|&i| self.assessment(workspace, c, i).outstanding())
                .count(),
            covered: r.report.covered.len(),
            omitted: c.files.len().saturating_sub(r.patches.len()),
            approved: r.patches.len(),
        })
    }
}
pub struct Overview {
    pub status: Status,
    pub findings: usize,
    pub covered: usize,
    pub approved: usize,
    pub omitted: usize,
}
impl Overview {
    pub fn indicator(&self) -> String {
        match (self.status, self.findings) {
            (Status::Running, _) => "Reviewing…".into(),
            (Status::Incomplete, _) => "Incomplete".into(),
            (_, 0) => "Review complete".into(),
            (_, 1) => "1 finding".into(),
            (_, n) => format!("{n} findings"),
        }
    }
}
impl Controls {
    pub fn investigate_answer(
        &mut self,
        answer: &rednib_core::session::Answer,
    ) -> Result<String, String> {
        use rednib_core::findings::{Confidence, Finding, Severity};
        if !self.findings.enabled() || self.findings.running() {
            return Err("Open a demo review and finish active reviews first".into());
        }
        let workspace = self.storage.as_deref().unwrap_or("default");
        let s = self
            .local
            .active
            .as_mut()
            .ok_or("Reopen the local review")?;
        let pinned = self
            .findings
            .pinned(&s.source)
            .ok_or("Source unavailable")?;
        let approval = rednib_core::context::Preview::new(
            workspace,
            &pinned,
            &Default::default(),
            &Default::default(),
        )
        .approve()?;
        let loc = answer.question.location();
        let finding = Finding {
            path: loc.path.clone(),
            side: loc.side,
            first: loc.first,
            last: loc.last,
            severity: Severity::Informational,
            confidence: Confidence::Unknown,
            category: "Saved answer".into(),
            message: answer.question.text.clone(),
            evidence: answer.text.clone(),
            remedy: "Verify the answer against the pinned source.".into(),
            limitations: vec!["Reviewer-selected answer; no independent verification.".into()],
        };
        finding.validate(&approval)?;
        let pins = approval.pins();
        self.local
            .db
            .as_mut()
            .ok_or("Storage unavailable")?
            .update(s, |work, _, _| {
                if work.items.get(answer.index) != Some(&answer.question)
                    || !work.answers.contains(answer)
                {
                    return Err("Question changed / reopen Review questions");
                }
                if !work
                    .assessments
                    .at(pins)
                    .is_some_and(|d| d.originals().any(|f| f == &finding))
                {
                    work.assessments.update(pins, &finding, Action::Investigate);
                }
                Ok(())
            })
            .map_err(|e| e.to_string())?;
        if let Some(feed) = self.findings.runs.iter_mut().find(|r| {
            r.workspace == workspace
                && r.project == pinned.project
                && r.id == pinned.id
                && r.report.pins == *pins
        }) && !feed.report.findings.contains(&finding)
        {
            feed.report.findings.push(finding);
        }
        self.restore_decisions();
        Ok("Answer saved in Findings / O to review".into())
    }
    pub fn restore_decisions(&mut self) {
        let p = &mut self.findings;
        let Some(s) = self.local.active.as_ref().filter(|_| p.enabled()) else {
            p.restored = None;
            return;
        };
        if p.restored == Some((s.id, s.version)) {
            return;
        }
        p.restored = Some((s.id, s.version));
        let Some(change) = p.pinned(&s.source) else {
            return;
        };
        let pins = &change.comparison.as_ref().unwrap().pins;
        let workspace = self.storage.as_deref().unwrap_or("default");
        if p.installed
            && p.visible(workspace, &change).is_none()
            && let Some(saved) = &s.work.agent_report
            && let Ok(approval) = rednib_core::context::Preview::new(
                workspace,
                &change,
                &Default::default(),
                &Default::default(),
            )
            .approve()
            && let Some(feed) = Feed::restore(&approval, saved)
        {
            p.follow(feed);
            p.restored = Some((s.id, s.version));
        }
        let Some(decisions) = s.work.assessments.at(pins) else {
            return;
        };
        if p.visible(workspace, &change).is_none()
            || decisions.originals().any(|f| f.category == "Saved answer")
        {
            let preview = rednib_core::context::Preview::new(
                workspace,
                &change,
                &Default::default(),
                &Default::default(),
            );
            let approval = preview
                .approve()
                .expect("pinned demo includes review criteria");
            let retained = Feed::retained(&approval, decisions);
            if let Some(feed) = p.runs.iter_mut().find(|r| {
                r.workspace == workspace
                    && r.project == change.project
                    && r.id == change.id
                    && r.report.pins == *pins
            }) {
                if feed.report.status != Status::Running {
                    for f in retained.report.findings {
                        if f.category == "Saved answer" && !feed.report.findings.contains(&f) {
                            feed.report.findings.push(f);
                        }
                    }
                }
            } else {
                p.follow(retained);
            }
            p.restored = Some((s.id, s.version));
        }
        p.decisions.insert(
            (workspace.into(), change.project, change.id),
            decisions.clone(),
        );
    }
    pub fn save_installed(&mut self) {
        self.save_background();
        let Some((id, generation)) = self.findings.active_run else {
            return;
        };
        if self.findings.running() {
            return;
        }
        let Some(db) = self.local.db.as_mut() else {
            return;
        };
        let result = db.load(id).and_then(|mut loaded| {
            let feed = self
                .findings
                .current(self.storage.as_deref().unwrap_or("default"), &loaded.source)
                .ok_or(std::io::Error::other("Review changed during inference"))?;
            let session = self
                .local
                .active
                .as_mut()
                .filter(|s| s.id == id)
                .unwrap_or(&mut loaded);
            db.update(session, |w, _, _| {
                if w.agent_report.as_ref().is_none_or(|report| {
                    report.generation != generation || report.pins != feed.report.pins
                }) {
                    return Err("Agent review superseded");
                }
                w.agent_report = Some(feed.snapshot(generation));
                Ok(())
            })
        });
        self.findings.active_run = None;
        if let Err(e) = result {
            self.notice = e.to_string()
        }
    }
    pub fn queue_action(&mut self, app: &App, action: QueueAction) {
        if let Some(i) = app.state.index(&app.changes) {
            let workspace = self.storage.as_deref().unwrap_or("default");
            if self
                .findings
                .queue_action_available(action, workspace, &app.changes[i])
            {
                if self.findings.installed && action == QueueAction::Discard {
                    let (Some(db), Some(s)) = (&mut self.local.db, &mut self.local.active) else {
                        return;
                    };
                    if let Err(e) = db.update(s, |w, shown, _| {
                        if w.agent_report != shown.agent_report {
                            return Err("Agent review changed");
                        }
                        w.agent_report = None;
                        Ok(())
                    }) {
                        self.notice = e.to_string();
                        return;
                    }
                }
                self.findings.adjust(action, workspace, &app.changes[i]);
                self.save_installed();
                self.launch_queued(app);
                if self.findings.checkpoint().is_err() {
                    self.notice = "Could not save queue changes".into();
                }
            }
        }
    }
    fn batch_approval(&self, c: &Change, config: &Resolved) -> Result<Job, String> {
        let pinned;
        let change = if c.comparison.is_some() {
            c
        } else {
            pinned = Demo::pinned(c).ok_or("Comparison unavailable")?;
            &pinned
        };
        let work = Default::default();
        let mut review = config
            .criteria(&format!("demo/{}", change.project), &Default::default())?
            .review;
        if let Some(depth) = self.findings.depth {
            review.depth = Some(depth);
        }
        if review.agent.as_deref().is_some_and(|a| a != "opencode") {
            return Err("Unsupported agent".into());
        }
        rednib_infra::managed::check_guidance(&review)?;
        let workspace = self.storage.as_deref().unwrap_or("default");
        let preview = rednib_core::context::Preview::new(workspace, change, &work, &review);
        let approval = preview.approve()?;
        if approval.patch_paths().next().is_none() {
            return Err("No eligible patches".into());
        }
        Ok(Job {
            inbox: None,
            workspace: workspace.into(),
            project: c.project.clone(),
            id: c.id,
            approval,
            review,
            account: config.workspace.github.clone(),
        })
    }
    fn prepare_batch(&mut self, app: &App) {
        let Some(config) = &self.resolved else {
            self.notice = "Check configuration first".into();
            return;
        };
        let depth = self
            .findings
            .depth
            .map_or("Repository defaults".into(), |d| {
                format!("Shared depth: {d:?}")
            });
        let state = if self.findings.paused {
            "Start paused"
        } else {
            "Start immediately"
        };
        let mut lines = vec![
            format!("Simulated reviews · Limit {} · {state}", limit(config)),
            format!("{depth} · Title, description and selected patches"),
            "Excludes notes, drafts and previous findings.".into(),
            String::new(),
            "PR       Repository      Patches   Title".into(),
        ];
        let mut jobs = vec![];
        for c in app.changes.iter().filter(|c| self.findings.marked(c)) {
            let label = format!("#{:<8}{:<16}", c.id, c.project);
            match self.batch_approval(c, config) {
                Ok(job) => {
                    lines.push(format!(
                        "{label}{} of {}    {}",
                        job.approval.patch_paths().count(),
                        c.files.len(),
                        c.title
                    ));
                    jobs.push(job);
                }
                Err(reason) => lines.push(format!("{label}Skipped: {reason}")),
            }
        }
        lines.push(String::new());
        lines.push(format!(
            "{} of {} selected reviews eligible · {} skipped",
            jobs.len(),
            self.findings.marks.len(),
            self.findings.marks.len() - jobs.len()
        ));
        for job in &jobs {
            lines.push(format!("#{} · [PgDn] Context", job.id));
            launch_details(&mut lines, &job.approval, &job.review);
        }
        if jobs.iter().any(|job| {
            self.findings
                .runs
                .iter()
                .any(|r| r.id == job.id && r.project == job.project && r.workspace == job.workspace)
        }) {
            lines.push("Starting replaces previous results for the eligible reviews.".into());
        }
        self.findings.proposed = jobs;
        self.findings.batch = true;
        self.findings.launch = Some(lines);
        self.findings.show();
    }
    pub fn launch_queued(&mut self, app: &App) {
        if self.findings.paused || self.findings.queued.is_empty() {
            return;
        }
        let storage = self.storage.clone();
        let workspace = storage.as_deref().unwrap_or("default");
        let config = self.config.as_deref().and_then(|file| {
            rednib_infra::config::resolve(file, self.selected.as_deref(), None).ok()
        });
        while self.findings.active_count() < config.as_ref().map_or(3, limit)
            && self
                .findings
                .queued
                .front()
                .is_some_and(|job| job.workspace == workspace)
            && let Some(job) = self.findings.queued.pop_front()
        {
            if job.inbox.is_some() {
                self.launch_inbox(job);
            } else if self.findings.demo
                && let Some(config) = &config
                && let Some(c) = app.changes.iter().find(|c| job.matches(workspace, c))
                && self.batch_approval(c, config).is_ok_and(|fresh| {
                    fresh.approval == job.approval
                        && fresh.review == job.review
                        && fresh.account == job.account
                })
            {
                self.findings.follow(simulate(job.approval));
            } else {
                self.notice = format!(
                    "Skipped {} #{}: comparison, account or settings changed",
                    job.project, job.id
                );
                self.findings
                    .skipped
                    .insert((job.workspace, job.project, job.id));
            }
        }
    }
    pub fn show_findings(&mut self, app: &App) {
        self.findings.selected = 0;
        self.findings.from_overview = std::mem::take(&mut self.findings.overview);
        if let Some(view) = &app.state.review
            && let Some(i) = app.state.index(&app.changes)
            && let Some(file) = app.changes[i].files.get(view.open)
            && let Some(report) = self.findings.visible(
                self.storage.as_deref().unwrap_or("default"),
                &app.changes[i],
            )
            && let Some((index, _)) = report
                .findings
                .iter()
                .enumerate()
                .filter(|(_, f)| f.path == file.path)
                .min_by_key(|(_, f)| {
                    file.lines
                        .get(view.line)
                        .and_then(|l| l.number(f.side))
                        .map_or(usize::MAX, |line| line.abs_diff(f.last))
                })
        {
            self.findings.selected = index;
        }
        self.findings.details = false;
        self.findings.show();
    }
    pub fn installed_settings(&self, change: &Change) -> Result<Review, String> {
        let setup = self
            .local
            .active
            .as_ref()
            .map(|s| s.work.setup.clone())
            .unwrap_or_default();
        self.installed_settings_for(change, &setup)
    }
    fn installed_settings_for(
        &self,
        change: &Change,
        setup: &rednib_core::criteria::Setup,
    ) -> Result<Review, String> {
        let cfg = rednib_infra::config::resolve(
            self.config.as_deref().ok_or("Check configuration")?,
            self.selected.as_deref(),
            self.repository.as_deref(),
        )?;
        if self.resolved.as_ref().is_none_or(|old| {
            old.workspace.id != cfg.workspace.id
                || if self.gitlab {
                    old.workspace.gitlab != cfg.workspace.gitlab
                        || old.workspace.gitlab_token_env != cfg.workspace.gitlab_token_env
                } else {
                    old.workspace.github != cfg.workspace.github
                }
        }) {
            return Err("Workspace changed / reopen review".into());
        }
        let review = cfg.criteria(&change.project, setup)?.review;
        let previous = self.resolved.as_ref().unwrap();
        if previous.criteria(&change.project, setup)?.review != review
            || previous.writing(&change.project) != cfg.writing(&change.project)
        {
            return Err("Agent settings changed / reload configuration before continuing".into());
        }
        if !self.findings.installed || !cfg.opencode_enabled() {
            return Err(
                "OpenCode disabled / check review.agent and review.model, then reopen RedNib"
                    .into(),
            );
        }
        rednib_infra::managed::agents::validate(&review)?;
        Ok(review)
    }
    fn review_settings(&self, change: &Change) -> Result<Review, String> {
        let mut settings = self.installed_settings(change)?;
        if let (Some(db), Some(owner)) = (&self.local.db, self.reviewer()) {
            settings.personal = db.personal_guidance(&owner, &change.project, &settings)?;
        }
        Ok(settings)
    }
    pub fn writer_settings(&self, change: &Change) -> Result<Review, String> {
        let mut review = self.installed_settings(change)?;
        let writing = self.resolved.as_ref().unwrap().writing(&change.project);
        review.model = writing.model.or(review.model);
        review.skills = None;
        review.criteria = writing.style.map(|path| vec![path]);
        rednib_infra::managed::agents::validate(&review)?;
        Ok(review)
    }
    pub fn prepare_agent(&mut self, app: &App) {
        if !self.findings.enabled() || self.findings.running() {
            return;
        }
        if self.findings.installed && self.connected_inbox && app.state.review.is_none() {
            self.submitted = Some("prepare agent inbox".into());
            return;
        }
        if app.state.review.is_none() && !self.findings.marks.is_empty() {
            self.findings.depth = None;
            self.findings.paused = false;
            self.prepare_batch(app);
            return;
        }
        let Some(i) = app.state.index(&app.changes) else {
            return;
        };
        let Some(change) = self.findings.pinned(&app.changes[i]) else {
            self.notice = "Open a pinned diff first".into();
            return;
        };
        let approval = if let Some(a) = self.local.approval.take() {
            a
        } else {
            self.open_context(app);
            let Some(panel) = self.context.take() else {
                return;
            };
            self.inspect = false;
            match panel.preview.approve() {
                Ok(a) => a,
                Err(e) => {
                    self.notice = e.into();
                    return;
                }
            }
        };
        let Ok(material) = approval.material(self.storage.as_deref().unwrap_or("default"), &change)
        else {
            self.notice = "Review changed / approve context again".into();
            return;
        };
        let mut lines = vec![format!(
            "{} #{} / {}",
            change.project, change.id, change.title
        )];
        if self.findings.installed {
            if approval.allows_history()
                || !approval.files().is_empty()
                || approval.patch_paths().next().is_none()
            {
                self.notice =
                    "Select patches only / OpenCode text mode has no repository tools".into();
                return;
            }
            let settings = match self.review_settings(&change) {
                Ok(s) => s,
                Err(e) => {
                    self.notice = e;
                    return;
                }
            };
            lines.extend([
                format!(
                    "OpenCode · {} · no tools or OS sandbox",
                    settings.model.as_deref().unwrap_or_default()
                ),
                "Uses the active subscription. Switching accounts can redirect this request."
                    .into(),
                "Accepting findings can request wording. Only you can publish.".into(),
                format!(
                    "Configured guidance: {} files, {} skills",
                    settings.criteria.iter().flatten().count(),
                    settings.skills.iter().flatten().count()
                ),
            ]);
            lines.extend(
                settings
                    .personal
                    .iter()
                    .map(|s| format!("Personal guidance: {s}")),
            );
            self.findings.launch_settings = Some(settings);
        } else {
            lines.push("Simulated responses only. No provider connection.".into())
        }
        lines.push("Included context".into());
        lines.extend(material.iter().map(|m| format!("  {}", m.label)));
        lines.push(format!(
            "{} of {} patches selected",
            approval.patch_paths().count(),
            change.files.len()
        ));
        if self
            .findings
            .current(self.storage.as_deref().unwrap_or("default"), &change)
            .is_some()
        {
            lines.push("Starting replaces the previous results.".into())
        }
        lines.push("Only listed inputs are included. Unselected private items stay local.".into());
        for m in material
            .iter()
            .filter(|m| m.kind == rednib_core::context::Kind::Reviewer)
        {
            lines.push(format!("{}:\n{}", m.label, m.text));
        }
        launch_details(
            &mut lines,
            &approval,
            self.findings
                .launch_settings
                .as_ref()
                .unwrap_or(&Review::default()),
        );
        self.findings.pending = Some(approval);
        self.findings.launch = Some(lines);
        self.findings.show();
    }
    pub fn findings_key(&mut self, app: &App, key: KeyCode) {
        use KeyCode::*;
        // Deliberate assessment in an open diff is review work. Reading a
        // finding or browsing the inbox must never create a local session.
        if matches!(
            key,
            Char('a' | 'd' | 'D' | 'X' | 's' | 'i' | 'b' | 'r' | 'u')
        ) && self.findings.enabled()
            && self.findings.launch.is_none()
            && !self.findings.overview
            && !self.findings.details
            && self.local.active.is_none()
            && let Some(view) = &app.state.review
            && let Some(i) = app.state.index(&app.changes)
            && self
                .findings
                .visible(
                    self.storage.as_deref().unwrap_or("default"),
                    &app.changes[i],
                )
                .is_some_and(|r| self.findings.selected < r.findings.len())
            && let Err(e) =
                self.local_action(&mut app.changes[i].clone(), &mut view.clone(), "start")
        {
            self.findings.open = false;
            self.notice = e;
            return;
        }
        self.restore_decisions();
        if self.findings.installed
            && !self.findings.batch
            && self.findings.launch.is_some()
            && key == Enter
            && self.local.active.is_none()
        {
            let (Some(view), Some(i)) = (&app.state.review, app.state.index(&app.changes)) else {
                return;
            };
            if let Err(e) =
                self.local_action(&mut app.changes[i].clone(), &mut view.clone(), "start")
            {
                self.notice = e;
                self.findings.open = false;
                return;
            }
        }
        let settings = if self.findings.installed
            && !self.findings.batch
            && (key == Enter && self.findings.launch.is_some()
                || matches!(key, Char('w' | 'a' | 'r' | 't')) && !self.findings.wording.editing)
        {
            let Some(i) = app.state.index(&app.changes) else {
                return;
            };
            let settings = if self.findings.launch.is_some() {
                self.review_settings(&app.changes[i])
            } else {
                self.writer_settings(&app.changes[i])
            };
            match settings {
                Ok(s) => Some(s),
                Err(e) => {
                    self.notice = e;
                    self.findings.open = false;
                    return;
                }
            }
        } else {
            None
        };
        let p = &mut self.findings;
        if settings.is_some() {
            p.wording.settings = settings.clone()
        }
        if p.wording.open {
            match key {
                PageDown => p.scroll.move_by(5),
                PageUp => p.scroll.move_by(-5),
                _ => p.wording.key(key, &mut self.local),
            }
            if !p.wording.open && self.local.groups.is_some() {
                p.open = false;
            }
            return;
        }
        if key == Esc {
            if std::mem::take(&mut p.more) {
                p.scroll = Reader::default();
                return;
            }
            if std::mem::take(&mut p.from_overview) {
                p.overview = true;
                p.show();
                return;
            }
            p.overview = false;
            p.open = false;
            p.launch = None;
            p.batch = false;
            p.preparing = None;
            p.proposed.clear();
            if let Some(a) = p.pending.take() {
                self.local.approval = Some(a)
            }
            return;
        }
        let Some(i) = app.state.index(&app.changes) else {
            return;
        };
        let c = &app.changes[i];
        let workspace = self.storage.as_deref().unwrap_or("default");
        match key {
            PageDown => p.scroll.move_by(5),
            PageUp => p.scroll.move_by(-5),
            F(3) => p.full = !p.full,
            Enter if p.overview => self.show_findings(app),
            _ if p.overview => (),
            Char('d') if p.batch && p.demo => {
                p.depth = match p.depth {
                    None => Some(Depth::Quick),
                    Some(Depth::Quick) => Some(Depth::Standard),
                    Some(Depth::Standard) => Some(Depth::Thorough),
                    Some(Depth::Thorough) => None,
                };
                self.prepare_batch(app);
            }
            Char('p') if p.batch => {
                p.paused = !p.paused;
                if p.installed {
                    self.inbox_confirmation()
                } else {
                    self.prepare_batch(app);
                }
            }
            Enter if p.batch && p.enabled() && !p.proposed.is_empty() => {
                for job in &p.proposed {
                    p.skipped
                        .remove(&(job.workspace.clone(), job.project.clone(), job.id));
                }
                p.queued.extend(p.proposed.drain(..));
                if p.checkpoint().is_err() {
                    p.proposed = p.queued.drain(..).collect();
                    self.notice = "Could not persist queue / no reviews started".into();
                    return;
                }
                p.marks.clear();
                p.batch = false;
                p.open = false;
                p.launch = None;
                p.selected = 0;
                p.details = false;
                self.launch_queued(app);
            }
            _ if p.batch => (),
            Char('c') if p.launch.is_some() => {
                p.open = false;
                p.launch = None;
                p.pending = None;
                self.open_context(app);
            }
            Enter if p.launch.is_some() && p.enabled() => {
                p.open = false;
                p.launch = None;
                let Some(a) = p.pending.take() else { return };
                let Some(change) = p.pinned(c) else {
                    return;
                };
                if a.material(workspace, &change).is_err() || p.launch_settings.take() != settings {
                    self.notice = "Review changed / approve context again".into();
                    return;
                }
                p.selected = 0;
                p.details = false;
                p.skipped
                    .remove(&(workspace.into(), c.project.clone(), c.id));
                if let Some(db) = &p.recovery
                    && db.save(&p.runs, std::iter::once(&a)).is_err()
                {
                    self.notice = "Could not persist intent / no review started".into();
                    return;
                }
                if let Some(review) = settings {
                    let (Some(db), Some(s)) = (&mut self.local.db, &mut self.local.active) else {
                        return;
                    };
                    if s.source.project != c.project
                        || s.source.id != c.id
                        || s.source
                            .comparison
                            .as_ref()
                            .is_none_or(|d| &d.pins != a.pins())
                    {
                        self.notice = "Reopen matching review".into();
                        return;
                    }
                    match rednib_infra::managed::agents::review(a, &change, review, |feed| {
                        db.update(s, |w, shown, generation| {
                            if w.agent_report != shown.agent_report {
                                return Err("Agent review changed");
                            }
                            w.agent_report = Some(feed.snapshot(generation));
                            Ok(())
                        })
                    }) {
                        Ok(feed) => {
                            p.active_run = Some((s.id, s.version));
                            p.follow(feed)
                        }
                        Err(e) => {
                            self.notice = e.to_string();
                            return;
                        }
                    }
                } else {
                    p.follow(simulate(a));
                }
                self.notice.clear();
            }
            _ if p.launch.is_some() => (),
            Char('w') if p.enabled() && !p.details && app.state.review.is_some() => {
                if let Some(s) = &self.local.active
                    && let Some(report) = p.visible(workspace, c)
                    && let Some(f) = report.findings.get(p.selected)
                    && s.source.id == c.id
                    && s.source.project == c.project
                    && p.assessment(workspace, c, p.selected).decision
                        == rednib_core::assessment::Decision::Accepted
                {
                    let pins = report.pins.clone();
                    let f = f.clone();
                    p.wording.show(s, &pins, &f);
                    p.scroll = Reader::default();
                }
            }
            Char('D' | 'X') if app.state.review.is_none() => (),
            Char('c' | 'p')
                if !p.details
                    && app.state.review.is_some()
                    && p.visible(workspace, c)
                        .is_some_and(|r| p.selected < r.findings.len()) =>
            {
                p.open = false;
                p.more = false;
                p.from_overview = false;
                self.submitted = Some(
                    if key == Char('p') {
                        "finding-note"
                    } else {
                        "finding-comment"
                    }
                    .into(),
                );
            }
            Tab => {
                p.more = false;
                p.details = !p.details;
                p.scroll = Reader::default()
            }
            Up | Down => {
                if let Some(report) = p.visible(workspace, c) {
                    let n = report.findings.len().max(1);
                    p.selected = (p.selected + if key == Down { 1 } else { n - 1 }) % n;
                    p.scroll = Reader::default();
                }
            }
            _ if !p.details => {
                let request_wording = self.resolved.as_ref().is_some_and(|cfg| {
                    if p.demo {
                        cfg.wording_on_accept(&format!("demo/{}", c.project))
                    } else {
                        cfg.wording_on_accept(&c.project)
                    }
                });
                if let Err(e) = p.assess(workspace, c, key, &mut self.local, request_wording) {
                    p.open = false;
                    self.notice = e;
                }
            }
            _ => (),
        }
    }
}

#[test]
#[cfg(target_os = "linux")]
#[ignore = "requires Linux user namespaces, Bubblewrap, Python and installed OpenCode v2"]
fn standalone_findings_reach_the_panel_during_manual_review() {
    use rednib_core::{
        context::Preview,
        managed::{Evidence, SignIn},
    };
    use rednib_infra::managed::sandbox;
    use std::time::{Duration, Instant};
    let mut app = App::load(&Demo);
    let mut controls = Controls::default();
    let source = Demo::pinned(&app.changes[0]).unwrap();
    let review = Default::default();
    let approval = Preview::new("default", &source, &Default::default(), &review)
        .approve()
        .unwrap();
    let home = tempfile::tempdir().unwrap();
    let root = home.path().to_owned();
    let prepare = move |_, model: &str| {
        assert_eq!(model, "test/fixture");
        let mut command = sandbox::isolated_command();
        command
            .args([
                "--",
                "/usr/bin/python3",
                "-I",
                "-c",
                include_str!("../../../checks/isolated_provider.py"),
            ])
            .arg(&root)
            .arg("panel");
        Ok(command)
    };
    let fixture = || Evidence {
        installed: true,
        sign_in: SignIn::Subscription(1),
        verified_model: Some("test/fixture".into()),
        policy_verified: true,
        isolation_verified: true,
        renewal_verified: true,
        provider_only: true,
        platform_enabled: true,
    };
    let until = Instant::now() + Duration::from_secs(45);
    let launch = sandbox::Launch {
        workspace: "default".into(),
        source: source.clone(),
        review,
        skills: home.path().into(),
    };
    controls
        .findings
        .follow(launch.execute(approval, until, fixture, prepare));
    app.state.selected = Some(app.changes[1].id);
    let mut streamed = false;
    while controls.findings.running() {
        assert!(Instant::now() < until);
        if !controls.poll_findings(&app) {
            std::thread::sleep(Duration::from_millis(5));
            continue;
        }
        assert_eq!(app.state.selected, Some(app.changes[1].id));
        assert!(
            controls
                .findings
                .visible("default", &app.changes[1])
                .is_none()
        );
        assert!(!controls.findings.open);
        let report = controls.findings.visible("default", &source).unwrap();
        streamed |= report.status == Status::Running && !report.findings.is_empty();
    }
    assert!(streamed);
    let report = controls.findings.visible("default", &source).unwrap();
    assert_eq!(report.status, Status::Complete);
    assert_eq!(report.covered, ["src/editor.rs"]);
    app.state.selected = Some(source.id);
    controls.show_findings(&app);
    let mut term = ratatui::Terminal::new(ratatui::backend::TestBackend::new(120, 36)).unwrap();
    term.draw(|frame| {
        crate::ui::draw(
            frame,
            &app,
            &mut controls,
            &mut crate::mouse::Hits::default(),
        )
    })
    .unwrap();
    let text: String = term
        .backend()
        .buffer()
        .content
        .iter()
        .map(|cell| cell.symbol())
        .collect();
    assert!(text.contains("Check restored position"));
}

#[test]
fn ten_jobs_recheck_guidance_identity_and_pins_without_stealing_focus() {
    use crate::controls::Command;
    use QueueAction::*;
    use std::fs;
    // Isolate the installed skill directory without changing other test threads.
    let home = tempfile::tempdir().unwrap();
    let Some(root) = std::env::var_os("REDNIB_QUEUE_FIXTURE") else {
        let mut child = std::process::Command::new(std::env::current_exe().unwrap());
        let status = child
            .env_clear()
            .env("HOME", home.path())
            .env("REDNIB_QUEUE_FIXTURE", home.path())
            .envs(std::env::vars_os().filter(|(key, _)| key == "LLVM_PROFILE_FILE"))
            .args([
                "--exact",
                "findings::ten_jobs_recheck_guidance_identity_and_pins_without_stealing_focus",
            ])
            .status()
            .unwrap();
        assert!(status.success());
        return;
    };
    let skill = std::path::PathBuf::from(root).join(".config/opencode/skills/review");
    fs::create_dir_all(skill.parent().unwrap()).unwrap();
    fs::create_dir(&skill).unwrap();
    fs::write(skill.join("SKILL.md"), "Check error handling").unwrap();
    let mut app = App::load(&Demo);
    let original = Demo::pinned(&app.changes[0]).unwrap();
    app.changes = (1..=10)
        .map(|id| Change {
            id,
            project: format!("repo{id}"),
            ..original.clone()
        })
        .collect();
    app.state.selected = Some(10);
    let file = home.path().join("config.toml");
    let config = "max_reviews=4\n[agent_limits]\nopencode=3\n[workspace]\nmax_reviews=5\ngithub='sam'\n[workspace.overrides.'demo/repo1'.review]\ndepth='thorough'\n[workspace.overrides.'demo/repo7'.review]\nskills=['review']\n";
    fs::write(&file, config).unwrap();
    let mut c = Controls::default();
    c.config = Some(file.clone());
    c.reload();
    c.findings.demo = true;
    for change in &app.changes {
        c.findings.toggle(change);
    }
    c.prepare_agent(&app);
    assert_eq!(c.findings.eligible(), 10);
    assert_eq!(c.findings.proposed[0].review.depth, Some(Depth::Thorough));
    for depth in [
        Some(Depth::Quick),
        Some(Depth::Standard),
        Some(Depth::Thorough),
        None,
        Some(Depth::Quick),
    ] {
        c.findings_key(&app, KeyCode::Char('d'));
        assert_eq!(c.findings.depth, depth);
        if depth.is_some() {
            assert!(c.findings.proposed.iter().all(|j| j.review.depth == depth));
        }
    }
    c.findings_key(&app, KeyCode::Char('p'));
    c.findings_key(&app, KeyCode::Enter);
    assert_eq!(c.findings.active_count(), 0);
    let label = |c: &Controls| {
        c.findings
            .waiting_label("default", &app.changes[9])
            .unwrap()
    };
    assert_eq!(label(&c), "Paused · 10");
    c.findings.adjust(First, "different", &app.changes[9]);
    c.queue_action(&app, Pause);
    let selected = app.state.selected.take();
    c.queue_action(&app, Resume);
    app.state.selected = selected;
    assert_eq!(label(&c), "Paused · 10");
    c.queue_action(&app, First);
    assert_eq!(label(&c), "Paused · 1");
    c.queue_action(&app, Last);
    c.queue_action(&app, Resume);
    assert_eq!(c.findings.active_count(), 3);
    assert_eq!(label(&c), "Queued · 7");
    c.queue_action(&app, Pause);
    for run in &mut c.findings.runs {
        run.report.status = Status::Empty;
    }
    c.launch_queued(&app);
    assert_eq!(c.findings.runs.len(), 3);
    let _ = c.invoke(&mut app, Command::AgentQueue(Resume));
    assert_eq!(c.findings.runs.len(), 6);
    assert_eq!(c.findings.active_count(), 3);
    c.storage = Some("other".into());
    c.queue_action(&app, CancelAll);
    assert_eq!(c.findings.active_count(), 3);
    assert!(c.findings.visible("other", &app.changes[0]).is_none());
    assert!(c.findings.waiting_label("other", &app.changes[9]).is_none());
    fs::write(skill.join("new-tool.sh"), "exit 1").unwrap();
    c.findings.queued[1].account = Some("other".into());
    app.changes[8].comparison.as_mut().unwrap().pins.head = "a".repeat(40).try_into().unwrap();
    for run in &mut c.findings.runs {
        run.report.status = Status::Empty;
    }
    c.launch_queued(&app);
    assert_eq!(c.findings.queued.len(), 4);
    assert!(c.findings.skipped.is_empty());
    c.storage = None;
    c.launch_queued(&app);
    assert_eq!(c.findings.runs.len(), 7);
    for change in &app.changes[6..9] {
        assert_eq!(
            c.findings.waiting_label("default", change).as_deref(),
            Some("Skipped")
        );
    }
    assert_eq!(app.state.selected, Some(10));
    assert_eq!(c.findings.runs.last().unwrap().id, 10);
    assert!(c.findings.visible("other", &app.changes[9]).is_none());
    c.queue_action(&app, Cancel);
    assert_eq!(
        c.findings
            .visible("default", &app.changes[9])
            .unwrap()
            .status,
        Status::Incomplete
    );
    assert!(c.local.active.is_none() && c.submitted.is_none());
}

#[test]
fn batch_limits_exclusions_and_cancellation() {
    use QueueAction::*;
    let app = App::load(&Demo);
    let mut c = Controls::default();
    let home = tempfile::tempdir().unwrap();
    let path = home.path().join("config.toml");
    c.config = Some(path.clone());
    c.findings.demo = true;
    for change in &app.changes {
        c.findings.toggle(change);
    }
    c.prepare_agent(&app);
    assert!(!c.findings.open);
    std::fs::write(path,"[workspace]\nmax_reviews=1\n[workspace.overrides.'demo/editor'.review]\nagent='unsupported'").unwrap();
    c.reload();
    c.prepare_agent(&app);
    assert!(
        c.findings
            .launch
            .as_ref()
            .unwrap()
            .iter()
            .any(|line| line.contains("Unsupported agent"))
    );
    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(120, 36)).unwrap();
    let draw = |c: &mut Controls,
                terminal: &mut ratatui::Terminal<ratatui::backend::TestBackend>| {
        terminal
            .draw(|frame| crate::ui::draw(frame, &app, c, &mut crate::mouse::Hits::default()))
            .unwrap();
        terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>()
    };
    assert!(draw(&mut c, &mut terminal).contains("Pause on start"));
    c.findings_key(&app, KeyCode::Enter);
    assert_eq!(c.findings.active_count(), 1);
    assert!(draw(&mut c, &mut terminal).contains("Queued"));
    let mut inbox = App::load(&Demo);
    let quit = crate::controls::Command::Review(rednib_core::Action::Quit);
    assert!(c.invoke(&mut inbox, quit).is_continue());
    assert!(draw(&mut c, &mut terminal).contains("Wait for agent reviews"));
    c.exit_key(&app, KeyCode::Char('w'));
    assert!(!c.ready_to_exit());
    assert!(draw(&mut c, &mut terminal).contains("Waiting for agent reviews"));
    c.exit_key(&app, KeyCode::Esc);
    assert!(c.exit.is_none());
    c.queue_action(&app, Pause);
    assert!(c.invoke(&mut inbox, quit).is_continue());
    c.exit_key(&app, KeyCode::Char('w'));
    assert!(draw(&mut c, &mut terminal).contains("Queue paused"));
    c.exit_key(&app, KeyCode::Esc);
    c.queue_action(&app, Resume);
    while c.findings.queued.len() > 1 {
        let job = c.findings.queued.back().unwrap();
        let change = app
            .changes
            .iter()
            .find(|c| job.matches("default", c))
            .unwrap();
        c.findings.adjust(Cancel, "default", change);
    }
    assert!(
        app.changes
            .iter()
            .any(|change| c.findings.waiting_label("default", change).as_deref() == Some("Queued"))
    );
    assert!(c.invoke(&mut inbox, quit).is_continue());
    c.exit_key(&app, KeyCode::Char('c'));
    assert!(c.ready_to_exit());
    assert!(!c.findings.running());
    assert_eq!(c.findings.runs.len(), 1);
    assert_eq!(c.findings.runs[0].report.status, Status::Incomplete);
    assert!(c.findings.runs[0].report.limitations[0].contains("Cancelled"));
    for b in crate::controls::bindings(true, false) {
        if matches!(b.command, crate::controls::Command::AgentQueue(_)) {
            assert!(!b.description().is_empty());
            assert_eq!(
                b.disabled(&app, &c).is_some(),
                b.command != crate::controls::Command::AgentQueue(Discard)
                    || c.findings.current("default", &app.changes[0]).is_none()
            );
        }
    }
}

#[test]
fn single_and_batch_confirmation_replace_only_the_matching_feed() {
    let app = App::load(&Demo);
    let home = tempfile::tempdir().unwrap();
    let mut controls = Controls::default();
    controls.config = Some(home.path().join("config.toml"));
    controls.reload();
    controls.findings.demo = true;
    controls.prepare_agent(&app);
    assert!(!controls.findings.running());
    controls.findings_key(&app, KeyCode::Enter);
    assert_eq!(controls.findings.active_count(), 1);
    let first = &app.changes[0];
    let second = &app.changes[1];
    let overview = controls.findings.overview("default", first).unwrap();
    assert_eq!((overview.approved, overview.omitted), (2, 0));
    controls.findings.runs[0].report.status = Status::Incomplete;
    controls.findings.toggle(first);
    controls.findings.toggle(second);
    controls.prepare_agent(&app);
    assert_eq!(controls.findings.eligible(), 2);
    for installed in [true, false] {
        controls.findings.installed = installed;
        let mut t = ratatui::Terminal::new(ratatui::backend::TestBackend::new(64, 24)).unwrap();
        t.draw(|f| crate::ui::draw(f, &app, &mut controls, &mut crate::mouse::Hits::default()))
            .unwrap();
        let text = t
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();
        assert!(text.contains("[Enter] Start reviews") && text.contains("[Esc] Cancel"));
    }
    controls.findings_key(&app, KeyCode::Enter);
    assert_eq!(controls.findings.runs.len(), 2);
    assert_eq!(controls.findings.active_count(), 2);
    assert!(controls.findings.visible("default", second).is_some());
    assert!(controls.findings.visible("other", second).is_none());
    assert!(controls.findings.marks.is_empty());
    let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while controls.findings.running() {
        assert!(std::time::Instant::now() < until);
        if !controls.poll_findings(&app) {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
    for source in [first, second] {
        let report = controls.findings.visible("default", source).unwrap();
        assert_eq!(report.status, Status::Complete);
        assert_eq!(report.findings.len(), 2);
        assert!(
            report
                .covered
                .contains(&format!("src/{}.rs", source.project))
        );
    }
    check_decisions(&mut controls, &app);
    check_inline_decisions(controls.findings.visible("default", first).unwrap());
    let mut open = App::load(&Demo);
    let _ = open.dispatch(rednib_core::Action::Open);
    let mut attached = App::load(&Demo);
    let finding = &controls
        .findings
        .visible("default", first)
        .unwrap()
        .findings[0];
    attached.state.review = Some(
        finding
            .view(first, open.state.review.as_ref().unwrap())
            .unwrap(),
    );
    let _ = controls.invoke(&mut attached, crate::controls::Command::Palette);
    assert_eq!(controls.results(&attached)[0].label, "Review findings");
    controls.dialog = None;
    controls.findings.details = false;
    controls.findings.selected = 0;
    controls.storage = Some("default".into());
    controls.findings_key(&open, KeyCode::Char('i'));
    assert!(controls.local.active.is_none() && !controls.notice.is_empty());
    controls.storage = None;
    let mut db = rednib_infra::sessions::Journal::shared(home.path()).unwrap();
    let session = db
        .start("demo", first, open.state.review.as_ref().unwrap())
        .unwrap();
    let id = session.id;
    controls.local.active = Some(session);
    controls.local.db = Some(db);
    controls.findings.decisions.clear();
    controls.show_findings(&open);
    controls.findings.selected = 0;
    controls.findings_key(&open, KeyCode::Char('m'));
    let compact = |c: &mut Controls, width| {
        let mut t = ratatui::Terminal::new(ratatui::backend::TestBackend::new(width, 24)).unwrap();
        t.draw(|f| crate::ui::draw(f, &open, c, &mut crate::mouse::Hits::default()))
            .unwrap();
        t.backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>()
    };
    for width in [48, 64, 79, 80, 95, 96, 120] {
        let text = compact(&mut controls, width);
        assert!(
            text.contains("[a] Accept") && text.contains("[Esc] Back"),
            "{text}"
        );
    }
    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(120, 36)).unwrap();
    let mut draw = |c: &mut Controls| {
        terminal
            .draw(|f| crate::ui::draw(f, &open, c, &mut crate::mouse::Hits::default()))
            .unwrap();
        terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>()
    };
    assert!(draw(&mut controls).contains("Private note"));
    let run = controls
        .findings
        .runs
        .iter()
        .position(|r| r.id == first.id && r.project == first.project)
        .unwrap();
    let mut copy = controls.findings.runs[run].report.findings[0].clone();
    copy.limitations.push("Second observation".into());
    controls.findings.runs[run]
        .report
        .findings
        .push(copy.clone());
    copy.evidence = "Contrary evidence".into();
    controls.findings.runs[run].report.findings.push(copy);
    let press = |c: &mut Controls, key| c.findings_key(&open, KeyCode::Char(key));
    press(&mut controls, 'm');
    press(&mut controls, 'l');
    assert!(controls.findings.marked_findings.is_empty());
    let screen = draw(&mut controls);
    assert!(screen.contains("Likely duplicate") && screen.contains("Contrary evidence"));
    press(&mut controls, 'D');
    assert!(draw(&mut controls).contains("Dismissed · Session"));
    assert!(
        !controls
            .findings
            .assessment("default", first, 2)
            .outstanding()
    );
    assert!(
        controls
            .findings
            .assessment("default", first, 3)
            .outstanding()
    );
    let pins = controls.findings.runs[run].report.pins.clone();
    assert!(
        controls
            .local
            .active
            .as_ref()
            .unwrap()
            .work
            .assessments
            .for_next_session()
            .at(&pins)
            .is_none()
    );
    press(&mut controls, 'X');
    assert!(draw(&mut controls).contains("Dismissed · Change"));
    let mut peer = rednib_infra::sessions::Journal::open(&home.path().join("scopes")).unwrap();
    let mut prior = peer
        .start("demo", first, open.state.review.as_ref().unwrap())
        .unwrap();
    prior.work.assessments = controls
        .local
        .active
        .as_ref()
        .unwrap()
        .work
        .assessments
        .clone();
    peer.finish(&mut prior, false).unwrap();
    let next = peer
        .start("demo", first, open.state.review.as_ref().unwrap())
        .unwrap();
    let inherited = next.work.assessments.at(&pins).unwrap();
    assert_eq!(inherited.originals().count(), 1);
    assert!(
        !inherited
            .get(&controls.findings.runs[run].report.findings[2])
            .outstanding()
    );
    let foreign = peer
        .start("other", first, open.state.review.as_ref().unwrap())
        .unwrap();
    assert!(foreign.work.assessments.at(&pins).is_none());
    press(&mut controls, 'u');
    press(&mut controls, 'u');
    assert!(
        controls
            .findings
            .assessment("default", first, 2)
            .outstanding()
    );
    press(&mut controls, 'g');
    assert_eq!(controls.findings.marked_findings, BTreeSet::from([0, 2]));
    press(&mut controls, 'l');
    assert!(draw(&mut controls).contains("Linked"));
    press(&mut controls, 'x');
    assert!(controls.findings.related("default", first).is_empty());
    assert!(controls.findings.related("missing", first).is_empty());
    controls.findings.selected = 99;
    assert!(controls.findings.related("default", first).is_empty());
    controls.findings.selected = 0;
    assert_eq!(controls.findings.runs[run].report.findings.len(), 4);
    controls.findings.runs[run].report.findings.truncate(2);
    press(&mut controls, 'm');
    for key in [' ', ' ', ' '] {
        controls.findings_key(&open, KeyCode::Char(key));
    }
    assert!(draw(&mut controls).contains("1 selected"));
    controls.findings_key(&open, KeyCode::Down);
    assert!(draw(&mut controls).contains("Unselected"));
    controls.findings_key(&open, KeyCode::Char(' '));
    controls.findings_key(&open, KeyCode::Char('d'));
    assert_eq!(
        controls
            .findings
            .overview("default", first)
            .unwrap()
            .findings,
        0
    );
    controls.findings_key(&open, KeyCode::Up);
    for (key, target) in [('c', "finding-comment"), ('p', "finding-note")] {
        controls.show_findings(&open);
        controls.findings_key(&open, KeyCode::Char(key));
        assert_eq!(controls.submitted.take().as_deref(), Some(target));
        let mut view = open.state.review.clone().unwrap();
        controls
            .local_action(&mut first.clone(), &mut view, target)
            .unwrap();
        let editor = controls.local.editor.as_mut().unwrap();
        assert_eq!(editor.item.original.path, first.files[view.open].path);
        assert!(editor.item.text.is_empty());
        editor.paste("Reviewer wording");
        controls.edit_key(crossterm::event::KeyEvent::new(
            KeyCode::Char('s'),
            crossterm::event::KeyModifiers::CONTROL,
        ));
    }
    controls.findings.selected = 0;
    let before = controls.local.active.as_ref().unwrap().work.clone();
    assert_eq!(before.items.len(), 2);
    std::fs::write(
        controls.config.as_ref().unwrap(),
        "[writing]\non_accept=false",
    )
    .unwrap();
    controls.reload();
    press(&mut controls, 'a');
    assert!(
        !controls
            .findings
            .assessment("default", first, 0)
            .wording_requested
    );
    press(&mut controls, 'r');
    let after = &controls.local.active.as_ref().unwrap().work;
    assert_eq!(before.items, after.items);
    assert_eq!(before.selection, after.selection);
    assert_eq!(before.records, after.records);
    controls.show_findings(&open);
    controls.findings.selected = controls.findings.runs[run]
        .report
        .findings
        .iter()
        .position(|f| f.path == before.items[0].original.path)
        .unwrap();
    press(&mut controls, 'w');
    assert!(!controls.findings.wording.open);
    std::fs::write(
        controls.config.as_ref().unwrap(),
        "[writing]\non_accept=true",
    )
    .unwrap();
    controls.reload();
    press(&mut controls, 'a');
    assert!(draw(&mut controls).contains("Review wording"));
    press(&mut controls, 'w');
    assert!(draw(&mut controls).contains("Writing…"));
    assert!(!draw(&mut controls).contains("Add to review"));
    assert!(compact(&mut controls, 80).contains("[m] More"));
    controls.findings_key(&open, KeyCode::Char('m'));
    for width in [64, 79, 80] {
        let text = compact(&mut controls, width);
        assert!(!text.contains("Add to review"));
        for label in ["[e] Edit", "[Esc] Back", "[r] Rewrite"] {
            assert!(text.contains(label), "{text}");
        }
    }
    controls.findings_key(&open, KeyCode::Char('m'));
    for key in ['t', 'r', 'e', '!', 'λ'] {
        press(&mut controls, key);
    }
    assert!(draw(&mut controls).contains("Editing"));
    assert!(
        !controls
            .findings
            .wording
            .poll(std::time::Instant::now() + std::time::Duration::from_secs(5))
    );
    for key in [
        KeyCode::Left,
        KeyCode::Right,
        KeyCode::Home,
        KeyCode::Backspace,
        KeyCode::End,
        KeyCode::Up,
        KeyCode::Backspace,
        KeyCode::Enter,
        KeyCode::PageDown,
        KeyCode::PageUp,
        KeyCode::Up,
        KeyCode::Enter,
    ] {
        controls.findings_key(&open, key);
    }
    assert!(draw(&mut controls).contains("Overlapping draft"));
    assert!(!draw(&mut controls).contains("Add to review"));
    press(&mut controls, 'x');
    assert!(!controls.findings.wording.open);
    press(&mut controls, 'w');
    assert!(
        controls
            .findings
            .wording
            .poll(std::time::Instant::now() + std::time::Duration::from_secs(2))
    );
    assert!(draw(&mut controls).contains("Proposed wording"));
    controls.findings_key(&open, KeyCode::Esc);
    press(&mut controls, 'w');
    press(&mut controls, 'S');
    assert!(draw(&mut controls).contains("Draft added"));
    press(&mut controls, 'w');
    assert!(!controls.findings.wording.open);
    assert_eq!(controls.local.active.as_ref().unwrap().work.items.len(), 3);
    press(&mut controls, 'r');
    controls.findings.selected = 0;
    std::fs::write(
        controls.config.as_ref().unwrap(),
        "[writing]\non_accept=false",
    )
    .unwrap();
    controls.reload();
    controls.findings.demo = false;
    press(&mut controls, 'a');
    assert!(
        !controls
            .findings
            .assessment("default", first, 0)
            .wording_requested
    );
    controls.findings.demo = true;
    controls.restore_decisions();
    controls.findings_key(&open, KeyCode::Char('i'));
    controls.findings_key(&open, KeyCode::Char('b'));
    controls.restore_decisions();
    let mut other = Controls::default();
    other.findings.demo = true;
    let mut peer = rednib_infra::sessions::Journal::shared(home.path()).unwrap();
    other.local.active = Some(peer.claim(id, false).unwrap());
    other.local.db = Some(peer);
    other.restore_decisions();
    other.restore_decisions();
    let restored = other.findings.assessment("default", first, 0);
    assert!(restored.blocking && restored.outstanding());
    assert!(!other.findings.running());
    other.findings_key(&open, KeyCode::Char('u'));
    assert!(!other.findings.assessment("default", first, 0).blocking);
    let mut answer = other.findings.runs[0].report.findings[0].clone();
    answer.category = "Saved answer".into();
    let pins = other.findings.runs[0].report.pins.clone();
    let before = other.findings.runs[0].report.findings.len();
    other
        .local
        .active
        .as_mut()
        .unwrap()
        .work
        .assessments
        .update(&pins, &answer, Action::Investigate);
    other.findings.runs[0].report.status = Status::Running;
    other.local.active.as_mut().unwrap().version += 1;
    other.restore_decisions();
    assert_eq!(other.findings.runs[0].report.findings.len(), before);
    assert!(other.findings.poll());
    other.restore_decisions();
    assert_eq!(other.findings.runs[0].report.findings.len(), before + 1);
    for _ in 0..2 {
        other.local.active.as_mut().unwrap().version += 1;
        other.restore_decisions();
        assert_eq!(other.findings.runs[0].report.findings.len(), before + 1);
    }
    controls.findings_key(&open, KeyCode::Char('d'));
    assert!(
        controls.notice.contains("another terminal"),
        "{}",
        controls.notice
    );
    other.local.active.as_mut().unwrap().source.id += 1;
    other.findings_key(&open, KeyCode::Char('r'));
    assert!(other.notice.contains("matching local review"));
    other.local.active.as_mut().unwrap().version += 1;
    other.restore_decisions();
}

#[cfg(test)]
fn check_decisions(c: &mut Controls, app: &App) {
    let first = &app.changes[0];
    let second = &app.changes[1];
    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(120, 36)).unwrap();
    let mut screen = |c: &mut Controls| {
        terminal
            .draw(|frame| crate::ui::draw(frame, app, c, &mut crate::mouse::Hits::default()))
            .unwrap();
        terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>()
    };
    c.show_findings(app);
    c.findings.selected = 0;
    let press = |c: &mut Controls, ch| c.findings_key(app, KeyCode::Char(ch));
    assert!(screen(c).contains("Needs review"));
    for (key, label) in [
        ('i', "Investigating"),
        ('a', "Wording requested"),
        ('a', "Wording requested"),
        ('b', "Blocking"),
        ('u', "Accepted"),
        ('r', "Needs review"),
        ('d', "Dismissed"),
        ('s', "Accepted"),
    ] {
        press(c, key);
        assert!(screen(c).contains(label));
        assert_eq!(c.findings.selected, 0);
    }
    assert!(!c.findings.assessment("default", first, 0).wording_requested);
    assert_eq!(c.findings.overview("default", first).unwrap().findings, 1);
    assert_eq!(c.findings.overview("default", second).unwrap().findings, 2);
    assert!(c.findings.assessment("other", first, 0).outstanding());
    press(c, 'n');
    press(c, 'd');
    assert_eq!(c.findings.selected, 1);
    press(c, 'm');
    assert!(screen(c).contains("Advance: on"));
    press(c, 'n');
    assert!(screen(c).contains("Advance: off"));
    c.findings_key(app, KeyCode::Esc);
    assert!(!c.findings.more && c.findings.open);
    press(c, 'a');
    assert_eq!(c.findings.overview("default", first).unwrap().findings, 0);
    assert!(c.local.active.is_none() && c.submitted.is_none());
    c.findings
        .assess("other", first, KeyCode::Char('d'), &mut c.local, true)
        .unwrap();
    c.findings.selected = 42;
    press(c, 'd');
    press(c, 'x');
    c.findings.overview = true;
    assert!(screen(c).contains("Outstanding"));
    c.findings.overview = false;
    c.findings_key(app, KeyCode::Tab);
    press(c, 'd');
    assert!(screen(c).contains("Reported coverage"));
    c.findings_key(app, KeyCode::Esc);
    assert!(!c.findings.open);
}

#[cfg(test)]
fn check_inline_decisions(report: &Report) {
    use crate::mouse::{Hits, Pointer, Target};
    use crossterm::event::{KeyModifiers, MouseEvent, MouseEventKind};
    use ratatui::{Terminal, backend::TestBackend, layout::Rect};
    let mut app = App::load(&Demo);
    let _ = app.dispatch(rednib_core::Action::Open);
    let source = &app.changes[0];
    let view = report.findings[1]
        .view(source, app.state.review.as_ref().unwrap())
        .unwrap();
    let home = tempfile::tempdir().unwrap();
    let mut db = rednib_infra::sessions::Journal::shared(home.path()).unwrap();
    let mut c = Controls::default();
    c.local.active = Some(db.start("demo", source, &view).unwrap());
    c.local.db = Some(db);
    c.findings.demo = true;
    let pinned = Demo::pinned(source).unwrap();
    let approval = rednib_core::context::Preview::new(
        "default",
        &pinned,
        &Default::default(),
        &Default::default(),
    )
    .approve()
    .unwrap();
    let mut feed = Feed::retained(&approval, &Default::default());
    feed.report = report.clone();
    feed.report.status = Status::Incomplete;
    c.findings.follow(feed);
    let render = |c: &mut Controls, app: &App, width| {
        let mut term = Terminal::new(TestBackend::new(width, 24)).unwrap();
        term.draw(|f| crate::ui::draw(f, app, c, &mut Hits::default()))
            .unwrap();
        term.backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>()
    };
    app.state.review = Some(view.clone());
    c.show_findings(&app);
    assert!(render(&mut c, &app, 80).contains("Incomplete · 2 remaining"));
    c.findings_key(&app, KeyCode::Char('b'));
    c.findings_key(&app, KeyCode::Esc);
    c.local.groups = c.inline_groups(&app.changes[0], &view);
    let mut hits = Hits::default();
    hits.add(
        Rect::new(0, 0, 10, 1),
        Target::Annotation(crate::groups::FINDINGS, None),
    );
    let mut pointer = Pointer::default();
    for kind in [MouseEventKind::ScrollUp, MouseEventKind::ScrollDown] {
        let _ = pointer.handle(
            MouseEvent {
                kind,
                column: 1,
                row: 0,
                modifiers: KeyModifiers::NONE,
            },
            &hits,
            &mut c,
            &mut app,
        );
        assert_eq!(c.inline_index(&app), Some(1));
    }
    c.findings.marked_findings.insert(0);
    c.group_key(&app, KeyCode::Char('a'));
    let text = render(&mut c, &app, 40);
    for label in [
        "Blocking",
        "Accepted",
        "Review wording",
        "Dismiss",
        "Investigate",
    ] {
        assert!(text.contains(label), "{label}: {text}");
    }
    assert!(
        c.findings
            .assessment("default", &app.changes[0], 0)
            .outstanding()
    );
    c.group_key(&app, KeyCode::Char('w'));
    c.findings_key(&app, KeyCode::Esc);
    assert!(
        c.findings
            .wording
            .poll(std::time::Instant::now() + std::time::Duration::from_secs(2))
    );
    assert_eq!(c.inline_index(&app), Some(1));
    assert!(!c.findings.open);
    c.group_key(&app, KeyCode::Char('w'));
    for width in [64, 79, 80] {
        let text = render(&mut c, &app, width);
        assert!(
            text.contains("[Enter] Add to review") && text.contains("[m] More"),
            "{text}"
        );
    }
    c.findings_key(&app, KeyCode::Esc);
    let removed = c.findings.runs[0].report.findings.pop().unwrap();
    assert!(render(&mut c, &app, 80).contains("Finding changed"));
    c.group_key(&app, KeyCode::Char('d'));
    assert!(
        c.findings
            .assessment("default", &app.changes[0], 0)
            .outstanding()
    );
    c.findings.runs[0].report.findings.push(removed);
    c.findings.advance = true;
    c.group_key(&app, KeyCode::Char('i'));
    assert_eq!(c.findings.selected, 0);
    assert!(c.findings.open && c.local.groups.is_none());
    assert!(c.local.active.unwrap().work.items.is_empty());
}

#[test]
fn live_results_and_progress_are_scoped_to_the_review() {
    let app = App::load(&Demo);
    let change = &app.changes[0];
    let pins = Demo::pinned(change).unwrap().comparison.unwrap().pins;
    let (tx, updates) = std::sync::mpsc::channel();
    let mut panel = Panel {
        demo: true,
        runs: vec![Feed {
            interrupted_before_launch: false,
            stop: std::sync::mpsc::channel().0,
            workspace: "one".into(),
            project: change.project.clone(),
            id: change.id,
            report: Report::new(pins.clone()),
            updates,
            patches: change.files.iter().map(|f| f.path.clone()).collect(),
            started: 0,
        }],
        ..Default::default()
    };
    assert!(panel.visible("two", change).is_none());
    assert!(panel.visible("one", &app.changes[1]).is_none());
    assert!(panel.visible("one", change).is_some());
    let mut done = Report::new(pins);
    done.status = Status::Empty;
    tx.send(done).unwrap();
    assert!(panel.poll());
    assert_eq!(
        panel.overview("one", change).unwrap().indicator(),
        "Review complete"
    );
    panel.adjust(QueueAction::Discard, "one", change);
    panel.runs[0].report.status = Status::Incomplete;
    assert_eq!(
        panel.overview("one", change).unwrap().indicator(),
        "Incomplete"
    );
    panel.adjust(QueueAction::Discard, "two", change);
    assert_eq!(panel.runs.len(), 1);
    panel.adjust(QueueAction::Discard, "one", change);
    assert!(panel.runs.is_empty());
}
