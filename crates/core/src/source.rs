use crate::Diff;
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceLine {
    pub before: Option<usize>,
    pub after: Option<usize>,
    pub hunk: usize,
    pub text: String,
    pub aligned: usize,
    pub peer: Option<usize>,
}
impl SourceLine {
    pub fn marker(&self) -> char {
        match (self.before, self.after) {
            (None, Some(_)) => '+',
            (Some(_), None) => '-',
            _ => ' ',
        }
    }
}
fn start(token: &str, sign: char) -> Option<usize> {
    token
        .strip_prefix(sign)?
        .split(',')
        .next()?
        .parse::<u32>()
        .ok()
        .map(|n| n as usize)
}
impl Diff {
    pub fn parse(path: String, patch: &str) -> Self {
        let mut lines: Vec<SourceLine> = vec![];
        let (mut old, mut new, mut hunk, mut row) = (0, 0, 0, 0);
        let mut removed = std::collections::VecDeque::<usize>::new();
        for raw in patch.lines() {
            if let Some(header) = raw.strip_prefix("@@ ") {
                let mut parts = header.split_whitespace();
                let (Some(a), Some(b)) = (
                    parts.next().and_then(|v| start(v, '-')),
                    parts.next().and_then(|v| start(v, '+')),
                ) else {
                    break;
                };
                old = a;
                new = b;
                hunk += 1;
                removed.clear();
                continue;
            }
            if hunk == 0 {
                continue;
            }
            let Some(marker @ (b' ' | b'+' | b'-')) = raw.as_bytes().first().copied() else {
                continue;
            };
            let before = (marker != b'+').then_some(old).filter(|v| *v > 0);
            let after = (marker != b'-').then_some(new).filter(|v| *v > 0);
            if before.is_none() && after.is_none() {
                continue;
            }
            old += usize::from(before.is_some());
            new += usize::from(after.is_some());
            let index = lines.len();
            let peer = match marker {
                b'-' => {
                    removed.push_back(index);
                    None
                }
                b'+' => removed.pop_front(),
                _ => {
                    removed.clear();
                    None
                }
            };
            let aligned = if let Some(p) = peer {
                lines[p].peer = Some(index);
                lines[p].aligned
            } else {
                row += 1;
                row - 1
            };
            lines.push(SourceLine {
                before,
                after,
                hunk,
                text: raw[1..].into(),
                aligned,
                peer,
            });
        }
        Self { path, lines }
    }
}
#[test]
fn headers_are_not_source_and_blank_lines_are() {
    let file = Diff::parse(
        "a".into(),
        "@@ -12,2 +43,3 @@\n-old\n+new\n+\n ctx\n\\ No newline at end of file\n@@ -30 +60 @@\n more",
    );
    assert_eq!(file.lines.len(), 5);
    assert_eq!(file.lines[2].after, Some(44));
    assert_eq!(file.lines[2].text, "");
    assert_eq!(file.lines[3].before, Some(13));
    assert_eq!(file.lines[4].before, Some(30));
    assert_eq!(file.lines[1].aligned, 0);
}
