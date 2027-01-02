use super::{App, Approval, Change, Controls, Feed, KeyCode, Review, Status};
use rednib_core::context::Preview;
use rednib_infra::managed::agents;

#[derive(PartialEq, Eq)]
struct Plan {
    reviewer: String,
    manifest: String,
    source: Change,
    settings: Review,
    approval: Approval,
    previous: Option<i64>,
}

pub(crate) struct Panel {
    plan: Plan,
    feed: Option<Feed>,
    generation: Option<i64>,
    selected: usize,
}

impl Panel {
    pub fn text(&self) -> String {
        let plan = &self.plan;
        if let Some(feed) = &self.feed {
            let report = &feed.report;
            let mut text = format!(
                "Cross-PR findings / {:?} / Total: {}\n",
                report.status,
                report.findings.len()
            );
            if report.status == Status::Running {
                text.push_str("Esc stops local work. Provider outcome may be unknown.\n");
            } else {
                text.push_str("R Preview another run\n");
            }
            if let Some(f) = report.findings.get(self.selected) {
                text.push_str(&format!("Left/Right Select / N Keep as private stack note\n{} of {} / {:?} / {} {:?} {}-{}\n{}\n{}\n{}\n{}\n",
                    self.selected+1, report.findings.len(), f.severity, f.path, f.side, f.first, f.last, f.message, f.evidence, f.remedy, f.limitations.join("\n")));
            }
            return format!("{text}{}\n{}", report.limitations.join("\n"), plan.manifest);
        }
        let settings = &plan.settings;
        let mut text = format!(
            "Enter Start one combined review / Esc Cancel\nOpenCode / {} / active subscription / no tools or OS sandbox\nNo member drafts, notes or findings. Nothing published.\n",
            settings.model.as_deref().unwrap_or_default()
        );
        if plan.previous.is_some() {
            text.push_str("Replaces the previous integration report for this local review.\n");
        }
        for path in settings
            .criteria
            .iter()
            .chain(settings.skills.iter())
            .flatten()
        {
            text.push_str(&format!("Guidance: {path}\n"));
        }
        for instruction in &settings.personal {
            text.push_str(&format!("Personal guidance: {instruction}\n"));
        }
        let (workspace, _, _) = plan.approval.target();
        for material in plan.approval.material(workspace, &plan.source).unwrap() {
            text.push_str(&format!("{}\n{}\n", material.label, material.text));
        }
        text
    }
}

impl Controls {
    fn integration_plan(&self, app: &App) -> Result<Plan, String> {
        let stack = self
            .explorer
            .stack
            .as_ref()
            .filter(|_| self.explorer.can_identify())
            .ok_or("Refresh the stack")?;
        let manifest = stack.manifest();
        let mut source =
            app.changes[app.state.index(&app.changes).ok_or("Reopen the stack")?].clone();
        let session = self.local.active.as_ref().ok_or("Start a local review")?;
        if session.source.id != source.id || session.source.project != source.project {
            return Err("Reopen the original member".into());
        }
        source.description = format!(
            "Review interactions across these PRs in the cumulative patch. Report findings against the combined lines only.\n{manifest}"
        );
        let access = self.explorer.access.as_ref().ok_or("Reconnect to GitHub")?;
        for patch in &mut source.comparison.as_mut().unwrap().files {
            if patch.withheld(&access.policy.collapse) {
                patch.patch = None;
            }
        }
        let settings = self.review_settings(&source)?;
        let workspace = self.storage.as_deref().unwrap_or("default");
        let approval =
            Preview::new(workspace, &source, &Default::default(), &settings).approve()?;
        let size: usize = approval
            .patch_paths()
            .map(|p| p.len() + approval.patch(p).unwrap().len())
            .sum();
        if size == 0 || size > 512 * 1024 {
            return Err("Need eligible combined patches within 512 KiB".into());
        }
        let previous = session
            .work
            .integration_report
            .as_ref()
            .map(|(_, r)| r.generation);
        Ok(Plan {
            reviewer: access.reviewer(),
            manifest,
            source,
            settings,
            approval,
            previous,
        })
    }

    pub(crate) fn open_integration(&mut self, app: &App) {
        let plan = match self.integration_plan(app) {
            Ok(plan) => plan,
            Err(e) => {
                self.notice = e;
                return;
            }
        };
        let feed = self
            .local
            .active
            .as_ref()
            .unwrap()
            .work
            .integration_report
            .as_ref()
            .filter(|(manifest, _)| *manifest == plan.manifest)
            .and_then(|(_, report)| Feed::restore(&plan.approval, report));
        self.integration = Some(Panel {
            plan,
            feed,
            generation: None,
            selected: 0,
        });
        self.configuration = Default::default();
        self.inspect = true;
    }

    fn start_integration(&mut self, app: &App) -> Result<(), String> {
        let plan = self.integration_plan(app)?;
        if self.integration.as_ref().unwrap().plan != plan {
            return Err("Settings or comparison changed / inspect again".into());
        }
        let access = self.explorer.access.clone().unwrap();
        let stack = self.explorer.stack.clone().unwrap();
        let verify = Box::new(move || {
            let api = access
                .connect(Default::default())
                .map_err(|_| "Cannot verify GitHub account")?;
            stack
                .verify(&api)
                .map_err(|_| "Stack changed / no inference requested")
        });
        let s = self.local.active.as_mut().unwrap();
        let db = self.local.db.as_mut().unwrap();
        let feed = agents::checked_review(
            plan.approval,
            &plan.source,
            plan.settings,
            |feed| {
                db.update(s, |w, base, generation| {
                    if w.paused
                        || w.setup != base.setup
                        || w.integration_report.as_ref().map(|(_, r)| r.generation) != plan.previous
                    {
                        return Err("Review changed before launch");
                    }
                    w.integration_report = Some((plan.manifest, feed.snapshot(generation)));
                    Ok(())
                })
            },
            verify,
        )
        .map_err(|e| e.to_string())?;
        let panel = self.integration.as_mut().unwrap();
        panel.feed = Some(feed);
        panel.generation = Some(s.version);
        panel.plan.previous = Some(s.version);
        self.configuration = Default::default();
        Ok(())
    }

    fn save_integration(&mut self) -> Result<(), String> {
        let panel = self.integration.as_ref().unwrap();
        let generation = panel.generation.ok_or("Missing integration generation")?;
        let feed = panel.feed.as_ref().unwrap();
        self.local
            .db
            .as_mut()
            .unwrap()
            .update(self.local.active.as_mut().unwrap(), |w, _, _| {
                let (_, saved) = w
                    .integration_report
                    .as_mut()
                    .filter(|(m, r)| *m == panel.plan.manifest && r.generation == generation)
                    .ok_or("Integration review superseded")?;
                *saved = feed.snapshot(generation);
                Ok(())
            })
            .map_err(|e| e.to_string())
    }

    pub(crate) fn close_integration(&mut self) {
        if let Some(mut panel) = self.integration.take()
            && let Some(feed) = &mut panel.feed
        {
            feed.cancel();
        }
    }

    pub(crate) fn poll_integration(&mut self) -> bool {
        let Some(panel) = &mut self.integration else {
            return false;
        };
        if self.explorer.stack_changed {
            self.close_integration();
            self.inspect = false;
            self.notice = "Stack changed / integration review stopped".into();
            return true;
        }
        let Some(feed) = panel
            .feed
            .as_mut()
            .filter(|f| f.report.status == Status::Running)
        else {
            return false;
        };
        match feed.updates.try_recv() {
            Ok(report) if report.pins == feed.report.pins => feed.report = report,
            Err(super::TryRecvError::Empty) => return false,
            _ => feed.report.status = Status::Incomplete,
        }
        if let Err(e) = self.save_integration() {
            self.close_integration();
            self.inspect = false;
            self.notice = e;
        }
        true
    }

    pub(crate) fn integration_key(&mut self, app: &mut App, key: KeyCode) -> bool {
        let panel = self.integration.as_mut().unwrap();
        match (&panel.feed, key) {
            (None, KeyCode::Enter) => {
                if let Err(e) = self.start_integration(app) {
                    self.notice = e;
                    self.close_integration();
                    self.inspect = false;
                }
            }
            (Some(feed), KeyCode::Char('r' | 'R')) if feed.report.status != Status::Running => {
                panel.feed = None;
                panel.selected = 0;
                self.configuration = Default::default();
            }
            (Some(feed), KeyCode::Left | KeyCode::Right) => {
                panel.selected = panel
                    .selected
                    .saturating_add_signed(if key == KeyCode::Left { -1 } else { 1 })
                    .min(feed.report.findings.len().saturating_sub(1));
                self.configuration = Default::default();
            }
            (Some(feed), KeyCode::Char('n' | 'N')) if !feed.report.findings.is_empty() => {
                let finding = feed.report.findings[panel.selected].clone();
                self.close_integration();
                self.inspect = false;
                let i = app.state.index(&app.changes).unwrap();
                let v = app.state.review.as_mut().unwrap();
                self.notice = finding
                    .view(&app.changes[i], v)
                    .map_err(str::to_owned)
                    .and_then(|mut cursor| {
                        let message =
                            self.local_action(&mut app.changes[i], &mut cursor, "stack-note")?;
                        *v = cursor;
                        self.local.editor.as_mut().unwrap().insert(&finding.message);
                        Ok(message)
                    })
                    .unwrap_or_else(|e| e);
            }
            _ => return false,
        }
        true
    }
}

#[cfg(all(test, target_os = "linux"))]
pub(super) fn check_failures(c: &mut Controls, app: &mut App) {
    use crate::controls::Command::Integration;
    let i = app.state.index(&app.changes).unwrap();
    app.changes[i].project.push('x');
    let _ = c.invoke(app, Integration);
    assert!(c.notice.contains("original member"));
    app.changes[i].project.pop();
    let _ = c.invoke(app, Integration);
    assert!(!c.poll_integration());
    let p = c.integration.as_mut().unwrap();
    p.plan.settings.criteria = Some(vec!["review.md".into()]);
    p.plan.settings.personal.push("Check ordering".into());
    assert!(
        p.text()
            .contains("Guidance: review.md\nPersonal guidance: Check ordering")
    );
    let _ = c.key(app, KeyCode::Esc.into());
    let uid = c.explorer.access.as_ref().unwrap().uid;
    c.explorer.access.as_mut().unwrap().uid += 1;
    let _ = c.invoke(app, Integration);
    let _ = c.key(app, KeyCode::Enter.into());
    super::installed_tests::until(|| {
        c.poll_integration();
        c.integration
            .as_ref()
            .unwrap()
            .feed
            .as_ref()
            .unwrap()
            .report
            .status
            != Status::Running
    });
    c.explorer.access.as_mut().unwrap().uid = uid;
    let p = c.integration.as_mut().unwrap();
    let feed = p.feed.as_mut().unwrap();
    assert_eq!(feed.report.status, Status::Incomplete);
    feed.report.status = Status::Running;
    feed.updates = std::sync::mpsc::channel().1;
    p.generation = Some(-1);
    assert!(c.poll_integration());
    assert!(c.notice.contains("superseded"));
    assert!(c.integration.is_none());
}
