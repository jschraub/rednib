use rednib_app::App;
use rednib_core::{
    Change, Diff, Pane, Review,
    comparison::Commit,
    source::{Side, SourceLine},
};
use rednib_infra::offline::Archive;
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
    pub gitlab_token_env: Option<String>,
    pub reads: rednib_infra::github::ReadSession,
    pub archive: Option<Arc<Archive>>,
    pub pull: rednib_core::inbox::Pull,
    pub store: rednib_infra::repository::Store,
    pub policy: rednib_infra::strategy::Fetch,
    pub login: String,
    pub uid: u64,
    pub credential: Credential,
    pub repo: String,
}
impl Access {
    fn read_host<T>(
        &self,
        stop: Arc<AtomicBool>,
        read: impl FnOnce(
            &dyn rednib_app::hosts::ReviewHost<Failure = rednib_infra::github::Failure>,
        ) -> Result<T, String>,
    ) -> Result<T, String> {
        if self.archive.is_some() {
            return Err("Offline review".into());
        }
        let provider = rednib_infra::hosts::registered(self.store.host())?;
        let github = || crate::authenticate(&self.reads, &self.login, &self.credential);
        let host = (provider.connect)(rednib_infra::hosts::Connection {
            login: &self.login,
            uid: self.uid,
            token_env: self.gitlab_token_env.as_deref(),
            github: &github,
            stop,
        });
        read(host.as_ref())
    }
    pub(crate) fn discussions(
        &self,
        stop: Arc<AtomicBool>,
    ) -> Result<rednib_core::discussion::Discussion, String> {
        self.read_host(stop, |host| host.discussions(&self.pull))
    }
    pub fn reviewer(&self) -> String {
        format!(
            "{}:{}",
            if self.store.is_gitlab() {
                "gitlab"
            } else {
                "github"
            },
            self.uid
        )
    }
    pub(crate) fn source(
        &self,
        revision: &Commit,
        path: &str,
        stop: Arc<AtomicBool>,
        limit: u64,
    ) -> Result<Vec<u8>, String> {
        if let Some(saved) = &self.archive {
            return saved.source(revision, path).map_err(|e| e.to_string());
        }
        if self.policy.strategy != rednib_infra::strategy::Strategy::Remote
            && let Ok(bytes) = self.store.read(revision, path, limit)
        {
            return Ok(bytes);
        }
        self.read_host(stop, |host| host.source(&self.pull, revision, path, limit))
    }
    pub(crate) fn connect(&self, stop: Arc<AtomicBool>) -> Result<Github, String> {
        self.verified(&self.reads, stop)
    }
    pub(crate) fn publication_client(&self) -> Result<Github, String> {
        self.verified(&Default::default(), Default::default())
    }
    fn verified(
        &self,
        reads: &rednib_infra::github::ReadSession,
        stop: Arc<AtomicBool>,
    ) -> Result<Github, String> {
        if self.store.is_gitlab() {
            return Err("GitHub operation unavailable for GitLab".into());
        }
        if self.archive.is_some() {
            return Err("Offline review".into());
        }
        let mut api =
            crate::authenticate(reads, &self.login, &self.credential).map_err(|e| e.advice())?;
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
    Origin(Option<u64>, Box<rednib_core::comparison::Patch>),
    Revision(
        Box<(Change, rednib_core::inbox::Pull)>,
        String,
        bool,
        Option<rednib_infra::github::stacks::Stack>,
    ),
    Inspect(usize, Diff),
    Matches(Commit, Vec<Diff>, String),
    Source(Commit, Side, Diff, usize),
    Note(String),
    Tree(Commit, Side, Listing),
    File(usize, Diff),
}
struct Job {
    combined: bool,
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
    verified: Option<(u64, rednib_core::comparison::Patch)>,
    pub(crate) stack: Option<rednib_infra::github::stacks::Stack>,
    pub stack_changed: bool,
    pub gitlab: bool,
    pub prior_progress: Option<rednib_core::session::Progress>,
    pub pending: Option<(Change, rednib_core::inbox::Pull)>,
    pub preview: Option<(Change, Review)>,
    pub original_head: Option<Commit>,
    matches: Option<rednib_core::search::Matches>,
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
    pub fn can_identify(&self) -> bool {
        self.stack.is_some() && self.preview.is_some() && !self.stack_changed && self.job.is_none()
    }
    pub fn verified(&self, app: &App) -> Option<(u64, &rednib_core::comparison::Patch)> {
        let (number, patch) = self.verified.as_ref()?;
        let current = &app.changes[app.state.index(&app.changes)?];
        let file = current
            .comparison
            .as_ref()?
            .files
            .get(app.state.review.as_ref()?.open)?;
        (self.can_identify() && patch == file).then_some((*number, patch))
    }
    pub fn identify(&mut self, v: &Review, current: &Change) -> Result<String, &'static str> {
        self.verified = None;
        let stack = self.stack.clone().ok_or("Open a combined comparison")?;
        let access = self.access.clone().ok_or("Reconnect to GitHub")?;
        let patch = current
            .comparison
            .as_ref()
            .and_then(|diff| diff.files.get(v.open))
            .filter(|p| p.patch.is_some() && !p.withheld(&access.policy.collapse))
            .ok_or("Select a visible patch")?
            .clone();
        self.start(v, move |stop| {
            let api = access.connect(stop)?;
            let origin = stack.origin(&api, &patch).map_err(|e| e.advice())?;
            Ok(Response::Origin(origin, Box::new(patch)))
        });
        self.job.as_mut().unwrap().combined = true;
        Ok("Checking member patches / Esc Cancel".into())
    }
    pub fn invalidate_stack(&mut self) {
        self.verified = None;
        self.stack_changed = true;
        if self.job.as_ref().is_some_and(|job| job.combined) {
            self.job = None;
        }
    }
    pub fn combined(
        &mut self,
        v: &Review,
        current: &Change,
        stack: rednib_infra::github::stacks::Stack,
    ) -> Result<String, &'static str> {
        if self.preview.is_some()
            || current.tree_revision.is_some()
            || self.job.is_some()
            || !self.back.is_empty()
        {
            return Err("Return to the pinned comparison");
        }
        let access = self
            .access
            .clone()
            .filter(|a| a.pull.id == current.id && a.repo == current.project)
            .ok_or("Open the connected stack member")?;
        let number = current
            .inbox_row
            .as_ref()
            .unwrap()
            .stack
            .as_ref()
            .unwrap()
            .number;
        self.start(v, move |stop| {
            let api = access.connect(stop)?;
            let diff = stack.comparison(&api).map_err(|e| match e {
                rednib_infra::github::Failure::Mismatch => {
                    "Stack changed or diverged / refresh the inbox"
                }
                other => other.advice(),
            })?;
            let note = format!(
                "{} / {} / Stack overview to choose member",
                diff.pins.label(),
                diff.coverage()
            );
            let row = Change {
                id: access.pull.id,
                project: access.repo,
                title: format!(
                    "Esc Return to #{} / Combined / Read-only / {} → {} / Stack #{number}",
                    access.pull.number,
                    diff.pins.base.short(),
                    diff.pins.head.short()
                ),
                files: diff
                    .files
                    .iter()
                    .map(|p| {
                        if p.withheld(&access.policy.collapse) {
                            Diff {
                                path: p.filename.clone(),
                                lines: vec![],
                            }
                        } else {
                            p.diff()
                        }
                    })
                    .collect(),
                comparison: Some(diff),
                ..Default::default()
            };
            Ok(Response::Revision(
                Box::new((row, access.pull)),
                note,
                true,
                Some(stack),
            ))
        });
        self.job.as_mut().unwrap().combined = true;
        Ok("Checking stack revisions / Esc Cancel".into())
    }
    pub fn reset_view(&mut self) {
        *self = Self {
            access: self.access.take(),
            gitlab: self.gitlab,
            ..Default::default()
        };
    }
    pub fn preview_revision(
        &mut self,
        c: &mut Change,
        v: &mut Review,
        next: Change,
        progress: Option<rednib_core::session::Progress>,
    ) {
        self.matches = None;
        self.job = None;
        self.forward.clear();
        self.prior_progress = progress;
        self.preview = Some((std::mem::replace(c, next), std::mem::take(v)));
    }
    pub fn pinned(&self, c: &Change) -> Option<(Change, Review)> {
        let original = self.back.first().filter(|s| s.revision.is_none())?;
        let mut source = c.clone();
        source.files = original.files.clone();
        source.tree_revision = None;
        Some((source, original.view.clone()))
    }
    pub fn origin(&mut self, c: Change, view: Review) {
        self.back.push(Snapshot {
            files: c.files,
            revision: c.tree_revision,
            listing: None,
            view,
        })
    }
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
            combined: false,
            stop,
            rx,
            start: location(v),
        });
    }
    fn swap(&mut self, c: &mut Change, v: &mut Review, mut s: Snapshot) -> Snapshot {
        self.matches = None;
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
        if let Some(m) = self.matches.take() {
            app.state.review = Some(m.original);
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
        if let Some((source, view)) = self.preview.take() {
            self.verified = None;
            self.stack = None;
            self.prior_progress = None;
            app.changes[i] = source;
            app.state.review = Some(view);
            self.forward.clear();
            return true;
        }
        false
    }
    #[cfg(test)]
    pub fn action(
        &mut self,
        c: &mut Change,
        v: &mut Review,
        action: &str,
    ) -> Result<String, String> {
        self.workspace_action(c, v, action, "default")
    }
    pub fn workspace_action(
        &mut self,
        c: &mut Change,
        v: &mut Review,
        action: &str,
        workspace: &str,
    ) -> Result<String, String> {
        if action == "revisions"
            || action == "delta"
            || action == "since start"
            || action == "since completed"
            || action.starts_with("compare ")
            || action.starts_with("commit ")
        {
            if self.preview.is_some() || c.tree_revision.is_some() {
                return Err("Return to the pinned review first".into());
            }
            let access = self
                .access
                .clone()
                .ok_or("Open the connected review to check revisions")?;
            let pins = c.comparison.as_ref().ok_or("No comparison")?.pins.clone();
            let target = c.target.clone();
            let original = self
                .original_head
                .clone()
                .unwrap_or_else(|| pins.head.clone());
            let cmd = action.to_owned();
            if cmd == "since completed"
                && (access.pull.id != c.id
                    || access.repo != c.project
                    || Some(access.pull.number) != c.number)
            {
                return Err("Reopen the original member".into());
            }
            let workspace = workspace.to_owned();
            if access.store.is_gitlab() {
                if cmd != "revisions" || access.archive.is_some() {
                    return Err("Open a connected GitLab review to check revisions".into());
                }
                self.start(v, move |stop| {
                    let token = access.gitlab_token_env.as_deref();
                    let (_, mut pulls) = rednib_infra::gitlab::inbox(
                        &access.login,
                        Some(access.uid),
                        &access.repo,
                        Some(access.pull.number),
                        token,
                        &stop,
                    )
                    .map_err(|_| "Cannot verify GitLab revision")?;
                    let pull = pulls.remove(0);
                    if pull.repo_id != access.pull.repo_id || pull.id != access.pull.id {
                        return Err("Merge request identity changed".into());
                    }
                    let diff = rednib_infra::gitlab::comparison(
                        &access.login,
                        access.uid,
                        &pull,
                        token,
                        &stop,
                    )
                    .map_err(|_| "GitLab comparison unavailable / retry")?;
                    let kind = if target != pull.target {
                        "Retargeted / acknowledgement required"
                    } else if pins == diff.pins {
                        "Current"
                    } else {
                        "Revision changed / ancestry unknown"
                    };
                    let note = format!("{kind} / {} / {}", diff.pins.label(), diff.coverage());
                    let mut row = pull.row(crate::live::now());
                    row.files = diff
                        .files
                        .iter()
                        .map(|p| {
                            if p.withheld(&access.policy.collapse) {
                                Diff {
                                    path: p.filename.clone(),
                                    lines: vec![],
                                }
                            } else {
                                p.diff()
                            }
                        })
                        .collect();
                    row.comparison = Some(diff);
                    Ok(Response::Revision(Box::new((row, pull)), note, false, None))
                });
                return Ok("Checking GitLab revision / Esc Cancel".into());
            }
            self.start(v, move |stop| {
                let prior = if cmd == "since completed" {
                    let dir = crate::settings::location("XDG_STATE_HOME", ".local/state")
                        .ok_or("No state directory")?
                        .join(workspace);
                    let prior = rednib_infra::sessions::stacks::completed_head(
                        &dir,
                        &access.reviewer(),
                        &access.pull,
                    )
                    .map_err(|_| "Cannot read completed reviews")?
                    .ok_or("No completed review for this PR")?;
                    if prior == pins.head {
                        return Ok(Response::Note(
                            "No changes since last completed review".into(),
                        ));
                    }
                    Some(prior)
                } else {
                    None
                };
                let api = access.connect(stop)?;
                let mut pull = api
                    .pull(&access.repo, access.pull.number)
                    .map_err(|e| e.advice())?;
                if pull.id != access.pull.id {
                    return Err("Proposal identity changed".into());
                }
                let preview = cmd != "revisions";
                match cmd.split_whitespace().collect::<Vec<_>>().as_slice() {
                    ["since", "completed"] => {
                        pull.target_revision = prior
                            .as_ref()
                            .ok_or("Missing completed revision")?
                            .id()
                            .into();
                        pull.revision = pins.head.id().into();
                    }
                    ["delta"] => pull.target_revision = pins.head.id().into(),
                    ["since", "start"] => pull.target_revision = original.id().into(),
                    ["commit", head] => {
                        let head = Commit::try_from(head.to_string())?;
                        pull.target_revision = api
                            .parent(&access.repo, &head)
                            .map_err(|e| e.advice())?
                            .id()
                            .into();
                        pull.revision = head.id().into()
                    }
                    ["compare", from, to] => {
                        pull.target_revision = from.to_string();
                        pull.revision = to.to_string()
                    }
                    ["revisions"] => (),
                    _ => return Err("Use compare BASE HEAD or commit SHA".into()),
                }
                let diff = api.comparison(&pull).map_err(|e| e.advice())?;
                let kind = if let Some(previous) = prior {
                    if diff.pins.base != previous || diff.pins.head != pins.head {
                        return Err("History diverged / inspect the pinned member instead".into());
                    }
                    "Since last completed review / Esc Return"
                } else if preview {
                    "Read-only comparison / Esc Return"
                } else if target != pull.target {
                    "Retargeted / acknowledgement required"
                } else if pins.head == diff.pins.head {
                    if pins.target == diff.pins.target {
                        "Current"
                    } else {
                        "Upstream changed"
                    }
                } else {
                    let mut delta = pull.clone();
                    delta.target_revision = pins.head.id().into();
                    match api.comparison(&delta) {
                        Ok(d) if d.pins.base == pins.head => "New commits",
                        Ok(_) => "Rewritten history",
                        Err(_) => "Head changed / ancestry unknown",
                    }
                };
                let note = format!("{kind} / {} / {}", diff.pins.label(), diff.coverage());
                let mut row = pull.row(crate::live::now());
                row.files = diff
                    .files
                    .iter()
                    .map(|p| {
                        if p.withheld(&access.policy.collapse) {
                            Diff {
                                path: p.filename.clone(),
                                lines: vec![],
                            }
                        } else {
                            p.diff()
                        }
                    })
                    .collect();
                row.comparison = Some(diff);
                Ok(Response::Revision(
                    Box::new((row, pull)),
                    note,
                    preview,
                    None,
                ))
            });
            return Ok("Checking revision / Esc Cancel".into());
        }
        if let Some(parts) = action.strip_prefix("offline") {
            let access = self.access.clone().ok_or("No connected account")?;
            if let Some(saved) = access.archive {
                return Ok(saved.coverage());
            }
            let diff = c.comparison.clone().ok_or("No hosted comparison")?;
            let parts = parts
                .split_whitespace()
                .map(str::to_owned)
                .collect::<Vec<_>>();
            if parts.is_empty() {
                return Ok(format!(
                    "{} patch bytes / choose Save offline snapshot in Commands / source size unknown",
                    diff.files
                        .iter()
                        .filter_map(|p| p.patch.as_ref())
                        .map(String::len)
                        .sum::<usize>()
                ));
            }
            if parts[0] != "save"
                || parts.iter().skip(1).any(|s| {
                    !matches!(
                        s.as_str(),
                        "changed" | "before" | "after" | "history" | "threads" | "--confirm"
                    )
                })
            {
                return Err(
                    "Use offline save [changed before after history threads --confirm]".into(),
                );
            }
            self.start(v, move |stop| {
                access.prepare(diff, parts, stop).map(Response::Note)
            });
            return Ok("Preparing offline review / Esc Cancel".into());
        }
        if self.access.as_ref().is_some_and(|a| a.archive.is_some()) && action.starts_with("repo ")
        {
            return Err("Offline review: repository maintenance disabled".into());
        }
        if action == "inspect" && c.tree_revision.is_none() {
            let i = v.open;
            let patch = c
                .comparison
                .as_ref()
                .and_then(|d| d.files.get(i))
                .filter(|f| f.patch.is_some())
                .ok_or("No hosted patch; use full before or full after")?
                .clone();
            self.start(v, move |_| Ok(Response::Inspect(i, patch.diff())));
            return Ok("Parsing patch / Esc Cancel".into());
        }
        if matches!(action, "next" | "previous") {
            return Ok(self.matches.as_mut().ok_or("Search first")?.jump(
                c,
                v,
                if action == "next" { 1 } else { -1 },
            ));
        }
        if let Some(query) = action
            .strip_prefix("find ")
            .or_else(|| action.strip_prefix("change "))
        {
            let mut hits =
                rednib_core::search::Matches::find(c, v, query, action.starts_with("change "))?;
            let note = hits.jump(c, v, 0);
            self.matches = Some(hits);
            return Ok(note);
        }
        if let Some(query) = action.strip_prefix("search ").filter(|s| !s.is_empty()) {
            let access = self.access.clone().ok_or("No repository cache")?;
            if access.policy.strategy == rednib_infra::strategy::Strategy::Remote {
                return Err("Remote only: use change search".into());
            }
            let rev = c
                .comparison
                .as_ref()
                .ok_or("Missing pins")?
                .pins
                .head
                .clone();
            let query = query.to_string();
            self.start(v, move |stop| {
                let matches = if let Some(saved) = access.archive {
                    saved
                        .search(&rev, &query, &stop)
                        .map_err(|e| e.to_string())?
                } else {
                    access
                        .store
                        .search(&rev, &query, &stop)
                        .map_err(|_| "Cached search unavailable / use repo fetch")?
                };
                Ok(Response::Matches(rev, matches, query))
            });
            return Ok("Searching cached head / partial coverage / Esc Cancel".into());
        }
        if action.starts_with("fold") || action == "reveal all" {
            v.fold(c.files.get(v.open).ok_or("Select a file first")?, action)?;
            return Ok("Z Fold or reveal / Reveal all folds".into());
        }
        if matches!(
            action,
            "full" | "full!" | "full before" | "full after" | "context" | "function" | "expand all"
        ) || action.starts_with("context ")
        {
            let access = self.access.clone().ok_or("No hosted source")?;
            let d = c.comparison.as_ref().ok_or("Missing revision")?;
            let f = c.files.get(v.open).ok_or("Select a file")?;
            let side = match action {
                "full before" => Side::Before,
                "full after" => Side::After,
                _ => f.lines.get(v.line).map_or(v.side, |l| l.side(v.side)),
            };
            let rev = if side == Side::Before {
                d.pins.base.clone()
            } else {
                d.pins.head.clone()
            };
            let path = if side == Side::Before && c.tree_revision.is_none() {
                d.files
                    .get(v.open)
                    .and_then(|p| p.previous_filename.clone())
                    .unwrap_or_else(|| f.path.clone())
            } else {
                f.path.clone()
            };
            let line = f
                .lines
                .get(v.line)
                .and_then(|l| {
                    l.number(side)
                        .or_else(|| l.peer.and_then(|i| f.lines[i].number(side)))
                })
                .unwrap_or(1);
            let expand = action == "expand all";
            let radius = if expand {
                Some(5)
            } else {
                action
                    .strip_prefix("context")
                    .map(|s| {
                        if s.is_empty() {
                            Ok(5)
                        } else {
                            s.trim().parse::<usize>().map_err(|_| "Use context N")
                        }
                    })
                    .transpose()?
            };
            let centers = if expand {
                f.lines
                    .iter()
                    .filter_map(|l| l.number(side))
                    .collect::<Vec<_>>()
            } else {
                vec![line]
            };
            let function = action == "function";
            let limit = if action == "full!" {
                20_000_000
            } else {
                5_000_000
            };
            self.start(v, move |stop| {
                let bytes = access.source(&rev, &path, stop, limit)?;
                if limit == 5_000_000 && bytes.split(|&b| b == b'\n').take(50002).count() > 50001 {
                    return Err("Over 50,000 lines / use full!".into());
                }
                let mut file = full(path, side, bytes)?;
                if let Some(n) = radius {
                    let cursor = file.context(side, &centers, n, line);
                    return Ok(Response::Source(rev, side, file, cursor));
                }
                let mut view = Review {
                    side,
                    line: line
                        .saturating_sub(1)
                        .min(file.lines.len().saturating_sub(1)),
                    ..Default::default()
                };
                let (start, end) = if function {
                    view.region(&file, true)?;
                    (view.origin.unwrap_or(0), view.line + 1)
                } else {
                    (0, file.lines.len())
                };
                file.lines.truncate(end);
                file.lines.drain(..start);
                for (i, l) in file.lines.iter_mut().enumerate() {
                    l.aligned = i;
                }
                let cursor = line
                    .saturating_sub(start + 1)
                    .min(file.lines.len().saturating_sub(1));
                Ok(Response::Source(rev, side, file, cursor))
            });
            return Ok("Loading pinned source / Esc Cancel".into());
        }
        if let Some(command) = action
            .strip_prefix("repo ")
            .or_else(|| action.starts_with("worktree ").then_some(action))
        {
            let access = self.access.clone().ok_or("Select a connected repository")?;
            if access.archive.is_some() {
                return Err("Offline review: maintenance disabled".into());
            }
            let pins = c.comparison.as_ref().map(|d| d.pins.clone());
            let command = if command.starts_with("worktree editor ")
                && let Some(anchor) = v.anchor(c)
            {
                if anchor.side == Side::Before {
                    return Err("Select an After line for the head checkout".into());
                }
                format!("{command} {}:{}", anchor.path, anchor.first)
            } else {
                command.to_owned()
            };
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
            let prefix = if self.gitlab {
                format!("https://gitlab.com/{}/-", c.project)
            } else {
                format!("https://github.com/{}", c.project)
            };
            return Ok(format!("{prefix}/blob/{rev}/{path}#L{}", a.first));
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
                let listing = if let Some(saved) = &access.archive {
                    saved
                        .trees
                        .get(rev.id())
                        .ok_or("Tree unavailable offline")?
                        .clone()
                } else {
                    access
                        .connect(stop)?
                        .tree(&access.repo, &rev)
                        .map_err(|e| e.advice())?
                };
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
        let rev = c.tree_revision.clone()?;
        self.start(v, move |stop| {
            let bytes = if let Some(saved) = &access.archive {
                saved.source(&rev, &entry.path).map_err(|e| e.to_string())?
            } else {
                access
                    .connect(stop)?
                    .blob(&access.repo, &entry, 5_000_000)
                    .map_err(|e| e.advice())?
            };
            if bytes.contains(&0) || std::str::from_utf8(&bytes).is_err() {
                return Ok(Response::Note(format!(
                    "Binary / {} bytes / {} / {}",
                    bytes.len(),
                    entry.mode,
                    entry.sha.short()
                )));
            }
            if bytes.split(|&b| b == b'\n').take(50002).count() > 50001 {
                return Err("Over 50,000 lines / use full!".into());
            }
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
            Ok(Response::Origin(Some(n), patch)) => {
                self.verified = Some((n, *patch));
                format!("Changed lines from #{n} / Stack overview → Enter to jump")
            }
            Ok(Response::Origin(None, _)) => {
                "Origin uncertain / choose a member and line before commenting".into()
            }
            Ok(Response::Revision(row, note, preview, stack)) => {
                if row.0.id != c.id || row.0.project != c.project {
                    return Some("Cancelled after switching reviews".into());
                }
                if preview {
                    if row.0.files.is_empty() {
                        return Some("No changes in this comparison".into());
                    }
                    self.preview_revision(c, v, row.0, None);
                    self.stack = stack;
                } else {
                    self.pending = Some(*row)
                }
                note
            }
            Ok(Response::Inspect(i, file)) => {
                c.files[i] = file;
                "Hosted patch / explicit inspection".into()
            }
            Ok(Response::Matches(rev, files, query)) => {
                if files.is_empty() {
                    return Some(
                        "No cached results / missing objects or incomplete coverage possible"
                            .into(),
                    );
                }
                let label = format!(
                    "{} paths / {} cached only / {query} / partial",
                    files.len(),
                    rev.short()
                );
                let old = self.swap(
                    c,
                    v,
                    Snapshot {
                        files,
                        revision: Some(rev),
                        listing: None,
                        view: Review::default(),
                    },
                );
                self.back.push(old);
                self.forward.clear();
                label
            }
            Ok(Response::Source(rev, side, file, line)) => {
                let label = format!(
                    "{side:?} / {} / {} source lines / Back to return",
                    rev.short(),
                    file.lines.len()
                );
                let old = self.swap(
                    c,
                    v,
                    Snapshot {
                        files: vec![file],
                        revision: Some(rev),
                        listing: None,
                        view: Review {
                            line,
                            side,
                            ..Default::default()
                        },
                    },
                );
                self.back.push(old);
                self.forward.clear();
                label
            }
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
                let entry = self.listing.as_ref()?.tree.get(i)?;
                let kind = if entry.mode == "120000" {
                    "Symlink target (not followed)"
                } else if c.files[i]
                    .lines
                    .first()
                    .is_some_and(|l| l.text.starts_with("version https://git-lfs.github.com/"))
                {
                    "LFS pointer (object not fetched)"
                } else {
                    "Pinned source"
                };
                format!(
                    "{kind} / mode {} / {}",
                    entry.mode,
                    c.tree_revision.as_ref()?.short()
                )
            }
        })
    }
}
#[test]
fn fold_during_loading_preserves_view() {
    let mut v = Review::default();
    assert!(
        Explorer::default()
            .action(&mut Change::default(), &mut v, "fold")
            .is_err()
    );
    assert_eq!(v, Review::default());
}
#[test]
fn pinned_full_source_keeps_blank_and_deleted_coordinates() {
    let file = full(
        "src/lib.rs".into(),
        Side::Before,
        b"fn f() {\n\n}\n".to_vec(),
    )
    .unwrap();
    let mut v = Review {
        line: 1,
        side: Side::Before,
        ..Default::default()
    };
    v.region(&file, true).unwrap();
    assert_eq!((v.origin, v.line), (Some(0), 2));
    assert_eq!(file.lines[1].before, Some(2));
    assert_eq!(file.lines[1].after, None);
}
impl Access {
    pub(crate) fn prepare(
        &self,
        diff: rednib_core::comparison::Comparison,
        parts: Vec<String>,
        stop: Arc<AtomicBool>,
    ) -> Result<String, String> {
        let has = |name: &str| parts.iter().any(|s| s == name);
        let mut archive = Archive::new(self.pull.clone(), diff);
        archive.reviewer_id = self.uid;
        if has("threads") {
            let mut data = self.discussions(stop.clone())?;
            data.pending.clear();
            archive.discussion = Some(data)
        }
        let pins = archive.diff.pins.clone();
        if has("history") {
            archive.history = Some(
                self.store
                    .history(&pins.head)
                    .map_err(|_| "Fetch history first")?,
            )
        }
        let mut remaining = self
            .policy
            .threshold_mb
            .saturating_mul(1_000_000)
            .min(128_000_000);
        for (kind, revision) in [("before", &pins.base), ("after", &pins.head)] {
            if !has(kind) && !has("changed") {
                continue;
            }
            if !has("--confirm") {
                return Err("Unknown transfer size / add --confirm to prepare source".into());
            }
            if !rednib_infra::hosts::registered(self.store.host())?.full_tree {
                if has(kind) {
                    return Err("GitLab: choose changed files for offline source".into());
                }
                for patch in &archive.diff.files {
                    if (kind == "before" && patch.status == "added")
                        || (kind == "after" && patch.status == "removed")
                    {
                        continue;
                    }
                    let path = if kind == "before" {
                        patch.previous_filename.as_ref().unwrap_or(&patch.filename)
                    } else {
                        &patch.filename
                    };
                    if stop.load(Ordering::Relaxed) {
                        return Err("Cancelled".into());
                    }
                    let bytes =
                        self.source(revision, path, stop.clone(), remaining.min(5_000_000))?;
                    remaining -= bytes.len() as u64;
                    archive
                        .files
                        .entry(revision.id().into())
                        .or_default()
                        .insert(
                            path.clone(),
                            String::from_utf8(bytes).map_err(|_| "Binary source")?,
                        );
                }
                continue;
            }
            let api = self.connect(stop.clone())?;
            let listing = api.tree(&self.repo, revision).map_err(|e| e.advice())?;
            if listing.truncated {
                archive.missing.push(format!("{kind} tree truncated"))
            }
            for entry in &listing.tree {
                if stop.load(Ordering::Relaxed) {
                    return Err("Cancelled".into());
                }
                if !has(kind)
                    && !archive.diff.files.iter().any(|f| {
                        f.filename == entry.path
                            || f.previous_filename.as_ref() == Some(&entry.path)
                    })
                {
                    continue;
                }
                let Some(size) = entry.size.filter(|s| *s <= remaining.min(5_000_000)) else {
                    archive.missing.push(entry.path.clone());
                    continue;
                };
                remaining -= size;
                let local = if self.policy.strategy == rednib_infra::strategy::Strategy::Remote {
                    None
                } else {
                    self.store.read(revision, &entry.path, size).ok()
                };
                let text = local
                    .or_else(|| api.blob(&self.repo, entry, size).ok())
                    .filter(|b| b.len() as u64 == size && !b.contains(&0))
                    .and_then(|b| String::from_utf8(b).ok());
                if let Some(text) = text {
                    archive
                        .files
                        .entry(revision.id().into())
                        .or_default()
                        .insert(entry.path.clone(), text);
                } else {
                    archive.missing.push(entry.path.clone());
                }
            }
            if has(kind) {
                archive.trees.insert(revision.id().into(), listing);
            }
        }
        let n = archive
            .retain(&self.store, &stop)
            .map_err(|e| e.to_string())?;
        Ok(format!(
            "Retained {n} bytes / {} / {}",
            archive.coverage(),
            pins.head.id()
        ))
    }
}
pub fn reopen(args: &[String], app: &mut App, c: &mut crate::Controls) -> std::io::Result<()> {
    use std::io::Error;
    let [_, login, repo, number, head] = args else {
        return Err(Error::other("Use offline LOGIN OWNER/REPO NUMBER HEAD"));
    };
    let root = rednib_infra::settings::location("XDG_STATE_HOME", ".local/state")
        .ok_or(Error::other("Missing state root"))?;
    let gitlab = login.starts_with("gitlab:");
    let open = if gitlab {
        rednib_infra::repository::Store::gitlab
    } else {
        rednib_infra::repository::Store::new
    };
    let store = open(
        &root,
        c.storage
            .as_deref()
            .ok_or(Error::other("Select a workspace"))?,
        login.strip_prefix("gitlab:").unwrap_or(login),
        repo,
    )?;
    let archive = Arc::new(Archive::reopen(
        &store,
        number.parse().map_err(Error::other)?,
        &Commit::try_from(head.clone()).map_err(Error::other)?,
    )?);
    let mut row = archive.pull.row(crate::live::now());
    c.gitlab = gitlab;
    c.explorer.gitlab = gitlab;
    row.files = archive.diff.files.iter().map(|p| p.diff()).collect();
    row.comparison = Some(archive.diff.clone());
    app.changes = vec![row];
    app.state = rednib_core::State::initial(&app.changes);
    c.workspace = format!("Offline / {repo}");
    c.notice = archive.coverage();
    c.explorer.access = Some(Access {
        gitlab_token_env: None,
        reads: Default::default(),
        archive: Some(archive.clone()),
        store,
        policy: Default::default(),
        login: login.clone(),
        uid: archive.reviewer_id,
        credential: Default::default(),
        repo: repo.clone(),
        pull: archive.pull.clone(),
    });
    Ok(())
}
