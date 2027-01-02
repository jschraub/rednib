use super::*;
use rednib_core::{criteria::Review, session::Session};
use rednib_infra::managed::agents;

pub struct Analysis {
    id: i64,
    version: i64,
    settings: Review,
    project: String,
    sources: Vec<Source>,
    workspace: bool,
    browsing: i64,
    cursor: usize,
    confirm: bool,
    pending: Option<agents::Reply>,
}
struct Source {
    review: i64,
    version: i64,
    label: &'static str,
    text: String,
    selected: bool,
}
fn sources(s: &Session) -> Vec<Source> {
    let mut rows = vec![];
    let mut add = |label, text: &str| {
        rows.push(Source {
            review: s.id,
            version: s.version,
            label,
            text: text.into(),
            selected: false,
        })
    };
    for item in &s.work.items {
        let reply = matches!(item.link, Some(rednib_core::discussion::Link::Reply(_)));
        if (rednib_core::context::permitted(&item.location().path)
            || (reply && item.location().path.is_empty()))
            && (item.link.is_none() || reply)
            && item.copied_from.is_none()
        {
            add(
                if reply {
                    "Reviewer reply"
                } else {
                    item.destination.label()
                },
                &item.text,
            );
        }
    }
    for answer in &s.work.answers {
        if let Some(question) = &answer.follow_up
            && rednib_core::context::permitted(&answer.question.location().path)
        {
            add("Follow-up question", question);
        }
    }
    rows
}
impl Analysis {
    fn new(s: &Session, mut settings: Review) -> Self {
        // No inherited review guidance or source context on this separate request.
        settings.skills = None;
        settings.criteria = None;
        Self {
            id: s.id,
            version: s.version,
            settings,
            project: s.source.project.clone(),
            sources: sources(s),
            workspace: false,
            browsing: s.id,
            cursor: 0,
            confirm: false,
            pending: None,
        }
    }
    fn selected(&self) -> impl Iterator<Item = &Source> {
        self.sources.iter().filter(|r| r.selected)
    }
    fn current(&self, db: &Journal, owner: &str) -> bool {
        db.skill_reviews(owner, &self.project).is_ok_and(|reviews| {
            reviews.contains(&(self.id, self.version))
                && self
                    .selected()
                    .all(|r| reviews.contains(&(r.review, r.version)))
        })
    }
    fn next_review(&mut self, db: &Journal, owner: &str) -> io::Result<()> {
        let ids = db.skill_reviews(owner, &self.project)?;
        self.advance(db, &ids)
    }
    fn advance(&mut self, db: &Journal, ids: &[(i64, i64)]) -> io::Result<()> {
        let stale = || io::Error::other("Review changed / reopen analysis");
        let i = ids
            .iter()
            .position(|(id, _)| *id == self.browsing)
            .ok_or_else(stale)?;
        if ids.len() == 1 {
            return Err(io::Error::other("No other reviews in this repository"));
        }
        let (id, version) = ids[(i + 1) % ids.len()];
        if let Some(index) = self.sources.iter().position(|r| r.review == id) {
            self.cursor = index;
        } else {
            let review = db.load(id)?;
            if review.version != version || review.source.project != self.project {
                return Err(stale());
            }
            self.cursor = self.sources.len();
            self.sources.extend(sources(&review));
        }
        self.browsing = id;
        Ok(())
    }
    pub fn text(&self) -> String {
        let mut out = format!(
            "{} · {} · {}\n",
            self.project,
            self.settings.agent.as_deref().unwrap_or("opencode"),
            self.settings.model.as_deref().unwrap_or_default()
        );
        out += &format!(
            "Destination: {} · Review {}\n",
            if self.workspace {
                "Workspace"
            } else {
                "Repository"
            },
            self.browsing
        );
        if self.pending.is_none() && !self.confirm {
            out.push_str("[Up/Down] Browse  [R] Next review  [W] Scope\n");
        }
        if self.pending.is_some() {
            return format!("{out}Analyzing selected text…");
        }
        if self.confirm {
            out.push_str("Send only the following reviewer text. No tools or OS sandbox.\n");
            for row in self.selected() {
                out.push_str(&format!(
                    "\nReview {} · {}\n{}\n",
                    row.review, row.label, row.text
                ))
            }
        } else if let Some(row) = self.sources.get(self.cursor) {
            out.push_str(&format!(
                "{} of {} · {} selected\n\n[{}] {}\n{}",
                self.cursor + 1,
                self.sources.len(),
                self.selected().count(),
                if row.selected { "x" } else { " " },
                row.label,
                row.text
            ));
        } else {
            out.push_str("Save a comment, note or question first.")
        }
        out
    }
    pub fn keys(&self) -> &'static str {
        if self.pending.is_some() {
            "[Esc] Cancel locally"
        } else if self.confirm {
            "[Ctrl+G] Send to agent  [PgUp/PgDn] Read  [Esc] Back"
        } else {
            "[Space] Select  [Enter] Preview  [Esc] Back"
        }
    }
}
impl Controls {
    pub fn analyze_skills(&mut self) {
        let s = self.local.active.as_ref().unwrap();
        let settings = match self.installed_settings(&s.source) {
            Ok(v) => v,
            Err(e) => {
                self.notice = e;
                return;
            }
        };
        let analysis = Analysis::new(s, settings);
        self.open_skills();
        if let Some(p) = &mut self.skills {
            p.analysis = Some(analysis);
        }
    }
    pub(super) fn analysis_key(&mut self, key: KeyEvent) {
        use KeyCode::*;
        let mut panel = self.skills.take().unwrap();
        let owner = panel.label().to_owned();
        let a = panel.analysis.as_mut().unwrap();
        panel.notice.clear();
        match key.code {
            Esc if a.confirm && a.pending.is_none() => a.confirm = false,
            Esc => return,
            _ if a.pending.is_some() => (),
            PageDown => panel.scroll = panel.scroll.saturating_add(5),
            PageUp => panel.scroll = panel.scroll.saturating_sub(5),
            Char('g') if a.confirm && key.modifiers.contains(KeyModifiers::CONTROL) => {
                let current = self
                    .local
                    .active
                    .as_ref()
                    .filter(|s| s.id == a.id && s.version == a.version)
                    .and_then(|s| {
                        self.installed_settings(&s.source)
                            .ok()
                            .map(|v| Analysis::new(s, v))
                    });
                if current.is_some_and(|v| v.settings == a.settings && v.project == a.project)
                    && a.current(self.local.db.as_ref().unwrap(), &owner)
                    && self.reviewer().as_ref() == panel.owners.first()
                {
                    a.pending = Some(agents::Reply::start(
                        a.settings.clone(),
                        rednib_app::agents::Text::Skill(
                            &a.selected()
                                .map(|r| (r.label, r.text.as_str()))
                                .collect::<Vec<_>>(),
                        ),
                    ));
                } else {
                    panel.notice = "Review or settings changed / reopen analysis".into();
                }
            }
            _ if a.confirm => (),
            Char('r' | 'R') => {
                if let Err(e) = a.next_review(self.local.db.as_ref().unwrap(), &owner) {
                    panel.notice = e.to_string()
                }
            }
            Char('w' | 'W') => a.workspace = !a.workspace,
            Up => a.cursor = a.cursor.saturating_sub(1),
            Down => a.cursor = (a.cursor + 1).min(a.sources.len().saturating_sub(1)),
            Char(' ') if let Some(row) = a.sources.get_mut(a.cursor) => {
                row.selected = !row.selected
            }
            Enter if a.selected().next().is_some() => {
                if a.selected()
                    .all(|r| matches!(r.label, "Saved instruction" | "Follow-up question"))
                {
                    panel.notice="Select feedback or a note too. Questions alone do not establish a preference.".into();
                } else {
                    a.confirm = true
                }
            }
            _ => (),
        }
        if let Some(row) = a.sources.get(a.cursor) {
            a.browsing = row.review;
        }
        if !matches!(key.code, PageUp | PageDown) {
            panel.scroll = 0;
        }
        self.skills = Some(panel);
    }
    pub fn poll_skill(&mut self) -> bool {
        let Some(panel) = self.skills.as_mut() else {
            return false;
        };
        let Some(a) = panel.analysis.as_mut() else {
            return false;
        };
        let Some(result) = a.pending.as_ref().and_then(agents::Reply::poll) else {
            return false;
        };
        a.pending = None;
        match result.and_then(|text| agents::suggestion(&text)) {
            Err(e) => panel.notice = e.into(),
            Ok(s) => {
                if !a.current(self.local.db.as_ref().unwrap(), &panel.owners[panel.owner]) {
                    panel.notice = "Sources changed / reopen analysis".into();
                    return true;
                }
                let action = Action::Suggest {
                    reviews: a.selected().map(|r| r.review).collect(),
                    repository: (!a.workspace).then(|| a.project.clone()),
                    wording: s.wording,
                    reason: s.reason,
                };
                panel.save(self.local.db.as_mut().unwrap(), action);
                panel.analysis = None;
                panel.selected = 0;
                panel.scroll = 0;
            }
        }
        true
    }
}

#[test]
fn stale_review_index_cannot_supply_activity() {
    use rednib_app::Inbox;
    let dir = tempfile::tempdir().unwrap();
    let mut db = Journal::shared(dir.path()).unwrap();
    let mut source = rednib_infra::Demo::pinned(&rednib_infra::Demo.changes()[0]).unwrap();
    let mut first = db.start("demo", &source, &Default::default()).unwrap();
    let thread = rednib_core::discussion::Thread {
        id: "1".into(),
        viewer_can_reply: true,
        ..Default::default()
    };
    let mut reply = thread.reply("head").unwrap();
    reply.text = "Cover the empty case".into();
    first.work.items.push(reply.clone());
    reply.link = Some(rednib_core::discussion::Link::Imported("external".into()));
    first.work.items.push(reply);
    let mut a = Analysis::new(&first, Default::default());
    assert_eq!(a.sources.len(), 1);
    assert!(a.text().contains("Reviewer reply"));
    assert!(a.advance(&db, &[]).is_err());
    source.id += 1;
    let second = db.start("demo", &source, &Default::default()).unwrap();
    assert!(
        a.advance(
            &db,
            &[(first.id, first.version), (second.id, second.version - 1)]
        )
        .is_err()
    );
    assert_eq!(a.browsing, first.id);
}
