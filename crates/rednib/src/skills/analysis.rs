use super::*;
use rednib_core::{criteria::Review, session::Session};
use rednib_infra::managed::agents;

pub struct Analysis {
    id: i64,
    version: i64,
    settings: Review,
    project: String,
    sources: Vec<(&'static str, String, bool)>,
    cursor: usize,
    confirm: bool,
    pending: Option<agents::Reply>,
}
impl Analysis {
    fn new(s: &Session, mut settings: Review) -> Self {
        // No inherited review guidance or source context on this separate request.
        settings.skills = None;
        settings.criteria = None;
        let mut sources = Vec::new();
        for item in &s.work.items {
            if rednib_core::context::permitted(&item.location().path)
                && item.link.is_none()
                && item.copied_from.is_none()
            {
                sources.push((item.destination.label(), item.text.clone(), false));
            }
        }
        for answer in &s.work.answers {
            if let Some(question) = &answer.follow_up
                && rednib_core::context::permitted(&answer.question.location().path)
            {
                sources.push(("Follow-up question", question.clone(), false));
            }
        }
        Self {
            id: s.id,
            version: s.version,
            settings,
            project: s.source.project.clone(),
            sources,
            cursor: 0,
            confirm: false,
            pending: None,
        }
    }
    fn selected(&self) -> Vec<(&'static str, &str)> {
        self.sources
            .iter()
            .filter(|r| r.2)
            .map(|r| (r.0, r.1.as_str()))
            .collect()
    }
    pub fn text(&self) -> String {
        let mut out = format!(
            "{} · {} · {}\n",
            self.project,
            self.settings.agent.as_deref().unwrap_or("opencode"),
            self.settings.model.as_deref().unwrap_or_default()
        );
        if self.pending.is_some() {
            return format!("{out}Analyzing selected text…");
        }
        if self.confirm {
            out.push_str("Send only the following reviewer text. No tools or OS sandbox.\n");
            for (label, text) in self.selected() {
                out.push_str(&format!("\n{label}\n{text}\n"))
            }
        } else if let Some((label, text, selected)) = self.sources.get(self.cursor) {
            out.push_str(&format!(
                "{} of {} · {} selected\n\n[{}] {label}\n{text}",
                self.cursor + 1,
                self.sources.len(),
                self.selected().len(),
                if *selected { "x" } else { " " }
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
            "[↑/↓] Browse  [Space] Select  [Enter] Preview  [Esc] Back"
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
                    && self.local.db.as_ref().unwrap().revision(a.id).ok() == Some(a.version)
                    && self.reviewer().as_ref() == panel.owners.first()
                {
                    a.pending = Some(agents::Reply::start(
                        a.settings.clone(),
                        rednib_app::agents::Text::Skill(&a.selected()),
                    ));
                } else {
                    panel.notice = "Review or settings changed / reopen analysis".into();
                }
            }
            _ if a.confirm => (),
            Up => a.cursor = a.cursor.saturating_sub(1),
            Down => a.cursor = (a.cursor + 1).min(a.sources.len().saturating_sub(1)),
            Char(' ') if let Some(row) = a.sources.get_mut(a.cursor) => row.2 = !row.2,
            Enter if !a.selected().is_empty() => a.confirm = true,
            _ => (),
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
                let action = Action::Suggest {
                    review: a.id,
                    repository: Some(a.project.clone()),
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
