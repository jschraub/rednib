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
    pub fn diff(&self) -> crate::Diff {
        crate::Diff {
            path: self.filename.clone(),
            lines: self
                .patch
                .as_deref()
                .unwrap_or_default()
                .lines()
                .map(str::to_owned)
                .collect(),
        }
    }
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
