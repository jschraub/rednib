use crate::{Controls, controls::Reader};
use crossterm::event::KeyCode;
use rednib_app::App;
use rednib_core::{
    Change,
    context::Approval,
    findings::{Report, Status},
};
use rednib_infra::{Demo, settings::Reveal};
use std::sync::mpsc::{Receiver, TryRecvError};

#[derive(Default)]
pub struct Panel {
    pub demo: bool,
    pub open: bool,
    pub overview: bool,
    from_overview: bool,
    pub full: bool,
    pub details: bool,
    pub selected: usize,
    pub scroll: Reader,
    pub launch: Option<Vec<String>>,
    pending: Option<Approval>,
    run: Option<Run>,
}
struct Run {
    workspace: String,
    project: String,
    id: u64,
    report: Report,
    updates: Receiver<Report>,
    revealed: bool,
    omitted: usize,
}
impl Panel {
    pub fn running(&self) -> bool {
        self.run
            .as_ref()
            .is_some_and(|r| r.report.status == Status::Running)
    }
    pub fn show(&mut self) {
        self.open = true;
        self.scroll = Reader::default();
    }
    pub fn poll(&mut self) -> bool {
        let Some(run) = &mut self.run else {
            return false;
        };
        if run.report.status != Status::Running {
            return false;
        }
        match run.updates.try_recv() {
            Ok(report) if report.pins == run.report.pins => run.report = report,
            Err(TryRecvError::Empty) => return false,
            _ => run.report.status = Status::Incomplete,
        }
        true
    }
    fn current(&self, workspace: &str, c: &Change) -> Option<&Run> {
        self.run.as_ref().filter(|r| {
            r.workspace == workspace
                && r.project == c.project
                && r.id == c.id
                && c.tree_revision.is_none()
                && c.comparison
                    .as_ref()
                    .is_none_or(|d| d.pins == r.report.pins)
        })
    }
    pub fn visible(&self, workspace: &str, c: &Change, reveal: Reveal) -> Option<&Report> {
        let r = self.current(workspace, c)?;
        (r.revealed || reveal == Reveal::Live || (reveal == Reveal::Completion && !self.running()))
            .then_some(&r.report)
    }
    pub fn overview(&self, workspace: &str, c: &Change, reveal: Reveal) -> Option<Overview> {
        let r = self.current(workspace, c)?;
        Some(Overview {
            status: r.report.status,
            findings: self
                .visible(workspace, c, reveal)
                .map(|report| report.findings.len()),
            covered: r.report.covered.len(),
            omitted: r.omitted,
            approved: c.files.len().saturating_sub(r.omitted),
        })
    }
}
pub struct Overview {
    pub status: Status,
    pub findings: Option<usize>,
    pub covered: usize,
    pub approved: usize,
    pub omitted: usize,
}
impl Overview {
    pub fn indicator(&self) -> String {
        match (self.status, self.findings) {
            (Status::Running, _) => "Reviewing…".into(),
            (Status::Incomplete, _) => "Incomplete".into(),
            (_, None) => "Findings hidden".into(),
            (_, Some(0)) => "Review complete".into(),
            (_, Some(1)) => "1 finding".into(),
            (_, Some(n)) => format!("{n} findings"),
        }
    }
}
impl Controls {
    pub fn show_findings(&mut self, app: &App) {
        self.findings.from_overview = std::mem::take(&mut self.findings.overview);
        if let Some(view) = &app.state.review
            && let Some(i) = app.state.index(&app.changes)
            && let Some(file) = app.changes[i].files.get(view.open)
            && let Some(report) = self.findings.visible(
                self.storage.as_deref().unwrap_or("default"),
                &app.changes[i],
                self.prefs.reveal,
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
    pub fn prepare_agent(&mut self, app: &App) {
        if !self.findings.demo || self.findings.running() {
            return;
        }
        let Some(i) = app.state.index(&app.changes) else {
            return;
        };
        let Some(change) = Demo::pinned(&app.changes[i]) else {
            self.notice = "Demo comparison unavailable".into();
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
        let mut lines = vec![
            format!("{} #{} / {}", change.project, change.id, change.title),
            "Simulated responses only. No provider connection.".into(),
            "Included context".into(),
        ];
        lines.extend(material.iter().map(|m| format!("  {}", m.label)));
        lines.push(format!(
            "{} of {} patches selected",
            approval.patch_paths().count(),
            change.files.len()
        ));
        if self.findings.run.is_some() {
            lines.push("Starting replaces the previous demo results.".into())
        }
        self.findings.pending = Some(approval);
        self.findings.launch = Some(lines);
        self.findings.show();
    }
    pub fn findings_key(&mut self, app: &App, key: KeyCode) {
        use KeyCode::*;
        let p = &mut self.findings;
        if key == Esc {
            if std::mem::take(&mut p.from_overview) {
                p.overview = true;
                p.show();
                return;
            }
            p.overview = false;
            p.open = false;
            p.launch = None;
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
            Char('c') if p.launch.is_some() => {
                p.open = false;
                p.launch = None;
                p.pending = None;
                self.open_context(app);
            }
            Enter if p.launch.is_some() && p.demo => {
                p.open = false;
                p.launch = None;
                let Some(a) = p.pending.take() else { return };
                let Some(change) = Demo::pinned(c) else {
                    return;
                };
                if a.material(workspace, &change).is_err() {
                    self.notice = "Review changed / approve context again".into();
                    return;
                }
                p.selected = 0;
                p.details = false;
                p.run = Some(Run {
                    workspace: workspace.into(),
                    project: c.project.clone(),
                    id: c.id,
                    omitted: c.files.len().saturating_sub(a.patch_paths().count()),
                    report: Report::new(a.pins().clone()),
                    updates: rednib_infra::managed::results::simulate(a),
                    revealed: false,
                });
                self.notice.clear();
            }
            _ if p.launch.is_some() => (),
            Char('v') => {
                self.prefs.reveal = match self.prefs.reveal {
                    Reveal::Live => Reveal::Completion,
                    Reveal::Completion => Reveal::Manual,
                    Reveal::Manual => Reveal::Live,
                };
                if let Some(run) = &mut p.run {
                    run.revealed = false
                }
            }
            Char('r') if p.current(workspace, c).is_some() => {
                p.run.as_mut().unwrap().revealed = true
            }
            Tab => {
                p.details = !p.details;
                p.scroll = Reader::default()
            }
            Up | Down => {
                if let Some(report) = p.visible(workspace, c, self.prefs.reveal) {
                    let n = report.findings.len().max(1);
                    p.selected = (p.selected + if key == Down { 1 } else { n - 1 }) % n;
                    p.scroll = Reader::default();
                }
            }
            _ => (),
        }
    }
}

#[test]
fn reveal_and_progress_are_scoped_to_the_review() {
    let app = App::load(&Demo);
    let change = &app.changes[0];
    let pins = Demo::pinned(change).unwrap().comparison.unwrap().pins;
    let (tx, updates) = std::sync::mpsc::channel();
    let mut panel = Panel {
        demo: true,
        run: Some(Run {
            workspace: "one".into(),
            project: change.project.clone(),
            id: change.id,
            report: Report::new(pins.clone()),
            updates,
            revealed: false,
            omitted: 0,
        }),
        ..Default::default()
    };
    assert!(panel.visible("two", change, Reveal::Live).is_none());
    assert!(
        panel
            .visible("one", &app.changes[1], Reveal::Live)
            .is_none()
    );
    assert!(panel.visible("one", change, Reveal::Live).is_some());
    assert!(panel.visible("one", change, Reveal::Completion).is_none());
    let mut done = Report::new(pins);
    done.status = Status::Empty;
    tx.send(done).unwrap();
    assert!(panel.poll());
    assert!(panel.visible("one", change, Reveal::Completion).is_some());
    assert!(panel.visible("one", change, Reveal::Manual).is_none());
    let hidden = panel.overview("one", change, Reveal::Manual).unwrap();
    assert_eq!(hidden.findings, None);
    assert_eq!(hidden.indicator(), "Findings hidden");
    assert_eq!(
        panel
            .overview("one", change, Reveal::Live)
            .unwrap()
            .indicator(),
        "Review complete"
    );
    panel.run.as_mut().unwrap().report.status = Status::Incomplete;
    assert_eq!(
        panel
            .overview("one", change, Reveal::Manual)
            .unwrap()
            .indicator(),
        "Incomplete"
    );
}
