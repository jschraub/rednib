use crate::{Controls, controls::Reader};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use rednib_app::App;
use rednib_core::{
    comparison::Commit,
    context::{GUIDANCE, Preview},
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc,
};

pub struct Panel {
    pub preview: Preview,
    pub detail: Option<usize>,
    pub status: String,
    pub guidance: Vec<&'static str>,
    loading: Option<mpsc::Receiver<Result<String, String>>>,
    stop: Arc<AtomicBool>,
    target: Option<Commit>,
}
impl Drop for Panel {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed)
    }
}
impl Controls {
    pub fn open_context(&mut self, app: &App) {
        let Some(i) = app.state.index(&app.changes) else {
            return;
        };
        let change = &app.changes[i];
        let fixture = self
            .findings
            .demo
            .then(|| rednib_infra::Demo::pinned(change))
            .flatten();
        let change = fixture.as_ref().unwrap_or(change);
        let empty = Default::default();
        let work = self.local.active.as_ref().map_or(&empty, |s| &s.work);
        let Some(config) = &self.resolved else {
            self.notice = "Check configuration first".into();
            return;
        };
        let effective = match config.criteria(&change.project, &work.setup) {
            Ok(e) => e,
            Err(e) => {
                self.notice = e;
                return;
            }
        };
        let mut preview = Preview::new(
            self.storage.as_deref().unwrap_or("default"),
            change,
            work,
            &effective.review,
        );
        let target = change.comparison.as_ref().map(|d| d.pins.target.clone());
        let workspace = self.storage.as_deref().unwrap_or("default");
        for other in &app.changes {
            if other.id != change.id
                && config.workspace.repositories.contains(&other.project)
                && !config
                    .workspace
                    .exclude
                    .iter()
                    .any(|repo| repo.eq_ignore_ascii_case(&other.project))
            {
                let _ = preview.related(workspace, other);
            }
        }
        let guidance = if target.is_some()
            && self
                .explorer
                .access
                .as_ref()
                .is_some_and(|a| a.repo == change.project && a.pull.id == change.id)
        {
            GUIDANCE.to_vec()
        } else {
            preview
                .excluded
                .push("Target guidance unavailable / no verified source".into());
            vec![]
        };
        self.local.approval = None;
        self.context = Some(Panel {
            preview,
            detail: None,
            status: String::new(),
            guidance,
            loading: None,
            stop: Arc::new(AtomicBool::new(false)),
            target,
        });
        self.configuration = Reader::default();
        self.inspect = true;
    }
    pub fn context_poll(&mut self) -> bool {
        let Some(p) = &mut self.context else {
            return false;
        };
        let Some(rx) = &p.loading else { return false };
        let result = match rx.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return false,
            Err(_) => Err("Target read interrupted".into()),
            Ok(r) => r,
        };
        p.loading = None;
        let path = p.guidance.remove(0);
        match result.and_then(|text| {
            if text.is_empty() {
                return Err("Empty guidance".into());
            }
            p.preview
                .target(p.target.as_ref().unwrap(), path, &text)
                .map_err(String::from)
        }) {
            Ok(()) => {
                self.configuration.row = (p.preview.choices.len() - 1) as u16;
                p.status = "Inspect with Enter before trusting this version".into();
            }
            Err(e) => {
                p.status = format!("{path}: {e}");
                p.preview.excluded.push(p.status.clone());
            }
        }
        true
    }
    pub fn context_key(&mut self, app: &App, key: KeyEvent) {
        use KeyCode::*;
        let Some(p) = &mut self.context else { return };
        let row = usize::from(self.configuration.row);
        match key.code {
            Esc => {
                if let Some(index) = p.detail.take() {
                    self.configuration.row = index as u16;
                } else {
                    self.context = None;
                    self.inspect = false;
                }
            }
            Up => self.configuration.move_by(-1),
            Down => self.configuration.move_by(1),
            PageUp => self.configuration.move_by(-10),
            PageDown => self.configuration.move_by(10),
            _ if p.detail.is_some() || p.loading.is_some() => (),
            Enter if row < p.preview.choices.len() => {
                p.preview.choices[row].inspect();
                p.detail = Some(row);
                self.configuration.row = 0;
            }
            Enter if row < p.preview.choices.len() + p.guidance.len() => {
                let Some(access) = self.explorer.access.clone() else {
                    return;
                };
                let Some(target) = p.target.clone() else {
                    return;
                };
                p.guidance.swap(0, row - p.preview.choices.len());
                let path = p.guidance[0];
                let (tx, rx) = mpsc::channel();
                let stop = p.stop.clone();
                p.loading = Some(rx);
                p.status = format!("Reading {path} at {} / Esc cancel", target.short());
                std::thread::spawn(move || {
                    let result = access.source(&target, path, stop, 65536).and_then(|bytes| {
                        String::from_utf8(bytes).map_err(|_| "Unsupported encoding".into())
                    });
                    let _ = tx.send(result);
                });
            }
            Char(' ') if row < p.preview.choices.len() => {
                p.status = p.preview.choices[row]
                    .toggle()
                    .err()
                    .unwrap_or_default()
                    .into();
            }
            Char('s') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                let Some(i) = app.state.index(&app.changes) else {
                    return;
                };
                match p.preview.approve().and_then(|a| {
                    let fixture = self
                        .findings
                        .demo
                        .then(|| rednib_infra::Demo::pinned(&app.changes[i]))
                        .flatten();
                    a.material(
                        self.storage.as_deref().unwrap_or("default"),
                        fixture.as_ref().unwrap_or(&app.changes[i]),
                    )?;
                    Ok(a)
                }) {
                    Ok(a) => {
                        self.local.approval = Some(a);
                        self.context = None;
                        self.inspect = false;
                        self.notice = "Context approved for one run / No agent started".into();
                        if app.state.review.is_none() {
                            self.prepare_agent(app);
                        }
                    }
                    Err(e) => p.status = e.into(),
                }
            }
            _ => (),
        }
    }
}
