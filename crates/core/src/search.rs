use crate::{Change, Pane, Review};
#[derive(Clone)]
pub struct Matches {
    pub original: Review,
    pub query: String,
    hits: Vec<(usize, usize)>,
    at: usize,
}
impl Matches {
    pub fn find(c: &Change, v: &Review, query: &str, all: bool) -> Result<Self, &'static str> {
        if query.is_empty() {
            return Err("Enter search text");
        }
        let mut hits = vec![];
        for (i, f) in c
            .files
            .iter()
            .enumerate()
            .filter(|(i, _)| all || *i == v.open)
        {
            for (j, l) in f.lines.iter().enumerate() {
                let found = if let Some(n) = query.strip_prefix("line:") {
                    n.parse::<usize>()
                        .ok()
                        .is_some_and(|n| l.number(l.side(v.side)) == Some(n))
                } else if let Some(name) = query.strip_prefix("path:") {
                    j == 0 && f.path.contains(name)
                } else if let Some(name) = query.strip_prefix("symbol:") {
                    ["fn ", "def ", "struct ", "class ", "func "]
                        .iter()
                        .any(|kind| l.text.contains(&format!("{kind}{name}")))
                } else {
                    l.text.contains(query)
                };
                if found {
                    hits.push((i, j));
                    if hits.len() == 10000 {
                        break;
                    }
                }
            }
            if hits.len() == 10000 {
                break;
            }
        }
        if hits.is_empty() {
            return Err("No matches in loaded lines / partial coverage");
        }
        Ok(Self {
            original: v.clone(),
            query: query.into(),
            hits,
            at: 0,
        })
    }
    pub fn jump(&mut self, c: &Change, v: &mut Review, delta: isize) -> String {
        self.at = (self.at as isize + delta).rem_euclid(self.hits.len() as isize) as usize;
        let (file, line) = self.hits[self.at];
        v.open = file;
        v.highlighted = file;
        v.tree.query.clear();
        v.tree.collapsed.clear();
        v.focus = Pane::Code;
        v.select(&c.files[file], line, false);
        v.folds.retain(|f| f.file != file);
        format!(
            "{} / {} for {} / loaded lines only / n N / Esc Return",
            self.at + 1,
            self.hits.len(),
            self.query
        )
    }
}
#[test]
fn query_and_jump_preserve_origin() {
    let c = Change {
        files: vec![crate::Diff::parse("a".into(), "@@ -4 +4 @@\n-old\n+new")],
        ..Default::default()
    };
    let mut v = Review::default();
    let mut m = Matches::find(&c, &v, "new", false).unwrap();
    m.jump(&c, &mut v, 0);
    assert_eq!((v.line, m.original.line), (1, 0));
}
