use serde::Deserialize;
use std::{
    collections::BTreeMap,
    env, fs, io,
    path::{Path, PathBuf},
};

pub type Overrides = BTreeMap<String, Vec<String>>;

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Keyboard {
    pub preset: Preset,
    pub bindings: Overrides,
    pub inbox: Overrides,
    pub files: Overrides,
    pub code: Overrides,
}

#[derive(Clone, Copy, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Preset {
    #[default]
    Standard,
    Vim,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub mouse: Option<bool>,
    pub keyboard: Keyboard,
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
