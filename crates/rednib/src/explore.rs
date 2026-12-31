use rednib_app::App;
use rednib_core::{
    Change, Diff, Pane, Review,
    comparison::Commit,
    source::{Side, SourceLine},
};
use rednib_infra::{
    config::Credential,
    github::{Github, Listing},
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc,
};
#[derive(Clone)]
pub struct Access {
    pub store: rednib_infra::repository::Store,
    pub policy: rednib_infra::strategy::Fetch,
    pub login: String,
    pub uid: u64,
    pub credential: Credential,
    pub repo: String,
}
impl Access {
    fn connect(&self, stop: Arc<AtomicBool>) -> Result<Github, String> {
        let mut api =
            Github::authenticate(&self.login, &self.credential).map_err(|e| e.advice())?;
        if api.account.id != self.uid {
            return Err("Account changed".into());
        }
        api.cancel_when(stop);
        Ok(api)
    }
}
struct Snapshot {
    files: Vec<Diff>,
    revision: Option<Commit>,
    view: Review,
    listing: Option<Listing>,
}
enum Response {
    Note(String),
    Tree(Commit, Side, Listing),
    File(usize, Diff),
}
struct Job {
    stop: Arc<AtomicBool>,
    rx: mpsc::Receiver<Result<Response, String>>,
    start: (usize, usize, usize, Pane),
}
impl Drop for Job {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed)
    }
}
#[derive(Default)]
pub struct Explorer {
    pub access: Option<Access>,
    back: Vec<Snapshot>,
    forward: Vec<Snapshot>,
    listing: Option<Listing>,
    job: Option<Job>,
}
fn location(v: &Review) -> (usize, usize, usize, Pane) {
    (v.open, v.highlighted, v.line, v.focus)
}
fn full(path: String, side: Side, bytes: Vec<u8>) -> Result<Diff, String> {
    let text = String::from_utf8(bytes).map_err(|_| "Binary or non-UTF8 content")?;
    if text.contains('\0') {
        return Err("Binary content".into());
    }
    Ok(Diff {
        path,
        lines: text
            .lines()
            .enumerate()
            .map(|(i, s)| SourceLine {
                before: (side == Side::Before).then_some(i + 1),
                after: (side == Side::After).then_some(i + 1),
                text: s.into(),
                hunk: 1,
                aligned: i,
                peer: None,
            })
            .collect(),
    })
}
impl Explorer {
    fn start(
        &mut self,
        v: &Review,
        work: impl FnOnce(Arc<AtomicBool>) -> Result<Response, String> + Send + 'static,
    ) {
        let (tx, rx) = mpsc::channel();
        let stop = Arc::<AtomicBool>::default();
        let flag = stop.clone();
        std::thread::spawn(move || {
            let _ = tx.send(work(flag));
        });
        self.job = Some(Job {
            stop,
            rx,
            start: location(v),
        });
    }
    fn swap(&mut self, c: &mut Change, v: &mut Review, mut s: Snapshot) -> Snapshot {
        std::mem::swap(&mut c.files, &mut s.files);
        std::mem::swap(&mut c.tree_revision, &mut s.revision);
        std::mem::swap(v, &mut s.view);
        std::mem::swap(&mut self.listing, &mut s.listing);
        s
    }
    pub fn back(&mut self, app: &mut App) -> bool {
        if self.job.take().is_some() {
            return true;
        }
        let Some(i) = app.state.index(&app.changes) else {
            return false;
        };
        if let Some(v) = &mut app.state.review
            && v.origin.is_none()
            && let Some(s) = self.back.pop()
        {
            let old = self.swap(&mut app.changes[i], v, s);
            self.forward.push(old);
            return true;
        }
        false
    }
    pub fn action(
        &mut self,
        c: &mut Change,
        v: &mut Review,
        action: &str,
    ) -> Result<String, String> {
        if let Some(command) = action.strip_prefix("repo ") {
            let access = self.access.clone().ok_or("Select a connected repository")?;
            let pins = c.comparison.as_ref().map(|d| d.pins.clone());
            let command = command.to_owned();
            self.start(v, move |stop| {
                access
                    .policy
                    .command(&access.store, &command, pins.as_ref(), &stop)
                    .map(Response::Note)
                    .map_err(|e| e.to_string())
            });
            return Ok("Repository operation / Esc Cancel".into());
        }
        if action == "forward" {
            let s = self.forward.pop().ok_or("No forward position")?;
            let old = self.swap(c, v, s);
            self.back.push(old);
            return Ok("Restored".into());
        }
        if action == "link" {
            let a = v.anchor(c).ok_or("Select a source line")?;
            let rev = a.revision.ok_or("No hosted revision")?;
            let path: String = a
                .path
                .bytes()
                .map(|b| {
                    if b.is_ascii_alphanumeric() || b"/._-".contains(&b) {
                        (b as char).to_string()
                    } else {
                        format!("%{b:02X}")
                    }
                })
                .collect();
            return Ok(format!(
                "https://github.com/{}/blob/{rev}/{path}#L{}",
                c.project, a.first
            ));
        }
        if let Some(side) = match action {
            "tree before" => Some(Side::Before),
            "tree after" | "tree" => Some(Side::After),
            _ => None,
        } {
            let pins = &c.comparison.as_ref().ok_or("No hosted comparison")?.pins;
            let rev = if side == Side::Before {
                &pins.base
            } else {
                &pins.head
            }
            .clone();
            let access = self.access.clone().ok_or("No connected account")?;
            self.start(v, move |stop| {
                let listing = access
                    .connect(stop)?
                    .tree(&access.repo, &rev)
                    .map_err(|e| e.advice())?;
                Ok(Response::Tree(rev, side, listing))
            });
        } else {
            v.tree_action(c, action)?;
            return Ok(String::new());
        }
        Ok("Reading pinned tree / Esc Cancel".into())
    }
    pub fn open(&mut self, c: &Change, v: &Review) -> Option<String> {
        let entry = self.listing.as_ref()?.tree.get(v.highlighted)?.clone();
        if !c.files.get(v.highlighted)?.lines.is_empty() {
            return None;
        }
        if entry.mode == "160000" {
            return Some(format!("Submodule {} / not initialized", entry.sha.id()));
        }
        if entry.size.is_some_and(|n| n > 5_000_000) {
            return Some("Over 5 MB / download withheld".into());
        }
        let access = self.access.clone()?;
        let side = v.side;
        let i = v.highlighted;
        self.start(v, move |stop| {
            let bytes = access
                .connect(stop)?
                .blob(&access.repo, &entry, 5_000_000)
                .map_err(|e| e.advice())?;
            Ok(Response::File(i, full(entry.path, side, bytes)?))
        });
        Some("Loading file / Esc Cancel".into())
    }
    pub fn poll(&mut self, app: &mut App) -> Option<String> {
        let i = app.state.index(&app.changes)?;
        let v = app.state.review.as_mut()?;
        let c = &mut app.changes[i];
        let job = self.job.as_ref()?;
        if job.start != location(v) {
            self.job = None;
            return Some("Cancelled after navigation".into());
        }
        let result = match job.rx.try_recv() {
            Ok(x) => x,
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(_) => Err("Read interrupted".into()),
        };
        self.job = None;
        Some(match result {
            Err(e) => e,
            Ok(Response::Note(note)) => note,
            Ok(Response::Tree(rev, side, listing)) => {
                if listing.tree.is_empty() {
                    return Some("Empty or unavailable tree".into());
                }
                let label = format!(
                    "Repository {side:?} / {} {}",
                    rev.short(),
                    if listing.truncated {
                        "Partial tree"
                    } else {
                        ""
                    }
                );
                let files = listing
                    .tree
                    .iter()
                    .map(|e| Diff {
                        path: e.path.clone(),
                        lines: vec![],
                    })
                    .collect();
                let old = self.swap(
                    c,
                    v,
                    Snapshot {
                        files,
                        revision: Some(rev),
                        view: Review {
                            focus: Pane::Files,
                            side,
                            ..Default::default()
                        },
                        listing: Some(listing),
                    },
                );
                self.back.push(old);
                self.forward.clear();
                label
            }
            Ok(Response::File(i, f)) => {
                c.files[i] = f;
                v.open = i;
                v.line = 0;
                v.focus = Pane::Code;
                v.clear_range();
                format!("Pinned source / {}", c.tree_revision.as_ref()?.short())
            }
        })
    }
}
