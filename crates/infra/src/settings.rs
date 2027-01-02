use serde::Deserialize;
use std::{
    collections::BTreeMap,
    env, fs, io,
    path::{Path, PathBuf},
};

pub type Overrides = BTreeMap<String, Vec<String>>;

#[derive(Default, Deserialize, schemars::JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Keyboard {
    pub preset: Preset,
    pub bindings: Overrides,
    pub inbox: Overrides,
    pub files: Overrides,
    pub code: Overrides,
}

#[derive(Clone, Copy, Default, Deserialize, PartialEq, Eq, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Preset {
    #[default]
    Standard,
    Vim,
}

#[derive(Default, Deserialize, schemars::JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    /// Maximum simultaneous reviews in this process. Defaults to three.
    pub max_reviews: Option<std::num::NonZeroUsize>,
    pub agent_limits: BTreeMap<String, std::num::NonZeroUsize>,
    pub include: Vec<String>,
    pub workspace: Option<crate::config::Workspace>,
    pub workspaces: BTreeMap<String, crate::config::Workspace>,
    pub appearance: crate::config::Appearance,
    pub review: crate::config::Review,
    pub profiles: BTreeMap<String, crate::config::Review>,
    pub writing: crate::config::Writing,
    pub mouse: Option<bool>,
    pub footer: Option<bool>,
    pub icons: Option<bool>,
    pub theme: Option<Theme>,
    pub keyboard: Keyboard,
}

#[derive(
    Default, Debug, Clone, Copy, PartialEq, Eq, Deserialize, serde::Serialize, schemars::JsonSchema,
)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    Terminal,
    #[serde(alias = "rednib")]
    Dark,
    Light,
    Enhanced,
    Mono,
    Ascii,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Startup {
    #[default]
    Repositories,
    LastRepository,
    LastReview,
}
impl Startup {
    pub fn label(self) -> &'static str {
        match self {
            Self::Repositories => "Repositories",
            Self::LastRepository => "Last repository",
            Self::LastReview => "Last review",
        }
    }
}

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq, Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AnnotationHints {
    MarkersOnly,
    #[default]
    OneLine,
    PerType,
    PerItem,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, serde::Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Preferences {
    pub annotation_hints: AnnotationHints,
    pub startup: Option<Startup>,
    pub diff: rednib_core::presentation::Options,
    pub footer: bool,
    pub icons: bool,
    pub diff_signs: bool,
    pub mouse: bool,
    pub theme: Theme,
    pub inbox: u16,
    pub files: u16,
    pub collapsed: bool,
    pub preview_hidden: bool,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            startup: None,
            annotation_hints: Default::default(),
            diff: Default::default(),
            footer: true,
            icons: true,
            diff_signs: true,
            mouse: true,
            theme: Theme::Terminal,
            inbox: 55,
            files: 24,
            collapsed: false,
            preview_hidden: false,
        }
    }
}

impl Preferences {
    pub fn show_icons(&self) -> bool {
        self.icons && self.theme != Theme::Ascii
    }
}

pub fn restore(path: &Path) -> io::Result<Preferences> {
    match fs::read_to_string(path) {
        Ok(text) => {
            text.parse::<toml::Table>()
                .and_then(|mut table| {
                    // Older builds persisted when to display findings.
                    table.remove("reveal");
                    table.try_into()
                })
                .map_err(|_| io::Error::other("Invalid interface preferences"))
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Preferences::default()),
        Err(e) => Err(e),
    }
}
pub type Shortcuts = BTreeMap<String, BTreeMap<String, String>>;

pub fn shortcuts(path: &Path) -> Result<Shortcuts, String> {
    match fs::read_to_string(path) {
        Ok(text) => toml::from_str(&text).map_err(|_| "Invalid shortcuts.toml".into()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Default::default()),
        Err(e) => Err(format!("Cannot read shortcuts.toml: {e}")),
    }
}
pub fn save(path: &Path, prefs: &impl serde::Serialize) -> io::Result<()> {
    use std::io::Write;
    let text = toml::to_string(prefs).map_err(io::Error::other)?;
    fs::create_dir_all(path.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
    let temp = path.with_extension(format!("{}.tmp", std::process::id()));
    let mut out = fs::File::create_new(&temp)?;
    let result = out
        .write_all(text.as_bytes())
        .and_then(|_| fs::rename(&temp, path));
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}

pub fn location(variable: &str, fallback: &str) -> Option<PathBuf> {
    env::var_os(variable)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(fallback)))
        .map(|p| p.join("rednib"))
}

pub fn load(path: &Path) -> Result<Settings, String> {
    match fs::read_to_string(path) {
        Ok(text) => toml::from_str(&text).map_err(|e: toml::de::Error| {
            format!(
                "Invalid configuration near byte {}",
                e.span().map_or(0, |s| s.start)
            )
        }),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(Settings::default()),
        Err(err) => Err(format!("Cannot read configuration: {err}")),
    }
}
