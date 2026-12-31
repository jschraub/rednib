use crate::Controls;
use crossterm::event::KeyCode;
use rednib_core::{Change, Review, annotation::Destination, session::Work};
#[derive(Default)]
pub struct Groups {
    pub all: bool,
    rows: [Vec<(bool, usize)>; 3],
    positions: [usize; 3],
    group: usize,
    pub scroll: u16,
}
impl Groups {
    pub fn refresh(&self, old: &Work, new: &Work, c: &Change, v: &Review) -> Option<Self> {
        let mut next = Self::collect(new, c, v, self.all)?;
        for group in 0..3 {
            let Some(&(draft, index)) = self.rows[group].get(self.positions[group]) else {
                continue;
            };
            if let Some(pos) = next.rows[group].iter().position(|&(other, i)| {
                draft == other
                    && if draft {
                        old.draft_id(index) == new.draft_id(i)
                    } else {
                        index == i
                    }
            }) {
                next.positions[group] = pos;
                if group == self.group {
                    next.group = group;
                    next.scroll = self.scroll;
                }
            }
        }
        Some(next)
    }
    pub fn index(destination: Destination) -> usize {
        match destination {
            Destination::Comment => 0,
            Destination::Note => 1,
            Destination::Instruction => 2,
        }
    }
    pub fn collect(w: &Work, c: &Change, v: &Review, all: bool) -> Option<Self> {
        let a = v.anchor(c);
        let mut groups = Self {
            all,
            ..Self::default()
        };
        for (draft, i, item) in w
            .items
            .iter()
            .enumerate()
            .map(|(i, it)| (false, i, it))
            .chain(
                w.unfinished
                    .iter()
                    .enumerate()
                    .map(|(i, (_, it))| (true, i, it)),
            )
        {
            let loc = match &item.placement {
                Some(rednib_core::reconcile::Placement::At(a)) => a,
                Some(_) if !all => continue,
                _ => &item.original,
            };
            if !all
                && !loc.path.is_empty()
                && !a.as_ref().is_some_and(|a| {
                    a.path == loc.path
                        && (loc.first == 0
                            || a.revision == loc.revision.as_deref()
                                && a.side == loc.side
                                && a.last >= loc.first
                                && a.first <= loc.last)
                })
            {
                continue;
            }
            groups.rows[Self::index(item.destination)].push((draft, i));
        }
        groups.group = groups.rows.iter().position(|r| !r.is_empty())?;
        Some(groups)
    }
    pub fn active(&self) -> (usize, usize) {
        (self.group, self.positions[self.group])
    }
    pub fn count(&self, group: usize) -> usize {
        self.rows[group].len()
    }
    pub fn types(&self) -> impl Iterator<Item = (usize, usize)> + '_ {
        self.rows
            .iter()
            .enumerate()
            .filter(|(_, r)| !r.is_empty())
            .map(|(i, r)| (i, r.len()))
    }
    pub fn select(&mut self, group: usize, position: Option<usize>) {
        let Some(row) = self.rows.get(group) else {
            return;
        };
        let pos = position.unwrap_or(self.positions[group]);
        if pos < row.len() {
            self.group = group;
            self.positions[group] = pos;
            self.scroll = 0;
        }
    }
    pub fn ordered(&self) -> impl Iterator<Item = (usize, usize)> + '_ {
        (0..3).flat_map(move |offset| {
            let group = (self.group + offset) % 3;
            let n = self.rows[group].len();
            (0..n).map(move |i| (group, (self.positions[group] + i) % n))
        })
    }
    pub fn item<'a>(
        &self,
        w: &'a Work,
        (group, pos): (usize, usize),
    ) -> (bool, &'a rednib_core::annotation::Item) {
        let (draft, i) = self.rows[group][pos];
        (
            draft,
            if draft {
                &w.unfinished[i].1
            } else {
                &w.items[i]
            },
        )
    }
    pub fn summary(&self) -> String {
        self.rows
            .iter()
            .zip(["review draft", "private note", "instruction"])
            .filter(|(row, _)| !row.is_empty())
            .map(|(row, name)| {
                let n = row.len();
                format!("{n} {name}{}", if n == 1 { "" } else { "s" })
            })
            .collect::<Vec<_>>()
            .join("   ")
    }
    fn selected(&self) -> (bool, usize) {
        self.rows[self.group][self.positions[self.group]]
    }
    pub fn published(&self, w: &Work) -> bool {
        let (unfinished, index) = self.selected();
        !unfinished && w.published(index + 1)
    }
    pub fn text(&self, w: &Work) -> String {
        let (draft, i) = self.selected();
        let item = if draft {
            &w.unfinished[i].1
        } else {
            &w.items[i]
        };
        use rednib_core::reconcile::Placement;
        let a = if let Some(Placement::At(a)) = &item.placement {
            a
        } else {
            &item.original
        };
        let status = match item.placement {
            Some(Placement::Uncertain) => " / unresolved",
            Some(Placement::Addressed) => " / addressed",
            Some(Placement::General) => " / general",
            Some(Placement::Discarded) => " / discarded",
            Some(Placement::At(_)) => " / relocated",
            None => "",
        };
        let kind = match item.replacement {
            Some(true) => "Included replacement",
            Some(false) => "Excluded replacement",
            None => item.destination.label(),
        };
        format!(
            "{} {} {} / {:?} {}:{}-{}{status}\n{}",
            kind,
            if draft { "unfinished" } else { "item" },
            i + 1,
            a.side,
            a.path,
            a.first,
            a.last,
            item.text
        )
    }
    fn rotate(&mut self, by: usize) {
        loop {
            self.group = (self.group + by) % 3;
            if !self.rows[self.group].is_empty() {
                break;
            }
        }
    }
}
impl Controls {
    pub fn group_key(&mut self, key: KeyCode) {
        let Some(g) = &mut self.local.groups else {
            return;
        };
        let n = g.rows[g.group].len();
        let p = &mut g.positions[g.group];
        match key {
            KeyCode::Left => g.rotate(2),
            KeyCode::Right => g.rotate(1),
            KeyCode::Up => *p = (*p + n - 1) % n,
            KeyCode::Down => *p = (*p + 1) % n,
            KeyCode::PageDown => {
                g.scroll = g.scroll.saturating_add(5);
                return;
            }
            KeyCode::PageUp => {
                g.scroll = g.scroll.saturating_sub(5);
                return;
            }
            KeyCode::Enter | KeyCode::Char('e') => {
                let (d, i) = g.selected();
                self.submitted = Some(format!("{} {}", if d { "draft" } else { "edit" }, i + 1));
                self.local.groups = None;
                return;
            }
            KeyCode::Esc => {
                self.local.groups = None;
                return;
            }
            _ => return,
        }
        g.scroll = 0;
    }
}
#[test]
fn wraps_by_group() {
    let mut g = Groups::default();
    g.rows[0].extend([(false, 0), (true, 0)]);
    g.rows[2].push((false, 1));
    assert_eq!(g.summary(), "2 review drafts   1 instruction");
    g.positions[0] = 1;
    g.rotate(1);
    assert_eq!(g.selected(), (false, 1));
    g.rotate(1);
    assert_eq!(g.selected(), (true, 0));
}
