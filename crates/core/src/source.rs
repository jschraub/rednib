use crate::Diff;
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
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
    pub fn hunk_start(header: &str) -> Option<(usize, usize)> {
        let mut parts = header.strip_prefix("@@ ")?.split_whitespace();
        Some((start(parts.next()?, '-')?, start(parts.next()?, '+')?))
    }
    pub fn context(
        &mut self,
        side: Side,
        centers: &[usize],
        radius: usize,
        cursor: usize,
    ) -> usize {
        let mut next = 0;
        let mut selected = 0;
        let mut hunk = 0;
        let mut previous = None;
        let mut centers = centers.iter().copied().peekable();
        self.lines.retain_mut(|line| {
            let Some(n) = line.number(side) else {
                return false;
            };
            while centers
                .peek()
                .is_some_and(|&c| c.saturating_add(radius) < n)
            {
                centers.next();
            }
            if centers.peek().is_none_or(|&c| c > n.saturating_add(radius)) {
                return false;
            }
            if previous != Some(n - 1) {
                hunk += 1
            }
            previous = Some(n);
            if n <= cursor {
                selected = next
            }
            line.aligned = next;
            line.hunk = hunk;
            next += 1;
            true
        });
        selected
    }
    pub fn parse(path: String, patch: &str) -> Self {
        let mut lines: Vec<SourceLine> = vec![];
        let (mut old, mut new, mut hunk, mut row) = (0, 0, 0, 0);
        let mut removed = std::collections::VecDeque::<usize>::new();
        for raw in patch.lines() {
            if raw.starts_with("@@ ") {
                let Some((a, b)) = Self::hunk_start(raw) else {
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
fn context_merges_adjacent_windows_and_clamps_edges() {
    let mut file = Diff::parse(
        "a".into(),
        "@@ -0,0 +1,9 @@\n+a\n+b\n+c\n+d\n+e\n+f\n+g\n+h\n+i",
    );
    assert_eq!(file.context(Side::After, &[1, 3, 5, 9], 1, 5), 4);
    assert_eq!(
        file.lines
            .iter()
            .map(|l| (l.after.unwrap(), l.hunk))
            .collect::<Vec<_>>(),
        [
            (1, 1),
            (2, 1),
            (3, 1),
            (4, 1),
            (5, 1),
            (6, 1),
            (8, 2),
            (9, 2)
        ]
    );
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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Side {
    Before,
    #[default]
    After,
}
impl SourceLine {
    pub fn number(&self, side: Side) -> Option<usize> {
        match side {
            Side::Before => self.before,
            Side::After => self.after,
        }
    }
    pub fn side(&self, preferred: Side) -> Side {
        if self.number(preferred).is_some() {
            preferred
        } else if self.before.is_some() {
            Side::Before
        } else {
            Side::After
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Anchor<'a> {
    pub revision: Option<&'a str>,
    pub path: &'a str,
    pub side: Side,
    pub first: usize,
    pub last: usize,
}
use crate::{Change, Review};
impl Review {
    pub fn anchor<'a>(&self, change: &'a Change) -> Option<Anchor<'a>> {
        let mut anchor = self.line_anchor(change, self.line, self.side)?;
        if let Some(origin) = self.origin {
            let start = change.files[self.open]
                .lines
                .get(origin)?
                .number(anchor.side)?;
            anchor.first = anchor.first.min(start);
            anchor.last = anchor.last.max(start);
        }
        Some(anchor)
    }
    pub fn line_anchor<'a>(
        &self,
        change: &'a Change,
        index: usize,
        preferred: Side,
    ) -> Option<Anchor<'a>> {
        let f = change.files.get(self.open)?;
        let line = f.lines.get(index)?;
        let side = line.side(preferred);
        let current = line.number(side)?;
        let comparison = change
            .comparison
            .as_ref()
            .filter(|_| change.tree_revision.is_none());
        let path = match side {
            Side::Before => comparison
                .and_then(|c| c.files.get(self.open))
                .and_then(|p| p.previous_filename.as_deref())
                .unwrap_or(&f.path),
            Side::After => &f.path,
        };
        let revision = comparison.map(|c| match side {
            Side::Before => c.pins.base.id(),
            Side::After => c.pins.head.id(),
        });
        Some(Anchor {
            revision: change
                .tree_revision
                .as_ref()
                .map(|rev| rev.id())
                .or(revision),
            path,
            side,
            first: current,
            last: current,
        })
    }
    pub fn clear_range(&mut self) {
        self.origin = None;
        self.visual = false;
    }
    pub fn select(&mut self, file: &Diff, index: usize, extend: bool) {
        self.returning = None;
        let Some(line) = file.lines.get(index) else {
            return;
        };
        if extend {
            let start = *self.origin.get_or_insert(self.line);
            self.side = file.lines[start].side(self.side);
            if line.number(self.side).is_none() || line.hunk != file.lines[start].hunk {
                return;
            }
        } else {
            self.clear_range();
            self.side = line.side(self.side);
        }
        self.line = index;
    }
    pub fn extend(&mut self, file: &Diff, up: bool) {
        let Some(line) = file.lines.get(self.line) else {
            return;
        };
        let side = line.side(self.side);
        let mut pos = self.line;
        while let Some(next) = pos
            .checked_add_signed(if up { -1 } else { 1 })
            .filter(|i| *i < file.lines.len())
        {
            pos = next;
            if file.lines[pos].number(side).is_some() {
                self.select(file, pos, true);
                break;
            }
        }
    }
    pub fn region(&mut self, file: &Diff, function: bool) -> Result<(), &'static str> {
        let line = file.lines.get(self.line).ok_or("No source")?;
        let side = line.side(self.side);
        let rows: Vec<_> = file
            .lines
            .iter()
            .enumerate()
            .filter(|(_, l)| l.hunk == line.hunk && l.number(side).is_some())
            .collect();
        let (first, last) = if function {
            let start = rows
                .iter()
                .rposition(|(i, l)| {
                    *i <= self.line
                        && ["fn ", "pub fn ", "func ", "function "]
                            .iter()
                            .any(|s| l.text.starts_with(s))
                })
                .ok_or("No visible function start")?;
            let end = rows[start..]
                .iter()
                .find(|(_, l)| l.text.trim_end() == "}")
                .filter(|(i, _)| *i >= self.line)
                .ok_or("Function boundary unavailable")?;
            (rows[start].0, end.0)
        } else {
            (rows[0].0, rows[rows.len() - 1].0)
        };
        self.side = side;
        self.origin = Some(first);
        self.line = last;
        Ok(())
    }
}
#[test]
fn deletion_range_skips_insertions_and_retains_old_coordinates() {
    let c = Change {
        files: vec![Diff::parse(
            "test".into(),
            "@@ -10,3 +22,3 @@\n-old\n+new\n \n next",
        )],
        ..Default::default()
    };
    let mut v = Review::default();
    v.extend(&c.files[0], false);
    let a = v.anchor(&c).unwrap();
    assert_eq!((a.side, a.first, a.last), (Side::Before, 10, 11));
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Return {
    side: Side,
    line: usize,
    origin: Option<usize>,
    visual: bool,
}
impl Review {
    pub fn cross(&mut self, file: &Diff, to: Side) -> bool {
        if let Some(back) = self.returning.take()
            && back.side == to
        {
            self.line = back.line;
            self.side = to;
            self.origin = back.origin;
            self.visual = back.visual;
            return true;
        }
        let Some(current) = file.lines.get(self.line) else {
            return false;
        };
        let Some((index, _)) = file
            .lines
            .iter()
            .enumerate()
            .filter(|(_, l)| l.number(to).is_some())
            .min_by_key(|(_, l)| current.aligned.abs_diff(l.aligned))
        else {
            return false;
        };
        self.returning = Some(Return {
            side: current.side(self.side),
            line: self.line,
            origin: self.origin,
            visual: self.visual,
        });
        self.clear_range();
        self.line = index;
        self.side = to;
        true
    }
    pub fn horizontal_move(&mut self, file: &Diff, left: bool) {
        use crate::Pane;
        if self.focus == Pane::Files {
            if !left {
                self.focus = Pane::Code;
                if self.split
                    && file
                        .lines
                        .get(self.line)
                        .is_some_and(|l| l.side(self.side) == Side::After)
                {
                    self.cross(file, Side::Before);
                }
            }
            return;
        }
        if self.split
            && let Some(l) = file.lines.get(self.line)
        {
            match (left, l.side(self.side)) {
                (true, Side::After) if self.cross(file, Side::Before) => return,
                (false, Side::Before) => {
                    self.cross(file, Side::After);
                    return;
                }
                _ => (),
            }
        }
        if left {
            self.focus = Pane::Files
        }
    }
}
#[test]
fn immediate_return_restores_range_across_gap() {
    let f = Diff::parse("a".into(), "@@ -1,2 +1,3 @@\n-old\n+new\n+\n done");
    let mut v = Review {
        line: 2,
        origin: Some(1),
        split: true,
        ..Default::default()
    };
    v.horizontal_move(&f, true);
    assert!(f.lines[v.line].before.is_some());
    v.horizontal_move(&f, false);
    assert_eq!((v.line, v.origin), (2, Some(1)));
}
