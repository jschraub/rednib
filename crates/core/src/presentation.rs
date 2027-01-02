use crate::Diff;
use serde::{Deserialize, Serialize};
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
    pub split: bool,
    pub wrap: bool,
    pub continuous: bool,
    pub plain_words: bool,
    pub no_renames: bool,
    pub whitespace: bool,
    pub trailing: bool,
    pub blank: bool,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            wrap: true,
            split: false,
            continuous: false,
            plain_words: false,
            no_renames: false,
            whitespace: false,
            trailing: false,
            blank: false,
        }
    }
}
impl Options {
    pub fn toggle(&mut self, name: &str) -> bool {
        let setting = match name {
            "wrap" => &mut self.wrap,
            "continuous" => &mut self.continuous,
            "words" => &mut self.plain_words,
            "renames" => &mut self.no_renames,
            "whitespace" => &mut self.whitespace,
            "trailing" => &mut self.trailing,
            "blank" => &mut self.blank,
            _ => return false,
        };
        *setting = !*setting;
        true
    }
    pub fn hidden(self, file: &Diff, i: usize) -> bool {
        let l = &file.lines[i];
        if self.blank && l.text.trim().is_empty() {
            return true;
        }
        let Some(peer) = l.peer else { return false };
        let other = &file.lines[peer].text;
        (self.trailing && l.text.trim_end() == other.trim_end())
            || (self.whitespace && l.text.split_whitespace().eq(other.split_whitespace()))
    }
    pub fn labels(self) -> String {
        [
            (!self.wrap, "no wrap"),
            (self.continuous, "continuous"),
            (self.whitespace, "whitespace"),
            (self.trailing, "trailing"),
            (self.blank, "blank"),
            (self.no_renames, "paths only"),
            (self.plain_words, "plain words"),
        ]
        .into_iter()
        .filter_map(|(on, s)| on.then_some(s))
        .collect::<Vec<_>>()
        .join(" ")
    }
}
#[test]
fn filtering_leaves_numbered_source_unchanged() {
    let f = Diff::parse("a".into(), "@@ -8 +7 @@\n-a \n+a");
    let mut o = Options::default();
    assert!(!o.hidden(&f, 0));
    o.toggle("trailing");
    assert!(o.hidden(&f, 0) && o.hidden(&f, 1));
    o.toggle("trailing");
    assert_eq!(f.lines[1].after, Some(7));
}
