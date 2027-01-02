use crate::Controls;
use crossterm::event::KeyCode;
use rednib_core::{Change, Review, annotation::Destination, findings::Finding, session::Work};
pub const FINDINGS: usize = 3;
const TYPES: usize = 4;
#[derive(Clone, Copy)]
pub enum HintRow {
    Total,
    Type(usize),
    Item(usize, usize),
}
#[derive(Default)]
pub struct Groups {
    pub all: bool,
    rows: [Vec<(bool, usize)>; 3],
    findings: Vec<Finding>,
    positions: [usize; TYPES],
    group: usize,
    pub scroll: u16,
}
impl Groups {
    pub fn hints(
        &self,
        mode: rednib_infra::settings::AnnotationHints,
        limit: usize,
    ) -> Vec<HintRow> {
        use rednib_infra::settings::AnnotationHints::*;
        match mode {
            MarkersOnly => vec![],
            OneLine => vec![HintRow::Total],
            PerType => self
                .types()
                .map(|(g, _)| HintRow::Type(g))
                .take(limit)
                .collect(),
            PerItem => self
                .ordered()
                .map(|(g, p)| HintRow::Item(g, p))
                .take(limit)
                .collect(),
        }
    }
    pub fn refresh(&self, old: &Work, new: &Work, c: &Change, v: &Review) -> Option<Self> {
        let mut next = Self::build(new, v.anchor(c), self.all, false, self.findings.clone())?;
        next.positions[FINDINGS] = self.positions[FINDINGS];
        if self.group == FINDINGS {
            next.group = FINDINGS;
            next.scroll = self.scroll;
        }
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
        Self::build(w, v.anchor(c), all, false, vec![])
    }
    pub fn ending_at(
        w: &Work,
        a: rednib_core::source::Anchor<'_>,
        path: &str,
        findings: &[Finding],
    ) -> Option<Self> {
        let matches = findings
            .iter()
            .filter(|f| f.path == path && f.side == a.side && f.last == a.last)
            .cloned()
            .collect();
        Self::build(w, Some(a), false, true, matches)
    }
    fn build(
        w: &Work,
        a: Option<rednib_core::source::Anchor<'_>>,
        all: bool,
        end_only: bool,
        findings: Vec<Finding>,
    ) -> Option<Self> {
        let mut groups = Self {
            all,
            findings,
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
            if end_only
                && !a
                    .as_ref()
                    .is_some_and(|a| item.covers(a) && loc.last == a.last)
            {
                continue;
            }
            if !all
                && !loc.path.is_empty()
                && !a
                    .as_ref()
                    .is_some_and(|a| (loc.first == 0 && a.path == loc.path) || item.covers(a))
            {
                continue;
            }
            groups.rows[Self::index(item.destination)].push((draft, i));
        }
        groups.group = (0..TYPES).find(|&i| groups.count(i) > 0)?;
        Some(groups)
    }
    pub fn finding(&self) -> Option<&Finding> {
        (self.group == FINDINGS).then(|| &self.findings[self.positions[FINDINGS]])
    }
    pub fn finding_at(&self, pos: usize) -> &Finding {
        &self.findings[pos]
    }
    pub fn active(&self) -> (usize, usize) {
        (self.group, self.positions[self.group])
    }
    pub fn count(&self, group: usize) -> usize {
        if group == FINDINGS {
            self.findings.len()
        } else {
            self.rows[group].len()
        }
    }
    pub fn types(&self) -> impl Iterator<Item = (usize, usize)> + '_ {
        (0..TYPES)
            .map(|i| (i, self.count(i)))
            .filter(|(_, n)| *n > 0)
    }
    pub fn select(&mut self, group: usize, position: Option<usize>) {
        if group >= TYPES {
            return;
        }
        let pos = position.unwrap_or(self.positions[group]);
        if pos < self.count(group) {
            self.group = group;
            self.positions[group] = pos;
            self.scroll = 0;
        }
    }
    // Away from the cursor only items ending here have previews. The open
    // dialog also includes longer ranges crossing the clicked line.
    pub fn select_hint(&mut self, work: &Work, group: usize, position: Option<usize>, last: usize) {
        let index = (0..self.count(group))
            .filter(|&pos| {
                if group == FINDINGS {
                    self.finding_at(pos).last == last
                } else {
                    self.item(work, (group, pos)).1.location().last == last
                }
            })
            .nth(position.unwrap_or_default());
        self.select(group, index);
    }
    pub fn ordered(&self) -> impl Iterator<Item = (usize, usize)> + '_ {
        (0..TYPES).flat_map(move |offset| {
            let group = (self.group + offset) % TYPES;
            let n = self.count(group);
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
            .zip(["review draft", "note", "instruction"])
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
            Some(Placement::Stack(_)) => " / combined / Place stack note",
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
            self.group = (self.group + by) % TYPES;
            if self.count(self.group) > 0 {
                break;
            }
        }
    }
}
impl Controls {
    pub fn poll_findings(&mut self, app: &rednib_app::App) -> bool {
        if self.poll_integration() {
            return true;
        }
        if self.poll_inbox() {
            return true;
        }
        self.restore_decisions();
        let answered = self.questions.poll(std::time::Instant::now());
        if answered
            && let Err(error) = self.questions.save(
                self.storage.as_deref().unwrap_or("default"),
                &mut self.local,
            )
        {
            self.notice = error;
        }
        let written = self.findings.wording.poll(std::time::Instant::now());
        if !self.findings.poll() {
            return answered || written;
        }
        self.save_installed();
        self.launch_queued(app);
        if self.findings.checkpoint().is_err() {
            self.notice = "Could not save partial agent results".into();
        }
        if self.local.groups.as_ref().is_some_and(|g| !g.all)
            && let Some(i) = app.state.index(&app.changes)
            && let Some(view) = &app.state.review
        {
            let findings: Vec<_> = self.line_findings(&app.changes[i], view).cloned().collect();
            // Stream updates append validated results. Keep the current tab and scroll.
            if let Some(groups) = &mut self.local.groups
                && findings.starts_with(&groups.findings)
            {
                groups.findings = findings;
            }
        }
        true
    }
    pub fn line_findings<'a>(
        &'a self,
        c: &'a Change,
        v: &Review,
    ) -> impl Iterator<Item = &'a Finding> {
        let file = c.files.get(v.open);
        let anchor = v.anchor(c);
        self.findings
            .visible(self.storage.as_deref().unwrap_or("default"), c)
            .into_iter()
            .flat_map(|r| &r.findings)
            .filter(move |f| {
                file.is_some_and(|file| f.path == file.path)
                    && anchor
                        .as_ref()
                        .is_some_and(|a| f.side == a.side && f.first <= a.last && f.last >= a.first)
            })
    }
    pub fn inline_groups(&self, c: &Change, v: &Review) -> Option<Groups> {
        let findings = self.line_findings(c, v).cloned().collect();
        let empty = Work::default();
        Groups::build(
            self.local.active.as_ref().map_or(&empty, |s| &s.work),
            v.anchor(c),
            false,
            false,
            findings,
        )
    }
    pub fn inline_index(&self, app: &rednib_app::App) -> Option<usize> {
        let f = self.local.groups.as_ref()?.finding()?;
        let c = &app.changes[app.state.index(&app.changes)?];
        self.findings
            .visible(self.storage.as_deref().unwrap_or("default"), c)?
            .findings
            .iter()
            .position(|item| item == f)
    }
    pub fn group_key(&mut self, app: &rednib_app::App, key: KeyCode) {
        if matches!(key, KeyCode::Char('a' | 'd' | 'i' | 'w' | 'u' | 'r'))
            && let Some(index) = self.inline_index(app)
        {
            let p = &mut self.findings;
            p.selected = index;
            p.marked_findings.clear();
            p.overview = false;
            p.details = false;
            p.more = false;
            // Starting the first local session replaces Local. Keep the open
            // evidence and its scroll position across that transition.
            let groups = self.local.groups.take();
            self.findings_key(app, key);
            self.local.groups = groups;
            if self.findings.wording.open {
                self.findings.open = true;
            } else if self.findings.selected != index {
                self.local.groups = None;
                self.findings.show();
            }
            return;
        }
        let Some(g) = &mut self.local.groups else {
            return;
        };
        let n = g.count(g.group);
        let p = &mut g.positions[g.group];
        match key {
            KeyCode::Left => g.rotate(TYPES - 1),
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
                if g.group == FINDINGS {
                    return;
                }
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
