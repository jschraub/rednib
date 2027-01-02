use crate::Controls;
use rednib_app::App;
use rednib_core::alerts::{self, Detail, Event};
use rednib_core::queue::Decisions;
use rednib_core::view::Section;
use rednib_core::{Change, State, inbox::Pull};
use rednib_infra::github::{Discovery, Failure, Repo, name, repository};
use rednib_infra::{cache::Cache, settings};
use std::{
    io,
    sync::mpsc::{self, Receiver},
    thread,
    time::{SystemTime, UNIX_EPOCH},
};

pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}
enum Page {
    Repositories(u64, Vec<Repo>),
    Pulls(u64, Discovery),
}
#[derive(Clone)]
struct Source {
    gitlab: bool,
    reads: rednib_infra::github::ReadSession,
    cancelled: std::sync::Arc<std::sync::atomic::AtomicBool>,
    section: Section,
    target: Option<u64>,
    follows: Vec<(String, u64)>,
    views: rednib_core::view::Views,
    hidden: bool,
    marks: std::collections::BTreeSet<u64>,
    config: rednib_infra::config::Workspace,
    credential: rednib_infra::config::Credential,
    workspace: String,
    uid: Option<u64>,
    login: String,
    repo: Option<String>,
}
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct ViewPosition {
    section: &'static str,
    hidden: bool,
    filtered: bool,
}

impl Source {
    fn advice(&self, e: Failure) -> &'static str {
        if !self.gitlab {
            return e.advice();
        }
        match e {
            Failure::MissingTool => "Install glab to connect to GitLab.com",
            Failure::Credentials => "Check the GitLab token variable",
            Failure::Mismatch => "GitLab account or project changed",
            Failure::Rejected => "Check glab auth status for GitLab.com",
            Failure::Denied => "Check GitLab project access",
            Failure::Limited => "GitLab rate limit. Retry later.",
            Failure::Invalid => "Incomplete GitLab response",
            Failure::Offline => "GitLab unavailable. Check glab auth status and connectivity",
        }
    }
    fn position(&self) -> ViewPosition {
        ViewPosition {
            section: self.section.key(),
            hidden: self.hidden,
            filtered: !self.views.current.query.is_empty(),
        }
    }
    fn navigation(&self, c: &mut Controls) {
        c.gitlab = self.gitlab;
        let filtered = !self.views.current.query.is_empty();
        (c.inbox_label, c.inbox_back) = match self.repo.as_deref() {
            None => ("Repositories", None),
            Some(_) if self.target.is_some() => (
                if self.gitlab {
                    "Linked merge request"
                } else {
                    "Linked pull request"
                },
                Some("repository"),
            ),
            Some(_) if filtered => ("Filtered", Some("filter")),
            Some(_) if self.hidden => ("Hidden", Some("hidden")),
            Some(_) if self.section == Section::Mine => ("Mine", Some("inbox")),
            Some(_) if self.section == Section::History => ("History", Some("inbox")),
            Some(_) if self.gitlab => ("Merge requests", None),
            Some(_) => ("Inbox", Some("repositories")),
        };
    }

    fn rows(&self, pulls: &[Pull], decisions: &Decisions) -> Vec<Change> {
        let time = now();
        let view = &self.views.current;
        let groups = rednib_core::inbox::relationships(pulls, &self.config.stacks, self.gitlab);
        let mut rows: Vec<_> = pulls
            .iter()
            .filter_map(|p| {
                let excluded = if self.gitlab {
                    &self.config.gitlab_exclude
                } else {
                    &self.config.exclude
                };
                if excluded.iter().any(|r| p.repo.eq_ignore_ascii_case(r)) {
                    return None;
                }
                if self.target.is_none() && !view.matches(p, time).unwrap_or(false) {
                    return None;
                }
                if self.target.is_none() && !self.section.includes(p, &self.login) {
                    return None;
                }
                let mut row = p.row(time);
                if let Some(group) = groups.get(&p.id) {
                    row.inbox_row.as_mut()?.stack = Some(group.clone());
                }
                if row.inbox_row.as_ref()?.stack.is_some() {
                    row.inbox_row.as_mut()?.endpoint = Some(p.endpoint());
                }
                if let Some(access) = p.gitlab {
                    let label = |v| match v {
                        Some(true) => "yes",
                        Some(false) => "no",
                        None => "unknown",
                    };
                    row.inbox_row.as_mut()?.details = format!(
                        "Comment: {} / Approve: {}\nConflicts: {} / Discussions: {}{}",
                        label(access.create_note),
                        label(access.can_approve),
                        label(p.conflicts),
                        p.discussions.map_or("unknown".into(), |n| n.to_string()),
                        if p.attention.as_deref() == Some("mention") {
                            " / Mentioned"
                        } else {
                            ""
                        },
                    );
                }
                let meta = row.inbox_row.as_mut()?;
                if p.outcome.is_none() && p.attention.as_deref() == Some("mention") {
                    meta.reason = "Mentioned".into();
                }
                meta.compact = view.compact;
                meta.show_repo = self.repo.as_deref() == Some("monitored");
                if self.section != Section::Inbox || self.target.is_some() {
                    if let Some(outcome) = &p.outcome {
                        meta.badges.insert_str(0, &format!("[{outcome}] "));
                    }
                    return Some(((0, &p.created, p.id), row, p));
                }
                let local = decisions.get(&p.id).cloned().unwrap_or_default();
                if self.hidden != local.hidden.is_some() {
                    return None;
                }
                if let Some(trigger) = &local.hidden {
                    meta.reason = "Hidden".into();
                    meta.details
                        .push_str(&format!("\nHidden until {trigger:?}"));
                }
                if let Some(label) = &local.reviewed {
                    let state = if local.seen.as_ref() != Some(&p.revision) {
                        "New commits"
                    } else if local.updated != p.updated {
                        "New activity"
                    } else {
                        label
                    };
                    meta.badges.insert_str(0, &format!("[{state}] "));
                }
                if local.followed {
                    meta.badges.insert_str(0, "[Follow] ");
                }
                row.pinned = local.pinned;
                if self.marks.contains(&p.id) {
                    meta.badges.insert_str(0, "[x] ");
                }
                if self.repo.as_deref() == Some("monitored") {
                    let reasons = self.config.rules(&p.repo).reasons(p, &self.login);
                    if reasons.is_empty() && !local.followed {
                        return None;
                    }
                    if !reasons.is_empty() {
                        meta.details.push_str(&format!("\n{}", reasons.join(", ")));
                    }
                }
                let (rank, reason) = local.priority(p, &self.config.priority)?;
                let seen = if local.seen.as_ref() == Some(&p.revision) && local.updated == p.updated
                {
                    "Seen"
                } else {
                    "New"
                };
                if local.hidden.is_none() && p.attention.as_deref() != Some("mention") {
                    meta.reason = match reason {
                        "Direct" => "Review requested",
                        "Team" => "Team review requested",
                        "Monitored" if local.followed => "Following",
                        _ => reason,
                    }
                    .into();
                }
                meta.details
                    .push_str(&format!("\n{seen} / {}", self.config.priority.size(p)));
                Some((
                    (rank, p.requested_at.as_ref().unwrap_or(&p.created), p.id),
                    row,
                    p,
                ))
            })
            .collect();
        rows.sort_by_key(|r| r.0);
        match view.sort.as_str() {
            "repo" => rows.sort_by_key(|r| &r.2.repo),
            "age" => rows.sort_by_key(|r| &r.2.created),
            "recent" => rows.sort_by_key(|r| std::cmp::Reverse(&r.2.updated)),
            "author" => rows.sort_by_key(|r| &r.2.author),
            "size" => rows.sort_by_key(|r| r.2.adjusted.unwrap_or(u64::MAX)),
            _ => (),
        }
        if view.grouped {
            rows.sort_by_key(|r| &r.2.repo);
        }
        let mut visible: Vec<_> = rows.into_iter().map(|r| r.1).collect();
        rednib_core::inbox::group_stacks(&mut visible);
        visible
    }
    fn read(&self, previous: Vec<Pull>) -> Result<Page, Failure> {
        if self.gitlab {
            let token = self.config.gitlab_token_env.as_deref();
            if token.is_some()
                && !self
                    .config
                    .gitlab
                    .as_deref()
                    .is_some_and(|v| v.eq_ignore_ascii_case(&self.login))
            {
                return Err(Failure::Mismatch);
            }
            let (uid, mut pulls) = if self.repo.as_deref() == Some("monitored") {
                rednib_infra::gitlab::monitored(
                    &self.login,
                    self.uid,
                    &self.config,
                    &self.follows,
                    previous,
                    &self.cancelled,
                )?
            } else if self.target.is_none() {
                rednib_infra::gitlab::project_inbox(
                    &self.login,
                    self.uid,
                    self.repo.as_deref().ok_or(Failure::Invalid)?,
                    previous,
                    token,
                    &self.cancelled,
                )?
            } else {
                rednib_infra::gitlab::inbox(
                    &self.login,
                    self.uid,
                    self.repo.as_deref().ok_or(Failure::Invalid)?,
                    self.target,
                    token,
                    &self.cancelled,
                )?
            };
            if self.config.gitlab_dependencies {
                rednib_infra::gitlab::dependencies(&mut pulls, token, &self.cancelled);
            }
            return Ok(Page::Pulls(
                uid,
                Discovery {
                    pulls,
                    ..Default::default()
                },
            ));
        }
        let mut api = crate::authenticate(&self.reads, &self.login, &self.credential)?;
        api.cancel_when(self.cancelled.clone());
        if self.uid.is_some_and(|id| id != api.account.id) {
            return Err(Failure::Mismatch);
        }
        if let (Some(number), Some(repo)) = (self.target, &self.repo) {
            return Ok(Page::Pulls(
                api.account.id,
                Discovery {
                    pulls: vec![api.pull(repo, number)?],
                    ..Default::default()
                },
            ));
        }
        let mut page = match &self.repo {
            Some(repo) if repo == "monitored" => {
                let mut batch = api.discover(&self.config);
                for (repo, number) in &self.follows {
                    if self
                        .config
                        .exclude
                        .iter()
                        .any(|r| r.eq_ignore_ascii_case(repo))
                        || batch
                            .pulls
                            .iter()
                            .any(|p| p.repo.eq_ignore_ascii_case(repo) && p.number == *number)
                    {
                        continue;
                    }
                    match api.pull(repo, *number) {
                        Ok(p) => batch.pulls.push(p),
                        Err(e) => batch.failures.push((repo.clone(), e)),
                    }
                }
                Ok(Page::Pulls(api.account.id, batch))
            }
            Some(repo) => api.pulls(repo).map(|pulls| {
                Page::Pulls(
                    api.account.id,
                    Discovery {
                        pulls,
                        ..Default::default()
                    },
                )
            }),
            None => api
                .repositories()
                .map(|r| Page::Repositories(api.account.id, r)),
        }?;
        if let Page::Pulls(_, batch) = &mut page {
            let ids: std::collections::HashSet<_> = batch.pulls.iter().map(|p| p.id).collect();
            for old in previous {
                if ids.contains(&old.id) {
                    continue;
                }
                if old.outcome.is_some() {
                    batch.pulls.push(old);
                    continue;
                }
                let eligible = self.repo.as_deref() == Some(&old.repo)
                    || self
                        .config
                        .repositories
                        .iter()
                        .any(|r| r.eq_ignore_ascii_case(&old.repo))
                    || self.config.organizations.iter().any(|org| {
                        old.repo
                            .split('/')
                            .next()
                            .is_some_and(|owner| owner.eq_ignore_ascii_case(org))
                    });
                if !eligible
                    || self
                        .config
                        .exclude
                        .iter()
                        .any(|r| r.eq_ignore_ascii_case(&old.repo))
                {
                    continue;
                }
                match api.pull(&old.repo, old.number) {
                    Ok(p) if p.id == old.id && p.outcome.is_some() => batch.pulls.push(p),
                    Ok(_) => batch.failures.push((old.repo, Failure::Invalid)),
                    Err(e) => batch.failures.push((old.repo, e)),
                }
            }
        }
        Ok(page)
    }
}
fn restore_source(
    row: &mut Change,
    session: &rednib_core::session::Session,
    c: &mut Controls,
) -> rednib_core::Review {
    let metadata = row.inbox_row.take();
    let view = if let Some((context, view)) = &session.work.context {
        c.explorer
            .origin(session.source.clone(), session.work.view.clone());
        *row = context.clone();
        view
    } else {
        *row = session.source.clone();
        &session.work.view
    };
    row.inbox_row = metadata;
    view.clone()
}

use rednib_infra::sessions::stacks::Round;
#[derive(Default)]
pub struct StackPicker {
    pub combined: bool,
    pub heading: String,
    pub members: Vec<(Change, String)>,
}
#[cfg(test)]
impl StackPicker {
    fn contains(&self, label: &str) -> bool {
        self.heading.contains(label) || self.members.iter().any(|(_, s)| s.contains(label))
    }
}
struct StackView {
    rows: Vec<Change>,
    ids: Vec<u64>,
    saved: Option<std::collections::BTreeMap<String, Round>>,
}
fn review_url(gitlab: bool, project: &str, number: u64) -> String {
    if gitlab {
        format!("https://gitlab.com/{project}/-/merge_requests/{number}")
    } else {
        format!("https://github.com/{project}/pull/{number}")
    }
}
#[test]
fn published_review_links_preserve_host_and_namespace() {
    assert_eq!(
        review_url(true, "studio/tools/editor", 42),
        "https://gitlab.com/studio/tools/editor/-/merge_requests/42"
    );
    assert_eq!(
        review_url(false, "org/ui", 42),
        "https://github.com/org/ui/pull/42"
    );
}
fn same_comparison(p: &Pull, r: &Round) -> bool {
    r.head.as_deref() == Some(&p.revision)
        && r.target.as_deref() == Some(&p.target_revision)
        && r.branch == p.target
}
fn round_label(p: &Pull, round: Option<&Round>) -> String {
    let Some(r) = round else {
        return "Not started".into();
    };
    if !same_comparison(p, r) {
        return "Comparison changed / review again".into();
    }
    let status = match r.state.as_str() {
        "completed" => "Completed",
        "paused" => "Paused",
        _ => "In review",
    };
    let count = |n: Option<u32>| n.map_or_else(|| "unknown".into(), |v| v.to_string());
    format!(
        "{status}  /  Saved threads: {}  /  Findings: {}",
        count(r.threads),
        count(r.findings)
    )
}

fn member_signature(
    row: &Change,
) -> (
    u64,
    &str,
    &Option<rednib_core::inbox::Membership>,
    &Option<rednib_core::inbox::StackEndpoint>,
) {
    let data = row.inbox_row.as_ref().unwrap();
    (row.id, &row.project, &data.stack, &data.endpoint)
}
fn same_member(old: &Change, new: &Change) -> bool {
    member_signature(old) == member_signature(new)
}

fn stack_key(row: &Change) -> Option<String> {
    let m = row.inbox_row.as_ref()?.stack.as_ref()?;
    Some(format!(
        "stack:{}:{}{}",
        row.project,
        m.origin.prefix(),
        m.id
    ))
}

fn fold_stacks(
    rows: &mut Vec<Change>,
    cache: &Cache,
    source: &Source,
    selected: Option<u64>,
) -> Option<u64> {
    if !rows
        .iter()
        .any(|row| row.inbox_row.as_ref().is_some_and(|m| m.stack.is_some()))
    {
        return selected;
    }
    let pins = cache.stack_pins().unwrap_or_default();
    if !pins.is_empty() {
        for row in rows.iter_mut() {
            if stack_key(row).is_some_and(|key| pins.contains(&key)) {
                row.inbox_row.as_mut().unwrap().stack_pinned = true;
            }
        }
        rows.sort_by_key(|row| !row.inbox_row.as_ref().unwrap().stack_pinned);
    }
    if !source.views.current.query.is_empty() || source.target.is_some() {
        return selected;
    }
    let collapsed = cache.collapsed_groups().unwrap_or_default();
    let mut first = std::collections::BTreeMap::new();
    let mut focus = selected;
    rows.retain_mut(|row| {
        let Some(key) = stack_key(row).filter(|k| collapsed.contains(k)) else {
            return true;
        };
        let leader = *first.entry(key).or_insert(row.id);
        if selected == Some(row.id) {
            focus = Some(leader);
        }
        row.inbox_row.as_mut().unwrap().folded = true;
        row.id == leader
    });
    focus
}

pub struct Live {
    previewed: Option<(u64, std::time::Instant)>,
    validation: Option<Validation>,
    comparison: Option<Opening>,
    selections: std::collections::BTreeMap<ViewPosition, u64>,
    repositories: Vec<Repo>,
    repository_pins: std::collections::BTreeSet<u64>,
    next: i64,
    heartbeat: i64,
    version: i64,
    observe: std::time::Instant,
    retry: i64,
    limited_until: i64,
    follow_on_open: bool,
    decisions: Decisions,
    opened: Option<u64>,
    cache: Cache,
    updated: Option<i64>,
    source: Source,
    pending: Option<Receiver<Result<Page, Failure>>>,
    pulls: Vec<Pull>,
}
impl Drop for Live {
    fn drop(&mut self) {
        self.source
            .cancelled
            .store(true, std::sync::atomic::Ordering::Relaxed);
    }
}
enum Validation {
    Checking(Receiver<Result<Pull, Failure>>),
    Notice(&'static str),
}
struct Loaded {
    diff: rednib_core::comparison::Comparison,
    files: Vec<rednib_core::Diff>,
    validation: Option<Validation>,
}
struct Opening {
    jump: Option<StackJump>,
    pull: Pull,
    view: rednib_core::Review,
    request: ComparisonRequest,
}
struct StackJump {
    head: String,
    target: String,
    patch: rednib_core::comparison::Patch,
    anchor: rednib_core::annotation::Location,
}
impl StackJump {
    fn capture(app: &App, c: &Controls, p: &Pull) -> Option<Self> {
        let (number, patch) = c.explorer.verified(app)?;
        if number != p.number {
            return None;
        }
        let anchor = rednib_core::annotation::Location::capture(
            &app.changes[app.state.index(&app.changes)?],
            app.state.review.as_ref()?,
            "",
        )
        .ok()?;
        Some(Self {
            head: p.revision.clone(),
            target: p.target_revision.clone(),
            anchor,
            patch: patch.clone(),
        })
    }
    fn place(&self, row: &Change, view: &mut rednib_core::Review) -> &'static str {
        if self.apply(row, view).is_some() {
            "Verified member line · check placement before commenting"
        } else {
            "Member patch changed · select a line manually"
        }
    }
    fn apply(&self, row: &Change, view: &mut rednib_core::Review) -> Option<()> {
        let pins = &row.comparison.as_ref()?.pins;
        if row.tree_revision.is_some()
            || pins.head.id() != self.head
            || pins.target.id() != self.target
            || pins.base != pins.target
        {
            return None;
        }
        let a = &self.anchor;
        let i = row
            .comparison
            .as_ref()?
            .files
            .iter()
            .position(|p| p == &self.patch)?;
        let file = row.files.get(i).filter(|f| f.path == a.path)?;
        let at = |n| {
            file.lines
                .iter()
                .position(|line| line.number(a.side) == Some(n))
        };
        let (first, last) = (at(a.first)?, at(a.last)?);
        view.open = i;
        view.highlighted = i;
        view.line = last;
        view.origin = (first != last).then_some(first);
        view.side = a.side;
        view.focus = rednib_core::Pane::Code;
        view.horizontal = 0;
        view.folds.clear();
        Some(())
    }
}
fn stack_source<'a>(app: &'a App, c: &'a Controls) -> Option<&'a Change> {
    c.explorer
        .preview
        .as_ref()
        .map(|(source, _)| source)
        .or_else(|| Some(&app.changes[app.state.index(&app.changes)?]))
}
struct ComparisonRequest {
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    result: Receiver<Result<Loaded, Failure>>,
}
impl Drop for ComparisonRequest {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}
impl ComparisonRequest {
    fn start(source: &Source, pull: Pull) -> Self {
        let (tx, result) = mpsc::channel();
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = stop.clone();
        let collapse = source.config.fetch_for(&pull.repo).collapse.clone();
        let (login, credential, uid) =
            (source.login.clone(), source.credential.clone(), source.uid);
        let reads = source.reads.clone();
        let gitlab = source.gitlab;
        let token = source.config.gitlab_token_env.clone();
        thread::spawn(move || {
            let domain = if gitlab { "gitlab.com" } else { "github.com" };
            let response = uid.ok_or(Failure::Mismatch).and_then(|uid| {
                let provider = rednib_infra::hosts::provider(domain)?;
                let github = || crate::authenticate(&reads, &login, &credential);
                let reader = (provider.connect)(rednib_infra::hosts::Connection {
                    login: &login,
                    uid,
                    token_env: token.as_deref(),
                    github: &github,
                    stop: flag,
                });
                let snapshot = reader.comparison(&pull)?;
                Ok(Loaded {
                    files: snapshot.files(&collapse),
                    diff: snapshot.diff,
                    validation: snapshot.validation.map(Validation::Checking),
                })
            });
            let _ = tx.send(response);
        });
        Self { stop, result }
    }
}
impl Live {
    fn alert(&self, p: &Pull, event: Event, key: &str, c: &mut Controls) {
        let config = &self.source.config;
        let policy = config
            .overrides
            .get(&p.repo)
            .and_then(|o| o.alerts.as_ref())
            .unwrap_or(&config.alerts);
        if !policy.events.contains(&event) {
            return;
        }
        if self.cache.claim_alert(&format!("{}:{event:?}:{key}", p.id)) != Ok(true) {
            return;
        }
        if c.notice.is_empty() {
            c.notice = event.message(Detail::Full, &self.source.workspace, p);
        }
        rednib_infra::notify::deliver(
            policy,
            event.message(policy.detail, &self.source.workspace, p),
        );
    }
    pub fn start(
        app: &mut App,
        c: &mut Controls,
        mut args: Vec<String>,
    ) -> io::Result<Option<Self>> {
        let mut target = None;
        let mut follow_on_open = false;
        if args
            .first()
            .is_some_and(|s| matches!(s.as_str(), "open" | "follow"))
        {
            let (host, repo, number) =
                args.get(1)
                    .and_then(|url| crate::change_url(url))
                    .ok_or(io::Error::other(
                        "Expected a GitHub pull request or GitLab merge request URL",
                    ))?;
            let workspace = &c
                .resolved
                .as_ref()
                .ok_or(io::Error::other(
                    "Select --workspace NAME before opening a URL",
                ))?
                .workspace;
            let login = match &args[2..] {
                [] => if host == "--gitlab" {
                    &workspace.gitlab
                } else {
                    &workspace.github
                }
                .clone()
                .ok_or_else(|| io::Error::other(format!("Specify {host} LOGIN")))?,
                [flag, login] if flag == host => login.clone(),
                _ => return Err(io::Error::other(format!("Use open URL [{host} LOGIN]"))),
            };
            follow_on_open = args[0] == "follow";
            target = Some(number);
            args = vec![host.into(), login, repo];
        }
        if args.is_empty()
            && let Some(resolved) = &c.resolved
            && let Some(login) = &resolved.workspace.github
        {
            args = vec!["--github".into(), login.clone()];
        }
        if args.is_empty()
            && let Some(w) = c.resolved.as_ref().map(|s| &s.workspace)
            && let Some(login) = &w.gitlab
        {
            args = vec![
                "--gitlab".into(),
                login.clone(),
                w.gitlab_project
                    .clone()
                    .or_else(|| {
                        (!w.gitlab_groups.is_empty() || !w.gitlab_projects.is_empty())
                            .then(|| "monitored".into())
                    })
                    .ok_or(io::Error::other(
                        "Set gitlab_project or use --gitlab LOGIN GROUP/PROJECT",
                    ))?,
            ];
        }
        let gitlab = args.first().is_some_and(|v| v == "--gitlab");
        if args.is_empty()
            || args == ["--demo"]
            || (cfg!(test) && !gitlab && std::env::var_os("REDNIB_TEST_PORT").is_none())
        {
            return Ok(None);
        }
        if c.resolved.is_none() {
            return Err(io::Error::other(
                "Cannot connect: check configuration and select --workspace NAME",
            ));
        }
        if gitlab {
            if args.len() != 3
                || !name(&args[1])
                || (args[2] != "monitored" && !rednib_infra::gitlab::project(&args[2]))
            {
                return Err(io::Error::other("Expected --gitlab LOGIN GROUP/PROJECT"));
            }
        } else if !(2..=3).contains(&args.len())
            || args[0] != "--github"
            || !name(&args[1])
            || args.get(2).is_some_and(|s| !repository(s))
        {
            return Err(io::Error::other("Expected --github LOGIN [OWNER/REPO]"));
        }
        app.changes.clear();
        app.state = Default::default();
        let workspace = c
            .resolved
            .as_ref()
            .map_or("default", |s| s.label.as_str())
            .to_string();
        let id = c.storage.as_deref().unwrap_or(&workspace);
        let dir = settings::location("XDG_STATE_HOME", ".local/state")
            .ok_or(io::Error::other("Missing state directory"))?
            .join(id);
        let cache_login = if gitlab {
            format!("gitlab:{}", args[1])
        } else {
            args[1].clone()
        };
        let cache = Cache::open(&dir, &cache_login)?;
        let identity = cache.identity().map_err(io::Error::other)?;
        let config = c
            .resolved
            .as_ref()
            .map(|s| s.workspace.clone())
            .unwrap_or_default();
        let decisions: Decisions = cache.local("queue").map_err(io::Error::other)?;
        c.monitored = decisions.values().any(|d| d.followed)
            || !config.repositories.is_empty()
            || !config.organizations.is_empty()
            || config.account_requests;
        let mut repo = args.get(2).cloned();
        if repo.is_none() && c.startup() == settings::Startup::LastRepository {
            repo = cache
                .local::<Option<String>>("last-repository")
                .map_err(io::Error::other)?
                .or_else(|| identity.as_ref().and_then(|v| v.1.clone()))
                .filter(|r| repository(r));
        }
        if target.is_none()
            && let Some(name) = &repo
        {
            c.repository = Some(name.clone());
            if cache.save("last-repository", name).is_err() {
                c.notice = "Cannot remember repository".into()
            }
        }
        let source = Source {
            gitlab,
            reads: Default::default(),
            cancelled: Default::default(),
            section: Section::Inbox,
            target,
            follows: vec![],
            views: cache.local("views").map_err(io::Error::other)?,
            hidden: false,
            marks: Default::default(),
            credential: config.credential_for(&args[1]),
            config,
            workspace: if gitlab {
                format!("{workspace} / GitLab")
            } else {
                workspace
            },
            uid: identity.as_ref().map(|v| v.0),
            login: args[1].clone(),
            repo,
        };
        let snapshot = source
            .repo
            .as_deref()
            .filter(|_| target.is_none())
            .map(|r| cache.load(r))
            .transpose()
            .map_err(io::Error::other)?
            .flatten();
        let updated = snapshot.as_ref().map(|s| s.updated);
        let pulls = snapshot.map(|s| s.pulls).unwrap_or_default();
        app.changes = source.rows(&pulls, &decisions);
        fold_stacks(&mut app.changes, &cache, &source, None);
        app.state = State::initial(&app.changes);
        c.picker = Default::default();
        c.inbox_read = None;
        source.navigation(c);
        let mut live = Self {
            previewed: None,
            comparison: None,
            validation: None,
            selections: Default::default(),
            repositories: vec![],
            repository_pins: Default::default(),
            next: 0,
            heartbeat: 0,
            version: -1,
            observe: std::time::Instant::now(),
            retry: 0,
            limited_until: 0,
            follow_on_open,
            decisions,
            opened: None,
            cache,
            updated,
            source,
            pending: None,
            pulls,
        };
        if live.source.repo.is_none() || live.source.target.is_some() {
            live.next = now() + live.source.config.sync.review.max(1);
            live.refresh(c);
        } else {
            live.schedule(app, c);
        }
        Ok(Some(live))
    }
    pub fn retry(&mut self, c: &mut Controls) {
        if self
            .source
            .cancelled
            .load(std::sync::atomic::Ordering::Relaxed)
        {
            self.retry = 0;
        }
        self.refresh(c);
    }
    pub fn selected_pin(&self, app: &App) -> Option<bool> {
        if self.source.section != Section::Inbox
            || self.source.target.is_some()
            || app.state.review.is_some()
        {
            return None;
        }
        let id = app.changes.get(app.state.index(&app.changes)?)?.id;
        if self.source.repo.is_none() {
            return (id != 0).then(|| self.repository_pins.contains(&id));
        }
        Some(self.decisions.get(&id).is_some_and(|d| d.pinned))
    }
    pub fn refresh_status(&self) -> Option<String> {
        if self.opened.is_some() {
            return self.validation.as_ref().map(|status| match status {
                Validation::Checking(_) => "Cached diff / Checking revisions".into(),
                Validation::Notice(text) => (*text).into(),
            });
        }
        if let Some(opening) = &self.comparison {
            return Some(format!(
                "Loading pinned diff #{} / Esc Cancel",
                opening.pull.number
            ));
        }
        self.pending.as_ref()?;
        if self.source.repo.is_none() {
            return Some("Loading repositories...".into());
        }
        let Some(updated) = self.updated else {
            if self.source.gitlab {
                return Some("Loading merge requests...".into());
            }
            return Some("Loading pull requests...".into());
        };
        let elapsed = Self::cache_age(updated);
        Some(format!(
            "Refreshing...  Showing cached results ({elapsed} old)"
        ))
    }
    fn cache_age(updated: i64) -> String {
        let age = now().saturating_sub(updated).max(0);
        match age {
            0..60 => format!("{age}s"),
            _ => rednib_core::inbox::compact_age(age),
        }
    }
    fn refresh(&mut self, c: &mut Controls) {
        if self.source.target.is_none()
            && let Some(scope) = &self.source.repo
            && !self.cache.owns()
        {
            if self.cache.request(scope).is_err() {
                c.notice = "Could not request refresh".into();
            }
            self.heartbeat = 0;
            return;
        }
        let retry = self.retry.max(self.limited_until);
        if now() < retry {
            c.notice = format!("Backoff: retry in {}s", retry - now());
            return;
        }
        if self.pending.is_some() {
            return;
        }
        self.source.cancelled = Default::default();
        let mut source = self.source.clone();
        source.follows = self
            .decisions
            .values()
            .filter(|d| d.followed)
            .filter_map(|d| d.location.clone())
            .collect();
        c.workspace = format!(
            "{} / @{} / {}",
            source.workspace,
            source.login,
            source.repo.as_deref().unwrap_or("Choose repository")
        );
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        let previous = self.pulls.clone();
        thread::spawn(move || {
            let _ = tx.send(source.read(previous));
        });
    }
    fn schedule(&mut self, app: &mut App, c: &mut Controls) -> bool {
        if self.source.target.is_some() {
            let t = now();
            if app.state.review.is_some()
                && self.pending.is_none()
                && t >= self.next.max(self.retry).max(self.limited_until)
            {
                self.next = t + self.source.config.sync.review.max(1);
                self.refresh(c);
                return true;
            }
            return false;
        }
        let Some(scope) = self.source.repo.clone() else {
            return false;
        };
        let time = now();
        let mut changed = false;
        if self.heartbeat <= time {
            self.heartbeat = time + 1;
            match self.cache.coordinate(&scope, time) {
                Ok(Some(request)) => {
                    let interval = if app.state.review.is_some() {
                        self.source.config.sync.review
                    } else {
                        self.source.config.sync.inbox
                    };
                    if (request
                        || time >= self.next
                        || self.updated.is_some_and(|t| time - t >= interval))
                        && time >= self.retry.max(self.limited_until)
                        && self.pending.is_none()
                    {
                        self.next = time + interval;
                        self.refresh(c);
                        changed = true;
                    }
                }
                Ok(None) => {
                    self.source
                        .cancelled
                        .store(true, std::sync::atomic::Ordering::Relaxed);
                    self.pending = None;
                    if self.version < 0 {
                        c.workspace = format!(
                            "{} / @{} / shared refresh",
                            self.source.workspace, self.source.login
                        );
                        changed = true;
                    }
                }
                Err(_) => {
                    c.notice = "Cannot coordinate refresh. Check local storage.".into();
                    changed = true;
                }
            }
        }
        if self.observe.elapsed().as_millis() >= 150 && (app.state.review.is_some() || !c.overlay())
        {
            self.observe = std::time::Instant::now();
            if let Ok(version) = self.cache.version()
                && version != self.version
            {
                self.version = version;
                if let Ok(decisions) = self.cache.local("queue") {
                    self.decisions = decisions;
                }
                if !self.cache.owns()
                    && let Ok(Some(s)) = self.cache.load(&scope)
                    && let Ok(Some((uid, _))) = self.cache.identity()
                    && self.source.uid.is_none_or(|expected| expected == uid)
                {
                    self.source.uid = Some(uid);
                    self.updated = Some(s.updated);
                    c.inbox_read = Some(Ok(()));
                    c.workspace = format!(
                        "{} / @{} / {scope} / shared",
                        self.source.workspace, self.source.login
                    );
                    self.accept_metadata(s.pulls, app, c);
                }
                if app.state.review.is_none() {
                    self.render(app)
                }
                changed = true;
            }
        }
        changed
    }
    fn accept_metadata(&mut self, pulls: Vec<Pull>, app: &App, c: &mut Controls) {
        if app.state.review.is_some()
            && let Some(id) = self.opened
        {
            let pinned = c
                .explorer
                .access
                .as_ref()
                .map(|a| &a.pull)
                .or_else(|| self.pulls.iter().find(|p| p.id == id));
            if let Some(old) = pinned {
                let source = c
                    .explorer
                    .preview
                    .as_ref()
                    .map(|(row, _)| row)
                    .or_else(|| app.changes.iter().find(|r| r.id == id));
                let restacked = source.is_some_and(|source| {
                    let Some(key) = stack_key(source) else {
                        return false;
                    };
                    let fresh = self.source.rows(&pulls, &self.decisions);
                    let belongs = |r: &&Change| stack_key(r).as_ref() == Some(&key);
                    let previous = app
                        .changes
                        .iter()
                        .map(|row| if row.id == id { source } else { row })
                        .filter(belongs);
                    let next = fresh.iter().filter(belongs);
                    !previous
                        .map(member_signature)
                        .eq(next.map(member_signature))
                });
                let warning = match pulls.iter().find(|p| p.id == id) {
                    None => Some("Absent from inbox / Check new revisions"),
                    Some(p) if p.outcome.is_some() => Some("Proposal closed / Check new revisions"),
                    Some(p)
                        if p.revision != old.revision
                            || p.base_revision != old.base_revision
                            || p.target_revision != old.target_revision
                            || p.target != old.target =>
                    {
                        Some("Review changes / Check new revisions")
                    }
                    _ if restacked => Some("Stack changed / return to the inbox and refresh"),
                    _ => None,
                };
                if let Some(text) = warning {
                    if restacked {
                        c.explorer.invalidate_stack();
                        c.stack_info = None;
                        c.stack_request = None;
                        c.stack_step = None;
                    }
                    c.board.fresh = false;
                    self.validation = None;
                    c.workspace = text.into();
                }
            }
        }
        self.pulls = pulls;
    }
    fn render(&mut self, app: &mut App) {
        self.previewed = None;
        let previous = app.state.index(&app.changes).unwrap_or(0);
        app.changes = self.source.rows(&self.pulls, &self.decisions);
        self.source
            .marks
            .retain(|id| app.changes.iter().any(|r| r.id == *id));
        app.state.selected = fold_stacks(
            &mut app.changes,
            &self.cache,
            &self.source,
            app.state.selected,
        );
        if app.state.index(&app.changes).is_none() {
            app.state.selected = app
                .changes
                .get(previous)
                .or_else(|| app.changes.last())
                .map(|c| c.id);
        }
    }
    fn leave_scope(&mut self) {
        self.validation = None;
        self.comparison = None;
        self.selections.clear();
        self.source
            .cancelled
            .store(true, std::sync::atomic::Ordering::Relaxed);
        self.pending = None;
        self.cache.release();
        self.source.marks.clear();
        self.version = -1;
        self.next = 0;
        self.retry = 0;
        self.heartbeat = 0;
    }

    fn render_repositories(&mut self, app: &mut App, c: &mut Controls, restored: Option<Repo>) {
        match self.cache.repository_pins() {
            Ok(pins) => self.repository_pins = pins,
            Err(_) => c.notice = "Cannot load repository pins".into(),
        }
        let repos = if self.repositories.is_empty() {
            restored.as_slice()
        } else {
            &self.repositories
        };
        let recent = self.cache.recent_repositories().unwrap_or_default();
        match self.cache.collapsed_groups() {
            Ok(groups) => c.picker.restore(groups),
            Err(_) => c.notice = "Cannot load repository groups".into(),
        }
        c.picker.load(
            app,
            repository_rows(repos, &self.repository_pins),
            recent,
            self.cache.open_counts().unwrap_or_default(),
        );
    }

    fn show_repositories(&mut self, app: &mut App, c: &mut Controls) {
        let Some(repo) = self.source.repo.take() else {
            return;
        };
        self.leave_scope();
        let repo_id = self.pulls.first().map_or(0, |p| p.repo_id);
        self.pulls.clear();
        self.updated = None;
        c.inbox_read = None;
        self.source.navigation(c);
        c.repository = None;
        // A restored inbox can be opened before the first repository listing.
        self.render_repositories(
            app,
            c,
            (repo != "monitored").then(|| Repo {
                id: repo_id,
                full_name: repo.clone(),
                pushed_at: None,
            }),
        );
        app.state.selected = app
            .changes
            .iter()
            .find(|r| r.project == repo)
            .or_else(|| app.changes.first())
            .map(|r| r.id);
        if self.repositories.is_empty() {
            self.refresh(c);
        }
        c.workspace = format!(
            "{} / @{} / Choose repository",
            self.source.workspace, self.source.login
        );
    }

    fn change_view(&mut self, app: &mut App, update: impl FnOnce(&mut Source)) {
        let previous = self.source.position();
        update(&mut self.source);
        let next = self.source.position();
        if previous != next {
            if let Some(id) = app.state.selected {
                self.selections.insert(previous, id);
            }
            if let Some(id) = self.selections.get(&next) {
                app.state.selected = Some(*id);
            }
        }
        self.render(app);
    }

    pub fn action(&mut self, action: &str, app: &mut App, c: &mut Controls) {
        if action == "browse-views" {
            let names = self
                .source
                .views
                .saved
                .keys()
                .chain(self.source.config.views.keys())
                .collect::<std::collections::BTreeSet<_>>();
            c.local.tabs = Some(crate::local::Tabs::new(
                "Saved views",
                names
                    .into_iter()
                    .map(|name| (format!("view {name}"), name.clone()))
                    .collect(),
            ));
            return;
        }
        if action == "continue stack" && app.state.review.is_none() {
            if let Err(reason) = self.continue_stack(app, c) {
                c.notice = reason.into();
            }
            return;
        }
        if matches!(action, "toggle stack" | "pin stack") {
            if app.state.review.is_none()
                && let Some(index) = app.state.index(&app.changes)
                && let Some(key) = stack_key(&app.changes[index])
            {
                let row = app.changes[index].inbox_row.as_ref().unwrap();
                let saved = if action == "pin stack" {
                    self.cache.set_stack_pin(&key, !row.stack_pinned)
                } else {
                    self.cache.set_group_collapsed(&key, !row.folded)
                };
                if saved.is_ok() {
                    self.render(app);
                } else {
                    c.notice = "Cannot save stack state / check local storage".into();
                }
            }
            return;
        }
        if matches!(action, "prepare agent inbox" | "prepare stack agent") {
            if !c.findings.installed || app.state.review.is_some() || c.findings.running() {
                return;
            }
            let stack_mode = action == "prepare stack agent";
            let selected = if stack_mode {
                let Ok(view) = self.stack_view(app, c) else {
                    c.notice = "Refresh the stack first".into();
                    return;
                };
                view.ids
                    .iter()
                    .filter_map(|id| self.pulls.iter().find(|p| p.id == *id).cloned())
                    .collect()
            } else {
                self.pulls
                    .iter()
                    .filter(|p| {
                        app.changes.iter().any(|row| {
                            row.id == p.id
                                && row.project == p.repo
                                && if c.findings.marks.is_empty() {
                                    Some(row.id) == app.state.selected
                                } else {
                                    c.findings.marked(row)
                                }
                        })
                    })
                    .cloned()
                    .collect::<Vec<_>>()
            };
            if self.source.gitlab
                || self.source.uid.is_none()
                || selected.is_empty()
                || (!stack_mode
                    && !c.findings.marks.is_empty()
                    && selected.len() != c.findings.marks.len())
            {
                c.notice = "Refresh the GitHub inbox or clear hidden review selections".into();
                return;
            }
            let source = self.source.clone();
            c.prepare_inbox(selected, source.uid.unwrap(), stack_mode, move || {
                let api = crate::authenticate(&source.reads, &source.login, &source.credential)?;
                if Some(api.account.id) != source.uid {
                    return Err(Failure::Mismatch);
                }
                Ok(api)
            });
            return;
        }
        if action == "monitored" && self.source.repo.is_none() && c.monitored {
            self.open_repository("monitored".into(), app, c);
            return;
        }
        if action == "cancel open" {
            self.comparison = None;
            self.render(app);
            return;
        }
        if self.source.repo.is_none()
            && matches!(action, "toggle pin" | "remove recent")
            && let Some(pinned) = self.selected_pin(app)
            && let Some(row) = app.state.index(&app.changes).map(|i| &app.changes[i])
        {
            if action == "remove recent" {
                if !c.picker.removable(row) {
                    return;
                }
                if self.cache.set_recent(row.id, false).is_err() {
                    c.notice = "Cannot update Recently opened".into();
                    return;
                }
            } else if self.cache.set_repository_pin(row.id, !pinned).is_err() {
                c.notice = "Cannot save repository pin".into();
                return;
            }
            c.notice.clear();
            let restored = Some(Repo {
                id: row.id,
                full_name: row.project.clone(),
                pushed_at: None,
            });
            self.render_repositories(app, c, restored);
            return;
        }
        if app.state.review.is_some() || self.source.repo.is_none() {
            c.notice = "Return to the inbox first".into();
            return;
        }
        c.notice.clear();
        if action == "repositories" && c.inbox_back == Some("repositories") {
            self.show_repositories(app, c);
            return;
        }
        if action == "repository" && self.source.target.is_some() {
            if let Some(repo) = self.source.repo.clone() {
                self.open_repository(repo, app, c);
            }
            return;
        }
        if self.source.target.is_some() && !matches!(action, "follow" | "unfollow") {
            c.notice = "Go back to the repository inbox first".into();
            return;
        }
        if let Some(section) = match action {
            "mine" => Some(Section::Mine),
            "history" => Some(Section::History),
            "inbox" => Some(Section::Inbox),
            _ => None,
        } {
            match self.cache.local(section.key()) {
                Ok(views) => {
                    self.change_view(app, |source| {
                        source.views = views;
                        source.section = section;
                        source.hidden = false;
                        source.marks.clear();
                    });
                }
                Err(_) => c.notice = "Cannot load view".into(),
            }
            return;
        }
        match self.source.views.edit(action, &self.source.config.views) {
            Err(e) => {
                c.notice = e.into();
                return;
            }
            Ok(Some(next)) => {
                if self.cache.save(self.source.section.key(), &next).is_err() {
                    c.notice = "Cannot save views".into();
                    return;
                }
                self.change_view(app, |source| source.views = next);
                return;
            }
            Ok(None) => (),
        }
        if self.source.section != Section::Inbox && matches!(action, "hidden" | "mark") {
            c.notice = "Choose Show inbox first".into();
            return;
        }
        if action == "hidden" {
            self.change_view(app, |source| {
                source.hidden = !source.hidden;
                source.marks.clear();
            });
            return;
        } else if let Some(id) = app.state.selected {
            if action == "mark" {
                if !self.source.marks.insert(id) {
                    self.source.marks.remove(&id);
                }
            } else {
                let mut next = self.decisions.clone();
                let time = now();
                let single = action == "toggle pin";
                let action = if single {
                    match self.selected_pin(app) {
                        Some(true) => "unpin",
                        Some(false) => "pin",
                        None => return,
                    }
                } else {
                    action
                };
                for p in &self.pulls {
                    let selected = if single || self.source.marks.is_empty() {
                        p.id == id
                    } else {
                        self.source.marks.contains(&p.id)
                    };
                    if selected && let Err(e) = next.entry(p.id).or_default().apply(action, p, time)
                    {
                        c.notice = e.into();
                        return;
                    }
                }
                if self.cache.update_queue(&self.decisions, &next).is_err() {
                    c.notice = "Queue changed or unavailable. Check storage and retry.".into();
                    return;
                }
                self.decisions = next;
                if !single {
                    self.source.marks.clear();
                }
            }
        } else {
            c.notice = "No pull request selected".into();
        }
        self.render(app);
    }
    fn combined(&self, app: &App, c: &mut Controls) -> Result<String, &'static str> {
        let view = app
            .state
            .review
            .as_ref()
            .ok_or("Open a stack member first")?;
        let ids = self.stack_view(app, c)?.ids;
        let rows: Vec<_> = ids
            .iter()
            .filter_map(|id| self.pulls.iter().find(|p| p.id == *id))
            .collect();
        let stack = rednib_infra::github::stacks::Stack::capture(&rows)
            .ok_or("Need a complete stack with matching parents / refresh the inbox")?;
        let current = &app.changes[app.state.index(&app.changes).unwrap()];
        c.explorer.combined(view, current, stack)
    }
    fn stack_view(&self, app: &App, c: &Controls) -> Result<StackView, &'static str> {
        let current = stack_source(app, c).ok_or("Select a stacked pull request")?;
        let Some(member) = current.inbox_row.as_ref().and_then(|r| r.stack.as_ref()) else {
            return Err("Select a stacked pull request");
        };
        let visible = self.source.rows(&self.pulls, &self.decisions);
        let ids: Vec<_> = visible
            .iter()
            .filter(|row| {
                row.project == current.project
                    && row
                        .inbox_row
                        .as_ref()
                        .unwrap()
                        .stack
                        .as_ref()
                        .is_some_and(|m| m.id == member.id && m.origin == member.origin)
            })
            .map(|row| row.id)
            .collect();
        if c.explorer.stack_changed || !visible.iter().any(|r| same_member(current, r)) {
            return Err("Stack changed / return to the inbox and refresh");
        }
        let saved = self
            .source
            .uid
            .zip(settings::location("XDG_STATE_HOME", ".local/state"))
            .and_then(|(uid, root)| {
                rednib_infra::sessions::stacks::rounds(
                    &root.join(c.storage.as_deref().unwrap_or("default")),
                    &format!(
                        "{}:{uid}",
                        if self.source.gitlab {
                            "gitlab"
                        } else {
                            "github"
                        }
                    ),
                    &current.project,
                    &ids,
                )
                .ok()
            });
        Ok(StackView {
            rows: visible,
            ids,
            saved,
        })
    }
    fn preview_stack(&mut self, app: &App, c: &mut Controls) {
        let member = crate::controls::membership(app).filter(|_| {
            app.state.review.is_none()
                && ((!app.state.preview_hidden && !c.zoom)
                    || app.changes[app.state.index(&app.changes).unwrap()]
                        .inbox_row
                        .as_ref()
                        .unwrap()
                        .folded)
        });
        let Some(member) = member else {
            self.previewed = None;
            c.continuation = None;
            c.stack_preview = None;
            return;
        };
        let id = app.state.selected.unwrap();
        if self
            .previewed
            .is_some_and(|(previous, at)| previous == id && at.elapsed().as_secs() == 0)
        {
            return;
        }
        self.previewed = Some((id, std::time::Instant::now()));
        c.continuation = None;
        c.stack_preview = self.stack_view(app, c).ok().map(|view| {
            let members: Vec<_> = view
                .ids
                .iter()
                .map(|id| self.pulls.iter().find(|p| p.id == *id).unwrap())
                .collect();
            let selected = members.iter().find(|p| p.id == id).unwrap();
            let time = now();
            let activity = members
                .iter()
                .filter_map(|p| p.since_update(time))
                .min()
                .map_or_else(|| "unknown".into(), rednib_core::inbox::compact_age);
            let prefix = if self.source.gitlab { '!' } else { '#' };
            let order = members
                .iter()
                .map(|p| format!("{prefix}{}", p.number))
                .collect::<Vec<_>>()
                .join("  ");
            let mut text = format!(
                "{}Stack #{}  /  {}/{}  /  Updated {activity}\nVisible order: {order}",
                member.origin.prefix(),
                member.number,
                member.position,
                member.size
            );
            if let Some(saved) = view.saved {
                let next = members.iter().find(|p| {
                    saved
                        .get(&p.id.to_string())
                        .is_none_or(|r| r.state != "completed" || !same_comparison(p, r))
                });
                let done = members
                    .iter()
                    .filter(|p| {
                        saved
                            .get(&p.id.to_string())
                            .is_some_and(|r| r.state == "completed" && same_comparison(p, r))
                    })
                    .count();
                let target = next.map_or("All visible complete".into(), |p| {
                    format!("Continue {prefix}{}", p.number)
                });
                c.continuation =
                    Some((id, format!("{target} · {done}/{} reviewed", members.len())));
                text.insert_str(
                    0,
                    &format!(
                        "{target} · {} of {} visible · {} hidden\n",
                        members.len(),
                        member.size,
                        (member.size as usize).saturating_sub(members.len())
                    ),
                );
                text += &format!(
                    "\n{done}/{} visible complete\n{}",
                    members.len(),
                    round_label(selected, saved.get(&id.to_string()))
                );
            } else {
                text.push_str("\nLocal progress unavailable");
            }
            text
        });
    }
    fn continue_stack(&self, app: &mut App, c: &Controls) -> Result<(), &'static str> {
        let StackView { rows, ids, saved } = self.stack_view(app, c)?;
        let saved = saved.ok_or("Local progress unavailable / open a member directly")?;
        let next = ids
            .into_iter()
            .find(|id| {
                let pull = self.pulls.iter().find(|p| p.id == *id).unwrap();
                saved
                    .get(&id.to_string())
                    .is_none_or(|r| r.state != "completed" || !same_comparison(pull, r))
            })
            .ok_or("All visible stack members completed")?;
        app.changes = rows;
        app.state.selected = Some(next);
        let _ = app.dispatch(rednib_core::Action::Open);
        Ok(())
    }
    fn stack_overview(&self, app: &App, c: &Controls) -> StackPicker {
        let StackView { ids, saved, rows } = match self.stack_view(app, c) {
            Ok(view) => view,
            Err(reason) => {
                return StackPicker {
                    heading: reason.into(),
                    ..Default::default()
                };
            }
        };
        let current = stack_source(app, c).unwrap();
        let member = current.inbox_row.as_ref().unwrap().stack.as_ref().unwrap();
        let mut text = format!(
            "{}  /  {}Stack #{}  /  Base {} @ {}\n{} of {} visible",
            current.project,
            member.origin.prefix(),
            member.number,
            member.base,
            member.revision.short(),
            ids.len(),
            member.size
        );
        if saved.is_none() {
            text.push_str("  /  Local progress unavailable");
        }
        let mut members = vec![];
        for id in ids {
            let p = self.pulls.iter().find(|p| p.id == id).unwrap();
            let row = rows.iter().find(|r| r.id == id).unwrap();
            let position = row
                .inbox_row
                .as_ref()
                .unwrap()
                .stack
                .as_ref()
                .unwrap()
                .position;
            let mut label = format!(
                "{position:>2}  {}{:<5} {}\n      {} → {}",
                if self.source.gitlab { "!" } else { "#" },
                p.number,
                p.title.replace(char::is_control, " "),
                p.source,
                p.target
            );
            if let Some(rounds) = &saved {
                label += &format!("\n      {}", round_label(p, rounds.get(&id.to_string())));
            }
            members.push((row.clone(), label));
        }
        let combined = app.state.review.is_some()
            && c.explorer.preview.is_none()
            && !c.sending()
            && rednib_infra::github::stacks::Stack::capture(
                &members
                    .iter()
                    .map(|(m, _)| self.pulls.iter().find(|p| p.id == m.id).unwrap())
                    .collect::<Vec<_>>(),
            )
            .is_some();
        text.push_str(if combined {
            "\n[c] Combined · base to tip · read-only"
        } else if c.explorer.stack.is_some() {
            "\nCombined active · Enter opens member"
        } else if app.state.review.is_none() {
            "\nCombined requires an open member"
        } else {
            "\nCombined needs a complete native GitHub chain on a pinned diff"
        });
        StackPicker {
            combined,
            heading: text,
            members,
        }
    }
    fn published(&mut self, app: &mut App, c: &mut Controls) {
        let Some((verdict, count)) = c.board.completed.take() else {
            return;
        };
        let Some(session) = &c.local.active else {
            return;
        };
        let mut note = crate::board::completion(
            &verdict,
            count,
            !session.work.selection.summary.trim().is_empty(),
        );
        let mut next = self.decisions.clone();
        if let Some(p) = self.pulls.iter().find(|p| p.id == session.source.id) {
            let entry = next.entry(p.id).or_default();
            if session
                .source
                .comparison
                .as_ref()
                .is_some_and(|d| d.pins.head.id() == p.revision)
            {
                entry.mark(p);
                entry.reviewed = Some(
                    if c.board.waiting || verdict == rednib_core::publication::Verdict::Changes {
                        "Waiting"
                    } else {
                        "Reviewed"
                    }
                    .into(),
                );
                if self.cache.update_queue(&self.decisions, &next).is_ok() {
                    self.decisions = next
                } else {
                    note += " / queue changed"
                }
            }
        }
        use crate::board::After;
        if c.board.after == After::Host {
            let url = review_url(
                self.source.gitlab,
                &session.source.project,
                session.source.number.unwrap_or_default(),
            );
            let program = if cfg!(target_os = "macos") {
                "open"
            } else {
                "xdg-open"
            };
            std::thread::spawn(move || {
                let _ = std::process::Command::new(program).arg(url).output();
            });
        }
        if c.board.after != After::Stay {
            self.validation = None;
            self.opened = None;
            self.comparison = None;
            app.state.review = None;
            self.render(app);
            if c.board.after == After::Next {
                let _ = app.dispatch(rednib_core::Action::Down);
            }
        }
        c.notice = note;
    }
    pub fn after_input(&mut self, app: &mut App, c: &mut Controls) {
        let mut jump = None;
        if let Some(request) = c.stack_request.take() {
            use crate::controls::StackRequest;
            let opening = matches!(request, StackRequest::Member(_));
            match request {
                StackRequest::Overview => {
                    let mut picker = self.stack_overview(app, c);
                    let origin = c.explorer.verified(app).map(|(n, _)| n);
                    if let Some(n) = origin {
                        picker.heading.push_str(&format!(" · From #{n}"));
                    }
                    c.configuration.row = picker
                        .members
                        .iter()
                        .position(|(m, _)| {
                            origin.map_or(Some(m.id) == app.state.selected, |n| m.number == Some(n))
                        })
                        .unwrap_or_default() as u16;
                    c.configuration.last = picker.members.len().saturating_sub(1) as u16;
                    c.stack_info = Some(picker);
                    c.inspect = true;
                }
                StackRequest::Member(member) => {
                    let Ok(view) = self.stack_view(app, c) else {
                        c.notice = "Stack changed / refresh the inbox".into();
                        return;
                    };
                    if !view.ids.contains(&member.id)
                        || !view.rows.iter().any(|r| same_member(&member, r))
                    {
                        c.notice = "Member changed / refresh the inbox".into();
                        return;
                    }
                    if app.state.review.is_some() {
                        let pull = self.pulls.iter().find(|p| p.id == member.id).unwrap();
                        jump = StackJump::capture(app, c, pull);
                        if c.explorer.preview.is_some() {
                            c.explorer.back(app);
                        }
                        if c.explorer.preview.is_some() || !c.save_position(app) {
                            return;
                        }
                        crate::leave_review(c, false, false);
                        self.opened = None;
                        self.validation = None;
                        app.state.review = None;
                    }
                    app.changes = view.rows;
                    app.state.selected = Some(member.id);
                    let _ = app.dispatch(rednib_core::Action::Open);
                }
                StackRequest::Combined => {
                    c.notice = self.combined(app, c).unwrap_or_else(str::to_owned)
                }
                StackRequest::Submission => {
                    c.notice = self.stack_submission(app, c).unwrap_or_else(|e| e);
                }
            }
            if !opening {
                return;
            }
        }
        if let Some(next) = c.stack_step.take()
            && let Some(destination) = crate::controls::neighbor(app, next)
        {
            let fresh = self.source.rows(&self.pulls, &self.decisions);
            let current = &app.changes[app.state.index(&app.changes).unwrap()];
            if c.explorer.stack_changed
                || ![current, destination]
                    .iter()
                    .all(|old| fresh.iter().any(|row| same_member(old, row)))
            {
                c.notice = "Stack changed / return to the inbox".into();
                return;
            }
            let id = destination.id;
            if app.state.review.is_some() {
                if !c.save_position(app) {
                    return;
                }
                self.opened = None;
                self.validation = None;
                crate::leave_review(c, false, false);
                app.state.review = Some(Default::default());
            }
            app.state.selected = Some(id);
            if app.state.review.is_some() {
                app.changes = fresh;
            }
        }
        if self.source.gitlab
            && self.opened.is_none()
            && self
                .pulls
                .iter()
                .find(|p| Some(p.id) == app.state.selected)
                .is_none_or(|p| {
                    p.target_revision.is_empty()
                        || p.revision.is_empty()
                        || p.base_revision.is_empty()
                })
            && app.state.review.take().is_some()
        {
            app.state.preview_hidden = false;
            c.notice = "Merge request preview / pinned diff unavailable".into();
        }
        if let Some((group, collapsed)) = c.picker.pending.take()
            && self.cache.set_group_collapsed(&group, collapsed).is_err()
        {
            c.notice = "Cannot save repository group state".into();
        }
        self.published(app, c);
        self.source.navigation(c);
        if let Some(opening) = &self.comparison {
            if app.state.selected == Some(opening.pull.id)
                && self.pulls.iter().any(|p| {
                    p.id == opening.pull.id
                        && p.revision == opening.pull.revision
                        && p.base_revision == opening.pull.base_revision
                        && p.target == opening.pull.target
                        && p.target_revision == opening.pull.target_revision
                })
            {
                // Repeated Open keeps the original request and the inbox active.
                app.state.review = None;
                c.inbox_back = Some("cancel open");
                return;
            }
            self.comparison = None;
        }
        if app.state.review.is_none() {
            if self.opened.take().is_some() {
                self.validation = None;
                self.comparison = None;
                c.notice.clear();
                self.render(app);
            }
        } else if self.opened.is_none()
            && let Some(p) = self.pulls.iter().find(|p| Some(p.id) == app.state.selected)
        {
            if !p.target_revision.is_empty()
                && let Some(view) = app.state.review.take()
            {
                self.comparison = Some(Opening {
                    jump,
                    pull: p.clone(),
                    view,
                    request: ComparisonRequest::start(&self.source, p.clone()),
                });
                c.notice.clear();
                c.inbox_back = Some("cancel open");
                return;
            }
            self.enter(p.clone(), c);
        }
        if self.source.repo.is_none()
            && app.state.review.is_some()
            && let Some(i) = app.state.index(&app.changes)
        {
            self.open_repository(app.changes[i].project.clone(), app, c);
        }
    }
    fn stack_submission(&self, app: &mut App, c: &mut Controls) -> Result<String, String> {
        let stack = self.stack_view(app, c)?;
        let i = app.state.index(&app.changes).unwrap();
        let row = &mut app.changes[i];
        let access = c
            .explorer
            .access
            .as_ref()
            .filter(|a| {
                a.archive.is_none()
                    && a.uid != 0
                    && Some(a.uid) == self.source.uid
                    && a.pull.id == row.id
                    && a.repo == row.project
                    && a.store.is_gitlab() == self.source.gitlab
            })
            .ok_or("Reconnect to this stack member")?;
        let reviewer = access.reviewer();
        let peers: Vec<_> = stack
            .ids
            .iter()
            .filter(|id| **id != row.id)
            .filter_map(|id| {
                self.pulls
                    .iter()
                    .find(|p| p.id == *id && p.repo == row.project)
                    .cloned()
            })
            .collect();
        let member = row.inbox_row.as_ref().unwrap().stack.as_ref().unwrap();
        let label = format!(
            "Stack #{} / {} of {} visible / F8 only confirms {}{}",
            member.number,
            stack.ids.len(),
            member.size,
            if c.gitlab { "!" } else { "#" },
            access.pull.number
        );
        let message = c.local_action(row, app.state.review.as_mut().unwrap(), "submit")?;
        c.board.load_stack(
            c.storage.clone().unwrap_or_else(|| "default".into()),
            reviewer,
            peers,
            label,
            c.gitlab,
        );
        Ok(message)
    }
    fn enter(&mut self, p: Pull, c: &mut Controls) {
        self.opened = Some(p.id);
        let open = if self.source.gitlab {
            rednib_infra::repository::Store::gitlab
        } else {
            rednib_infra::repository::Store::new
        };
        if let Some(uid) = self.source.uid
            && let Some(root) = settings::location("XDG_STATE_HOME", ".local/state")
            && let Ok(store) = open(
                &root,
                c.storage.as_deref().unwrap_or("default"),
                &self.source.login,
                &p.repo,
            )
        {
            c.explorer.access = Some(crate::explore::Access {
                gitlab_token_env: self.source.config.gitlab_token_env.clone(),
                reads: self.source.reads.clone(),
                pull: p.clone(),
                archive: None,
                store,
                policy: self.source.config.fetch_for(&p.repo).clone(),
                login: self.source.login.clone(),
                uid,
                credential: self.source.credential.clone(),
                repo: p.repo.clone(),
            });
        }
        let mut next = self.decisions.clone();
        next.entry(p.id).or_default().mark(&p);
        if self.cache.update_queue(&self.decisions, &next).is_ok() {
            self.decisions = next;
        } else {
            c.notice = "Cannot save seen state".into();
        }
    }
    fn open_repository(&mut self, repo: String, app: &mut App, c: &mut Controls) {
        let snapshot = match self.cache.load(&repo) {
            Ok(snapshot) => snapshot,
            Err(_) => {
                app.state.review = None;
                c.notice = "Cannot load repository cache".into();
                return;
            }
        };
        self.leave_scope();
        c.notice.clear();
        if repo != "monitored" && self.cache.save("last-repository", &repo).is_err() {
            c.notice = "Cannot remember repository".into();
        }
        if repo != "monitored"
            && self.source.repo.is_none()
            && let Some(id) = app.state.selected.filter(|id| *id != 0)
            && self.cache.set_recent(id, true).is_err()
        {
            c.notice = "Cannot save recent repositories".into()
        }
        c.picker.searching = false;
        c.picker.query.clear();
        self.updated = snapshot.as_ref().map(|s| s.updated);
        c.inbox_read = None;
        self.pulls = snapshot.map(|s| s.pulls).unwrap_or_default();
        self.source.target = None;
        self.follow_on_open = false;
        c.repository = Some(repo.clone());
        c.workspace = format!(
            "{} / @{} / {repo}",
            self.source.workspace, self.source.login
        );
        self.source.repo = Some(repo);
        self.source.navigation(c);
        app.state.review = None;
        app.state.selected = None;
        self.render(app);
        self.schedule(app, c);
    }
    pub fn cancel(&mut self, c: &mut Controls) {
        if self.pending.take().is_some() {
            self.source
                .cancelled
                .store(true, std::sync::atomic::Ordering::Relaxed);
            self.retry = now() + self.source.config.sync.inbox;
            c.workspace = "Cancelled [r] Retry".into();
        }
    }
    fn check_cached(&mut self, app: &App) -> bool {
        let Some(Validation::Checking(rx)) = &self.validation else {
            return false;
        };
        let result = match rx.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return false,
            Err(_) => Err(Failure::Offline),
        };
        self.validation = None;
        let Some(p) = self
            .pulls
            .iter_mut()
            .find(|p| Some(p.id) == self.opened && Some(p.id) == app.state.selected)
        else {
            return true;
        };
        let fresh = match result {
            Ok(fresh) => fresh,
            Err(error) => {
                self.validation = Some(Validation::Notice(match error {
                    Failure::Denied | Failure::Mismatch => {
                        "Cached diff / access unverified / Check repository access"
                    }
                    Failure::Rejected => "Cached diff / sign-in rejected / Renew sign-in",
                    _ => "Cached diff / revisions unverified / Check new revisions",
                }));
                return true;
            }
        };
        let moved = p.revision != fresh.revision
            || p.target_revision != fresh.target_revision
            || p.target != fresh.target;
        if moved || fresh.outcome.is_some() {
            self.validation = Some(Validation::Notice(if fresh.outcome.is_some() {
                "Proposal closed / Check new revisions"
            } else if p.target != fresh.target {
                "Retargeted / Check new revisions"
            } else {
                "Revision changed / Check new revisions"
            }));
            // Update the inbox only. The open view and draft anchors stay pinned.
            p.revision = fresh.revision;
            p.target_revision = fresh.target_revision;
            p.target = fresh.target;
            p.outcome = fresh.outcome;
            p.updated = fresh.updated;
        }
        true
    }
    pub fn poll(&mut self, app: &mut App, c: &mut Controls) -> bool {
        let changed = self.poll_host(app, c);
        let previous = c.stack_preview.clone();
        self.preview_stack(app, c);
        changed || previous != c.stack_preview
    }
    fn poll_host(&mut self, app: &mut App, c: &mut Controls) -> bool {
        if self.check_cached(app) {
            return true;
        }
        if !c.overlay()
            && let Some(opening) = &self.comparison
        {
            let Some(mut index) = app
                .state
                .index(&app.changes)
                .filter(|_| app.state.selected == Some(opening.pull.id))
            else {
                self.comparison = None;
                self.source.navigation(c);
                return true;
            };
            let result = match opening.request.result.try_recv() {
                Err(mpsc::TryRecvError::Empty) => return false,
                Err(_) => Err(Failure::Offline),
                Ok(r) => r,
            };
            let opening = self.comparison.take().unwrap();
            self.source.navigation(c);
            if self.source.gitlab {
                if let Err(error) = &result {
                    c.notice = match error {
                        Failure::Mismatch => {
                            "GitLab identity or revision changed / refresh the inbox"
                        }
                        Failure::Denied => {
                            "Check project and fork access / hosted diff unavailable"
                        }
                        _ => self.source.advice(*error),
                    }
                    .into();
                    return true;
                }
                c.explorer = crate::explore::Explorer::default();
                c.explorer.gitlab = true;
            }
            app.state.review = Some(opening.view);
            if app.changes[index]
                .inbox_row
                .as_ref()
                .is_some_and(|r| r.folded)
            {
                let fresh = self.source.rows(&self.pulls, &self.decisions);
                if let Some(new_index) = fresh.iter().position(|r| r.id == opening.pull.id) {
                    app.changes = fresh;
                    index = new_index;
                }
            }
            self.enter(opening.pull, c);
            match result {
                Ok(Loaded {
                    diff,
                    files,
                    validation,
                }) => {
                    self.validation = validation;
                    let row = &mut app.changes[index];
                    c.notice = format!("{} / {}", diff.coverage(), diff.pins.label());
                    row.files = files;
                    if let Some(access) = c.explorer.access.clone() {
                        let pins = diff.pins.clone();
                        let prefetch = access.policy.strategy
                            == rednib_infra::strategy::Strategy::Prefetch
                            && self.pulls.iter().find(|p| p.id == row.id).is_some_and(|p| {
                                access.policy.prefetch.iter().any(|s| match s.as_str() {
                                    "direct" => p.direct,
                                    "team" => p.team,
                                    "active" => p.active,
                                    "pinned" => self.decisions.get(&p.id).is_some_and(|d| d.pinned),
                                    "followed" => {
                                        self.decisions.get(&p.id).is_some_and(|d| d.followed)
                                    }
                                    _ => false,
                                })
                            });
                        thread::spawn(move || {
                            let _ = access.store.remember(&pins);
                            if prefetch {
                                let _ = access.policy.command(
                                    &access.store,
                                    "fetch",
                                    Some(&pins),
                                    &Default::default(),
                                );
                            }
                        });
                    }
                    row.comparison = Some(diff);
                    if let Some(a) = &c.explorer.access
                        && let Some(storage) = &c.storage
                        && let Ok(mut db) = crate::local::journal(storage)
                        && let Ok(Some(id)) = db.unfinished(&a.reviewer(), row)
                        && let Ok(session) = db.claim(id, false)
                    {
                        c.notice = format!("Resumed review {id}");
                        if session.source.comparison.as_ref().map(|d| &d.pins)
                            != row.comparison.as_ref().map(|d| &d.pins)
                            || session.source.target != row.target
                        {
                            c.explorer.pending = Some((row.clone(), a.pull.clone()));
                            c.notice =
                                "Revision changed / Compare new commits or Check new revisions"
                                    .into()
                        }
                        if !db.writable(id) {
                            c.notice.push_str(" / Read-only / Take over local review")
                        }
                        app.state.review = Some(restore_source(row, &session, c));
                        c.diff = session.work.view.options;
                        c.local = crate::local::Local {
                            db: Some(db),
                            active: Some(session),
                            ..Default::default()
                        };
                        c.recover_publication(row);
                    }
                    if let Some(jump) = opening.jump {
                        c.notice = format!(
                            "{} / {}",
                            jump.place(row, app.state.review.as_mut().unwrap()),
                            c.notice
                        );
                    }
                }
                Err(e) => c.notice = format!("Diff unavailable: {} / Back to retry", e.advice()),
            }
            return true;
        }
        if self.schedule(app, c) {
            return true;
        }
        if app.state.review.is_some() {
            return self.consume_refresh(app, c);
        }
        if c.overlay() {
            return false;
        }
        let time = now();
        let mut woke = vec![];
        let mut modified = None;
        for p in &self.pulls {
            if let Some(d) = self.decisions.get(&p.id)
                && d.hidden.is_some()
            {
                let mut next = d.clone();
                if next.wake(p, time) {
                    woke.push((p, format!("{:?}", d.hidden)));
                }
                if next.hidden != d.hidden {
                    modified
                        .get_or_insert_with(|| self.decisions.clone())
                        .insert(p.id, next);
                }
            }
        }
        if let Some(next) = modified {
            if self.cache.update_queue(&self.decisions, &next).is_err() {
                c.notice = "Cannot save wake state".into();
                return false;
            } else {
                self.decisions = next;
                for (p, key) in woke {
                    self.alert(p, Event::Wake, &key, c);
                }
            }
            self.render(app);
            return true;
        }
        self.consume_refresh(app, c)
    }
    fn consume_refresh(&mut self, app: &mut App, c: &mut Controls) -> bool {
        let Some(rx) = &self.pending else {
            return false;
        };
        let result = match rx.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return false,
            Err(_) => Err(Failure::Offline),
            Ok(r) => r,
        };
        self.pending = None;
        let label = self.source.repo.as_deref().unwrap_or("Choose repository");
        c.inbox_read = Some(Err(Failure::Invalid));
        c.workspace = format!(
            "{} / @{} / {label}",
            self.source.workspace, self.source.login
        );
        if let Ok(Page::Repositories(uid, _) | Page::Pulls(uid, _)) = &result {
            match self.cache.bind_identity(*uid) {
                Ok(true) => (),
                Ok(false) => {
                    c.inbox_read = Some(Err(Failure::Mismatch));
                    c.notice = self.source.advice(Failure::Mismatch).into();
                    return true;
                }
                Err(_) => {
                    c.notice = "Cannot save account identity / Retry".into();
                    return true;
                }
            }
        }
        match result {
            Ok(Page::Repositories(uid, repos)) => {
                c.inbox_read = Some(Ok(()));
                self.source.uid = Some(uid);
                let selected = app
                    .state
                    .index(&app.changes)
                    .map(|i| &app.changes[i].project);
                app.state.selected = repos
                    .iter()
                    .find(|r| Some(&r.full_name) == selected)
                    .map(|r| r.id);
                self.repositories = repos;
                c.notice.clear();
                self.render_repositories(app, c, None);
            }
            Ok(Page::Pulls(
                uid,
                Discovery {
                    mut pulls,
                    failures,
                },
            )) => {
                let t = now();
                if self.source.target.is_some() {
                    c.inbox_read = Some(Ok(()));
                    self.source.uid = Some(uid);
                    if app.state.review.is_some() {
                        self.accept_metadata(pulls, app, c);
                        return true;
                    }
                    self.pulls = pulls;
                    self.render(app);
                    if self.follow_on_open && app.state.selected.is_some() {
                        self.action("follow", app, c);
                        self.follow_on_open = false;
                    }
                    if self.source.gitlab {
                        app.state.preview_hidden = false;
                    } else if app.state.selected.is_some() {
                        let _ = app.dispatch(rednib_core::Action::Open);
                        self.after_input(app, c);
                    }
                    return true;
                }
                if let Some((scope, error)) = failures.first() {
                    c.inbox_read = Some(Err(*error));
                    self.retry = t + 60;
                    if failures.iter().any(|(_, e)| *e == Failure::Limited) {
                        self.limited_until = t + 3600;
                    }
                    c.workspace = format!("Incomplete {scope}: {} [r] Retry", error.advice());
                    let fresh: std::collections::HashSet<_> = pulls.iter().map(|p| p.id).collect();
                    pulls.extend(
                        self.pulls
                            .iter()
                            .filter(|p| !fresh.contains(&p.id))
                            .cloned(),
                    );
                } else if self.cache.commit(uid, label, &pulls, t).is_err() {
                    c.workspace = "Save failed. Previous cache retained. [r] Retry".into();
                    return true;
                }
                if failures.is_empty() {
                    c.inbox_read = Some(Ok(()));
                    let previous: std::collections::HashMap<_, _> =
                        self.pulls.iter().map(|p| (p.id, p)).collect();
                    for p in &pulls {
                        for event in alerts::changes(previous.get(&p.id).copied(), p) {
                            self.alert(p, event, &p.updated, c);
                        }
                    }
                    self.updated = Some(t);
                }
                self.source.uid = Some(uid);
                self.accept_metadata(pulls, app, c);
                if app.state.review.is_some() {
                    return true;
                }
                self.render(app);
            }
            Err(e) => {
                c.inbox_read = Some(Err(e));
                if e == Failure::Limited {
                    self.limited_until = now() + 3600;
                }
                if self.source.repo.is_none() {
                    c.notice = format!("Cannot list repositories: {} [r] Retry", e.advice());
                    return true;
                }
                if self.source.target.is_none() {
                    self.retry = now() + 60;
                }
                c.workspace = format!(
                    "{}: {}",
                    if let Some(t) = self.updated {
                        format!("Stale / {label} · cached {} old", Self::cache_age(t))
                    } else {
                        format!("No cache / {label}")
                    },
                    self.source.advice(e)
                );
                return true;
            }
        }
        if app.state.index(&app.changes).is_none() {
            app.state.selected = State::initial(&app.changes).selected;
        }
        true
    }
}

#[test]
fn gitlab_inbox_keeps_cached_rows_separate_from_github() {
    use std::os::unix::fs::PermissionsExt;
    let Some(root) = std::env::var_os("REDNIB_GITLAB_FIXTURE") else {
        let home = tempfile::tempdir().unwrap();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            use std::io::{BufRead, BufReader, Write};
            for mut connection in listener.incoming().flatten() {
                let mut request = String::new();
                BufReader::new(&connection).read_line(&mut request).unwrap();
                if request == "stop\n" {
                    break;
                }
                let body = if request.starts_with("GET /user ") {
                    r#"{"id":7,"login":"sam"}"#
                } else if request.contains("/pulls/12 ") {
                    r#"{"id":31,"number":12,"state":"open","title":"First member","user":{"login":"sam"},"draft":false,"created_at":"","updated_at":"","labels":[],"requested_reviewers":[],"assignees":[],
                    "base":{"ref":"main","sha":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","repo":{"id":1,"full_name":"team/api"}},"head":{"ref":"one","sha":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"}}"#
                } else if request.contains("/stacks/17 ") {
                    r#"{"id":42,"number":17,"open":true,"base":{"ref":"main"},"pull_requests":[
                    {"id":31,"number":12,"state":"open","base":{"ref":"main","sha":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","repo":{"id":1}},"head":{"ref":"one","sha":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb","repo":{"id":1}}},
                    {"id":32,"number":13,"state":"open","base":{"ref":"one","sha":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb","repo":{"id":1}},"head":{"ref":"two","sha":"cccccccccccccccccccccccccccccccccccccccc","repo":{"id":1}}}]}"#
                } else if request.contains("/compare/aaaaaaaa") {
                    r#"{"base_commit":{"sha":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"},"merge_base_commit":{"sha":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"},"files":[{"filename":"vendor/lib.rs","status":"modified","patch":"@@ -1 +1 @@\n-old\n+new"},{"filename":"main.rs","status":"modified","patch":"@@ -1 +1 @@\n-old\n+new"}]}"#
                } else if request.contains("/compare/bbbbbbbb") && request.contains("...cccccccc") {
                    r#"{"base_commit":{"sha":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"},"merge_base_commit":{"sha":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"},"files":[]}"#
                } else if request.contains("/git/trees/aaaaaaaa") {
                    "{}"
                } else if request.contains("/git/trees/ffffffff") {
                    r#"{"truncated":false,"tree":[{"mode":"100644","path":"wrong-size","size":2,"sha":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}]}"#
                } else if request.contains("/git/trees/") {
                    r#"{"truncated":true,"tree":[{"mode":"100644","path":"sample","size":3,"sha":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}]}"#
                } else if request.contains("/git/blobs/") {
                    "abc"
                } else {
                    r#"{"base_commit":{"sha":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"},"merge_base_commit":{"sha":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"},"files":[{"filename":"vendor/lib.rs","status":"modified","patch":"@@ -1 +1 @@\n-old\n+new"}]}"#
                };
                let _ = write!(
                    connection,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });
        let mut child = std::process::Command::new(std::env::current_exe().unwrap());
        child
            .env_clear()
            .env("HOME", home.path())
            .env("PATH", home.path())
            .env("REDNIB_GITLAB_FIXTURE", home.path())
            .env("REDNIB_TEST_PORT", port.to_string())
            .envs(std::env::vars_os().filter(|(k, _)| k == "LLVM_PROFILE_FILE"));
        let status = child
            .args([
                "--exact",
                "live::gitlab_inbox_keeps_cached_rows_separate_from_github",
            ])
            .status()
            .unwrap();
        std::io::Write::write_all(
            &mut std::net::TcpStream::connect(("127.0.0.1", port)).unwrap(),
            b"stop\n",
        )
        .unwrap();
        server.join().unwrap();
        assert!(status.success());
        return;
    };
    let root = std::path::PathBuf::from(root);
    let fake = root.join("glab");
    let config = root.join("config.toml");
    std::fs::write(
        &config,
        "[workspace]\ngitlab='sam'\ngitlab_project='team/api'",
    )
    .unwrap();
    std::fs::write(&fake,r#"#!/bin/sh
/bin/cat >/dev/null
echo '{"data":{"currentUser":{"id":"gid://gitlab/User/7","username":"sam"},"project":{"id":"gid://gitlab/Project/8","fullPath":"team/api","mergeRequests":{"pageInfo":{"hasNextPage":false},"nodes":[{"id":"gid://gitlab/MergeRequest/31","iid":"12","state":"opened","title":"Fix input","draft":true,"createdAt":"2026-01-01T00:00:00Z","updatedAt":"2026-01-01T00:00:00Z","sourceBranch":"fix","targetBranch":"main","reviewers":{"nodes":[]},"assignees":{"nodes":[]},"userPermissions":{"canApprove":false,"createNote":true}}]}}}}'
"#).unwrap();
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o700)).unwrap();
    let mut c = Controls::default();
    c.config = Some(config);
    c.reload();
    let mut app = App::load(&rednib_infra::Demo);
    let wait = |live: &mut Live, app: &mut App, c: &mut Controls| {
        let start = std::time::Instant::now();
        while !live.consume_refresh(app, c) {
            assert!(start.elapsed() < std::time::Duration::from_secs(3));
            std::thread::yield_now();
        }
    };
    let args = vec!["--gitlab".to_owned(), "sam".into(), "team/api".into()];
    assert!(Live::start(&mut app, &mut c, args[..2].to_vec()).is_err());
    let mut live = Live::start(&mut app, &mut c, vec![]).unwrap().unwrap();
    assert!(live.refresh_status().unwrap().contains("merge requests"));
    wait(&mut live, &mut app, &mut c);
    assert!(
        c.gitlab && c.workspace.contains("GitLab"),
        "{}",
        c.workspace
    );
    assert_eq!(app.changes.len(), 1);
    assert_eq!(app.changes[0].number, Some(12));
    assert_eq!(app.changes[0].excerpt, "fix -> main / head unknown");
    assert!(
        Event::Direct
            .message(Detail::Full, "default", &live.pulls[0])
            .contains("!12")
    );
    live.after_input(&mut app, &mut c);
    let mut missing = live.pulls[0].clone();
    missing.gitlab = Some(Default::default());
    let mut mentioned = missing.clone();
    mentioned.attention = Some("mention".into());
    mentioned.discussions = Some(0);
    mentioned.conflicts = Some(false);
    assert!(
        live.source.rows(&[mentioned], &live.decisions)[0]
            .inbox_row
            .as_ref()
            .unwrap()
            .details
            .contains("Conflicts: no / Discussions: 0 / Mentioned")
    );
    assert!(
        live.source.rows(&[missing], &live.decisions)[0]
            .inbox_row
            .as_ref()
            .unwrap()
            .details
            .contains("Approve: unknown\nConflicts: unknown / Discussions: unknown")
    );
    for (uid, expected) in [
        (8, "account or project changed"),
        (u64::MAX, "Cannot save account"),
    ] {
        let (tx, rx) = mpsc::channel();
        tx.send(Ok(Page::Pulls(uid, Default::default()))).unwrap();
        live.pending = Some(rx);
        wait(&mut live, &mut app, &mut c);
        assert!(c.notice.contains(expected));
        assert_eq!(app.changes[0].id, 31);
    }
    assert!(
        app.changes[0]
            .inbox_row
            .as_ref()
            .unwrap()
            .details
            .contains("Comment: yes / Approve: no")
    );
    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(120, 36)).unwrap();
    terminal
        .draw(|f| crate::ui::draw(f, &app, &mut c, &mut crate::mouse::Hits::default()))
        .unwrap();
    let text = terminal
        .backend()
        .buffer()
        .content
        .iter()
        .map(|c| c.symbol())
        .collect::<String>();
    assert!(text.contains("MR") && text.contains("!12") && text.contains("Fix input"));
    let _ = app.dispatch(rednib_core::Action::Open);
    live.after_input(&mut app, &mut c);
    assert!(app.state.review.is_none() && c.notice.contains("preview"));
    let original = std::fs::read_to_string(&fake).unwrap();
    c.storage = Some("default".into());
    let pull = &mut live.pulls[0];
    pull.base_revision = "a".repeat(40);
    pull.target_revision = "b".repeat(40);
    pull.revision = "c".repeat(40);
    let page=r#"{"data":{"currentUser":{"id":"gid://gitlab/User/7","username":"sam"},"project":{"id":"gid://gitlab/Project/8","fullPath":"team/api","mergeRequest":{
        "id":"gid://gitlab/MergeRequest/31","iid":"12","targetBranch":"main","diffRefs":{"baseSha":"BASE","startSha":"START","headSha":"HEAD"},
        "diffsOverflow":false,"diffs":{"pageInfo":{"hasNextPage":false},"nodes":[{"oldPath":"lib.rs","newPath":"lib.rs","diff":"@@ -1 +1 @@\n-old\n+new","renamedFile":"false","newFile":"false","deletedFile":"false","tooLarge":"false","collapsed":"false"}]}
    }}}}"#.replace("BASE",&pull.base_revision).replace("START",&pull.target_revision).replace("HEAD",&pull.revision);
    for (response,expected) in [(page.to_string().replace(&"c".repeat(40),&"d".repeat(40)),"revision changed"),(r#"{"data":{"currentUser":{"id":"gid://gitlab/User/7","username":"sam"},"project":null}}"#.into(),"fork access"),("{}".into(),"Incomplete"),(page.to_string(),"Hosted diff")]{
        std::fs::write(&fake,format!("#!/bin/sh\n/bin/cat > \"$HOME/request\"\nprintf '%s\\n' '{response}'\n")).unwrap();
        let _=app.dispatch(rednib_core::Action::Open);
        live.after_input(&mut app,&mut c);
        assert!(live.comparison.is_some()&&app.state.review.is_none());
        live.after_input(&mut app,&mut c);
        assert!(live.comparison.is_some());
        let start=std::time::Instant::now();
        while live.comparison.is_some(){
            live.poll(&mut app,&mut c);
            assert!(start.elapsed().as_secs()<4);
            std::thread::yield_now();
        }
        assert!(c.notice.contains(expected),"{}",c.notice);
        assert_eq!(app.state.review.is_some(),expected=="Hosted diff");
    }
    assert!(
        std::fs::read_to_string(root.join("request"))
            .unwrap()
            .contains("RedNibDiff")
    );
    let access = c.explorer.access.as_ref().unwrap();
    assert_eq!(access.reviewer(), "gitlab:7");
    assert!(access.publication_client().is_err());
    assert_eq!(app.changes[0].files[0].path, "lib.rs");
    let number = app.changes[0].number.take();
    terminal
        .draw(|f| crate::ui::draw(f, &app, &mut c, &mut crate::mouse::Hits::default()))
        .unwrap();
    assert!(
        terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|v| v.symbol())
            .collect::<String>()
            .contains("team/api")
    );
    app.changes[0].number = number;
    let mut github = crate::explore::Explorer::default();
    assert!(
        github
            .action(
                &mut app.changes[0],
                app.state.review.as_mut().unwrap(),
                "link"
            )
            .unwrap()
            .starts_with("https://github.com/team/api/blob/")
    );
    terminal
        .draw(|f| crate::ui::draw(f, &app, &mut c, &mut crate::mouse::Hits::default()))
        .unwrap();
    assert!(
        terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|v| v.symbol())
            .collect::<String>()
            .contains("!12")
    );
    assert!(
        c.explorer
            .action(
                &mut app.changes[0],
                app.state.review.as_mut().unwrap(),
                "link"
            )
            .unwrap()
            .starts_with("https://gitlab.com/team/api/-/blob/")
    );
    check_gitlab_threads(&c, &mut app, &fake, &original, &page);
    check_gitlab_updates(&mut c, &mut app, &fake, &original, &page);
    for opener in [root.join("open"), root.join("xdg-open")] {
        std::fs::write(&opener, "#!/bin/sh\nprintf %s \"$1\" > \"$HOME/opened\"\n").unwrap();
        std::fs::set_permissions(&opener, std::fs::Permissions::from_mode(0o700)).unwrap();
    }
    let mut finished = Controls::default();
    finished.local.active = Some(rednib_core::session::Session {
        id: 1,
        version: 1,
        source: app.changes[0].clone(),
        work: Default::default(),
    });
    finished.board.completed = Some((rednib_core::publication::Verdict::Comment, 1));
    finished.board.after = crate::board::After::Host;
    let mut isolated = App::load(&rednib_infra::Demo);
    let opened = live.opened;
    live.published(&mut isolated, &mut finished);
    live.opened = opened;
    let start = std::time::Instant::now();
    while std::fs::read_to_string(root.join("opened")).unwrap_or_default()
        != "https://gitlab.com/team/api/-/merge_requests/12"
    {
        assert!(start.elapsed().as_secs() < 3);
        std::thread::yield_now();
    }
    let mut moved = live.pulls.clone();
    moved[0].target_revision = "d".repeat(40);
    live.accept_metadata(moved, &app, &mut c);
    live.after_input(&mut app, &mut c);
    assert!(app.state.review.is_some() && c.workspace.contains("Review changes"));
    assert_eq!(
        app.changes[0].comparison.as_ref().unwrap().pins.target.id(),
        "b".repeat(40)
    );
    app.state.review = None;
    live.after_input(&mut app, &mut c);
    std::fs::write(&fake, original).unwrap();
    for failure in [
        Failure::MissingTool,
        Failure::Credentials,
        Failure::Mismatch,
        Failure::Rejected,
        Failure::Denied,
        Failure::Limited,
        Failure::Invalid,
        Failure::Offline,
    ] {
        assert!(!live.source.advice(failure).contains("GitHub"));
    }
    live.source.config.gitlab_token_env = Some("TOKEN".into());
    live.source.login = "different".into();
    assert!(matches!(live.source.read(vec![]), Err(Failure::Mismatch)));
    let dir = settings::location("XDG_STATE_HOME", ".local/state")
        .unwrap()
        .join("default");
    assert!(
        Cache::open(&dir, "sam")
            .unwrap()
            .load("team/api")
            .unwrap()
            .is_none()
    );
    drop(live);
    let link = "https://gitlab.com/team/api/-/merge_requests/12";
    for invalid in [
        vec!["open", "bad"],
        vec!["open", link, "--github", "sam"],
        vec!["open", "https://github.com/team/api/pull/12"],
    ] {
        assert!(
            Live::start(
                &mut app,
                &mut c,
                invalid.into_iter().map(String::from).collect()
            )
            .is_err()
        );
    }
    for verb in ["open", "follow"] {
        let mut launch = vec![verb.into(), link.into()];
        if verb == "follow" {
            launch.extend(["--gitlab".into(), "sam".into()]);
        }
        let mut linked = Live::start(&mut app, &mut c, launch).unwrap().unwrap();
        wait(&mut linked, &mut app, &mut c);
        assert_eq!(c.inbox_label, "Linked merge request");
        assert!(!app.state.preview_hidden && app.state.review.is_none());
        assert_eq!(app.changes[0].number, Some(12));
        assert_eq!(
            linked.decisions.get(&31).is_some_and(|d| d.followed),
            verb == "follow"
        );
        assert_eq!(c.inbox_back, Some("repository"));
        linked.action("repository", &mut app, &mut c);
        assert_eq!(c.inbox_label, "Merge requests");
        wait(&mut linked, &mut app, &mut c);
    }
    std::fs::write(c.config.as_ref().unwrap(),"[workspace]\ngitlab='sam'\ngitlab_groups=['team']\ngitlab_projects=['Team/API']\ngitlab_exclude=['team/skip']").unwrap();
    c.reload();
    let script=std::fs::read_to_string(&fake).unwrap().replace("/bin/cat >/dev/null",r#"body=$(/bin/cat)
printf '%s\n' "$body" >> "$HOME/queries"
case "$body" in
*RedNibGroup*)
echo '{"data":{"currentUser":{"id":"gid://gitlab/User/7","username":"sam"},"group":{"id":"gid://gitlab/Group/9","fullPath":"team","projects":{"pageInfo":{"hasNextPage":false},"nodes":[{"id":"gid://gitlab/Project/8","fullPath":"team/api","archived":false},{"id":"gid://gitlab/Project/10","fullPath":"team/skip","archived":false}]}}}}'
exit 0;;
esac"#);
    std::fs::write(&fake, &script).unwrap();
    let mut monitor = Live::start(&mut app, &mut c, vec![]).unwrap().unwrap();
    wait(&mut monitor, &mut app, &mut c);
    assert_eq!(app.changes.len(), 1);
    assert_eq!(monitor.source.repo.as_deref(), Some("monitored"));
    let queries = std::fs::read_to_string(root.join("queries")).unwrap();
    assert_eq!(queries.lines().count(), 2);
    assert!(queries.contains("includeSubgroups: true") && !queries.contains("team/skip"));
    let mut source = monitor.source.clone();
    {
        use rednib_core::{
            inbox::{Mode, Stage},
            queue::Until,
        };
        let mut monitored = source.clone();
        monitored
            .config
            .discovery
            .modes
            .insert(Mode::Team, Stage::Both);
        let mut p = monitor.pulls[0].clone();
        p.team = true;
        p.direct = false;
        p.active = false;
        p.attention = None;
        let mut decisions = Decisions::new();
        let rows = monitored.rows(std::slice::from_ref(&p), &decisions);
        let meta = rows[0].inbox_row.as_ref().unwrap();
        assert!(meta.show_repo && meta.details.contains("Team request"));
        assert_eq!(meta.reason, "Team review requested");
        monitored.hidden = true;
        decisions.entry(p.id).or_default().hidden = Some(Until::Commit("b".repeat(40)));
        let rows = monitored.rows(&[p], &decisions);
        assert_eq!(rows[0].inbox_row.as_ref().unwrap().reason, "Hidden");
    }
    source.config.gitlab_dependencies = true;
    assert!(source.read(vec![]).is_ok());
    let mut two = vec![monitor.pulls[0].clone(); 2];
    rednib_infra::gitlab::dependencies(&mut two, None, &source.cancelled);
    assert!(two.iter().all(|p| p.dependency.is_none()));
    source.config.gitlab_groups.clear();
    source.follows = vec![("team/api".into(), 12), ("team/skip".into(), 13)];
    let mut old = monitor.pulls[0].clone();
    old.number = 13;
    old.id = 32;
    old.outcome = Some("merged".into());
    source.section = Section::History;
    assert!(
        matches!(source.read(vec![old.clone(),monitor.pulls[0].clone()]),Ok(Page::Pulls(_,history)) if source.rows(&history.pulls,&monitor.decisions)[0].number==Some(13))
    );
    old.outcome = None;
    assert!(matches!(source.read(vec![old]), Err(Failure::Invalid)));
    source.config.gitlab_projects.clear();
    assert!(source.read(vec![]).is_ok());
    let empty=script.replace("Project/8","Project/11").replacen("Project/11","Project/8",1).replace("esac",r#"*'"iids":null'*) echo '{"data":{"currentUser":{"id":"gid://gitlab/User/7","username":"sam"},"project":{"id":"gid://gitlab/Project/8","fullPath":"team/api","mergeRequests":{"pageInfo":{"hasNextPage":false},"nodes":[]}}}}'; exit 0;;
esac"#);
    std::fs::write(&fake, empty).unwrap();
    source.config.gitlab_groups.push("team".into());
    assert!(matches!(source.read(vec![]), Err(Failure::Mismatch)));
    for bad in [
        script
            .replace("Project/8", "Project/11")
            .replacen("Project/11", "Project/8", 1),
        script.replace("team/skip", "Team/API"),
    ] {
        std::fs::write(&fake, bad).unwrap();
        assert!(matches!(
            monitor.source.read(vec![]),
            Err(Failure::Mismatch)
        ));
    }
    drop(monitor);
    std::fs::write(
        &fake,
        "#!/bin/sh\n/bin/cat >/dev/null\necho private-429 >&2\nexit 1\n",
    )
    .unwrap();
    let mut cached = Live::start(&mut app, &mut c, args).unwrap().unwrap();
    assert_eq!(app.changes[0].id, 31);
    assert!(cached.refresh_status().unwrap().contains("cached"));
    wait(&mut cached, &mut app, &mut c);
    assert!(c.workspace.contains("Stale / team/api") && !c.workspace.contains("private"));
    assert_eq!(c.inbox_read, Some(Err(Failure::Limited)));
    assert!(Live::cache_age(now() - 7200).ends_with('h'));
    assert_eq!(app.changes[0].id, 31);
    assert!(cached.limited_until > now());
    let mut linked = cached.source.clone();
    linked.target = Some(12);
    assert!(matches!(linked.read(vec![]), Err(Failure::Limited)));
    cached.retry(&mut c);
    assert!(cached.pending.is_none() && c.notice.contains("Backoff"));
    let closed=script.replace("\"state\":\"opened\"","\"state\":\"merged\"").replace("esac",r#"*'"iids":null'*) echo '{"data":{"currentUser":{"id":"gid://gitlab/User/7","username":"sam"},"project":{"id":"gid://gitlab/Project/8","fullPath":"team/api","mergeRequests":{"pageInfo":{"hasNextPage":false},"nodes":[]}}}}'; exit 0;;
esac"#);
    std::fs::write(&fake, closed.replace("MergeRequest/31", "MergeRequest/39")).unwrap();
    assert!(matches!(
        cached.source.read(cached.pulls.clone()),
        Err(Failure::Mismatch)
    ));
    std::fs::write(&fake, closed).unwrap();
    cached.limited_until = 0;
    cached.retry = 0;
    cached.retry(&mut c);
    wait(&mut cached, &mut app, &mut c);
    assert!(app.changes.is_empty());
    assert_eq!(c.inbox_read, Some(Ok(())));
    cached.source.section = Section::History;
    cached.render(&mut app);
    assert_eq!(app.changes[0].number, Some(12));
    assert!(
        app.changes[0]
            .inbox_row
            .as_ref()
            .unwrap()
            .badges
            .contains("merged")
    );
    drop(cached);
    let mut github = Live::start(
        &mut app,
        &mut c,
        vec!["--github".into(), "sam".into(), "team/api".into()],
    )
    .unwrap()
    .unwrap();
    assert!(!c.gitlab && app.changes.is_empty());
    assert!(github.refresh_status().unwrap().contains("pull requests"));
    assert!(github.source.advice(Failure::Offline).contains("GitHub"));
    let (tx, rx) = mpsc::channel();
    let pull = Pull {
        id: 31,
        number: 12,
        repo: "team/api".into(),
        title: "GitHub only".into(),
        revision: "a".repeat(40),
        ..Default::default()
    };
    tx.send(Ok(Page::Pulls(
        7,
        Discovery {
            pulls: vec![pull],
            ..Default::default()
        },
    )))
    .unwrap();
    github.pending = Some(rx);
    wait(&mut github, &mut app, &mut c);
    assert_eq!(app.changes[0].title, "GitHub only");
    github.pulls[0].target_revision = "b".repeat(40);
    github.action("prepare agent inbox", &mut app, &mut c);
    assert!(!c.findings.open);
    c.findings.installed = true;
    github.source.uid = Some(9);
    github.action("prepare agent inbox", &mut app, &mut c);
    let start = std::time::Instant::now();
    while !c.poll_findings(&app) {
        assert!(start.elapsed().as_secs() < 4);
        std::thread::yield_now();
    }
    assert_eq!(c.findings.eligible(), 0);
    c.findings_key(&app, crossterm::event::KeyCode::Esc);
    c.findings.installed = false;
    github.source.uid = Some(7);
    let mut other = github.source.clone();
    other.uid = Some(9);
    let request = ComparisonRequest::start(&other, github.pulls[0].clone());
    assert!(matches!(
        request
            .result
            .recv_timeout(std::time::Duration::from_secs(4)),
        Ok(Err(Failure::Mismatch))
    ));
    let _ = app.dispatch(rednib_core::Action::Open);
    github.after_input(&mut app, &mut c);
    let start = std::time::Instant::now();
    while github.comparison.is_some() {
        github.poll(&mut app, &mut c);
        assert!(start.elapsed().as_secs() < 4);
        std::thread::yield_now();
    }
    assert!(app.changes[0].comparison.is_some(), "{}", c.notice);
    assert!(app.changes[0].files[0].lines.is_empty());
    let access = c.explorer.access.as_ref().unwrap();
    assert_eq!(access.reviewer(), "github:7");
    let cached = ComparisonRequest::start(&github.source, access.pull.clone());
    let loaded = cached
        .result
        .recv_timeout(std::time::Duration::from_secs(3))
        .unwrap()
        .unwrap();
    assert!(
        matches!(loaded.validation, Some(Validation::Checking(check)) if check.recv_timeout(std::time::Duration::from_secs(3)).unwrap().is_err())
    );
    let other = "f".repeat(40).try_into().unwrap();
    assert!(
        access
            .source(&other, "absent", Default::default(), 4)
            .unwrap_err()
            .contains("absent")
    );
    assert!(
        access
            .source(&other, "wrong-size", Default::default(), 4)
            .is_err()
    );
    let rev = &loaded.diff.pins.target;
    assert!(
        access
            .source(rev, "absent", Default::default(), 4)
            .unwrap_err()
            .contains("Partial tree")
    );
    assert!(
        access
            .source(rev, "sample", Default::default(), 2)
            .unwrap_err()
            .contains("Large blob")
    );
    assert_eq!(
        access.source(rev, "sample", Default::default(), 3).unwrap(),
        b"abc"
    );
    assert!(access.discussions(Default::default()).is_err());
    assert!(access.connect(Default::default()).is_ok());
    let comparison = app.changes[0].comparison.clone().unwrap();
    assert!(
        access
            .source(&comparison.pins.head, "file", Default::default(), 40)
            .is_err()
    );
    assert!(
        access
            .prepare(
                comparison,
                vec!["changed".into(), "--confirm".into()],
                Default::default()
            )
            .is_err()
    );
    c.explorer
        .action(
            &mut app.changes[0],
            app.state.review.as_mut().unwrap(),
            "revisions",
        )
        .unwrap();
    let started = std::time::Instant::now();
    while c.explorer.poll(&mut app).is_none() {
        assert!(started.elapsed().as_secs() < 4);
        std::thread::yield_now();
    }
    assert!(app.changes[0].excerpt.ends_with(&"a".repeat(40)));
    check_combined(&mut github, &mut app, &mut c);
    drop(github);
    let args = [
        "open",
        "https://github.com/team/api/pull/12",
        "--github",
        "sam",
    ];
    let mut linked = Live::start(
        &mut app,
        &mut c,
        args.into_iter().map(String::from).collect(),
    )
    .unwrap()
    .unwrap();
    assert_eq!(c.inbox_label, "Linked pull request");
    let (tx, rx) = mpsc::channel();
    tx.send(Ok(Page::Pulls(7, Discovery::default()))).unwrap();
    linked.pending = Some(rx);
    wait(&mut linked, &mut app, &mut c);
    assert!(app.state.review.is_none() && app.changes.is_empty());
    assert_eq!(
        Cache::open(&dir, "gitlab:sam")
            .unwrap()
            .load("team/api")
            .unwrap()
            .unwrap()
            .pulls[0]
            .title,
        "Fix input"
    );
}

#[cfg(test)]
fn check_gitlab_threads(
    source: &Controls,
    app: &mut App,
    fake: &std::path::Path,
    original: &str,
    page: &str,
) {
    let mut c = Controls::default();
    c.gitlab = true;
    c.storage = Some("discussions".into());
    c.explorer.access = source.explorer.access.clone();
    c.explorer.access.as_mut().unwrap().store = rednib_infra::repository::Store::gitlab(
        fake.parent().unwrap(),
        "discussions",
        "sam",
        "team/api",
    )
    .unwrap();
    let change = app.changes[0].clone();
    let view = app.state.review.clone().unwrap();
    let mut missing = change.clone();
    missing.comparison = None;
    assert!(
        c.board_action(&mut missing, &mut view.clone(), "threads")
            .unwrap()
            .is_err()
    );
    let script=original.replace("/bin/cat >/dev/null",r#"case "$4" in
graphql) /bin/cat >/dev/null ;;
projects/8/merge_requests/12/approvals) echo '{"id":31,"iid":12,"project_id":8,"approvals_left":2,"approved_by":[]}'; exit 0 ;;
--paginate)
case "$5" in
projects/8/merge_requests/12/discussions*) echo '[{"id":"thread","individual_note":false,"notes":[{"id":1,"noteable_type":"MergeRequest","noteable_id":31,"body":"Why?","author":{"id":2,"username":"author"},"created_at":"today","updated_at":"today","system":false,"resolvable":true,"resolved":false}]}]' ;;
projects/8/merge_requests/12/draft_notes*) echo '[{"id":3,"merge_request_id":31,"author_id":7,"note":"private feedback"}]' ;;
*) exit 1 ;;
esac
exit 0 ;;
*) exit 1 ;;
esac"#).replace("\"draft\":true",&format!(r#""draft":true,"diffHeadSha":"{}","diffRefs":{{"baseSha":"{}","startSha":"{}","headSha":"{}"}}"#,"c".repeat(40),"a".repeat(40),"b".repeat(40),"c".repeat(40)));
    let refresh = |c: &mut Controls, action: &str, script: &str| {
        std::fs::write(fake, script).unwrap();
        c.board_action(&mut change.clone(), &mut view.clone(), action)
            .unwrap()
            .unwrap();
        if action == "threads" {
            assert_eq!(c.board_text(""), "Reading discussions");
        }
        let start = std::time::Instant::now();
        while !c.board_poll() {
            assert!(start.elapsed().as_secs() < 4);
            std::thread::yield_now()
        }
    };
    refresh(&mut c, "threads", &script);
    assert!(c.board.fresh, "{}", c.notice);
    assert!(c.board_text("").contains("Private GitLab drafts"));
    c.explorer
        .access
        .as_ref()
        .unwrap()
        .prepare(
            change.comparison.clone().unwrap(),
            vec!["threads".into()],
            Default::default(),
        )
        .unwrap();
    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(120, 36)).unwrap();
    terminal
        .draw(|f| crate::ui::draw(f, app, &mut c, &mut crate::mouse::Hits::default()))
        .unwrap();
    assert!(
        terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>()
            .contains("GitLab /")
    );
    let action = |c: &mut Controls, name| {
        c.board_action(&mut change.clone(), &mut view.clone(), name)
            .unwrap()
    };
    assert!(action(&mut c, "import 1").unwrap().contains("excluded"));
    assert!(action(&mut c, "import 1").is_err());
    action(&mut c, "reply").unwrap();
    c.local.editor.as_mut().unwrap().insert("local response");
    refresh(&mut c, "threads", &script.replace("Why?", "Updated"));
    assert!(c.board_text("").contains("Updated"));
    assert_eq!(c.local.editor.take().unwrap().item.text, "local response");
    let session = c.local.active.as_ref().unwrap();
    let restored = crate::local::journal("discussions")
        .unwrap()
        .load(session.id)
        .unwrap();
    assert_eq!(restored.work.discussion, c.board.data);
    assert_eq!(restored.work.items.len(), 1);
    refresh(&mut c, "preview", &script);
    let preview = c.board_text("");
    assert!(preview.contains("Approvals remaining  2"), "{preview}");
    assert!(preview.contains("1 untouched") && !preview.contains("private feedback"));
    c.gitlab = false;
    assert!(!c.board_text("").is_empty());
    c.gitlab = true;
    refresh(
        &mut c,
        "threads",
        &script.replace("discussions*) echo", "discussions*) exit 1; echo"),
    );
    assert!(!c.board.fresh && c.notice.contains("GitLab access"));
    refresh(
        &mut c,
        "threads",
        &script.replace(&"c".repeat(40), &"d".repeat(40)),
    );
    assert!(!c.board.fresh);
    assert!(action(&mut c, "import 2").is_err());
    assert!(action(&mut c, "thread 1").is_err());
    let threads = &mut c.board.data.as_mut().unwrap().threads;
    for id in ["one", "two"] {
        threads.push(rednib_core::discussion::Thread {
            id: id.into(),
            path: "lib.rs".into(),
            line: Some(1),
            diff_side: "LEFT".into(),
            ..Default::default()
        });
    }
    let mut cursor = view.clone();
    {
        use crossterm::event::KeyCode::*;
        c.board.data.as_mut().unwrap().threads[2].viewer_can_reply = true;
        c.board.data.as_mut().unwrap().threads[2]
            .messages
            .push(rednib_core::discussion::Message {
                body: "Second question".into(),
                id: "second-id".into(),
                ..Default::default()
            });
        c.board_key(Down);
        c.board_key(Down);
        c.board_key(Up);
        c.board_key(Down);
        assert_eq!(c.board.current(), Some(2));
        for (key, name) in [(Enter, "thread"), (Char('r'), "reply")] {
            c.board_key(key);
            assert_eq!(c.submitted.take().as_deref(), Some(name));
            action(&mut c, name).unwrap();
            assert!(c.board.anchor_open());
            terminal
                .draw(|f| crate::ui::draw(f, app, &mut c, &mut crate::mouse::Hits::default()))
                .unwrap();
        }
        assert_eq!(
            c.local.editor.take().unwrap().item.link,
            Some(rednib_core::discussion::Link::Reply("two".into()))
        );
        c.board_key(Char('i'));
        assert!(c.board_text("").contains("second-id"));
        c.board_key(Esc);
        c.board_key(Esc);
        assert!(!c.board.anchor_open() && c.board.current() == Some(2));
        action(&mut c, "conversation-details").unwrap();
        c.board_key(PageDown);
        c.board_key(Esc);
    }
    for n in [2, 3] {
        let notice = c
            .board_action(&mut change.clone(), &mut cursor, &format!("thread {n}"))
            .unwrap()
            .unwrap();
        assert!(notice.starts_with(&format!("Thread {n}")));
        assert_eq!(cursor.side, rednib_core::source::Side::Before);
        assert_eq!(change.files[cursor.open].lines[cursor.line].text, "old");
    }
    c.board.data.as_mut().unwrap().threads[1].diff_side = "RIGHT".into();
    assert!(action(&mut c, "thread 2").is_ok());
    c.board.data.as_mut().unwrap().threads[1].is_outdated = true;
    assert!(action(&mut c, "thread 2").is_err());
    assert!(action(&mut c, "thread 0").is_err());
    let post=script.replace("graphql) /bin/cat >/dev/null ;;",&format!(r#"graphql) case "$(/bin/cat)" in *RedNibDiff*) printf '%s\n' '{page}'; exit 0;; esac ;;
--method)
    [ "$5 $6 $7 $8" = "POST --input - projects/8/merge_requests/12/notes" ] || exit 1
    /bin/cat >> "$HOME/submitted"
    echo '{{"id":22,"author":{{"id":7}},"noteable_type":"MergeRequest","noteable_id":31,"body":"Reviewed"}}'
    exit 0 ;;"#));
    refresh(&mut c, "preview", &post);
    action(&mut c, "summary Reviewed").unwrap();
    action(&mut c, "comment-only").unwrap();
    let submission = fake.parent().unwrap().join("submitted");
    let preview = c.board_text("");
    assert!(c.gitlab_ready(), "{preview}");
    c.gitlab = false;
    c.board_key(crossterm::event::KeyCode::F(8));
    assert!(!c.sending());
    c.board_text("");
    c.board_key(crossterm::event::KeyCode::F(8));
    assert!(!c.sending());
    c.gitlab = true;
    for changed in [
        post.replace("RedNibDiff", "MissingDiff"),
        post.replace("+new", "+intervening"),
        post.replace("discussions*) echo", "discussions*) exit 1; echo"),
    ] {
        refresh(&mut c, "preview", &post);
        c.board_text("");
        std::fs::write(fake, changed).unwrap();
        c.board_key(crossterm::event::KeyCode::F(8));
        let start = std::time::Instant::now();
        while c.sending() {
            c.board_poll();
            assert!(start.elapsed().as_secs() < 5);
            std::thread::yield_now();
        }
        assert!(
            !submission.exists() && c.board.completed.is_none(),
            "{}",
            c.notice
        );
    }
    refresh(&mut c, "preview", &post);
    terminal
        .draw(|f| crate::ui::draw(f, app, &mut c, &mut crate::mouse::Hits::default()))
        .unwrap();
    assert!(!submission.exists());
    c.board_key(crossterm::event::KeyCode::F(8));
    let start = std::time::Instant::now();
    while c.sending() {
        c.board_poll();
        assert!(start.elapsed().as_secs() < 5);
        std::thread::yield_now();
    }
    assert!(c.board.completed.is_some(), "{}", c.notice);
    assert_eq!(
        std::fs::read_to_string(submission).unwrap(),
        r#"{"body":"Reviewed"}"#
    );
}

#[cfg(test)]
fn check_gitlab_updates(
    c: &mut Controls,
    app: &mut App,
    fake: &std::path::Path,
    original: &str,
    page: &str,
) {
    let access = c.explorer.access.clone().unwrap();
    let pinned = app.changes[0].comparison.clone().unwrap();
    access
        .prepare(pinned.clone(), vec![], Default::default())
        .unwrap();
    let mut saved = Controls::default();
    saved.storage = Some("default".into());
    let changed = vec!["changed".into(), "--confirm".into()];
    std::fs::write(fake, "#!/bin/sh\nexit 1").unwrap();
    let mut added = pinned.clone();
    added.files[0].status = "added".into();
    assert!(
        access
            .prepare(added, changed.clone(), Default::default())
            .is_err()
    );
    assert!(
        access
            .prepare(pinned.clone(), changed.clone(), Default::default())
            .is_err()
    );
    assert!(
        access
            .prepare(
                pinned.clone(),
                vec!["before".into(), "--confirm".into()],
                Default::default()
            )
            .is_err()
    );
    let stopped = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    assert!(
        access
            .prepare(pinned.clone(), changed.clone(), stopped)
            .is_err()
    );
    std::fs::write(fake,r#"#!/bin/sh
body=$(/bin/cat)
printf '%s\n' "$body" >> "$HOME/blobs"
echo '{"data":{"currentUser":{"id":"gid://gitlab/User/7","username":"sam"},"project":{"id":"gid://gitlab/Project/8","fullPath":"team/api","repository":{"blobs":{"nodes":[{"path":"lib.rs","rawSize":"3","rawTextBlob":"abc"}]}}}}}'
"#).unwrap();
    access
        .prepare(pinned.clone(), changed, Default::default())
        .unwrap();
    let bodies = std::fs::read_to_string(fake.with_file_name("blobs")).unwrap();
    assert_eq!(bodies.lines().count(), 2);
    assert!(bodies.contains(pinned.pins.base.id()) && bodies.contains(pinned.pins.head.id()));
    let mut offline = App::load(&rednib_infra::Demo);
    let args = [
        "offline",
        "gitlab:sam",
        "team/api",
        "12",
        pinned.pins.head.id(),
    ]
    .map(String::from);
    crate::explore::reopen(&args, &mut offline, &mut saved).unwrap();
    assert_eq!(offline.changes[0].comparison.as_ref(), Some(&pinned));
    assert!(saved.gitlab && saved.explorer.gitlab);
    assert!(
        saved
            .explorer
            .access
            .as_ref()
            .unwrap()
            .discussions(Default::default())
            .is_err()
    );
    let mut db = crate::local::journal("default").unwrap();
    let id = db
        .start(
            &access.reviewer(),
            &offline.changes[0],
            app.state.review.as_ref().unwrap(),
        )
        .unwrap()
        .id;
    drop(db);
    let mut resumed = Controls::default();
    resumed.storage = Some("default".into());
    resumed.resume(&mut offline, id).unwrap();
    crate::leave_review(&mut resumed, true, true);
    let view = offline.state.review.as_mut().unwrap();
    resumed
        .local_action(&mut offline.changes[0], view, "takeover")
        .unwrap();
    assert!(resumed.gitlab && resumed.explorer.access.is_none());
    assert!(
        resumed
            .explorer
            .action(
                &mut offline.changes[0],
                offline.state.review.as_mut().unwrap(),
                "link"
            )
            .unwrap()
            .starts_with("https://gitlab.com/team/api/-/blob/")
    );
    assert_eq!(
        saved
            .explorer
            .access
            .as_ref()
            .unwrap()
            .source(&pinned.pins.head, "lib.rs", Default::default(), 10)
            .unwrap(),
        b"abc"
    );
    drop(resumed);
    let mut newer = offline.changes[0].clone();
    newer.comparison.as_mut().unwrap().pins.head = "d".repeat(40).try_into().unwrap();
    assert!(
        saved
            .local_action(&mut newer, offline.state.review.as_mut().unwrap(), "start")
            .unwrap_err()
            .contains("Restored earlier")
    );
    assert_eq!(newer.comparison.as_ref(), Some(&pinned));
    crate::leave_review(&mut saved, true, false);
    assert!(saved.explorer.gitlab && saved.explorer.access.is_some());
    crate::leave_review(&mut saved, false, false);
    assert!(!saved.explorer.gitlab && saved.explorer.access.is_none());
    let mut wrong = args.clone();
    wrong[1] = "sam".into();
    assert!(crate::explore::reopen(&wrong, &mut offline, &mut saved).is_err());
    assert!(
        c.explorer
            .action(
                &mut app.changes[0],
                app.state.review.as_mut().unwrap(),
                "delta"
            )
            .is_err()
    );
    let inbox=original.replace("\"targetBranch\":\"main\"",&format!(r#""targetBranch":"main","diffHeadSha":"{}","diffRefs":{{"baseSha":"{}","startSha":"{}","headSha":"{}"}}"#,pinned.pins.head.id(),pinned.pins.base.id(),pinned.pins.target.id(),pinned.pins.head.id()));
    let script = inbox.replace(
        "/bin/cat >/dev/null",
        &format!(
            r#"case "$(/bin/cat)" in
*RedNibDiff*) printf '%s\n' '{page}'; exit 0;;
esac"#
        ),
    );
    let mut run = |script: &str, expected: &str| {
        std::fs::write(fake, script).unwrap();
        c.explorer.pending = None;
        c.explorer
            .action(
                &mut app.changes[0],
                app.state.review.as_mut().unwrap(),
                "revisions",
            )
            .unwrap();
        let start = std::time::Instant::now();
        let note = loop {
            if let Some(note) = c.explorer.poll(app) {
                break note;
            }
            assert!(start.elapsed().as_secs() < 5);
            std::thread::yield_now();
        };
        assert!(note.contains(expected), "{note}");
        assert_eq!(app.changes[0].comparison.as_ref(), Some(&pinned));
    };
    run("#!/bin/sh\nexit 1", "Cannot verify");
    run(
        &script.replace("MergeRequest/31", "MergeRequest/32"),
        "identity changed",
    );
    run(&inbox, "unavailable");
    run(&script, "Current");
    run(&script.replace("\"main\"", "\"release\""), "Retargeted");
    run(
        &script
            .replace(pinned.pins.head.id(), &"d".repeat(40))
            .replace("lib.rs", "vendor/lib.rs"),
        "ancestry unknown",
    );
    assert!(
        c.explorer.pending.as_ref().unwrap().0.files[0]
            .lines
            .is_empty()
    );
    c.explorer.pending = None;
}

fn repository_rows(repos: &[Repo], pins: &std::collections::BTreeSet<u64>) -> Vec<Change> {
    let mut rows: Vec<_> = repos
        .iter()
        .map(|repo| Change {
            id: repo.id,
            project: repo.full_name.clone(),
            pinned: pins.contains(&repo.id),
            title: repo.full_name.clone(),
            status: repo.pushed_at.clone().unwrap_or_default(),
            ..Default::default()
        })
        .collect();
    // Keep the host's order within each owner and within the pinned section.
    rows.sort_by_cached_key(|row| {
        (!row.pinned).then(|| {
            row.project
                .split_once('/')
                .map_or("", |p| p.0)
                .to_ascii_lowercase()
        })
    });
    rows
}

#[test]
fn repository_groups_follow_owners_even_when_the_host_interleaves_them() {
    let repos = ["team/api", "lab/docs", "Team/cli", "lab/ui", "tools/api"]
        .into_iter()
        .enumerate()
        .map(|(i, path)| Repo {
            id: i as u64,
            full_name: path.into(),
            pushed_at: None,
        })
        .collect::<Vec<_>>();
    let grouped = repository_rows(&repos, &[3, 4].into());
    assert_eq!(
        grouped.iter().map(|r| r.id).collect::<Vec<_>>(),
        [3, 4, 1, 0, 2]
    );
}

#[test]
fn repository_pins_follow_ids_and_preserve_listing_order() {
    let home = tempfile::tempdir().unwrap();
    let cache = Cache::open(home.path(), "sam").unwrap();
    let repos = [3, 1, 4, 2].map(|id| Repo {
        id,
        full_name: format!("org/repo{id}"),
        pushed_at: None,
    });
    cache.set_repository_pin(2, true).unwrap();
    cache.set_repository_pin(1, true).unwrap();
    let rows = |cache: &Cache| {
        repository_rows(&repos, &cache.repository_pins().unwrap())
            .into_iter()
            .map(|r| r.id)
            .collect::<Vec<_>>()
    };
    assert_eq!(rows(&cache), [1, 2, 3, 4]);
    assert_eq!(
        rows(&Cache::open(home.path(), "ren").unwrap()),
        [3, 1, 4, 2]
    );
    cache.set_repository_pin(1, false).unwrap();
    assert_eq!(rows(&cache), [2, 3, 1, 4]);
}

#[test]
fn refresh_during_composition_keeps_the_pinned_view() {
    let home = tempfile::tempdir().unwrap();
    let mut cache = Cache::open(home.path(), "sam").unwrap();
    cache.coordinate("org/ui", now()).unwrap();
    let mut app = App::load(&rednib_infra::Demo);
    let _ = app.dispatch(rednib_core::Action::Open);
    let before = app.changes.clone();
    let old = Pull {
        id: app.state.selected.unwrap(),
        revision: "a".repeat(40),
        repo: "org/ui".into(),
        ..Default::default()
    };
    let source = Source {
        gitlab: false,
        reads: Default::default(),
        cancelled: Default::default(),
        section: Section::Inbox,
        target: None,
        follows: vec![],
        views: Default::default(),
        hidden: false,
        marks: Default::default(),
        config: Default::default(),
        credential: Default::default(),
        workspace: "one".into(),
        uid: Some(7),
        login: "sam".into(),
        repo: Some(old.repo.clone()),
    };
    let mut live = Live {
        previewed: None,
        comparison: None,
        validation: None,
        selections: Default::default(),
        repositories: vec![],
        repository_pins: Default::default(),
        next: i64::MAX,
        heartbeat: i64::MAX,
        version: -1,
        observe: std::time::Instant::now(),
        retry: 0,
        limited_until: 0,
        follow_on_open: false,
        decisions: Default::default(),
        opened: Some(old.id),
        cache,
        updated: None,
        source,
        pending: None,
        pulls: vec![old.clone()],
    };
    let mut c = Controls::default();
    let _ = c.invoke(&mut app, crate::controls::Command::Palette);
    c.notice = "working".into();
    for revision in ["b", "c"] {
        live.version = -1;
        live.observe = std::time::Instant::now() - std::time::Duration::from_secs(1);
        let (tx, rx) = mpsc::channel();
        live.pending = Some(rx);
        let fresh = Pull {
            revision: revision.repeat(40),
            ..old.clone()
        };
        tx.send(Ok(Page::Pulls(
            7,
            Discovery {
                pulls: vec![fresh.clone()],
                ..Default::default()
            },
        )))
        .unwrap();
        assert!(live.poll(&mut app, &mut c));
        assert!(live.pending.is_some());
        assert_eq!(live.version, live.cache.version().unwrap());
        assert_eq!(app.changes, before);
        assert!(app.state.review.is_some() && c.dialog.is_some());
        assert_eq!(c.notice, "working");
        assert!(live.poll(&mut app, &mut c));
        assert!(live.pending.is_none());
        assert_eq!(live.pulls, [fresh]);
        assert_eq!(app.changes, before);
        assert!(app.state.review.is_some() && c.dialog.is_some());
        assert_eq!(c.notice, "working");
        assert!(c.workspace.contains("Check new revisions"));
    }
    let cached = live.pulls.clone();
    for response in [
        Err(Failure::Denied),
        Ok(Page::Pulls(8, Discovery::default())),
    ] {
        let (tx, rx) = mpsc::channel();
        live.pending = Some(rx);
        tx.send(response).unwrap();
        assert!(live.consume_refresh(&mut app, &mut c));
        assert_eq!(live.source.uid, Some(7));
        assert_eq!(live.pulls, cached);
        assert_eq!(app.changes, before);
        assert!(app.state.review.is_some() && c.dialog.is_some());
        assert!(live.pending.is_none());
    }
    // A second process can start before the first successful sync binds the login.
    live.cache.release();
    let mut owner = Cache::open(home.path(), "sam").unwrap();
    owner.coordinate("org/ui", now()).unwrap();
    owner.commit(7, "org/ui", &[old], now()).unwrap();
    live.source.uid = None;
    live.observe = std::time::Instant::now() - std::time::Duration::from_secs(1);
    assert!(live.schedule(&mut app, &mut c));
    assert_eq!(live.source.uid, Some(7));
    check_stack_navigation(&mut live);
    app.state.review = None;
    live.updated = None;
    live.source.repo = Some("org/ui".into());
    live.source.target = None;
    let deliver = |live: &mut Live, app: &mut App, c: &mut Controls, result| {
        let (tx, rx) = mpsc::channel();
        live.pending = Some(rx);
        tx.send(result).unwrap();
        assert!(live.consume_refresh(app, c));
    };
    deliver(&mut live, &mut app, &mut c, Err(Failure::Credentials));
    assert!(c.workspace.contains("No cache") && c.inbox_read == Some(Err(Failure::Credentials)));
    deliver(
        &mut live,
        &mut app,
        &mut c,
        Ok(Page::Pulls(
            7,
            Discovery {
                failures: vec![("org/ui".into(), Failure::Denied)],
                ..Default::default()
            },
        )),
    );
    assert_eq!(c.inbox_read, Some(Err(Failure::Denied)));
    live.repositories = vec![Repo {
        id: 1,
        full_name: "org/ui".into(),
        pushed_at: None,
    }];
    live.show_repositories(&mut app, &mut c);
    assert!(c.inbox_read.is_none());
    deliver(
        &mut live,
        &mut app,
        &mut c,
        Ok(Page::Repositories(7, vec![])),
    );
    assert_eq!(c.inbox_read, Some(Ok(())));
}

#[cfg(test)]
fn check_stack_note(app: &mut App, c: &mut Controls, pulls: &[Pull]) {
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use rednib_core::annotation::Destination;
    let mut target = app.changes[0].clone();
    target.id = pulls[1].id;
    target.number = Some(pulls[1].number);
    target.target = pulls[1].target.clone();
    let diff = target.comparison.as_mut().unwrap();
    diff.pins.target = pulls[1].target_revision.clone().try_into().unwrap();
    diff.pins.head = pulls[1].revision.clone().try_into().unwrap();
    diff.files[1].patch = Some("@@ -1 +1 @@\n-old\n+new".into());
    target.files[1] = diff.files[1].diff();
    c.explorer.access.as_mut().unwrap().pull = pulls[0].clone();
    let view = app.state.review.as_mut().unwrap();
    view.line = 0;
    let row = &mut app.changes[0];
    let run = |c: &mut Controls, row: &mut Change, view: &mut rednib_core::Review, cmd: &str| {
        c.local_action(row, view, cmd)
    };
    run(c, row, view, "stack-note").unwrap();
    c.edit_key(KeyCode::Tab.into());
    let editor = c.local.editor.as_mut().unwrap();
    assert_eq!(editor.item.destination, Destination::Note);
    editor.insert("Check the final integration");
    let save = KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL);
    c.edit_key(save);
    let source = c.local.active.as_ref().unwrap();
    let id = source.id;
    let original = source.work.items.clone();
    assert!(original[0].stack_note());
    let notes = crate::groups::Groups::collect(&source.work, row, view, true).unwrap();
    assert!(notes.text(&source.work).contains("Place stack note"));
    assert!(
        !source
            .work
            .selection
            .includes(&source.work, 1, &original[0])
    );
    for cmd in [
        "general 1",
        "relocate 1",
        "convert 1 comment",
        "copy 1 comment",
    ] {
        assert!(run(c, row, view, cmd).is_err());
    }
    c.local = Default::default();
    c.explorer.access.as_mut().unwrap().pull = pulls[1].clone();
    let mut cursor = rednib_core::Review {
        open: 1,
        line: 1,
        ..Default::default()
    };
    let place = format!("stack-place {id} 1");
    for cmd in [
        "stack-note",
        "stack-place",
        "stack-place a 1",
        "stack-place 1 0",
        "stack-place 999 1",
    ] {
        assert!(run(c, &mut target, &mut cursor, cmd).is_err(), "{cmd}");
    }
    c.explorer.stack_changed = true;
    assert!(run(c, &mut target, &mut cursor, &place).is_err());
    c.explorer.stack_changed = false;
    target.number = None;
    assert!(run(c, &mut target, &mut cursor, &place).is_err());
    target.number = Some(pulls[1].number);
    assert!(c.local.active.is_none());
    run(c, &mut target, &mut cursor, &place).unwrap();
    let draft = &c.local.editor.as_ref().unwrap().item;
    assert_eq!(draft.text, original[0].text);
    assert_eq!(draft.destination, Destination::Comment);
    assert_eq!(draft.original.source, "new");
    assert_eq!(
        draft.original.revision.as_deref(),
        Some(pulls[1].revision.as_str())
    );
    c.edit_key(save);
    let db = c.local.db.as_ref().unwrap();
    assert_eq!(db.load(id).unwrap().work.items, original);
    for (who, repo, stack) in [
        ("github:8", "team/api", 42),
        ("github:7", "team/api", 43),
        ("github:7", "other/api", 42),
    ] {
        assert!(db.stack_note(who, repo, stack, id, 0).is_err());
    }
    let dest = c.local.active.as_ref().unwrap();
    assert_ne!(dest.id, id);
    assert_eq!(dest.work.items.len(), 1);
    assert!(dest.work.records.is_empty());
    run(c, &mut target, &mut cursor, "general 1").unwrap();
    run(c, &mut target, &mut cursor, "copy 1 note").unwrap();
    assert_eq!(
        c.local.editor.as_ref().unwrap().item.destination,
        Destination::Note
    );
    c.local = Default::default();
    c.explorer.access.as_mut().unwrap().pull = pulls[0].clone();
}

#[cfg(test)]
fn check_combined(live: &mut Live, app: &mut App, c: &mut Controls) {
    use crate::controls::Command;
    live.pulls = [("main", "one", "a", "b"), ("one", "two", "b", "c")]
        .into_iter()
        .enumerate()
        .map(|(i, (target, source, base, head))| Pull {
            id: 31 + i as u64,
            number: 12 + i as u64,
            repo: "team/api".into(),
            repo_id: 1,
            target: target.into(),
            source: source.into(),
            target_revision: base.repeat(40),
            revision: head.repeat(40),
            stack: Some(rednib_core::inbox::Membership {
                origin: Default::default(),
                id: 42,
                number: 17,
                position: 1 + i as u32,
                size: 2,
                base: "main".into(),
                revision: "a".repeat(40).try_into().unwrap(),
            }),
            ..Default::default()
        })
        .collect();
    let pinned = app.changes[0].clone();
    live.render(app);
    app.changes[0].files = pinned.files;
    app.changes[0].comparison = pinned.comparison;
    let original = app.changes[0].clone();
    let wait = |app: &mut App, c: &mut Controls| {
        let start = std::time::Instant::now();
        loop {
            if let Some(note) = c.explorer.poll(app) {
                break note;
            }
            assert!(start.elapsed().as_secs() < 4);
            std::thread::yield_now();
        }
    };
    let _ = c.invoke(app, Command::StackOverview);
    live.after_input(app, c);
    assert!(c.stack_info.is_some());
    assert!(c.stack_info.as_ref().unwrap().combined);
    let _ = c.key(app, crossterm::event::KeyCode::Char('c').into());
    live.after_input(app, c);
    let open = |live: &mut Live, app: &mut App, c: &mut Controls| {
        let _ = c.invoke(app, Command::StackDiff);
        live.after_input(app, c);
    };
    assert!(c.notice.contains("Checking stack"), "{}", c.notice);
    assert!(live.combined(app, c).is_err());
    let note = wait(app, c);
    assert!(note.contains("Stack overview"), "{note}");
    assert!(app.changes[0].title.contains("Return to #12"));
    let result = c.local_action(
        &mut app.changes[0],
        app.state.review.as_mut().unwrap(),
        "comment",
    );
    assert!(result.unwrap_err().contains("Read-only") && c.local.editor.is_none());
    assert!(app.changes[0].files[0].lines.is_empty());
    assert!(!app.changes[0].files[1].lines.is_empty());
    let _ = c.invoke(app, Command::StackOrigin);
    assert!(c.notice.contains("visible patch"), "{}", c.notice);
    app.state.review.as_mut().unwrap().open = 1;
    let _ = c.invoke(app, Command::StackOrigin);
    assert!(wait(app, c).contains("from #12"));
    let _ = c.invoke(app, Command::StackOverview);
    live.after_input(app, c);
    assert!(c.stack_info.as_ref().unwrap().heading.contains("From #12"));
    let _ = c.key(app, crossterm::event::KeyCode::Esc.into());
    let combined = app.changes[0].clone();
    let view = app.state.review.as_mut().unwrap();
    view.line = combined.files[1]
        .lines
        .iter()
        .position(|l| l.marker() == '+')
        .unwrap();
    let line = view.line;
    c.dialog = Some(Default::default());
    assert_eq!(c.results(app)[0].label, "Stack overview");
    c.dialog = None;
    assert!(StackJump::capture(app, c, &live.pulls[1]).is_none());
    app.state.review.as_mut().unwrap().line = usize::MAX;
    assert!(StackJump::capture(app, c, &live.pulls[0]).is_none());
    app.state.review.as_mut().unwrap().line = line;
    let jump = StackJump::capture(app, c, &live.pulls[0]).unwrap();
    let mut member = combined.clone();
    member.comparison.as_mut().unwrap().pins.head =
        live.pulls[0].revision.clone().try_into().unwrap();
    let mut target = Default::default();
    assert!(jump.place(&combined, &mut target).contains("changed"));
    assert!(jump.place(&member, &mut target).contains("Verified"));
    assert_eq!((target.open, target.line), (1, line));
    let _ = c.invoke(app, Command::StackOverview);
    live.after_input(app, c);
    let _ = c.key(app, crossterm::event::KeyCode::Enter.into());
    let previous = c.explorer.preview.as_ref().unwrap().1.clone();
    c.local.failed = true;
    let saved = c.local.active.take();
    c.local.active = Some(rednib_core::session::Session {
        id: 1,
        source: original.clone(),
        work: Default::default(),
        version: 1,
    });
    live.after_input(app, c);
    assert_eq!(app.state.review.as_ref(), Some(&previous));
    c.local.active = saved;
    c.local.failed = false;
    open(live, app, c);
    wait(app, c);
    app.state.review.as_mut().unwrap().open = 1;
    app.changes[0].comparison.as_mut().unwrap().files[1].patch = Some("different".into());
    assert!(jump.apply(&app.changes[0], &mut target).is_none());
    let _ = c.invoke(app, Command::StackOrigin);
    assert!(wait(app, c).contains("Origin uncertain"));
    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(120, 24)).unwrap();
    terminal
        .draw(|f| crate::ui::draw(f, app, c, &mut Default::default()))
        .unwrap();
    assert!(
        terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>()
            .contains("Combined")
    );
    check_stack_note(app, c, &live.pulls);
    assert_eq!(app.changes[0], original);
    let (tx, result) = mpsc::channel();
    tx.send(Ok(Loaded {
        files: member.files,
        diff: member.comparison.unwrap(),
        validation: None,
    }))
    .unwrap();
    live.comparison = Some(Opening {
        jump: Some(jump),
        pull: live.pulls[0].clone(),
        view: Default::default(),
        request: ComparisonRequest {
            result,
            stop: Default::default(),
        },
    });
    let mut other = Controls::default();
    let position = app.state.review.take();
    assert!(live.poll_host(app, &mut other));
    assert!(
        other.notice.contains("Verified member line"),
        "{}",
        other.notice
    );
    assert_eq!(app.state.review.as_ref().unwrap().line, line);
    app.state.review = position;
    app.changes[0] = original.clone();
    open(live, app, c);
    app.state.selected = Some(32);
    assert!(wait(app, c).contains("switching reviews"));
    app.state.selected = Some(31);
    let before = live.pulls.clone();
    live.opened = Some(31);
    c.explorer.access.as_mut().unwrap().pull = before[0].clone();
    c.board.fresh = true;
    live.accept_metadata(before.clone(), app, c);
    assert!(!c.explorer.stack_changed && c.board.fresh);
    let mut moved = before.clone();
    moved[1].revision = "e".repeat(40);
    open(live, app, c);
    live.accept_metadata(moved, app, c);
    assert!(c.explorer.stack_changed && c.explorer.poll(app).is_none());
    assert!(c.workspace.contains("Stack changed"));
    assert!(!c.board.fresh);
    assert_eq!(app.changes[0], original);
    assert!(live.combined(app, c).is_err());
    c.explorer.reset_view();
    for variant in 0..5 {
        let mut changed = before.clone();
        match variant {
            0 => {
                changed.pop();
            }
            1 => changed[1].outcome = Some("merged".into()),
            2 => changed[1].target = "main".into(),
            3 => {
                for p in &mut changed {
                    let m = p.stack.as_mut().unwrap();
                    m.position = 3 - m.position;
                }
            }
            _ => {
                let mut third = changed[1].clone();
                third.id += 1;
                third.number += 1;
                third.stack.as_mut().unwrap().position = 3;
                changed.push(third);
                for p in &mut changed {
                    p.stack.as_mut().unwrap().size = 3;
                }
            }
        }
        c.stack_step = Some(true);
        live.accept_metadata(changed, app, c);
        assert!(c.explorer.stack_changed && c.stack_step.is_none());
        assert_eq!(app.changes[0], original);
        c.explorer.reset_view();
    }
    live.pulls = before;
    live.pulls[1].revision = "f".repeat(40);
    open(live, app, c);
    assert!(wait(app, c).contains("diverged"));
    for p in &mut live.pulls {
        p.stack.as_mut().unwrap().number = 18;
    }
    live.render(app);
    open(live, app, c);
    assert!(wait(app, c).contains("Unexpected GitHub"));
    live.pulls.pop();
    assert!(live.combined(app, c).is_err());
    let row = &mut app.changes[0];
    row.comparison = Some(rednib_core::comparison::Comparison {
        files: vec![],
        truncated: false,
        pins: rednib_core::comparison::Pins {
            head: "a".repeat(40).try_into().unwrap(),
            target: "a".repeat(40).try_into().unwrap(),
            base: "a".repeat(40).try_into().unwrap(),
        },
    });
    c.explorer
        .action(row, app.state.review.as_mut().unwrap(), "since start")
        .unwrap();
    let note = wait(app, c);
    assert!(note.contains("Read-only comparison"), "{note}");
    assert!(!c.explorer.can_identify());
    assert!(c.explorer.back(app));
    let storage = c.storage.replace("previous-round".into());
    app.changes[0].files = original.files;
    let mut entries = Vec::new();
    crate::actions::register(&mut entries);
    let binding = entries
        .iter()
        .find(|b| b.label == "Changes since last completed review")
        .unwrap();
    assert_eq!(binding.disabled(app, c), None);
    let _ = c.invoke(app, binding.command);
    assert_eq!(c.submitted.take().as_deref(), Some("since completed"));
    let since = |app: &mut App, c: &mut Controls| {
        c.local_action(
            &mut app.changes[0],
            app.state.review.as_mut().unwrap(),
            "since completed",
        )
        .unwrap();
        wait(app, c)
    };
    app.changes[0].project.push('x');
    assert!(
        c.local_action(
            &mut app.changes[0],
            app.state.review.as_mut().unwrap(),
            "since completed"
        )
        .is_err()
    );
    app.changes[0].project.pop();
    c.storage = Some("\0".into());
    assert!(since(app, c).contains("Cannot read completed"));
    c.storage = Some("previous-round".into());
    assert!(since(app, c).contains("No completed review"));
    let mut db = crate::local::journal("previous-round").unwrap();
    let reviewer = c.explorer.access.as_ref().unwrap().reviewer();
    let mut prior = app.changes[0].clone();
    let mut finish = |row: &Change| {
        let mut s = db.start(&reviewer, row, &Default::default()).unwrap();
        db.finish(&mut s, false).unwrap();
    };
    finish(&prior);
    assert!(since(app, c).contains("No changes"));
    app.changes[0].comparison.as_mut().unwrap().pins.head = "d".repeat(40).try_into().unwrap();
    let pinned = app.changes[0].clone();
    let note = since(app, c);
    assert!(note.contains("Since last completed review"), "{note}");
    assert_eq!(
        app.changes[0].comparison.as_ref().unwrap().pins.head.id(),
        "d".repeat(40)
    );
    assert!(c.explorer.back(app));
    assert_eq!(app.changes[0], pinned);
    prior.comparison.as_mut().unwrap().pins.head = "b".repeat(40).try_into().unwrap();
    finish(&prior);
    assert!(since(app, c).contains("diverged"));
    assert_eq!(app.changes[0], pinned);
    c.storage = storage;
}

#[cfg(test)]
fn check_stack_navigation(live: &mut Live) {
    use crate::controls::Command;
    use ratatui::{Terminal, backend::TestBackend};
    let mut app = App::load(&rednib_infra::Demo);
    let files = app.changes[0].files.clone();
    let mut c = Controls::default();
    live.source.uid = None;
    live.pulls = (1..=3)
        .rev()
        .map(|position| Pull {
            id: position.into(),
            number: position.into(),
            repo: "org/ui".into(),
            title: format!("Part {position}"),
            stack: Some(rednib_core::inbox::Membership {
                origin: Default::default(),
                id: 42,
                number: 17,
                position,
                size: 3,
                base: "main".into(),
                revision: "a".repeat(40).try_into().unwrap(),
            }),
            ..Default::default()
        })
        .collect();
    live.render(&mut app);
    app.state.selected = Some(1);
    let draw = |app: &App, c: &mut Controls, width| {
        let mut terminal = Terminal::new(TestBackend::new(width, 24)).unwrap();
        terminal
            .draw(|f| crate::ui::draw(f, app, c, &mut Default::default()))
            .unwrap();
        terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>()
    };
    assert!(draw(&app, &mut c, 120).contains("Stack #17  1/3"));
    live.preview_stack(&app, &mut c);
    assert!(draw(&app, &mut c, 120).contains("Local progress unavailable"));
    live.preview_stack(&app, &mut c);
    app.state.preview_hidden = true;
    live.preview_stack(&app, &mut c);
    assert!(c.stack_preview.is_none());
    app.state.preview_hidden = false;
    assert!(
        c.binding(&app, Command::StackDiff)
            .disabled(&app, &c)
            .is_some()
    );
    let _ = c.invoke(&mut app, Command::StackOverview);
    live.after_input(&mut app, &mut c);
    let screen = draw(&app, &mut c, 120);
    assert!(
        screen.contains("Stack overview") && screen.contains("Local progress unavailable"),
        "{screen}"
    );
    let _ = c.key(&mut app, crossterm::event::KeyCode::Esc.into());
    assert!(c.stack_info.is_none());
    let _ = c.invoke(&mut app, Command::StackOverview);
    live.after_input(&mut app, &mut c);
    let _ = c.key(&mut app, crossterm::event::KeyCode::Down.into());
    assert_eq!(c.configuration.row, 1);
    let _ = c.key(&mut app, crossterm::event::KeyCode::Enter.into());
    let previous = live.pulls[1].stack.take();
    live.after_input(&mut app, &mut c);
    assert!(c.notice.contains("changed") && app.state.review.is_none());
    live.pulls[1].stack = previous;
    let _ = c.invoke(&mut app, Command::StackOverview);
    live.after_input(&mut app, &mut c);
    let mut hits = crate::mouse::Hits::default();
    hits.add(
        ratatui::layout::Rect::new(0, 0, 6, 2),
        crate::mouse::Target::Member(1),
    );
    use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
    for kind in [
        MouseEventKind::ScrollDown,
        MouseEventKind::ScrollUp,
        MouseEventKind::Down(MouseButton::Left),
    ] {
        let _ = crate::mouse::Pointer::default().handle(
            MouseEvent {
                kind,
                column: 1,
                row: 0,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            &hits,
            &mut c,
            &mut app,
        );
    }
    live.after_input(&mut app, &mut c);
    assert_eq!(app.state.selected, Some(2));
    assert!(app.state.review.is_some() || live.comparison.is_some());
    live.comparison = None;
    live.opened = None;
    app.state.review = None;
    app.state.selected = Some(1);
    live.source.uid = Some(7);
    let workspace = tempfile::tempdir().unwrap();
    c.storage = Some(workspace.path().to_string_lossy().into_owned());
    assert!(live.stack_overview(&app, &c).contains("Not started"));
    live.preview_stack(&app, &mut c);
    assert!(draw(&app, &mut c, 120).contains("0/3 visible complete"));
    assert!(!workspace.path().join("reviews.sqlite").exists());
    let original = live.pulls.clone();
    for p in &mut live.pulls {
        p.repo_id = 7;
        p.stack = None;
        p.source = p.id.to_string();
        p.target = (p.id - 1).to_string();
        p.revision = p.source.repeat(40);
        p.target_revision = p.target.repeat(40);
    }
    live.render(&mut app);
    assert!(draw(&app, &mut c, 120).contains("Inferred Stack #1"));
    assert!(live.stack_overview(&app, &c).contains("Inferred Stack"));
    live.source.gitlab = true;
    live.source
        .config
        .stacks
        .insert("gitlab.com/org/ui".into(), vec![vec![3, 1, 2]]);
    live.render(&mut app);
    assert!(live.stack_overview(&app, &c).contains("Local Stack #3"));
    live.preview_stack(&app, &mut c);
    assert!(draw(&app, &mut c, 120).contains("Visible order: !3  !1  !2"));
    assert_eq!(app.changes[0].id, 3);
    assert!(live.stack_overview(&app, &c).contains("!2"));
    live.source.gitlab = false;
    live.source.config.stacks.clear();
    live.pulls = original;
    live.render(&mut app);
    app.state.selected = Some(1);
    c.storage = None;
    live.source.uid = None;
    live.pulls.push(Pull {
        id: 4,
        repo: "org/ui".into(),
        number: 4,
        ..Default::default()
    });
    live.decisions.entry(4).or_default().pinned = true;
    live.render(&mut app);
    assert_eq!(app.changes[0].id, 4);
    app.state.selected = Some(4);
    assert!(live.stack_overview(&app, &c).contains("Select a stacked"));
    app.state.selected = Some(2);
    let _ = c.invoke(&mut app, Command::PinStack);
    let pin = c.submitted.take().unwrap();
    live.action(&pin, &mut app, &mut c);
    assert_eq!(
        app.changes.iter().map(|r| r.id).collect::<Vec<_>>(),
        [1, 2, 3, 4]
    );
    assert_eq!(app.state.selected, Some(2));
    assert!(draw(&app, &mut c, 120).contains("Pinned stack #17"));
    assert!(app.changes[3].pinned && app.changes[..3].iter().all(|r| !r.pinned));
    live.action(&pin, &mut app, &mut c);
    assert_eq!(app.changes[0].id, 4);
    live.pulls.pop();
    live.render(&mut app);
    app.state.selected = Some(1);
    check_folding(live, &mut app, &mut c, draw);
    let _ = c.invoke(&mut app, Command::StackStep(false));
    assert!(c.stack_step.is_none());
    let _ = c.invoke(&mut app, Command::StackStep(true));
    live.after_input(&mut app, &mut c);
    assert_eq!(app.state.selected, Some(2));
    assert!(app.state.review.is_none());
    app.changes[1].files = files.clone();
    let _ = app.dispatch(rednib_core::Action::Open);
    assert!(draw(&app, &mut c, 120).contains("+ Stack #17"));
    let _ = c.invoke(&mut app, Command::PinStack);
    assert!(c.submitted.is_none());
    let _ = c.invoke(&mut app, Command::Stack);
    let text = draw(&app, &mut c, 120);
    assert!(text.contains("{ #1") && text.contains("} #3"), "{text}");
    assert!(draw(&app, &mut c, 70).contains("Stack 2/3"));
    let choose = |c: &mut Controls, app: &mut App, live: &mut Live| {
        let _ = c.invoke(app, Command::StackOverview);
        live.after_input(app, c);
        c.configuration.row = 0;
        let _ = c.key(app, crossterm::event::KeyCode::Enter.into());
    };
    choose(&mut c, &mut app, live);
    live.pulls[0].stack = None;
    live.pulls[1].stack.as_mut().unwrap().size = 4;
    live.after_input(&mut app, &mut c);
    assert!(c.notice.contains("Stack changed"));
    assert!(live.stack_overview(&app, &c).contains("Stack changed"));
    live.pulls[1].stack.as_mut().unwrap().size = 3;
    let _ = c.key(&mut app, crossterm::event::KeyCode::Char('}').into());
    live.after_input(&mut app, &mut c);
    assert!(c.notice.contains("Stack changed"));
    assert_eq!(app.state.selected, Some(2));
    c.explorer.preview = Some(Default::default());
    let _ = c.invoke(&mut app, Command::StackStep(false));
    assert!(c.stack_step.is_none());
    c.explorer.preview = None;
    let dir = tempfile::tempdir().unwrap();
    let mut db = rednib_infra::sessions::Journal::open(dir.path()).unwrap();
    c.local.active = Some(
        db.start(
            "github:7",
            &app.changes[1],
            app.state.review.as_ref().unwrap(),
        )
        .unwrap(),
    );
    c.local.db = Some(db);
    let mut session = c.local.active.as_ref().unwrap().clone();
    session.source.inbox_row = None;
    session.source.title = "Saved".into();
    let mut row = app.changes[1].clone();
    restore_source(&mut row, &session, &mut c);
    assert_eq!(row.title, "Saved");
    assert!(row.inbox_row.as_ref().unwrap().stack.is_some());
    session.work.context = Some((session.source.clone(), Default::default()));
    restore_source(&mut row, &session, &mut c);
    assert!(row.inbox_row.unwrap().stack.is_some());
    c.local.failed = true;
    choose(&mut c, &mut app, live);
    live.after_input(&mut app, &mut c);
    assert_eq!(app.state.selected, Some(2));
    let _ = c.invoke(&mut app, Command::StackStep(false));
    live.after_input(&mut app, &mut c);
    assert_eq!(app.state.selected, Some(2));
    c.local.failed = false;
    choose(&mut c, &mut app, live);
    live.after_input(&mut app, &mut c);
    assert_eq!(app.state.selected, Some(1));
    assert_eq!(live.opened, Some(1));
    assert!(c.local.active.is_none());
    app.changes[0].files = files;
    assert!(draw(&app, &mut c, 120).contains("} #2"));
}

#[cfg(test)]
fn check_folding(
    live: &mut Live,
    app: &mut App,
    c: &mut Controls,
    draw: impl Fn(&App, &mut Controls, u16) -> String,
) {
    use crate::{
        controls::Command,
        mouse::{Hits, Pointer, Target},
    };
    use crossterm::event::{MouseButton, MouseEvent, MouseEventKind::*};
    let mut hits = Hits::default();
    hits.add(ratatui::layout::Rect::new(0, 0, 1, 1), Target::Stack(1));
    let mut pointer = Pointer::default();
    let mut mouse = |kind, c: &mut Controls, app: &mut App| {
        let _ = pointer.handle(
            MouseEvent {
                kind,
                column: 0,
                row: 0,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            &hits,
            c,
            app,
        );
    };
    mouse(ScrollDown, c, app);
    assert_eq!(app.state.selected, Some(2));
    c.inbox_label = "Filtered";
    let _ = c.invoke(app, Command::Stack);
    assert!(c.submitted.is_none());
    c.inbox_label = "Inbox";
    live.source.marks.insert(2);
    let _ = c.invoke(app, Command::Stack);
    let action = c.submitted.take().unwrap();
    live.action(&action, app, c);
    assert_eq!(app.state.selected, Some(1));
    assert_eq!(app.changes.len(), 1);
    assert!(live.source.marks.contains(&2));
    live.source
        .config
        .views
        .insert("Parts".into(), "Part".into());
    live.action("browse-views", app, c);
    c.choose_tab(0);
    assert_eq!(c.submitted.take().as_deref(), Some("view Parts"));
    live.source.views.current.query = "Part".into();
    let mut rows: Vec<_> = live.pulls.iter().map(|p| p.row(0)).collect();
    fold_stacks(&mut rows, &live.cache, &live.source, None);
    assert_eq!(rows.len(), 3);
    live.source.views.current.query.clear();
    live.render(app);
    assert!(app.changes[0].inbox_row.as_ref().unwrap().folded);
    assert!(live.stack_overview(app, c).contains("3 of 3 visible"));
    assert!(draw(app, c, 120).contains("Continue stack"));
    c.selected_pin = Some(false);
    let _ = c.invoke(app, Command::TogglePin);
    assert_eq!(c.submitted.take().as_deref(), Some("pin stack"));
    app.changes[0].inbox_row.as_mut().unwrap().stack_pinned = true;
    assert!(draw(app, c, 120).contains("Pinned stack #17"));
    app.changes[0].inbox_row.as_mut().unwrap().stack_pinned = false;
    check_continue_stack(live, app, c);
    let poll_open = |live: &mut Live, app: &mut App, c: &mut Controls, pull: Pull| {
        let (tx, result) = mpsc::channel();
        tx.send(Err(Failure::Offline)).unwrap();
        live.comparison = Some(Opening {
            jump: None,
            pull,
            view: Default::default(),
            request: ComparisonRequest {
                result,
                stop: Default::default(),
            },
        });
        assert!(live.poll(app, c));
    };
    let first = live.pulls.pop().unwrap();
    poll_open(live, app, c, first.clone());
    assert_eq!(app.changes.len(), 1);
    live.pulls.push(first.clone());
    poll_open(live, app, c, first);
    assert_eq!(app.changes.len(), 3);
    live.action("toggle stack", app, c);
    assert_eq!(app.changes.len(), 3);
    let _ = app.dispatch(rednib_core::Action::Back);
    live.after_input(app, c);
    assert_eq!(app.changes.len(), 1);
    mouse(Down(MouseButton::Left), c, app);
    let action = c.submitted.take().unwrap();
    live.action(&action, app, c);
    assert_eq!(app.changes.len(), 3);
    let rows = std::mem::take(&mut app.changes);
    mouse(Down(MouseButton::Left), c, app);
    assert!(c.submitted.is_none());
    app.changes = rows;
    let dir = tempfile::tempdir().unwrap();
    let mut db = Cache::open(dir.path(), "sam").unwrap();
    assert!(
        std::process::Command::new("python3")
            .args([
                "-c",
                "import sqlite3,sys; sqlite3.connect(sys.argv[1]).execute('DROP TABLE local')"
            ])
            .arg(dir.path().join("inbox.sqlite"))
            .status()
            .unwrap()
            .success()
    );
    std::mem::swap(&mut db, &mut live.cache);
    live.action(&action, app, c);
    assert!(c.notice.contains("Cannot save stack"));
    std::mem::swap(&mut db, &mut live.cache);
}

#[cfg(test)]
fn check_continue_stack(live: &mut Live, app: &mut App, c: &mut Controls) {
    use crate::controls::Command;
    use rednib_core::{
        Action,
        comparison::{Comparison, Pins},
    };
    let _ = c.invoke(app, Command::ContinueStack);
    let action = c.submitted.take().unwrap();
    live.action(&action, app, c);
    assert!(c.notice.contains("progress unavailable"));
    assert!(app.state.review.is_none());
    let workspace = tempfile::tempdir().unwrap();
    c.storage = Some(workspace.path().to_string_lossy().into_owned());
    live.source.uid = Some(7);
    let original = live.pulls.clone();
    for p in &mut live.pulls {
        p.revision = "b".repeat(40);
        p.target_revision = "a".repeat(40);
    }
    live.render(app);
    let mut db = rednib_infra::sessions::Journal::open(workspace.path()).unwrap();
    let files = App::load(&rednib_infra::Demo).changes[0].files.clone();
    for id in 1..=3 {
        live.previewed = None;
        live.preview_stack(app, c);
        assert!(
            c.continuation
                .as_ref()
                .unwrap()
                .1
                .contains(&format!("Continue #{id}"))
        );
        let _ = c.invoke(app, Command::Review(Action::Open));
        assert_eq!(c.submitted.take(), Some(action.clone()));
        live.action(&action, app, c);
        assert_eq!(app.state.selected, Some(id));
        assert!(app.state.review.is_some());
        let mut row = app.changes[app.state.index(&app.changes).unwrap()].clone();
        row.files = files.clone();
        let target = live.pulls[0].target_revision.clone().try_into().unwrap();
        row.comparison = Some(Comparison {
            files: vec![],
            truncated: false,
            pins: Pins {
                head: live.pulls[0].revision.clone().try_into().unwrap(),
                base: target,
                target: "a".repeat(40).try_into().unwrap(),
            },
        });
        let mut s = db.start("github:7", &row, &Default::default()).unwrap();
        db.finish(&mut s, false).unwrap();
        let _ = app.dispatch(Action::Back);
        live.action("cancel open", app, c);
        assert_eq!(app.changes.len(), 1);
    }
    live.action(&action, app, c);
    assert!(c.notice.contains("All visible"));
    live.previewed = None;
    live.preview_stack(app, c);
    assert!(
        c.continuation
            .as_ref()
            .unwrap()
            .1
            .contains("All visible complete")
    );
    assert!(
        c.stack_preview
            .as_ref()
            .unwrap()
            .contains("3/3 visible complete")
    );
    assert!(app.state.review.is_none());
    live.pulls[1].target_revision = "d".repeat(40);
    live.action(&action, app, c);
    assert_eq!(app.state.selected, Some(2));
    let _ = app.dispatch(Action::Back);
    live.source.uid = None;
    c.storage = None;
    live.pulls = original;
    live.render(app);
}

#[test]
fn progress_is_bound_to_the_actual_parent_and_head() {
    let p = Pull {
        revision: "a".repeat(40),
        target_revision: "b".repeat(40),
        target: "parent".into(),
        ..Default::default()
    };
    let mut r = rednib_infra::sessions::stacks::Round {
        head: Some(p.revision.clone()),
        target: Some(p.target_revision.clone()),
        branch: p.target.clone(),
        state: "open".into(),
        threads: None,
        findings: Some(0),
    };
    assert_eq!(
        round_label(&p, Some(&r)),
        "In review  /  Saved threads: unknown  /  Findings: 0"
    );
    r.state = "paused".into();
    assert!(round_label(&p, Some(&r)).starts_with("Paused"));
    r.state = "completed".into();
    assert!(round_label(&p, Some(&r)).starts_with("Completed"));
    for changed in [
        Pull {
            target: "other".into(),
            ..p.clone()
        },
        Pull {
            revision: "c".repeat(40),
            ..p.clone()
        },
        Pull {
            target_revision: "d".repeat(40),
            ..p.clone()
        },
    ] {
        assert!(round_label(&changed, Some(&r)).contains("review again"));
    }
}
