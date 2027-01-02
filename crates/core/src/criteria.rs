use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

macro_rules! choices {
    ($name:ident: $($value:ident),+) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
        #[serde(rename_all="kebab-case")]
        pub enum $name { $($value),+ }
        impl $name {
            pub const ALL: &'static [Self] = &[$(Self::$value),+];
        }
    }
}
choices!(Depth: Quick, Standard, Thorough);
choices!(Focus: Correctness, Maintainability, Architecture, ErrorHandling, Performance, Security, Testing, Documentation, Requirements);
choices!(Scope: ChangedLines, ChangeRelated, BroaderContext);
choices!(Reporting: CriticalOnly, Significant, Balanced, Detailed, Exhaustive);

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Review {
    pub profile: Option<String>,
    pub depth: Option<Depth>,
    pub focus: Option<Vec<Focus>>,
    pub scope: Option<Scope>,
    pub reporting: Option<Reporting>,
    pub positive: Option<bool>,
    pub agent: Option<String>,
    pub model: Option<String>,
    pub skills: Option<Vec<String>>,
    pub criteria: Option<Vec<String>>,
    pub max_retries: Option<u16>,
    /// Resolved for a confirmed review only. Never read from configuration.
    #[serde(skip)]
    pub personal: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Setup {
    pub review: Review,
    pub brief: String,
    pub reset_builtin: bool,
}

pub const BUILTINS: &[&str] = &[
    "standard",
    "quick",
    "comprehensive",
    "architecture",
    "performance",
    "security",
    "testing",
    "documentation",
    "requirements",
];

fn preset(name: &str) -> Review {
    use Focus::*;
    let mut r = Review::default();
    match name {
        "standard" => {
            r.depth = Some(Depth::Standard);
            r.focus = Some(vec![Correctness, Maintainability, ErrorHandling, Testing]);
            r.scope = Some(Scope::ChangeRelated);
            r.reporting = Some(Reporting::Balanced);
            r.positive = Some(false);
        }
        "quick" => {
            r.depth = Some(Depth::Quick);
            r.focus = Some(vec![Correctness, ErrorHandling]);
            r.reporting = Some(Reporting::Significant);
        }
        "comprehensive" => {
            r.depth = Some(Depth::Thorough);
            r.focus = Some(Focus::ALL.to_vec());
            r.reporting = Some(Reporting::Detailed);
        }
        "architecture" => r.focus = Some(vec![Architecture]),
        "performance" => r.focus = Some(vec![Performance]),
        "security" => r.focus = Some(vec![Security]),
        "testing" => r.focus = Some(vec![Testing]),
        "documentation" => r.focus = Some(vec![Documentation]),
        "requirements" => r.focus = Some(vec![Requirements]),
        _ => {}
    }
    r
}

#[derive(Default)]
pub struct Effective {
    pub review: Review,
    pub sources: BTreeMap<&'static str, String>,
}
impl Effective {
    fn apply(&mut self, patch: &Review, source: &str) {
        macro_rules! fields {
            ($($field:ident),+) => {$(
                if patch.$field.is_some() {
                    self.review.$field.clone_from(&patch.$field);
                    self.sources.insert(stringify!($field),source.into());
                }
            )+};
        }
        fields!(
            depth,
            focus,
            scope,
            reporting,
            positive,
            agent,
            model,
            skills,
            criteria,
            max_retries
        );
    }
}

pub fn resolve(
    profiles: &BTreeMap<String, Review>,
    layers: &[(&str, &Review)],
    reset_builtin: bool,
) -> Result<Effective, String> {
    let mut result = Effective::default();
    result.apply(&preset("standard"), "default");
    let selected = layers
        .iter()
        .enumerate()
        .rev()
        .find_map(|(i, (_, r))| r.profile.as_deref().map(|name| (i, name)));
    let (at, name) = selected.unwrap_or((0, "standard"));
    let builtin = BUILTINS.contains(&name);
    if !builtin && !profiles.contains_key(name) {
        return Err(format!("Unknown review profile: {name}"));
    }
    result.review.profile = Some(name.into());
    result.sources.insert(
        "profile",
        selected.map_or("default", |(i, _)| layers[i].0).into(),
    );
    for (i, (scope, review)) in layers.iter().enumerate() {
        if i == at {
            result.apply(&preset(name), name);
            if !(builtin && reset_builtin)
                && let Some(custom) = profiles.get(name)
            {
                result.apply(custom, &format!("profiles.{name}"));
            }
        }
        result.apply(review, scope);
    }
    Ok(result)
}
