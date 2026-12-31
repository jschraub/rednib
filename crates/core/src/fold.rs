use crate::{Diff, Review};
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Fold {
    pub file: usize,
    pub start: usize,
    pub end: usize,
    pub label: String,
}
impl Review {
    pub fn fold_at(&self, row: usize) -> Option<&Fold> {
        self.folds
            .iter()
            .filter(|f| f.file == self.open && f.start <= row && row <= f.end)
            .max_by_key(|f| f.end - f.start)
    }
    pub fn fold(&mut self, file: &Diff, kind: &str) -> Result<(), &'static str> {
        let l = file.lines.get(self.line).ok_or("No source")?;
        if kind == "reveal all" {
            self.folds.retain(|f| f.file != self.open);
            return Ok(());
        }
        if let Some(f) = self.fold_at(l.aligned).cloned() {
            self.folds.retain(|x| *x != f);
            return Ok(());
        }
        let (a, b) = match kind {
            "fold unchanged" => {
                if l.marker() != ' ' {
                    return Err("Select unchanged context");
                }
                let matches =
                    |i: usize| file.lines[i].marker() == ' ' && file.lines[i].hunk == l.hunk;
                let mut a = self.line;
                let mut b = a;
                while a > 0 && matches(a - 1) {
                    a -= 1
                }
                while b + 1 < file.lines.len() && matches(b + 1) {
                    b += 1
                }
                (a, b)
            }
            "fold function" => {
                let mut region = self.clone();
                region.region(file, true)?;
                (region.origin.unwrap_or(self.line), region.line)
            }
            "fold" | "fold hunk" => {
                let a = file.lines.partition_point(|r| r.hunk < l.hunk);
                let b = file.lines.partition_point(|r| r.hunk <= l.hunk) - 1;
                (a, b)
            }
            _ => return Err("Use fold hunk, fold unchanged, fold function or reveal all"),
        };
        let start = file.lines[a..=b].iter().map(|l| l.aligned).min().unwrap();
        let end = file.lines[a..=b].iter().map(|l| l.aligned).max().unwrap();
        let hidden: Vec<_> = file
            .lines
            .iter()
            .filter(|l| (start..=end).contains(&l.aligned))
            .collect();
        let edits = hidden.iter().filter(|l| l.marker() != ' ').count();
        let nums = hidden
            .iter()
            .filter_map(|l| l.number(l.side(self.side)))
            .collect::<Vec<_>>();
        let label = format!(
            "[+] {}-{} / {} rows / {edits} edits",
            nums[0],
            nums[nums.len() - 1],
            end - start + 1
        );
        self.folds.push(Fold {
            file: self.open,
            start,
            end,
            label,
        });
        Ok(())
    }
}
#[test]
fn reveal_preserves_source() {
    let f = Diff::parse("a".into(), "@@ -1 +1,2 @@\n-old\n+new\n+\n");
    let mut v = Review {
        line: 2,
        origin: Some(1),
        ..Default::default()
    };
    let original = v.clone();
    v.fold(&f, "fold").unwrap();
    assert!(v.fold_at(0).unwrap().label.contains("3 edits"));
    v.fold(&f, "fold").unwrap();
    assert_eq!(v, original);
}
