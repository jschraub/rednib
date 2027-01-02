use reqwest::{blocking::Client, redirect::Policy};
use serde::Deserialize;
use std::{process::Command, time::Duration};

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Failure {
    MissingTool,
    Credentials,
    Mismatch,
    Rejected,
    Offline,
    Denied,
    Limited,
    Invalid,
}
impl Failure {
    pub fn advice(self) -> &'static str {
        match self {
            Self::MissingTool => {
                "Missing credential helper. Check the configured command or GitHub CLI."
            }
            Self::Credentials => "No credentials. Check the configured source or gh auth status.",
            Self::Mismatch => "Wrong GitHub account. Check the requested login.",
            Self::Rejected => "Expired or rejected credentials. Renew your sign-in.",
            Self::Offline => "GitHub unavailable. Check connectivity and retry.",
            Self::Denied => "Access denied. Check repository permissions.",
            Self::Limited => "GitHub rate limit. Retry later.",
            Self::Invalid => "Unexpected GitHub response. Check the request and retry.",
        }
    }
}

pub fn name(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 100
        && !matches!(value, "." | "..")
        && !value.starts_with('-')
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

#[derive(Clone, Deserialize)]
pub struct Account {
    pub login: String,
    pub id: u64,
}

struct Transport {
    rejected: std::sync::Arc<std::sync::atomic::AtomicBool>,
    cancelled: std::sync::Arc<std::sync::atomic::AtomicBool>,
    limited: std::sync::atomic::AtomicBool,
    client: Client,
    base: String,
    token: String,
}
impl Transport {
    fn reject(&self) -> Failure {
        self.rejected
            .store(true, std::sync::atomic::Ordering::Relaxed);
        Failure::Rejected
    }
    fn get(&self, path: &str) -> Result<reqwest::blocking::Response, Failure> {
        self.request(path, None, false)
    }
    fn request(
        &self,
        path: &str,
        etag: Option<&str>,
        raw: bool,
    ) -> Result<reqwest::blocking::Response, Failure> {
        use std::sync::atomic::Ordering::Relaxed;
        if self.cancelled.load(Relaxed) {
            return Err(Failure::Offline);
        }
        if self.limited.load(Relaxed) {
            return Err(Failure::Limited);
        }
        let mut request = self
            .client
            .get(format!("{}{path}", self.base))
            .bearer_auth(&self.token);
        if raw {
            request = request.header("Accept", "application/vnd.github.raw+json");
        }
        if let Some(tag) = etag {
            request = request.header("If-None-Match", tag);
        }
        let response = request.send().map_err(|_| Failure::Offline)?;
        if response.status().as_u16() == 429
            || response
                .headers()
                .get("x-ratelimit-remaining")
                .is_some_and(|v| v == "0")
            || response.headers().contains_key("retry-after")
        {
            self.limited.store(true, Relaxed);
        }
        match response.status().as_u16() {
            200 => Ok(response),
            304 if etag.is_some() => Ok(response),
            401 => Err(self.reject()),
            403 if response
                .headers()
                .get("x-ratelimit-remaining")
                .is_some_and(|v| v == "0") =>
            {
                Err(Failure::Limited)
            }
            429 => Err(Failure::Limited),
            403 | 404 => Err(Failure::Denied),
            500..=599 => Err(Failure::Offline),
            _ => Err(Failure::Invalid),
        }
    }
}
pub struct Github {
    comparisons: std::sync::Arc<std::sync::Mutex<comparisons::Cache>>,
    pages: PageCache,
    pub account: Account,
    transport: Transport,
}
mod comparisons;
pub mod stacks;
/// A workspace connection shares verified identity and HTTP pooling, never cancellation.
#[derive(Clone, Default)]
pub struct ReadSession(std::sync::Arc<std::sync::Mutex<Option<Github>>>);
#[derive(Clone, Default)]
struct PageCache(std::sync::Arc<std::sync::Mutex<std::collections::HashMap<String, Cached>>>);
#[derive(Clone)]
struct Cached {
    tag: String,
    next: bool,
    body: Vec<u8>,
    loaded: std::time::Instant,
}
impl Github {
    pub fn parent(
        &self,
        repo: &str,
        sha: &rednib_core::comparison::Commit,
    ) -> Result<rednib_core::comparison::Commit, Failure> {
        #[derive(Deserialize)]
        struct CommitRef {
            sha: rednib_core::comparison::Commit,
        }
        #[derive(Deserialize)]
        struct Parents {
            parents: Vec<CommitRef>,
        }
        if !repository(repo) {
            return Err(Failure::Invalid);
        }
        let data: Parents = self
            .transport
            .get(&format!("/repos/{repo}/git/commits/{}", sha.id()))?
            .json()
            .map_err(|_| Failure::Invalid)?;
        data.parents
            .into_iter()
            .next()
            .map(|p| p.sha)
            .ok_or(Failure::Invalid)
    }
    pub fn comparison(&self, pull: &Pull) -> Result<rednib_core::comparison::Comparison, Failure> {
        self.compare(&pull.repo, &pull.target_revision, &pull.revision)
    }
    fn compare(
        &self,
        repo: &str,
        target: &str,
        head: &str,
    ) -> Result<rednib_core::comparison::Comparison, Failure> {
        use rednib_core::comparison::*;
        #[derive(Deserialize)]
        struct Revision {
            sha: Commit,
        }
        #[derive(Deserialize)]
        struct Reply {
            base_commit: Revision,
            merge_base_commit: Revision,
            files: Vec<Patch>,
        }
        if !repository(repo) {
            return Err(Failure::Invalid);
        }
        let head = Commit::try_from(head.to_owned()).map_err(|_| Failure::Invalid)?;
        let target = Commit::try_from(target.to_owned()).map_err(|_| Failure::Invalid)?;
        let path = format!(
            "/repos/{}/compare/{}...{}?per_page=1",
            repo,
            target.id(),
            head.id()
        );
        let reply: Reply = self
            .transport
            .get(&path)?
            .json()
            .map_err(|_| Failure::Invalid)?;
        if reply.base_commit.sha != target {
            return Err(Failure::Mismatch);
        }
        Ok(Comparison {
            pins: Pins {
                head,
                target,
                base: reply.merge_base_commit.sha,
            },
            truncated: reply.files.len() >= 300,
            files: reply.files,
        })
    }
    pub fn cancel_when(&mut self, flag: std::sync::Arc<std::sync::atomic::AtomicBool>) {
        self.transport.cancelled = flag;
    }
    pub fn pull(&self, repo: &str, number: u64) -> Result<Pull, Failure> {
        if !repository(repo) || number == 0 {
            return Err(Failure::Invalid);
        }
        let p = self
            .transport
            .get(&format!("/repos/{repo}/pulls/{number}"))?
            .json::<Remote>()
            .map_err(|_| Failure::Invalid)?
            .convert(&self.account.login)?;
        if !p.repo.eq_ignore_ascii_case(repo) || p.number != number {
            return Err(Failure::Mismatch);
        }
        Ok(p)
    }
    pub fn authenticate(login: &str, source: &crate::config::Credential) -> Result<Self, Failure> {
        ReadSession::default().authenticate(login, source)
    }
    pub fn connect(login: &str) -> Result<Self, Failure> {
        Self::authenticate(login, &crate::config::Credential::Gh)
    }
    fn reader(&self) -> Self {
        Self {
            comparisons: self.comparisons.clone(),
            account: self.account.clone(),
            pages: self.pages.clone(),
            transport: Transport {
                rejected: self.transport.rejected.clone(),
                cancelled: Default::default(),
                limited: Default::default(),
                client: self.transport.client.clone(),
                base: self.transport.base.clone(),
                token: self.transport.token.clone(),
            },
        }
    }
}
impl ReadSession {
    pub fn invalidate(&self) {
        if let Ok(mut cached) = self.0.lock() {
            *cached = None;
        }
    }
    /// Loopback integration harness. Never accepts installed credentials.
    #[doc(hidden)]
    pub fn simulated(&self, port: u16) -> Result<Github, Failure> {
        self.with_token(
            "sam",
            "synthetic".into(),
            &format!("http://127.0.0.1:{port}"),
        )
    }
    pub fn authenticate(
        &self,
        login: &str,
        source: &crate::config::Credential,
    ) -> Result<Github, Failure> {
        let result = self.load(login, source);
        if result.is_err() {
            self.invalidate();
        }
        result
    }
    fn load(&self, login: &str, source: &crate::config::Credential) -> Result<Github, Failure> {
        use crate::config::Credential::*;
        let mut command = match source {
            Gh => {
                return self.verify(
                    login,
                    std::process::Command::new("gh"),
                    "https://api.github.com",
                );
            }
            Environment(key) => {
                return self.with_token(
                    login,
                    std::env::var(key).map_err(|_| Failure::Credentials)?,
                    "https://api.github.com",
                );
            }
            Command(argv) => {
                let mut cmd = std::process::Command::new(argv.first().ok_or(Failure::Credentials)?);
                cmd.args(&argv[1..]);
                cmd
            }
            Keyring(service) => {
                #[cfg(target_os = "macos")]
                let mut cmd = std::process::Command::new("/usr/bin/security");
                #[cfg(target_os = "macos")]
                cmd.args(["find-generic-password", "-s", service, "-a", login, "-w"]);
                #[cfg(not(target_os = "macos"))]
                let mut cmd = std::process::Command::new("secret-tool");
                #[cfg(not(target_os = "macos"))]
                cmd.args(["lookup", "service", service, "account", login]);
                cmd
            }
        };
        let out = command.output().map_err(|_| Failure::MissingTool)?;
        if !out.status.success() {
            return Err(Failure::Credentials);
        }
        self.with_token(
            login,
            String::from_utf8(out.stdout).map_err(|_| Failure::Credentials)?,
            "https://api.github.com",
        )
    }
    fn verify(&self, login: &str, mut gh: Command, base: &str) -> Result<Github, Failure> {
        if !name(login) {
            return Err(Failure::Mismatch);
        }
        let out = gh
            .args(["auth", "token", "--hostname", "github.com", "--user", login])
            .env("GH_PROMPT_DISABLED", "1")
            .output()
            .map_err(|_| Failure::MissingTool)?;
        let token = String::from_utf8(out.stdout)
            .map_err(|_| Failure::Credentials)?
            .trim()
            .to_owned();
        if !out.status.success() || token.is_empty() {
            return Err(Failure::Credentials);
        }
        self.with_token(login, token, base)
    }
    fn with_token(&self, login: &str, token: String, base: &str) -> Result<Github, Failure> {
        let token = token.trim().to_string();
        if token.is_empty() || !name(login) {
            return Err(Failure::Credentials);
        }
        let mut cached = self.0.lock().map_err(|_| Failure::Invalid)?;
        if let Some(api) = cached.as_ref()
            && api.account.login.eq_ignore_ascii_case(login)
            && api.transport.base == base
            && api.transport.token == token
            && !api
                .transport
                .rejected
                .load(std::sync::atomic::Ordering::Relaxed)
        {
            return Ok(api.reader());
        }
        *cached = None;
        let client = Client::builder()
            .user_agent("rednib")
            .retry(reqwest::retry::never())
            .timeout(Duration::from_secs(15))
            .redirect(Policy::none())
            .build()
            .map_err(|_| Failure::Offline)?;
        let transport = Transport {
            rejected: Default::default(),
            cancelled: Default::default(),
            limited: Default::default(),
            client,
            base: base.into(),
            token,
        };
        let account: Account = transport
            .get("/user")?
            .json()
            .map_err(|_| Failure::Invalid)?;
        if account.id == 0 || !account.login.eq_ignore_ascii_case(login) {
            return Err(Failure::Mismatch);
        }
        let api = Github {
            comparisons: Default::default(),
            account,
            transport,
            pages: Default::default(),
        };
        *cached = Some(api.reader());
        Ok(api)
    }
}
impl Github {
    fn pages<T: serde::de::DeserializeOwned>(&self, path: &str) -> Result<Vec<T>, Failure> {
        self.list(path, 0)
    }
    fn list<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        ttl: i64,
    ) -> Result<Vec<T>, Failure> {
        let mut rows = vec![];
        let sep = if path.contains('?') { '&' } else { '?' };
        for page in 1..=1000 {
            let url = format!("{path}{sep}per_page=100&page={page}");
            let key = format!("{}:{url}", self.account.id);
            let previous = self
                .pages
                .0
                .lock()
                .map_err(|_| Failure::Invalid)?
                .get(&key)
                .cloned();
            if let Some(old) = &previous
                && old.loaded.elapsed().as_secs() < (ttl.max(0) as u64)
            {
                rows.extend(
                    serde_json::from_slice::<Vec<T>>(&old.body).map_err(|_| Failure::Invalid)?,
                );
                if old.next {
                    continue;
                }
                return Ok(rows);
            }
            let response = self.transport.request(
                &url,
                previous
                    .as_ref()
                    .map(|p| p.tag.as_str())
                    .filter(|s| !s.is_empty()),
                false,
            )?;
            let entry = if response.status().as_u16() == 304 {
                Cached {
                    loaded: std::time::Instant::now(),
                    ..previous.ok_or(Failure::Invalid)?
                }
            } else {
                let next = response
                    .headers()
                    .get("link")
                    .and_then(|v| v.to_str().ok())
                    .is_some_and(|s| s.contains("rel=\"next\""));
                let tag = response
                    .headers()
                    .get("etag")
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or_default()
                    .to_owned();
                Cached {
                    tag,
                    next,
                    body: response.bytes().map_err(|_| Failure::Invalid)?.to_vec(),
                    loaded: std::time::Instant::now(),
                }
            };
            rows.extend(
                serde_json::from_slice::<Vec<T>>(&entry.body).map_err(|_| Failure::Invalid)?,
            );
            let next = entry.next;
            if entry.body.len() <= 2_000_000 {
                let mut cache = self.pages.0.lock().map_err(|_| Failure::Invalid)?;
                if cache.values().map(|v| v.body.len()).sum::<usize>() + entry.body.len()
                    > 8_000_000
                {
                    cache.clear();
                }
                cache.insert(key, entry);
            }
            if !next {
                return Ok(rows);
            }
        }
        Err(Failure::Invalid)
    }
    pub fn repositories(&self) -> Result<Vec<Repo>, Failure> {
        self.pages("/user/repos?sort=full_name")
    }
    fn requested(&self) -> Result<Vec<String>, Failure> {
        #[derive(Deserialize)]
        struct Search {
            items: Vec<Item>,
            total_count: usize,
            incomplete_results: bool,
        }
        #[derive(Deserialize)]
        struct Item {
            repository_url: String,
        }
        let mut repos = vec![];
        for page in 1..=10 {
            let search: Search = self
                .transport
                .get(&format!(
                    "/search/issues?q=is:pr+is:open+review-requested:{}&per_page=100&page={page}",
                    self.account.login
                ))?
                .json()
                .map_err(|_| Failure::Invalid)?;
            if search.incomplete_results {
                return Err(Failure::Invalid);
            }
            for item in search.items {
                repos.push(
                    item.repository_url
                        .strip_prefix("https://api.github.com/repos/")
                        .filter(|r| repository(r))
                        .ok_or(Failure::Invalid)?
                        .to_owned(),
                );
            }
            if repos.len() >= search.total_count {
                return Ok(repos);
            }
        }
        Err(Failure::Invalid)
    }
    pub fn discover(&self, w: &crate::config::Workspace) -> Discovery {
        use std::collections::BTreeMap;
        let mut sources = BTreeMap::new();
        let mut result = Discovery::default();
        for repo in &w.repositories {
            sources.insert(repo.to_lowercase(), false);
        }
        for org in &w.organizations {
            match self.list::<Repo>(&format!("/orgs/{org}/repos"), w.sync.discovery) {
                Ok(repos) => {
                    for r in repos {
                        sources.insert(r.full_name.to_lowercase(), false);
                    }
                }
                Err(e) => result.failures.push((org.clone(), e)),
            }
        }
        if w.account_requests {
            match self.requested() {
                Ok(repos) => {
                    for r in repos {
                        sources.entry(r.to_lowercase()).or_insert(true);
                    }
                }
                Err(e) => result.failures.push(("requests".into(), e)),
            }
        }
        let mut unique = BTreeMap::new();
        for (repo, outside) in sources {
            if w.exclude.iter().any(|r| r.eq_ignore_ascii_case(&repo)) {
                continue;
            }
            match self.pulls(&repo) {
                Ok(rows) => {
                    for mut p in rows {
                        if !p.repo.eq_ignore_ascii_case(&repo) {
                            result.failures.push((repo.clone(), Failure::Mismatch));
                            break;
                        }
                        if outside && !p.direct {
                            continue;
                        }
                        p.outside = outside;
                        unique.insert(p.id, p);
                    }
                }
                Err(e) => result.failures.push((repo, e)),
            }
        }
        result.pulls = unique.into_values().collect();
        for p in &mut result.pulls {
            let rules = w.rules(&p.repo);
            if w.priority.metadata || rules.path.is_some() || rules.max_lines.is_some() {
                #[derive(Deserialize)]
                struct File {
                    filename: String,
                    changes: u64,
                }
                if let Ok(files) =
                    self.pages::<File>(&format!("/repos/{}/pulls/{}/files", p.repo, p.number))
                    && files.len() < 3000
                {
                    w.priority.count(
                        p,
                        files.into_iter().map(|f| (f.filename, f.changes)).collect(),
                    );
                }
            }
            if w.priority.metadata
                || rules.ci.is_some()
                || w.priority.ci != rednib_core::queue::Checks::Show
            {
                #[derive(Deserialize)]
                struct Status {
                    state: String,
                    total_count: u64,
                }
                if name(&p.revision)
                    && let Ok(r) = self
                        .transport
                        .get(&format!("/repos/{}/commits/{}/status", p.repo, p.revision))
                    && let Ok(status) = r.json::<Status>()
                    && status.total_count > 0
                {
                    p.ci = Some(
                        match status.state.as_str() {
                            "success" => "passed",
                            "pending" => "pending",
                            _ => "failed",
                        }
                        .into(),
                    );
                }
            }
            if w.priority.metadata
                || rules.status.is_some()
                || rules
                    .modes
                    .contains_key(&rednib_core::inbox::Mode::Participated)
            {
                #[derive(Deserialize)]
                struct Review {
                    user: Option<Person>,
                    state: String,
                }
                if let Ok(reviews) =
                    self.pages::<Review>(&format!("/repos/{}/pulls/{}/reviews", p.repo, p.number))
                {
                    p.participated = reviews.iter().any(|r| {
                        r.user
                            .as_ref()
                            .is_some_and(|u| u.login.eq_ignore_ascii_case(&self.account.login))
                    });
                    p.status = reviews.last().map(|r| r.state.to_lowercase());
                }
            }
        }
        if result.pulls.iter().any(|p| !p.team_ids.is_empty()) {
            match self.pages::<Team>("/user/teams") {
                Ok(teams) => {
                    for p in &mut result.pulls {
                        p.team = teams.iter().any(|t| p.team_ids.contains(&t.id));
                    }
                }
                Err(e) => result.failures.push(("Team membership".into(), e)),
            }
        }
        result
    }
    pub fn pulls(&self, repo: &str) -> Result<Vec<Pull>, Failure> {
        if !repository(repo) {
            return Err(Failure::Invalid);
        }
        self.pages::<Remote>(&format!("/repos/{repo}/pulls?state=open"))?
            .into_iter()
            .map(|row| row.convert(&self.account.login))
            .collect()
    }
}

use rednib_core::inbox::Pull;
#[derive(Default)]
pub struct Discovery {
    pub pulls: Vec<Pull>,
    pub failures: Vec<(String, Failure)>,
}
pub fn repository(value: &str) -> bool {
    value
        .split_once('/')
        .is_some_and(|(a, b)| name(a) && name(b))
}
pub fn parse_url(url: &str) -> Option<(String, u64)> {
    let path = url
        .strip_prefix("https://github.com/")?
        .trim_end_matches('/');
    let (repo, number) = path.split_once("/pull/")?;
    if !repository(repo) || !number.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some((repo.into(), number.parse().ok().filter(|n: &u64| *n > 0)?))
}
#[derive(Deserialize, Clone, Debug, serde::Serialize)]
pub struct Repo {
    pub id: u64,
    pub full_name: String,
    pub pushed_at: Option<String>,
}
#[derive(Deserialize)]
struct Person {
    login: String,
    #[serde(rename = "type")]
    kind: Option<String>,
}
#[derive(Deserialize)]
struct Ref {
    sha: String,
    #[serde(rename = "ref")]
    branch: String,
    repo: Option<Repo>,
}
#[derive(Deserialize)]
struct Label {
    name: String,
}
#[derive(Deserialize)]
struct Team {
    id: u64,
}
#[derive(Deserialize)]
struct Remote {
    // An unavailable or malformed optional extension must not drop the PR.
    stack: Option<serde_json::Value>,
    state: String,
    merged_at: Option<String>,
    #[serde(default)]
    requested_teams: Vec<Team>,
    id: u64,
    number: u64,
    title: String,
    body: Option<String>,
    user: Person,
    draft: bool,
    created_at: String,
    updated_at: String,
    head: Ref,
    base: Ref,
    labels: Vec<Label>,
    requested_reviewers: Vec<Person>,
    assignees: Vec<Person>,
}
fn membership(raw: serde_json::Value) -> Option<rednib_core::inbox::Membership> {
    #[derive(Deserialize)]
    struct Native {
        id: u64,
        number: u64,
        position: u32,
        size: u32,
        base: Ref,
    }
    let s: Native = serde_json::from_value(raw).ok()?;
    if s.id == 0
        || s.number == 0
        || s.position == 0
        || s.position > s.size
        || s.base.branch.is_empty()
        || s.base.branch.chars().any(char::is_control)
    {
        return None;
    }
    Some(rednib_core::inbox::Membership {
        origin: Default::default(),
        id: s.id,
        number: s.number,
        position: s.position,
        size: s.size,
        base: s.base.branch,
        revision: s.base.sha.try_into().ok()?,
    })
}
impl Remote {
    fn convert(self, login: &str) -> Result<Pull, Failure> {
        let repo = self.base.repo.ok_or(Failure::Invalid)?;
        let me = |u: &Person| u.login.eq_ignore_ascii_case(login);
        Ok(Pull {
            stack: self.stack.and_then(membership),
            outcome: if self.merged_at.is_some() {
                Some("merged".into())
            } else if self.state == "closed" {
                Some("closed".into())
            } else {
                None
            },
            team_ids: self.requested_teams.into_iter().map(|t| t.id).collect(),
            id: self.id,
            number: self.number,
            repo: repo.full_name,
            repo_id: repo.id,
            title: self.title,
            body: self.body.unwrap_or_default(),
            author: self.user.login,
            bot: self.user.kind.as_deref() == Some("Bot"),
            draft: self.draft,
            created: self.created_at,
            updated: self.updated_at,
            revision: self.head.sha,
            fork: self
                .head
                .repo
                .filter(|r| r.id != repo.id)
                .map(|r| r.full_name),
            target_revision: self.base.sha,
            source: self.head.branch,
            target: self.base.branch,
            labels: self.labels.into_iter().map(|l| l.name).collect(),
            direct: self.requested_reviewers.iter().any(me),
            assigned: self.assignees.iter().any(me),
            ..Default::default()
        })
    }
}

#[derive(Clone, Deserialize, serde::Serialize, Debug, PartialEq, Eq)]
pub struct Entry {
    pub path: String,
    pub sha: rednib_core::comparison::Commit,
    pub mode: String,
    pub size: Option<u64>,
}
#[derive(Deserialize, serde::Serialize, Debug, Clone, PartialEq, Eq)]
pub struct Listing {
    pub tree: Vec<Entry>,
    pub truncated: bool,
}
impl Github {
    pub fn tree(
        &self,
        repo: &str,
        revision: &rednib_core::comparison::Commit,
    ) -> Result<Listing, Failure> {
        if !repository(repo) {
            return Err(Failure::Invalid);
        }
        let mut listing: Listing = self
            .transport
            .get(&format!(
                "/repos/{repo}/git/trees/{}?recursive=1",
                revision.id()
            ))?
            .json()
            .map_err(|_| Failure::Invalid)?;
        listing.tree.retain(|item| item.mode != "040000");
        Ok(listing)
    }
    pub fn blob(&self, repo: &str, entry: &Entry, limit: u64) -> Result<Vec<u8>, Failure> {
        use std::io::Read;
        if !repository(repo) || entry.mode == "160000" || entry.size.is_some_and(|n| n > limit) {
            return Err(Failure::Invalid);
        }
        let mut bytes = Vec::new();
        self.transport
            .request(
                &format!("/repos/{repo}/git/blobs/{}", entry.sha.id()),
                None,
                true,
            )?
            .take(limit + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| Failure::Offline)?;
        if bytes.len() as u64 > limit || entry.size.is_some_and(|s| s != bytes.len() as u64) {
            return Err(Failure::Invalid);
        }
        Ok(bytes)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{Read, Write},
        net::TcpListener,
        thread,
    };
    pub(super) fn fake(login: &str, replies: Vec<&str>) -> Result<Github, Failure> {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let replies = replies.into_iter().map(str::to_owned).collect::<Vec<_>>();
        thread::spawn(move || {
            for reply in replies {
                let (link, body) = match reply.strip_prefix("NEXT:") {
                    Some(body) => ("Link: <https://else.invalid/>; rel=\"next\"\r\n", body),
                    None => ("", reply.as_str()),
                };
                let (mut socket, _) = listener.accept().unwrap();
                let mut request = [0; 4096];
                let n = socket.read(&mut request).unwrap();
                assert!(String::from_utf8_lossy(&request[..n]).starts_with("GET /"));
                write!(
                    socket,
                    "HTTP/1.1 200 OK\r\n{link}Connection: close\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
        });
        let home = tempfile::tempdir().unwrap();
        let mut gh = Command::new("/bin/sh");
        gh.env_clear().env("HOME", home.path()).args([
            "-c",
            "test \"$1\" = auth && test \"$2\" = token && echo synthetic-secret",
            "gh",
        ]);
        ReadSession::default().verify(login, gh, &url)
    }
    const WHO: &str = r#"{"id":7,"login":"sam"}"#;
    #[test]
    fn reads_reverify_rotated_and_rejected_credentials() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let server = thread::spawn(move || {
            for (path, status) in [
                ("/user", 200),
                ("/user", 200),
                ("/repos/org/ui/pulls/9", 401),
                ("/user", 200),
            ] {
                let (mut socket, _) = listener.accept().unwrap();
                let mut buf = [0; 4096];
                let n = socket.read(&mut buf).unwrap();
                assert!(String::from_utf8_lossy(&buf[..n]).starts_with(&format!("GET {path} ")));
                write!(socket,"HTTP/1.1 {status} Test\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{WHO}",WHO.len()).unwrap();
            }
        });
        let session = ReadSession::default();
        let read = |token: &str| session.with_token("sam", token.to_owned(), &url).unwrap();
        let first = read("first");
        let same = read("first");
        assert!(std::sync::Arc::ptr_eq(
            &first.transport.rejected,
            &same.transport.rejected
        ));
        let rotated = read("second");
        assert!(std::sync::Arc::ptr_eq(&first.pages.0, &same.pages.0));
        assert!(!std::sync::Arc::ptr_eq(&first.pages.0, &rotated.pages.0));
        assert!(!std::sync::Arc::ptr_eq(
            &first.comparisons,
            &rotated.comparisons
        ));
        assert_eq!(rotated.pull("org/ui", 9).err(), Some(Failure::Rejected));
        assert_eq!(read("second").account.id, 7);
        server.join().unwrap();
    }
    #[test]
    fn hosted_coverage_matches_returned_paths() {
        for (count, omitted, expected) in [
            (0, false, "Empty comparison"),
            (299, false, "Hosted diff"),
            (300, false, "Truncated file list"),
            (2, true, "Partial: missing patches"),
        ] {
            let files = (0..count)
                .map(|i| {
                    let mut file =
                        serde_json::json!({"filename":format!("src/{i}"),"status":"modified"});
                    if !omitted || i != 0 {
                        file["patch"] = "@@ -1 +1 @@\n-a\n+b".into()
                    }
                    file
                })
                .collect::<Vec<_>>();
            let p = Pull {
                repo: "org/ui".into(),
                target_revision: "a".repeat(40),
                revision: "b".repeat(40),
                ..Default::default()
            };
            let body=serde_json::json!({"base_commit":{"sha":p.target_revision},"merge_base_commit":{"sha":p.target_revision},"files":files}).to_string();
            let mut replies = vec![WHO, body.as_str(), body.as_str()];
            if expected != "Hosted diff" {
                replies.push(&body);
            }
            let api = fake("sam", replies).unwrap();
            let (diff, hit) = api.open_comparison(&p).unwrap();
            assert!(!hit);
            assert_eq!(
                api.reader().open_comparison(&p).unwrap().1,
                expected == "Hosted diff"
            );
            assert!(
                !api.open_comparison(&Pull {
                    repo_id: 77,
                    ..p.clone()
                })
                .unwrap()
                .1
            );
            assert_eq!(diff.coverage(), expected);
            assert_eq!(diff.files.len(), count);
            for (i, file) in diff.files.iter().enumerate() {
                assert_eq!(file.filename, format!("src/{i}"))
            }
        }
    }
    #[test]
    fn pinned_compare_rejects_a_different_target() {
        let body = r#"{"base_commit":{"sha":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"},"merge_base_commit":{"sha":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"},"files":[{"filename":"lib.rs","status":"modified","patch":"@@ -1 +1 @@\n-old\n+new"}]}"#;
        let api = fake("sam", vec![WHO, body, body]).unwrap();
        let mut p = Pull {
            repo: "org/ui".into(),
            target_revision: "a".repeat(40),
            revision: "c".repeat(40),
            ..Default::default()
        };
        let diff = api.comparison(&p).unwrap();
        assert_eq!(diff.pins.base.short(), "bbbbbbbb");
        assert_eq!(diff.files[0].diff().lines[1].text, "new");
        p.target_revision = "d".repeat(40);
        assert_eq!(api.comparison(&p), Err(Failure::Mismatch));
    }
    #[test]
    fn page_two_is_required_and_never_follows_foreign_links() {
        let first = r#"NEXT:[{"id":1,"full_name":"org/a"}]"#;
        let api = fake("sam", vec![WHO, first, r#"[{"id":2,"full_name":"org/b"}]"#]).unwrap();
        assert_eq!(api.repositories().unwrap().len(), 2);
        let api = fake("sam", vec![WHO, first, "broken"]).unwrap();
        assert_eq!(api.repositories().unwrap_err(), Failure::Invalid);
    }
    #[test]
    fn native_membership_survives_cache_and_partial_visibility() {
        let mut row = serde_json::json!({
            "id":91,"number":9,"state":"open","user":{"login":"ren"},"title":"Keep focus",
            "draft":false,"created_at":"","updated_at":"","head":{"sha":"a".repeat(40),"ref":"topic","repo":{"id":2,"full_name":"ren/ui"}},
            "base":{"sha":"b".repeat(40),"ref":"parent","repo":{"id":1,"full_name":"org/ui"}},
            "assignees":[],"labels":[],"requested_reviewers":[],
            "stack":{"id":313,"number":42,"position":2,"size":3,"base":{"ref":"main","sha":"c".repeat(40)}}
        });
        let list = serde_json::json!([row]).to_string();
        let single = row.to_string();
        let api = fake("sam", vec![WHO, &list, &single]).unwrap();
        let pulls = api.pulls("org/ui").unwrap();
        assert_eq!(pulls[0], api.pull("org/ui", 9).unwrap());
        let home = tempfile::tempdir().unwrap();
        let mut cache = crate::cache::Cache::open(home.path(), "sam").unwrap();
        cache.coordinate("org/ui", 1).unwrap();
        cache.commit(7, "org/ui", &pulls, 1).unwrap();
        let cached = cache.load("org/ui").unwrap().unwrap();
        let pull = &cached.pulls[0];
        assert_eq!(
            pull.row(1).inbox_row.unwrap().branches,
            "ren/ui:topic -> parent"
        );
        let member = pull.row(1).inbox_row.unwrap().stack.unwrap();
        assert_eq!(
            (member.id, member.number, member.position, member.size),
            (313, 42, 2, 3)
        );
        assert_eq!(member.base, "main");
        assert_eq!(member.revision.id(), "c".repeat(40));
        assert_eq!(pull.target, "parent");
        assert_eq!(pull.target_revision, "b".repeat(40));
        let valid = row["stack"].clone();
        for (key, value) in [
            ("id", 0),
            ("number", 0),
            ("position", 0),
            ("position", 4),
            ("size", 0),
        ] {
            row["stack"] = valid.clone();
            row["stack"][key] = value.into();
            assert!(membership(row["stack"].clone()).is_none());
        }
        for bad in [
            serde_json::json!({}),
            serde_json::json!(null),
            serde_json::json!("unknown"),
        ] {
            row["stack"] = bad;
            let pull = serde_json::from_value::<Remote>(row.clone())
                .unwrap()
                .convert("sam")
                .unwrap();
            assert!(pull.stack.is_none());
            assert_eq!(pull.number, 9);
        }
        for (name, sha) in [
            ("", "a".repeat(40)),
            ("bad\nref", "a".repeat(40)),
            ("main", "short".into()),
        ] {
            let mut invalid = valid.clone();
            invalid["base"] = serde_json::json!({"ref":name,"sha":sha});
            assert!(membership(invalid).is_none());
        }
    }
    #[test]
    fn simulated_connected_inbox() {
        let body = r#"[{"id":91,"number":9,"state":"open","user":{"login":"ren"},"title":"Keep focus","body":null,"draft":true,"created_at":"2026-01-01T00:00:00Z","updated_at":"2026-01-01T00:00:00Z","head":{"sha":"abcd","ref":"topic"},"base":{"sha":"1234","ref":"main","repo":{"id":1,"full_name":"org/ui"}},"assignees":[],"labels":[],"requested_reviewers":[{"login":"sam"}]}]"#;
        let api = fake("sam", vec![WHO, body]).unwrap();
        let workspace = crate::config::Workspace {
            repositories: vec!["org/ui".into()],
            ..Default::default()
        };
        let batch = api.discover(&workspace);
        assert!(batch.failures.is_empty());
        let p = &batch.pulls[0];
        assert_eq!(
            workspace.rules(&p.repo).reasons(p, "sam"),
            ["Direct request"]
        );
        assert_eq!(
            rednib_core::alerts::changes(None, p),
            [rednib_core::alerts::Event::Direct]
        );
    }
    #[test]
    fn validates_origin_and_complete_path() {
        assert_eq!(
            parse_url("https://github.com/org/api/pull/9"),
            Some(("org/api".into(), 9))
        );
        for bad in [
            "https://github.com@else.org/a/b/pull/1",
            "https://github.com/a/../pull/1",
            "https://github.com/a/b/pull/0",
            "https://github.com/a/b/pull/1/files",
        ] {
            assert!(parse_url(bad).is_none());
        }
    }
    #[test]
    fn combines_sources_and_keeps_failures_separate() {
        let api=fake("sam",vec![WHO,r#"[{"id":1,"full_name":"org/a"},{"id":2,"full_name":"org/skip"},{"id":3,"full_name":"org/b"}]"#,"[]","invalid"]).unwrap();
        let result = api.discover(&crate::config::Workspace {
            repositories: vec!["Org/A".into()],
            organizations: vec!["org".into()],
            exclude: vec!["org/skip".into()],
            ..Default::default()
        });
        assert_eq!(result.failures, vec![("org/b".into(), Failure::Invalid)]);
    }
    #[test]
    fn reads_repository_metadata_and_rejects_invalid_paths() {
        let api = fake(
            "sam",
            vec![WHO, r#"[{"id":9,"full_name":"sam/editor"}]"#, "[]"],
        )
        .unwrap();
        let repo = api.repositories().unwrap().remove(0);
        assert!(api.pulls(&repo.full_name).unwrap().is_empty());
        assert_eq!(api.pulls("sam/../user"), Err(Failure::Invalid));
    }
    #[test]
    fn verifies_before_exposing_client() {
        let mut api = fake("sam", vec![WHO]).unwrap();
        api.cancel_when(std::sync::Arc::new(std::sync::atomic::AtomicBool::new(
            true,
        )));
        assert_eq!(api.repositories().unwrap_err(), Failure::Offline);
        assert_eq!(fake("SAM", vec![WHO]).unwrap().account.id, 7);
        let error = fake("other", vec![WHO]).err().unwrap();
        assert_eq!(error, Failure::Mismatch);
        assert!(!error.advice().contains("synthetic-secret"));
    }
}
mod discussions;
mod publish;
