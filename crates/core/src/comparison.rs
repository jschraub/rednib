use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String")]
pub struct Commit(String);
impl TryFrom<String> for Commit {
    type Error = &'static str;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        if value.len() == 40 && value.bytes().all(|b| b.is_ascii_hexdigit()) {
            Ok(Self(value.to_ascii_lowercase()))
        } else {
            Err("Expected a full commit ID")
        }
    }
}
impl Commit {
    pub fn id(&self) -> &str {
        &self.0
    }
    pub fn short(&self) -> &str {
        &self.0[..8]
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pins {
    pub head: Commit,
    pub target: Commit,
    pub base: Commit,
}
impl Pins {
    pub fn label(&self) -> String {
        format!(
            "base {} / target {} / head {}",
            self.base.short(),
            self.target.short(),
            self.head.short()
        )
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Patch {
    pub filename: String,
    pub previous_filename: Option<String>,
    pub status: String,
    pub additions: Option<u64>,
    pub deletions: Option<u64>,
    pub patch: Option<String>,
}
impl Patch {
    pub fn withheld(&self, rules: &[String]) -> bool {
        rules.iter().any(|pattern| self.filename.contains(pattern))
            || self.patch.as_ref().is_some_and(|patch| {
                patch.len() > 5_000_000
                    || patch.lines().take(50001).count() > 50000
                    || patch.lines().any(|l| l.len() > 20000)
            })
    }
    pub fn metadata(&self) -> String {
        let size = self.patch.as_ref().map_or_else(
            || "Patch omitted (binary or truncated)".into(),
            |s| format!("{} patch bytes / collapsed / :inspect", s.len()),
        );
        format!("{} / {size} / :full before or :full after", self.status)
    }
    pub fn diff(&self) -> crate::Diff {
        crate::Diff::parse(
            self.filename.clone(),
            self.patch.as_deref().unwrap_or_default(),
        )
    }
}
#[test]
fn missing_and_large_are_distinct() {
    let mut p = Patch {
        filename: "vendor/a".into(),
        previous_filename: None,
        status: "added".into(),
        additions: None,
        deletions: None,
        patch: None,
    };
    assert!(p.metadata().contains("omitted"));
    assert!(p.withheld(&["vendor/".into()]));
    p.patch = Some("+\n".repeat(50001));
    assert!(p.withheld(&[]));
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Comparison {
    pub pins: Pins,
    pub files: Vec<Patch>,
    pub truncated: bool,
}
impl Comparison {
    pub fn coverage(&self) -> &'static str {
        if self.truncated {
            "Truncated file list"
        } else if self.files.is_empty() {
            "Empty comparison"
        } else if self.files.iter().any(|f| f.patch.is_none()) {
            "Partial: missing patches"
        } else {
            "Hosted diff"
        }
    }
}
