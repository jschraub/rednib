use crate::{
    github::{name, repository},
    settings::{Settings, Theme},
};
use schemars::JsonSchema;
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};
use toml::Value;

#[derive(Clone, Copy, Deserialize)]
#[serde(try_from = "String")]
pub struct Accent(pub [u8; 3]);

impl Accent {
    pub const ROSE: Self = Self([255, 145, 200]);
}

impl TryFrom<String> for Accent {
    type Error = &'static str;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        const INVALID: &str = "Expected an accent color in #RRGGBB format";
        let digits = value
            .strip_prefix('#')
            .filter(|s| s.len() == 6 && s.bytes().all(|b| b.is_ascii_hexdigit()))
            .ok_or(INVALID)?;
        let [_, r, g, b] = u32::from_str_radix(digits, 16)
            .map_err(|_| INVALID)?
            .to_be_bytes();
        Ok(Self([r, g, b]))
    }
}

#[derive(Clone, Default, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Appearance {
    /// Seconds to show routine confirmations. Zero keeps the latest one visible.
    pub confirmation_seconds: Option<u16>,
    /// Hotkeys, cursor and multi-line selection marker. Defaults to #FF91C8.
    #[schemars(with = "Option<String>", regex(pattern = r"^#[0-9A-Fa-f]{6}$"))]
    pub accent: Option<Accent>,
    pub preset: Option<Theme>,
    pub footer: Option<bool>,
    pub icons: Option<bool>,
    pub mouse: Option<bool>,
}
pub use rednib_core::criteria::Review;
#[derive(Clone, Default, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct Writing {
    pub model: Option<String>,
    pub on_accept: Option<bool>,
    pub style: Option<String>,
}
impl Writing {
    fn overlay(&mut self, other: &Self) {
        if other.style.is_some() {
            self.style.clone_from(&other.style)
        }
        if other.model.is_some() {
            self.model.clone_from(&other.model)
        }
        self.on_accept = other.on_accept.or(self.on_accept);
    }
}
#[derive(Clone, Default, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Override {
    pub fetch: Option<crate::strategy::Fetch>,
    pub alerts: Option<rednib_core::alerts::Alerts>,
    pub discovery: Option<rednib_core::inbox::Rules>,
    pub appearance: Appearance,
    pub review: Review,
    pub writing: Writing,
}
#[derive(Clone, Default, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Workspace {
    pub stacks: BTreeMap<String, Vec<Vec<u64>>>,
    pub max_reviews: Option<std::num::NonZeroUsize>,
    pub restore_review: bool,
    pub draft_editor: Vec<String>,
    pub restrict_export: bool,
    pub fetch: crate::strategy::Fetch,
    pub alerts: rednib_core::alerts::Alerts,
    pub sync: Schedule,
    pub views: BTreeMap<String, String>,
    pub priority: rednib_core::queue::Priority,
    pub discovery: rednib_core::inbox::Rules,
    pub organizations: Vec<String>,
    pub exclude: Vec<String>,
    pub account_requests: bool,
    pub id: Option<String>,
    pub credentials: BTreeMap<String, Credential>,
    pub github: Option<String>,
    pub gitlab: Option<String>,
    pub gitlab_project: Option<String>,
    pub gitlab_dependencies: bool,
    pub gitlab_projects: Vec<String>,
    pub gitlab_groups: Vec<String>,
    pub gitlab_exclude: Vec<String>,
    pub gitlab_token_env: Option<String>,
    pub repositories: Vec<String>,
    pub appearance: Appearance,
    pub review: Review,
    pub writing: Writing,
    pub overrides: BTreeMap<String, Override>,
}
#[derive(Clone, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Schedule {
    pub inbox: i64,
    pub review: i64,
    pub discovery: i64,
}
impl Default for Schedule {
    fn default() -> Self {
        Self {
            inbox: 300,
            review: 120,
            discovery: 3600,
        }
    }
}
impl Workspace {
    pub fn credential_for(&self, login: &str) -> Credential {
        self.credentials
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(login))
            .map(|(_, source)| source.clone())
            .unwrap_or_default()
    }
    pub fn fetch_for(&self, repo: &str) -> &crate::strategy::Fetch {
        self.overrides
            .get(repo)
            .and_then(|r| r.fetch.as_ref())
            .unwrap_or(&self.fetch)
    }
    pub fn rules(&self, repo: &str) -> &rednib_core::inbox::Rules {
        self.overrides
            .get(repo)
            .and_then(|o| o.discovery.as_ref())
            .unwrap_or(&self.discovery)
    }
}
#[derive(Clone, Default, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Credential {
    #[default]
    Gh,
    Environment(String),
    Command(Vec<String>),
    Keyring(String),
}
pub struct Resolved {
    global_writing: Writing,
    global_review: Review,
    pub settings: Settings,
    pub workspace: Workspace,
    pub label: String,
    pub explanation: String,
}
impl Resolved {
    /// Only the user's global or workspace settings can enable a live runtime.
    /// Repository overrides, profiles and saved setup can refine a review later.
    pub fn opencode_enabled(&self) -> bool {
        let local = &self.workspace.review;
        let global = &self.global_review;
        local.agent.as_deref().or(global.agent.as_deref()) == Some("opencode")
            && local
                .model
                .as_deref()
                .or(global.model.as_deref())
                .and_then(crate::managed::installed::model_id)
                .is_some()
    }

    pub fn wording_on_accept(&self, repo: &str) -> bool {
        self.writing(repo).on_accept.unwrap_or(true)
    }
    pub fn writing(&self, repo: &str) -> Writing {
        let mut writing = self.global_writing.clone();
        writing.overlay(&self.workspace.writing);
        if let Some(exact) = self.workspace.overrides.get(repo) {
            writing.overlay(&exact.writing);
        }
        writing
    }
    pub fn criteria(
        &self,
        repo: &str,
        setup: &rednib_core::criteria::Setup,
    ) -> Result<rednib_core::criteria::Effective, String> {
        let empty = Review::default();
        let exact = self
            .workspace
            .overrides
            .get(repo)
            .map_or(&empty, |o| &o.review);
        rednib_core::criteria::resolve(
            &self.settings.profiles,
            &[
                ("global", &self.global_review),
                ("workspace", &self.workspace.review),
                ("repository", exact),
                ("review", &setup.review),
            ],
            setup.reset_builtin,
        )
    }
}

fn merge(base: &mut Value, patch: Value) {
    if let (Value::Table(a), Value::Table(b)) = (&mut *base, &patch) {
        for (key, value) in b {
            if let Some(prev) = a.get_mut(key) {
                merge(prev, value.clone());
            } else {
                a.insert(key.clone(), value.clone());
            }
        }
    } else {
        *base = patch;
    }
}
fn relative(dir: &Path, path: &str) -> PathBuf {
    match path.strip_prefix("~/").zip(std::env::var_os("HOME")) {
        Some((tail, home)) => PathBuf::from(home).join(tail),
        None => dir.join(path),
    }
}
fn paths(dir: &Path, node: &mut Value) {
    if let Value::Table(fields) = node {
        for (key, v) in fields {
            match (key.as_str(), v) {
                ("style", Value::String(path)) => *path = relative(dir, path).display().to_string(),
                ("criteria" | "skills", Value::Array(items)) => {
                    for item in items {
                        if let Value::String(path) = item
                            && (key == "criteria" || path.contains('/'))
                        {
                            *path = relative(dir, path).display().to_string();
                        }
                    }
                }
                (_, v) => paths(dir, v),
            }
        }
    }
}
fn read(
    file: &Path,
    depth: usize,
    base: &mut Value,
    sources: &mut Vec<String>,
) -> Result<(), String> {
    if depth > 12 || sources.len() > 64 {
        return Err("Check recursive or excessive includes".into());
    }
    let text = fs::read_to_string(file).map_err(|_| format!("Cannot read {}", file.display()))?;
    let issue = |e: toml::de::Error| {
        let line = text[..e.span().map_or(0, |s| s.start)]
            .lines()
            .count()
            .max(1);
        let reason = if e.message().starts_with("unknown field") {
            e.message().split(',').next().unwrap_or("Unknown key")
        } else {
            "Check key, syntax and type"
        };
        format!("{}:{line}: {reason}", file.display())
    };
    let parsed: Settings = toml::from_str(&text).map_err(issue)?;
    let dir = file.parent().unwrap_or(Path::new("."));
    for path in parsed.include {
        read(&relative(dir, &path), depth + 1, base, sources)?;
    }
    let mut value: Value = toml::from_str(&text).map_err(issue)?;
    paths(dir, &mut value);
    sources.push(file.display().to_string());
    merge(base, value);
    Ok(())
}
pub fn resolve(file: &Path, label: Option<&str>, repo: Option<&str>) -> Result<Resolved, String> {
    let mut raw = Value::Table(Default::default());
    let mut sources = vec![];
    if file.try_exists().map_err(|_| "Cannot inspect config")? {
        read(file, 0, &mut raw, &mut sources)?;
    }
    let local = file.with_file_name("config.local.toml");
    if local != file && local.exists() {
        read(&local, 0, &mut raw, &mut sources)?;
    }
    let mut settings: Settings = raw
        .try_into()
        .map_err(|_| "Invalid combined configuration")?;
    if settings.workspace.is_some() && !settings.workspaces.is_empty() {
        return Err("Use either workspace or workspaces".into());
    }
    let mut ids = std::collections::BTreeSet::new();
    for (key, w) in &settings.workspaces {
        if !ids.insert(w.id.as_ref().unwrap_or(key).to_ascii_lowercase()) {
            return Err("Duplicate workspace ID".into());
        }
        if !name(key) {
            return Err("Invalid workspace name".into());
        }
        validate(w)?;
    }
    let (label, workspace) = if settings.workspaces.is_empty() {
        if label.is_some_and(|s| s != "default") {
            return Err("Unknown workspace".into());
        }
        (
            "default".to_string(),
            settings.workspace.clone().unwrap_or_default(),
        )
    } else {
        let key = label
            .or_else(|| {
                (settings.workspaces.len() == 1)
                    .then(|| settings.workspaces.keys().next().unwrap().as_str())
            })
            .ok_or("Select --workspace NAME")?;
        (
            key.into(),
            settings
                .workspaces
                .get(key)
                .ok_or("Unknown workspace")?
                .clone(),
        )
    };
    validate(&workspace)?;
    for (key, profile) in &settings.profiles {
        if !name(key) || profile.profile.is_some() {
            return Err("Use a valid profile name without profile inheritance".into());
        }
    }
    let global_review = settings.review.clone();
    let global_writing = settings.writing.clone();
    let exact = repo
        .or_else(|| workspace.repositories.first().map(String::as_str))
        .and_then(|r| workspace.overrides.get(r))
        .cloned()
        .unwrap_or_default();
    let mut explanation = format!("Workspace {label}; files in order: {}", sources.join(", "));
    let mut accent = None;
    let mut confirmation_seconds = None;
    let mut layers = Vec::new();
    for (scope, appearance, review, writing) in [
        (
            "global",
            &settings.appearance,
            &global_review,
            &settings.writing.clone(),
        ),
        (
            "workspace",
            &workspace.appearance,
            &workspace.review,
            &workspace.writing,
        ),
        (
            "repository",
            &exact.appearance,
            &exact.review,
            &exact.writing,
        ),
    ] {
        settings.footer = appearance.footer.or(settings.footer);
        accent = appearance.accent.or(accent);
        confirmation_seconds = appearance.confirmation_seconds.or(confirmation_seconds);
        let [r, g, b] = accent.unwrap_or(Accent::ROSE).0;
        settings.icons = appearance.icons.or(settings.icons);
        settings.theme = appearance.preset.or(settings.theme);
        settings.mouse = appearance.mouse.or(settings.mouse);
        settings.writing.overlay(writing);
        layers.push((scope, review));
        settings.review =
            rednib_core::criteria::resolve(&settings.profiles, &layers, false)?.review;
        explanation.push_str(&format!(
            "\n{scope}: footer={} mouse={} theme={:?} icons={} accent=#{r:02X}{g:02X}{b:02X} retries={} skills={} criteria={}",
            settings.footer.unwrap_or(true),
            settings.mouse.unwrap_or(true),
            settings.theme.unwrap_or_default(),
            settings.icons.unwrap_or(true),
            settings.review.max_retries.unwrap_or(0),
            settings.review.skills.as_ref().map_or(0, Vec::len),
            settings.review.criteria.as_ref().map_or(0, Vec::len)
        ));
    }
    settings.appearance.accent = accent;
    settings.appearance.confirmation_seconds = confirmation_seconds;
    explanation.push_str(&format!(
        "\nProfile {}: {:?}, {:?}, {:?}, {:?}, positive={}",
        settings.review.profile.as_deref().unwrap_or_default(),
        settings.review.depth.unwrap(),
        settings.review.focus.as_deref().unwrap_or_default(),
        settings.review.scope.unwrap(),
        settings.review.reporting.unwrap(),
        settings.review.positive.unwrap()
    ));
    Ok(Resolved {
        global_writing,
        global_review,
        settings,
        workspace,
        label,
        explanation,
    })
}
fn validate(w: &Workspace) -> Result<(), String> {
    if w.gitlab.as_deref().is_some_and(|v| !name(v))
        || w.gitlab_project
            .as_deref()
            .is_some_and(|v| !crate::gitlab::project(v))
        || w.gitlab_token_env.as_deref().is_some_and(|v| !name(v))
        || w.gitlab_projects
            .iter()
            .chain(&w.gitlab_exclude)
            .any(|p| !crate::gitlab::project(p))
        || w.gitlab_groups
            .iter()
            .any(|g| !name(g) && !crate::gitlab::project(g))
        || (w.gitlab.is_none()
            && (w.gitlab_project.is_some()
                || w.gitlab_token_env.is_some()
                || !w.gitlab_projects.is_empty()
                || !w.gitlab_groups.is_empty()
                || !w.gitlab_exclude.is_empty()))
    {
        return Err("Check GitLab login, project path and credential variable".into());
    }
    let mut accounts = std::collections::HashSet::new();
    if w.credentials
        .keys()
        .any(|login| !accounts.insert(login.to_ascii_lowercase()))
    {
        return Err("Duplicate GitHub credential sources. Account names ignore case.".into());
    }
    for a in
        std::iter::once(&w.alerts).chain(w.overrides.values().filter_map(|o| o.alerts.as_ref()))
    {
        if a.command
            .first()
            .is_some_and(|p| !Path::new(p).is_absolute())
            || a.command.iter().any(|s| s.contains('\0'))
        {
            return Err("Alert commands require an absolute executable path".into());
        }
    }
    if [w.sync.inbox, w.sync.review, w.sync.discovery]
        .iter()
        .any(|v| !(1..=86400).contains(v))
    {
        return Err("Use sync intervals from 1 to 86400 seconds".into());
    }
    for query in w.views.values() {
        rednib_core::view::View {
            query: query.clone(),
            ..Default::default()
        }
        .matches(&Default::default(), 0)?;
    }
    if !w.priority.bands.is_sorted() {
        return Err("Sort priority bands in ascending order".into());
    }
    if w.organizations.iter().any(|org| !name(org)) || w.exclude.iter().any(|r| !repository(r)) {
        return Err("Invalid organization or excluded repository".into());
    }
    if w.id.as_deref().is_some_and(|s| !name(s))
        || w.credentials.iter().any(|(login, source)| {
            !name(login)
                || match source {
                    Credential::Command(cmd) => {
                        cmd.first().is_none_or(|p| !Path::new(p).is_absolute())
                            || cmd.iter().any(|a| a.contains('\0'))
                    }
                    Credential::Environment(var) => !name(var),
                    Credential::Keyring(service) => !name(service),
                    Credential::Gh => false,
                }
        })
    {
        return Err(
            "Check workspace ID and credential references. Use absolute command paths.".into(),
        );
    }
    if w.github.as_deref().is_some_and(|s| !name(s))
        || w.repositories.iter().any(|r| !repository(r))
        || w.overrides
            .keys()
            .any(|r| !repository(r) && (w.gitlab.is_none() || !crate::gitlab::project(r)))
    {
        return Err("Check GitHub login and OWNER/REPO references".into());
    }
    Ok(())
}
pub fn schema() -> String {
    serde_json::to_string_pretty(&schemars::schema_for!(Settings)).unwrap()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ambiguous_and_renamed_workspaces() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("config.toml");
        fs::write(
            &f,
            "[workspaces.work]\nid='org-a'\n[workspaces.home]\nid='personal'",
        )
        .unwrap();
        assert!(resolve(&f, None, None).is_err());
        let original = resolve(&f, Some("work"), None).unwrap().workspace.id;
        fs::write(
            &f,
            "[workspaces.work]\nid='org-b'\n[workspaces.old]\nid='org-a'",
        )
        .unwrap();
        assert_eq!(
            resolve(&f, Some("old"), None).unwrap().workspace.id,
            original
        );
        assert_ne!(
            resolve(&f, Some("work"), None).unwrap().workspace.id,
            original
        );
    }
    #[test]
    fn gitlab_project_settings_are_bound_to_the_login() {
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join("config.toml");
        for text in [
            "gitlab='-bad'",
            "gitlab_groups=['team']",
            "gitlab='sam'\ngitlab_groups=['team/../other']",
            "gitlab='sam'\ngitlab_exclude=['team']",
            "gitlab='sam'\ngitlab_project='team/../api'",
            "gitlab_token_env='TOKEN'",
            "gitlab='sam'\ngitlab_token_env='bad key'",
        ] {
            fs::write(&file, format!("[workspace]\n{text}")).unwrap();
            assert!(resolve(&file, None, None).is_err());
        }
        fs::write(
            &file,
            "[workspace]\ngitlab='sam'\ngitlab_project='team/group/api'\ngitlab_token_env='TOKEN'",
        )
        .unwrap();
        assert_eq!(
            resolve(&file, None, None)
                .unwrap()
                .workspace
                .gitlab_project
                .as_deref(),
            Some("team/group/api")
        );
    }
    #[test]
    fn reject_ambiguous_github_credentials() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(
            &path,
            "[workspace.credentials]\nsam='gh'\nSam={environment='SAM_TOKEN'}",
        )
        .unwrap();
        assert!(resolve(&path, None, None).is_err());
        fs::write(
            &path,
            "[workspace.credentials]\nSam={environment='SAM_TOKEN'}",
        )
        .unwrap();
        let w = resolve(&path, None, None).unwrap().workspace;
        assert!(matches!(w.credential_for("sam"),Credential::Environment(key) if key=="SAM_TOKEN"));
        assert!(matches!(w.credential_for("ren"), Credential::Gh));
    }
    #[test]
    fn accent_inherits_and_rejects_invalid_colors() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(&path,"[appearance]\naccent='#1234ab'\n[workspace.overrides.'org/api'.appearance]\naccent='#00CC88'").unwrap();
        let global = resolve(&path, None, None).unwrap();
        assert!(global.explanation.contains("accent=#1234AB"));
        let repo = resolve(&path, None, Some("org/api")).unwrap();
        assert!(repo.explanation.contains("accent=#00CC88"));
        for bad in ["123456", "#123", "#aaaaag", "#12345678", "#+12345"] {
            fs::write(&path, format!("[appearance]\naccent='{bad}'")).unwrap();
            assert!(resolve(&path, None, None).is_err());
        }
    }

    #[test]
    fn review_model_uses_profile_workspace_and_repository_precedence() {
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join("config.toml");
        fs::write(&file,"[review]\nprofile='backend'\n[profiles.backend]\nmodel='openai/profile'\n[workspace.review]\nmodel='openai/work'\n[workspace.overrides.'org/api'.review]\nmodel='openai/repo'").unwrap();
        let cfg = resolve(&file, None, Some("org/api")).unwrap();
        let mut setup = rednib_core::criteria::Setup::default();
        let repo = cfg.criteria("org/api", &setup).unwrap();
        assert_eq!(repo.review.model.as_deref(), Some("openai/repo"));
        assert_eq!(repo.sources["model"], "repository");
        assert_eq!(
            cfg.criteria("org/other", &setup)
                .unwrap()
                .review
                .model
                .as_deref(),
            Some("openai/work")
        );
        setup.review.profile = Some("backend".into());
        assert_eq!(
            cfg.criteria("org/api", &setup)
                .unwrap()
                .review
                .model
                .as_deref(),
            Some("openai/profile")
        );
        setup.review.model = Some("openai/local".into());
        assert_eq!(
            cfg.criteria("org/api", &setup)
                .unwrap()
                .review
                .model
                .as_deref(),
            Some("openai/local")
        );
    }
    #[test]
    fn selected_profile_replaces_earlier_profile_without_leaking_fields() {
        use rednib_core::criteria::*;
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("config.toml");
        let text = "[review]\nprofile='backend'\nskills=['review']\n[profiles.backend]\npositive=true\ndepth='thorough'\n[profiles.quick]\nfocus=['security']\n[workspace.review]\nreporting='exhaustive'\n[workspace.overrides.'org/api'.review]\nprofile='quick'\nskills=[]\ndepth='standard'";
        fs::write(&f, text).unwrap();
        let config = super::resolve(&f, None, Some("org/api")).unwrap();
        let r = &config.settings.review;
        assert_eq!(r.positive, Some(false));
        assert_eq!(r.depth, Some(Depth::Standard));
        assert_eq!(r.focus, Some(vec![Focus::Security]));
        assert_eq!(r.skills, Some(vec![]));
        assert_eq!(r.reporting, Some(Reporting::Significant));
        let mut setup = Setup {
            reset_builtin: true,
            ..Default::default()
        };
        let reset = config.criteria("org/api", &setup).unwrap();
        assert_eq!(
            reset.review.focus,
            Some(vec![Focus::Correctness, Focus::ErrorHandling])
        );
        assert_eq!(reset.sources["depth"], "repository");
        setup.review.profile = Some("backend".into());
        setup.review.focus = Some(vec![]);
        let switched = config.criteria("org/other", &setup).unwrap();
        assert_eq!(switched.review.reporting, Some(Reporting::Exhaustive));
        assert_eq!(switched.review.focus, Some(vec![]));
        assert_eq!(switched.review.positive, Some(true));
        assert_eq!(fs::read_to_string(&f).unwrap(), text);
        for invalid in [
            "[profiles.x]\nprofile='quick'",
            "[review]\nprofile='missing'",
            "[review]\ndepth='unsafe'",
        ] {
            fs::write(&f, invalid).unwrap();
            assert!(super::resolve(&f, None, None).is_err());
        }
    }
    #[test]
    fn included_paths_and_replacements() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("config.toml");
        fs::write(&f,"[writing]\non_accept=false\n[workspace.writing]\non_accept=true\n[workspace.overrides.'org/api'.writing]\non_accept=false").unwrap();
        let config = resolve(&f, None, Some("org/api")).unwrap();
        assert_eq!(config.settings.writing.on_accept, Some(false));
        assert!(!config.wording_on_accept("org/api"));
        assert!(config.wording_on_accept("org/other"));
        fs::create_dir(d.path().join("shared")).unwrap();
        fs::write(
            d.path().join("shared/base.toml"),
            "[review]\nskills=['one']\ncriteria=['x.md']\nmax_retries=4",
        )
        .unwrap();
        fs::write(&f,"include=['shared/base.toml']\n[workspace]\ngithub='sam'\n[workspace.overrides.'org/api'.review]\nskills=[]\nmax_retries=0").unwrap();
        fs::write(
            d.path().join("config.local.toml"),
            "[appearance]\nfooter=false",
        )
        .unwrap();
        let s = resolve(&f, None, Some("org/api")).unwrap().settings;
        assert_eq!(s.footer, Some(false));
        assert_eq!(s.review.max_retries, Some(0));
        assert!(s.review.skills.unwrap().is_empty());
        assert!(s.review.criteria.unwrap()[0].ends_with("shared/x.md"));
        fs::write(&f, "token='secret-value'").unwrap();
        assert!(
            !resolve(&f, None, None)
                .err()
                .unwrap()
                .contains("secret-value")
        );
    }
}
