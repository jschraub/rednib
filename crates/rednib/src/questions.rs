use crate::controls::Reader;
use crossterm::event::KeyCode;
use rednib_core::{
    annotation::{Destination, Item},
    session::{Answer, Session},
};
use std::time::{Duration, Instant};

fn saved(s: &Session) -> impl Iterator<Item = (usize, &Item)> {
    s.work
        .items
        .iter()
        .enumerate()
        .filter(|(_, i)| i.destination == Destination::Instruction && i.can_replace())
}
pub fn available(s: &Session) -> bool {
    saved(s).next().is_some() || !s.work.investigations.is_empty()
}

#[derive(PartialEq, Eq)]
struct Identity {
    workspace: String,
    session: i64,
    project: String,
    number: u64,
    pins: Option<rednib_core::comparison::Pins>,
}
impl Identity {
    fn new(workspace: &str, s: &Session) -> Self {
        Self {
            workspace: workspace.into(),
            session: s.id,
            project: s.source.project.clone(),
            number: s.source.id,
            pins: s.source.comparison.as_ref().map(|c| c.pins.clone()),
        }
    }
}
struct Parked {
    identity: Identity,
    rows: Vec<Question>,
    pending: Vec<(Option<i64>, Answer)>,
}
#[derive(Default)]
pub struct Panel {
    more: bool,
    pub installed: bool,
    follow_up: Option<String>,
    references: Vec<rednib_core::annotation::Location>,
    pending: Vec<(Option<i64>, Answer)>,
    pub origin: Option<rednib_core::Review>,
    invalid: bool,
    pub open: bool,
    identity: Option<Identity>,
    parked: Vec<Parked>,
    save_on_return: bool,
    rows: Vec<Question>,
    cursor: usize,
    pub scroll: Reader,
}
struct Question {
    reply: Option<rednib_infra::managed::agents::Reply>,
    error: Option<String>,
    index: usize,
    item: Item,
    marked: bool,
    due: Option<Instant>,
    answers: Vec<Answer>,
    selected_answer: Option<usize>,
    request: Option<Answer>,
    version: Option<i64>,
    interrupted: Option<(i64, Answer)>,
    earlier: bool,
}
impl Question {
    fn new(index: usize, item: &Item) -> Self {
        Self {
            index,
            reply: None,
            error: None,
            item: item.clone(),
            marked: false,
            due: None,
            answers: vec![],
            selected_answer: None,
            request: None,
            version: None,
            interrupted: None,
            earlier: false,
        }
    }
    fn group(&self) -> usize {
        if self.interrupted.is_some() {
            3
        } else if self.due.is_some() {
            1
        } else if self.answers.is_empty() {
            0
        } else {
            2
        }
    }
    fn state(&self) -> &'static str {
        if self.interrupted.is_some() {
            return "Unfinished";
        }
        ["Pending", "Investigating", "Answered"][self.group()]
    }
}
impl crate::Controls {
    pub fn question_key(&mut self, app: &mut rednib_app::App, key: KeyCode) {
        let p = &mut self.questions;
        if p.origin.is_none() && p.follow_up.is_none() {
            if key == KeyCode::Char('m') || (p.more && key == KeyCode::Esc) {
                p.more = !p.more;
                p.scroll = Reader::default();
                return;
            }
            if key == KeyCode::Char('x') && p.rows[p.cursor].due.is_some() {
                p.rows[p.cursor].interrupt("Cancelled · any late reply is ignored".into());
            }
        }
        if p.origin.is_none() && p.rows[p.cursor].earlier {
            use KeyCode::*;
            match key {
                Char('x') => (),
                Esc | PageUp | PageDown | Up | Down | Left | Right | Tab => return p.key(key),
                _ => return,
            }
        }
        if p.origin.is_none()
            && p.follow_up.is_none()
            && p.rows[p.cursor].interrupted.is_some()
            && !matches!(key, KeyCode::Char('n' | 'c' | 'v'))
        {
            let workspace = self.storage.as_deref().unwrap_or("default");
            match key {
                KeyCode::Char('r' | 'x') => {
                    if let Err(e) = p.recover(workspace, &mut self.local, key == KeyCode::Char('r'))
                    {
                        self.notice = e;
                        p.open = false;
                    } else {
                        self.dispatch_questions();
                    }
                }
                KeyCode::Char('e' | 'R' | ' ' | 'f' | 'o') | KeyCode::Enter => (),
                _ => p.navigate(app, key),
            }
            return;
        }
        if p.origin.is_none()
            && p.follow_up.is_none()
            && matches!(key, KeyCode::Char('e' | 'R' | 'n' | 'c' | 'v'))
        {
            let q = &p.rows[p.cursor];
            if q.due.is_some() {
                return;
            }
            p.open = false;
            let Some(s) = self.local.active.as_ref().filter(|s| {
                p.identity.as_ref()
                    == Some(&Identity::new(
                        self.storage.as_deref().unwrap_or("default"),
                        s,
                    ))
                    && s.work.items.get(q.index) == Some(&q.item)
            }) else {
                self.notice = "Question changed / reopen Review questions".into();
                return;
            };
            if matches!(key, KeyCode::Char('n' | 'c' | 'v')) {
                let Some(answer) = q
                    .selected_answer
                    .and_then(|i| q.answers.get(i))
                    .filter(|a| s.work.answers.contains(a) && !p.invalid)
                else {
                    p.open = true;
                    return;
                };
                if key == KeyCode::Char('v') {
                    let answer = answer.clone();
                    self.notice = self.investigate_answer(&answer).unwrap_or_else(|e| e);
                    return;
                }
                let mut item = q.item.clone();
                item.destination = if key == KeyCode::Char('n') {
                    Destination::Note
                } else {
                    Destination::Comment
                };
                item.text = answer.text.clone();
                item.copied_from = Some(q.index + 1);
                item.link = None;
                item.replacement = None;
                self.local.editor = Some(crate::editor::Editor::new(item, None));
                return;
            }
            if s.work.unfinished.iter().any(|(id, _)| *id == Some(q.index)) {
                self.notice = "Finish the existing draft before editing this question".into();
                return;
            }
            let mut item = q.item.clone();
            if key == KeyCode::Char('R') {
                item.destination = Destination::Note;
                self.notice =
                    "Remove from questions / Ctrl+S keep as a private note / Ctrl+D cancel".into();
            }
            self.local.editor = Some(crate::editor::Editor::new(item, Some(q.index)));
            return;
        }
        p.navigate(app, key);
        self.checkpoint_questions();
    }
    pub fn checkpoint_questions(&mut self) {
        if let Err(e) = self.questions.checkpoint(
            self.storage.as_deref().unwrap_or("default"),
            &mut self.local,
        ) {
            self.notice = e;
            self.questions.open = false;
        } else {
            self.dispatch_questions();
        }
    }
    fn dispatch_questions(&mut self) {
        if !self.findings.installed
            || !self
                .questions
                .rows
                .iter()
                .any(|q| q.request.is_some() && q.reply.is_none())
        {
            return;
        }
        let settings = self
            .local
            .active
            .as_ref()
            .ok_or("Reopen review".to_owned())
            .and_then(|s| self.installed_settings(&s.source));
        for q in self
            .questions
            .rows
            .iter_mut()
            .filter(|q| q.request.is_some() && q.reply.is_none() && q.version.is_some())
        {
            let request = q.request.as_ref().unwrap();
            q.error = None;
            match &settings {
                Ok(review) => {
                    q.reply = Some(rednib_infra::managed::agents::Reply::start(
                        review.clone(),
                        rednib_app::agents::Text::Question(
                            request,
                            q.selected_answer
                                .and_then(|i| q.answers.get(i))
                                .map(|a| a.text.as_str()),
                        ),
                    ))
                }
                Err(e) => q.interrupt(e.clone()),
            }
        }
    }
}
impl Question {
    fn interrupt(&mut self, reason: String) {
        self.error = Some(reason);
        self.interrupted = self.version.take().zip(self.request.take());
        self.reply = None;
        self.due = None;
    }
}
impl Panel {
    fn selected(&self) -> usize {
        self.rows.iter().filter(|q| q.marked).count()
    }
    pub fn footer(&self) -> String {
        let q = &self.rows[self.cursor];
        if self.follow_up.is_some() {
            "[Enter] Send follow-up  [Esc] Cancel".into()
        } else if q.earlier {
            "[x] Discard request  [Up/Down] Question  [Esc] Back".into()
        } else if q.interrupted.is_some() {
            "[r] Restart  [x] Discard request  [Esc] Back".into()
        } else if q.due.is_some() {
            "[x] Cancel  [g] View source  [Esc] Back".into()
        } else if self.selected() > 0 {
            format!(
                "[Enter] Ask {} selected  [m] More  [Esc] Back",
                self.selected()
            )
        } else if q.selected_answer.is_some() {
            "[f] Follow up  [m] More  [Esc] Back".into()
        } else {
            "[Enter] Ask this question  [m] More  [Esc] Back".into()
        }
    }
    fn checkpoint(
        &mut self,
        workspace: &str,
        local: &mut crate::local::Local,
    ) -> Result<(), String> {
        let requests: Vec<_> = self
            .rows
            .iter()
            .filter(|q| q.version.is_none())
            .filter_map(|q| q.request.clone())
            .collect();
        if requests.is_empty() {
            return Ok(());
        }
        let result = self.record(workspace, local, &requests, None);
        for q in &mut self.rows {
            if q.request.is_some() && q.version.is_none() {
                if let Ok(version) = result {
                    q.version = Some(version)
                } else {
                    q.request = None;
                    q.due = None
                }
            }
        }
        result.map(|_| ())
    }
    fn record(
        &self,
        workspace: &str,
        local: &mut crate::local::Local,
        requests: &[Answer],
        previous: Option<&(i64, Answer)>,
    ) -> Result<i64, String> {
        let s = local.active.as_mut().ok_or("Reopen review")?;
        if self.identity.as_ref() != Some(&Identity::new(workspace, s)) {
            return Err("Question belongs to another review".into());
        }
        local
            .db
            .as_mut()
            .ok_or("Storage unavailable")?
            .update(s, |w, _, version| {
                if let Some(old) = previous {
                    let pos = w
                        .investigations
                        .iter()
                        .position(|a| a == old)
                        .ok_or("Request changed / reopen questions")?;
                    w.investigations.remove(pos);
                }
                for a in requests {
                    if w.items.get(a.index) != Some(&a.question)
                        || w.investigations
                            .iter()
                            .any(|(_, r)| r.index == a.index && r.question == a.question)
                        || a.references.iter().any(|loc| {
                            !w.items.iter().any(|item| {
                                item.destination == Destination::Instruction
                                    && item.location() == loc
                                    && item.can_replace()
                            })
                        })
                    {
                        return Err("Question or reference changed / reopen questions");
                    }
                    w.investigations.push((version, a.clone()));
                }
                Ok(version)
            })
            .map_err(|e| e.to_string())
    }
    fn recover(
        &mut self,
        workspace: &str,
        local: &mut crate::local::Local,
        restart: bool,
    ) -> Result<(), String> {
        let previous = self.rows[self.cursor].interrupted.as_ref().unwrap();
        let requests = if restart {
            std::slice::from_ref(&previous.1)
        } else {
            &[]
        };
        let version = self.record(workspace, local, requests, Some(previous))?;
        if self.rows[self.cursor].earlier {
            self.rows.remove(self.cursor);
            self.open = !self.rows.is_empty();
            self.cursor = self.cursor.min(self.rows.len().saturating_sub(1));
            self.scroll = Reader::default();
            return Ok(());
        }
        let q = &mut self.rows[self.cursor];
        let (_, request) = q.interrupted.take().unwrap();
        if restart {
            q.version = Some(version);
            q.request = Some(request);
            q.due = Some(Instant::now() + Duration::from_millis(500));
        }
        Ok(())
    }
    pub fn ask_saved(&mut self, workspace: &str, s: &Session, index: usize) {
        self.show(workspace, s);
        if let Some(position) = self
            .rows
            .iter()
            .position(|q| !q.earlier && q.index == index)
        {
            self.cursor = position;
            if !self.installed {
                self.key(KeyCode::Enter);
            }
        }
    }
    pub fn save(&mut self, workspace: &str, local: &mut crate::local::Local) -> Result<(), String> {
        let (Some(db), Some(s)) = (&mut local.db, &mut local.active) else {
            return Ok(());
        };
        if self.identity.as_ref() != Some(&Identity::new(workspace, s)) {
            return Err("Question belongs to another review".into());
        }
        let mut superseded = false;
        db.update(s, |work, _, _| {
            // Keep the original question even if another terminal edited it.
            // Only exact matches appear under the current instruction.
            for (version, answer) in &self.pending {
                if let Some(version) = version {
                    let Some(index) = work
                        .investigations
                        .iter()
                        .position(|(v, a)| v == version && a.index == answer.index)
                    else {
                        superseded = true;
                        continue;
                    };
                    work.investigations.remove(index);
                }
                work.answers.push(answer.clone());
            }
            Ok(())
        })
        .map_err(|e| e.to_string())?;
        self.pending.clear();
        if superseded {
            let open = self.open;
            self.show(workspace, s);
            self.open &= open;
        }
        Ok(())
    }
    pub fn show(&mut self, workspace: &str, s: &Session) {
        let identity = Identity::new(workspace, s);
        if self.identity.as_ref() != Some(&identity) {
            // Only keep work in flight. Reload saved history from the journal.
            if let Some(old) = self.identity.take()
                && (!self.pending.is_empty() || self.rows.iter().any(|q| q.due.is_some()))
            {
                self.parked.push(Parked {
                    identity: old,
                    rows: std::mem::take(&mut self.rows),
                    pending: std::mem::take(&mut self.pending),
                });
            }
            self.rows.clear();
            if let Some(i) = self.parked.iter().position(|p| p.identity == identity) {
                let parked = self.parked.swap_remove(i);
                self.rows = parked.rows;
                self.pending = parked.pending;
            }
            self.identity = Some(identity);
        }
        self.save_on_return = !self.pending.is_empty();
        // An edit or relocation invalidates this simulated answer. Never apply
        // a delayed response to a different instruction occupying the same slot.
        self.rows
            .retain(|q| !q.earlier && s.work.items.get(q.index) == Some(&q.item));
        for (index, item) in saved(s) {
            if !self.rows.iter().any(|q| q.index == index) {
                self.rows.push(Question::new(index, item));
            }
        }
        // A peer can edit or retire the question while a follow-up is in
        // flight. Keep the original request separate from its replacement.
        for (_, a) in &s.work.investigations {
            if !self
                .rows
                .iter()
                .any(|q| q.index == a.index && q.item == a.question)
            {
                let mut row = Question::new(a.index, &a.question);
                row.earlier = true;
                self.rows.push(row);
            }
        }
        self.open = !self.rows.is_empty();
        for row in &mut self.rows {
            if row.earlier || self.pending.is_empty() {
                row.interrupted = s
                    .work
                    .investigations
                    .iter()
                    .find(|(_, a)| {
                        row.due.is_none() && a.index == row.index && a.question == row.item
                    })
                    .cloned();
                row.answers = s
                    .work
                    .answers
                    .iter()
                    .filter(|a| a.index == row.index && a.question == row.item)
                    .cloned()
                    .collect();
                row.selected_answer = row.answers.len().checked_sub(1);
            }
            row.marked = false;
        }
        self.references.clear();
        self.more = false;
        self.follow_up = None;
        self.invalid = false;
        self.cursor = 0;
        self.scroll = Reader::default();
    }
    pub fn poll(&mut self, now: Instant) -> bool {
        let mut changed = std::mem::take(&mut self.save_on_return);
        for q in &mut self.rows {
            if q.due.is_some_and(|due| now >= due) {
                let live = if self.installed {
                    let Some(result) = q
                        .reply
                        .as_ref()
                        .map(|r| r.poll())
                        .unwrap_or(Some(Err("OpenCode interrupted")))
                    else {
                        continue;
                    };
                    q.reply = None;
                    match result {
                        Ok(text) => Some(text),
                        Err(e) => {
                            q.interrupt(e.into());
                            changed = true;
                            continue;
                        }
                    }
                } else {
                    None
                };
                let loc = q.item.location();
                let mut answer = q.request.take().unwrap();
                answer.text = live.unwrap_or_else(||match (answer.follow_up.as_ref(), answer.references.len()) {
                    (Some(_), _) => format!(
                        "Partial · Simulated follow-up to answer {}. The pinned selection spans lines {}–{}. Runtime behavior remains unverified.",
                        q.answers.len(),
                        loc.first,
                        loc.last
                    ),
                    (_, 0) => format!(
                        "Inconclusive · Simulated answer. The selected range is in {} ({:?}). Behavior remains unverified.",
                        loc.path, loc.side
                    ),
                    (_, n) => format!(
                        "Partial · Simulated comparison with {n} additional references. Cross-file behavior remains unverified."
                    ),
                });
                self.pending.push((q.version.take(), answer.clone()));
                q.answers.push(answer);
                q.selected_answer = Some(q.answers.len() - 1);
                q.due = None;
                changed = true;
            }
        }
        changed
    }
    pub fn navigate(&mut self, app: &mut rednib_app::App, key: KeyCode) {
        if self.origin.is_some() {
            if key == KeyCode::Esc {
                app.state.review = self.origin.take();
            }
            return;
        }
        if self.follow_up.is_some() || key != KeyCode::Char('g') {
            self.key(key);
            return;
        }
        let loc = self.rows[self.cursor].item.location();
        let (Some(index), Some(mut view)) =
            (app.state.index(&app.changes), app.state.review.clone())
        else {
            self.open = false;
            return;
        };
        let change = &app.changes[index];
        view.side = loc.side;
        view.focus = rednib_core::Pane::Code;
        view.horizontal = 0;
        view.folds.clear();
        for (index, file) in change.files.iter().enumerate() {
            view.open = index;
            view.highlighted = index;
            let Some(line) = file
                .lines
                .iter()
                .position(|l| l.number(loc.side) == Some(loc.last))
            else {
                continue;
            };
            view.line = line;
            view.origin = file
                .lines
                .iter()
                .position(|l| l.number(loc.side) == Some(loc.first));
            if rednib_core::annotation::Location::capture(change, &view, "").as_ref() == Ok(loc) {
                self.origin = app.state.review.replace(view);
                self.invalid = false;
                return;
            }
        }
        self.invalid = true;
        self.scroll = Reader::default();
    }
    fn key(&mut self, key: KeyCode) {
        use KeyCode::*;
        let n = self.rows.len();
        let current = self.cursor;
        if let Some(input) = &mut self.follow_up {
            match key {
                Esc => {
                    self.follow_up = None;
                    return;
                }
                Backspace => {
                    input.pop();
                    return;
                }
                Char(ch) => {
                    input.push(ch);
                    return;
                }
                Enter if !input.trim().is_empty() => (),
                _ => return,
            }
        }
        match key {
            Esc => {
                self.open = false;
                self.references.clear();
                for q in &mut self.rows {
                    q.marked = false;
                }
            }
            PageDown => return self.scroll.move_by(5),
            Tab => {
                let selected = &self.rows[current];
                let index = selected.index;
                let item = selected.item.clone();
                self.rows.sort_by_key(Question::group);
                self.cursor = self
                    .rows
                    .iter()
                    .position(|q| q.index == index && q.item == item)
                    .unwrap();
            }
            PageUp => return self.scroll.move_by(-5),
            Left | Right => {
                let q = &mut self.rows[current];
                if let Some(i) = q.selected_answer {
                    let count = q.answers.len();
                    q.selected_answer =
                        Some((i + if key == Right { 1 } else { count - 1 }) % count);
                }
            }
            Up | Down | Char('J' | 'K') => {
                self.invalid = false;
                self.cursor = (current
                    + if matches!(key, Down | Char('J')) {
                        1
                    } else {
                        n - 1
                    })
                    % n;
                if matches!(key, Char(_)) {
                    self.rows.swap(current, self.cursor);
                }
            }
            Char(' ') if self.rows[current].due.is_none() => self.rows[current].marked ^= true,
            Char('l') => {
                let loc = self.rows[current].item.location();
                if let Some(i) = self.references.iter().position(|r| r == loc) {
                    self.references.remove(i);
                } else {
                    self.references.push(loc.clone());
                }
            }
            Char('f')
                if self.rows[current].due.is_none() && !self.rows[current].answers.is_empty() =>
            {
                self.follow_up = Some(String::new());
                self.scroll = Reader::default();
            }
            Enter if self.invalid => return,
            Enter | Char('o') => {
                let follow_up = self.follow_up.take();
                let independent = key == Char('o');
                let marked =
                    !independent && follow_up.is_none() && self.rows.iter().any(|q| q.marked);
                if !marked
                    && !independent
                    && follow_up.is_none()
                    && !self.rows[current].answers.is_empty()
                {
                    return;
                }
                self.more = false;
                for (i, q) in self.rows.iter_mut().enumerate() {
                    if q.interrupted.is_none()
                        && q.due.is_none()
                        && ((marked && q.marked) || (!marked && i == current))
                    {
                        q.request = Some(Answer {
                            independent,
                            index: q.index,
                            question: q.item.clone(),
                            references: self
                                .references
                                .iter()
                                .filter(|r| *r != q.item.location())
                                .cloned()
                                .collect(),
                            follow_up: follow_up.clone(),
                            text: String::new(),
                        });
                        q.due = Some(Instant::now() + Duration::from_millis(500));
                    }
                    q.marked = false;
                    q.error = None;
                }
                self.references.clear();
            }
            _ => return,
        }
        self.scroll = Reader::default();
    }
    pub fn text(&self) -> String {
        let q = &self.rows[self.cursor];
        let loc = q.item.location();
        let selected = self.selected();
        let mut text = format!(
            "Question {} of {}   {}   {} selected   [Up/Down] Browse\n{} {:?} {}–{}\n\n{}\n\n{}\n\n",
            self.cursor + 1,
            self.rows.len(),
            q.state(),
            selected,
            loc.path,
            loc.side,
            loc.first,
            loc.last,
            q.item.text,
            loc.source
        );
        if self.installed {
            text.insert_str(0,"OpenCode · active account can change · no OS sandbox\nSend selected questions, code and references. Follow-ups include the selected answer.\n");
        }
        if let Some(e) = &q.error {
            text.push_str(e);
            text.push('\n')
        }
        if let Some((_, a)) = &q.interrupted {
            text.push_str(if q.earlier{
                "Earlier question · the saved instruction changed. Restart is unavailable.\nDiscard ignores any outstanding reply and keeps saved answers.\n"
            }else{
                "Another terminal may still be working. Restart or discard ignores its reply.\n"
            });
            if let Some(prompt) = &a.follow_up {
                text.push_str(&format!("Follow-up: {prompt}\n"))
            }
            if a.independent {
                text.push_str("Independent opinion\n")
            }
            for loc in &a.references {
                text.push_str(&format!(
                    "Reference: {} {:?} {}–{}\n",
                    loc.path, loc.side, loc.first, loc.last
                ))
            }
            text.push('\n');
        }
        if q.marked {
            text.push_str("Selected for this batch\n");
        }
        if self.rows.len() > 1 {
            let mut counts = [0; 4];
            for row in &self.rows {
                counts[row.group()] += 1;
            }
            text.push_str(&format!(
                "Pending {}   In progress {}   Answered {}{}   [Tab] Group by status\n",
                counts[0],
                counts[1],
                counts[2],
                if counts[3] == 0 {
                    String::new()
                } else {
                    format!("   Unfinished {}", counts[3])
                }
            ));
        }
        if self.invalid {
            text.insert_str(
                0,
                "Blocked · Cannot verify this reference against the current comparison.\n",
            );
        }
        for (i, other) in self.rows.iter().enumerate().filter(|(_, row)| row.marked) {
            let at = other.item.location();
            text.push_str(&format!(
                "  {} · {} {:?} {}–{} · {}\n",
                i + 1,
                at.path,
                at.side,
                at.first,
                at.last,
                other.item.text
            ));
        }
        for (i, answer) in q.answers.iter().enumerate() {
            if answer.independent {
                text.push_str("Independent opinion · no previous answers included\n");
            }
            if let Some(prompt) = &answer.follow_up {
                text.push_str(&format!("Follow-up: {prompt}\n"));
            }
            let marker = if q.selected_answer == Some(i) {
                "> "
            } else {
                "  "
            };
            text.push_str(&format!("{marker}Answer {} · {}\n\n", i + 1, answer.text));
        }
        if self.more
            && q.selected_answer.is_some()
            && q.due.is_none()
            && !self.invalid
            && !q.earlier
        {
            text.push_str(
                "[Left/Right] Answer   [n] Private note   [c] Review draft   [v] Finding\n",
            );
        }
        for loc in &self.references {
            text.push_str(&format!(
                "Reference: {} {:?} {}–{}\n",
                loc.path, loc.side, loc.first, loc.last
            ));
        }
        if let Some(input) = &self.follow_up {
            text.insert_str(
                0,
                &format!(
                    "Follow-up: {input}▏\nOnly this question, code, references and answer {}\n",
                    q.selected_answer.unwrap() + 1
                ),
            );
        }
        if self.more && q.interrupted.is_none() {
            text.insert_str(0,"[Space] Select   [g] View source   [l] Toggle reference\n[o] Ask independently   [Shift+J/K] Reorder\n");
        } else if self.follow_up.is_none() && q.due.is_none() {
            text.push_str("\n[g] View source");
        }
        if self.more && q.due.is_none() && q.interrupted.is_none() {
            text.push_str(
                "\n[e] Edit   [Shift+R] Remove from questions and keep as a private note",
            );
        }
        text
    }
}

#[test]
fn restart_and_discard_fence_late_answers_across_terminals() {
    use KeyCode::*;
    use rednib_app::App;
    use rednib_core::annotation::Location;
    use rednib_infra::{Demo, sessions::Journal};
    let mut app = App::load(&Demo);
    let _ = app.dispatch(rednib_core::Action::Open);
    let home = tempfile::tempdir().unwrap();
    let mut db = Journal::shared(home.path()).unwrap();
    let source = &app.changes[0];
    let view = app.state.review.as_ref().unwrap();
    let mut s = db.start("demo", source, view).unwrap();
    db.update(&mut s, |w, _, _| {
        for (i, file) in source.files.iter().enumerate() {
            let mut view = view.clone();
            view.open = i;
            view.line = file.lines.iter().position(|l| l.after.is_some()).unwrap();
            w.items.push(Item {
                destination: Destination::Instruction,
                original: Location::capture(source, &view, "").unwrap(),
                text: format!("Review {i}"),
                link: None,
                placement: None,
                replacement: None,
                copied_from: None,
            });
        }
        Ok(())
    })
    .unwrap();
    let id = s.id;
    let open = || {
        let mut c = crate::Controls::default();
        let mut db = Journal::shared(home.path()).unwrap();
        let current = db.claim(id, false).unwrap();
        c.questions.show("default", &current);
        c.local.active = Some(current);
        c.local.db = Some(db);
        c
    };
    let later = || Instant::now() + Duration::from_secs(5);
    let mut batch = open();
    for k in [Char(' '), Down, Char(' ')] {
        batch.question_key(&mut app, k)
    }
    assert!(batch.questions.footer().contains("Ask 2 selected"));
    assert!(batch.questions.text().contains("Selected for this batch"));
    assert!(open().local.active.unwrap().work.investigations.is_empty());
    batch.question_key(&mut app, Enter);
    assert_eq!(open().local.active.unwrap().work.investigations.len(), 2);
    for k in [Char('x'), Up, Char('x')] {
        batch.question_key(&mut app, k)
    }
    assert!(!batch.questions.poll(later()));
    assert!(open().local.active.unwrap().work.investigations.is_empty());
    assert!(batch.questions.footer().contains("Ask this question"));
    let mut original = open();
    let mut stale = open();
    for k in [Char('l'), Down, Char('o')] {
        original.question_key(&mut app, k)
    }
    assert!(original.questions.text().contains("Investigating"));
    stale.question_key(&mut app, Down);
    stale.question_key(&mut app, Enter);
    assert!(!stale.questions.open && !stale.questions.poll(later()));
    let mut peer = open();
    let mut concurrent = open();
    for c in [&mut peer, &mut concurrent] {
        c.question_key(&mut app, Down);
        c.question_key(&mut app, Tab);
        assert!(c.questions.footer().contains("Restart"));
        c.question_key(&mut app, Enter);
        let text = c.questions.text();
        assert!(
            text.contains("Unfinished")
                && text.contains("Reference:")
                && text.contains("Independent opinion")
        );
        assert!(!c.questions.poll(later()));
    }
    peer.question_key(&mut app, Char('r'));
    assert!(peer.questions.footer().contains("Cancel"));
    concurrent.question_key(&mut app, Char('x'));
    assert!(concurrent.notice.contains("Request changed"));
    assert!(original.questions.poll(later()));
    original
        .questions
        .save("default", &mut original.local)
        .unwrap();
    assert!(open().local.active.unwrap().work.answers.is_empty());
    assert!(peer.questions.poll(later()));
    peer.questions.save("default", &mut peer.local).unwrap();
    let mut next = open();
    for k in [Down, Char('f'), Char('?'), Enter] {
        next.question_key(&mut app, k)
    }
    let mut restored = open();
    restored.question_key(&mut app, Down);
    assert!(restored.questions.text().contains("Follow-up: ?"));
    restored.question_key(&mut app, Char('x'));
    assert!(next.questions.poll(later()));
    next.questions.save("default", &mut next.local).unwrap();
    let current = open().local.active.unwrap();
    assert_eq!(current.work.answers.len(), 1);
    assert!(current.work.investigations.is_empty());
    assert_eq!(current.work.answers[0].references.len(), 1);
    let mut edited = open();
    for k in [Down, Char('f'), Char('!'), Enter] {
        edited.question_key(&mut app, k)
    }
    db.update(&mut s, |work, _, _| {
        work.items[1].text = "Revised question".into();
        Ok(())
    })
    .unwrap();
    let mut recovered = open();
    assert_eq!(recovered.questions.rows.len(), 3);
    for k in [
        Up,
        Tab,
        Enter,
        Char('r'),
        Char('n'),
        Char('c'),
        Char('v'),
        Char('l'),
        Char('g'),
    ] {
        recovered.question_key(&mut app, k);
        let text = recovered.questions.text();
        assert!(
            text.contains("Earlier question")
                && text.contains("Follow-up: !")
                && text.contains("Answer 1")
        );
        assert!(!recovered.questions.footer().contains("Restart"));
    }
    assert!(recovered.local.editor.is_none() && !recovered.questions.poll(later()));
    recovered.question_key(&mut app, Char('x'));
    assert!(recovered.questions.open && recovered.questions.text().contains("Revised question"));
    assert!(edited.questions.poll(later()));
    edited.questions.save("default", &mut edited.local).unwrap();
    assert_eq!(open().local.active.unwrap().work.answers.len(), 1);
    let mut mismatch = open();
    mismatch.storage = Some("other".into());
    mismatch.question_key(&mut app, Enter);
    assert!(mismatch.notice.contains("another review"));
    let mut retired = open();
    retired.question_key(&mut app, Enter);
    db.update(&mut s, |work, _, _| {
        for item in &mut work.items {
            item.destination = Destination::Note
        }
        Ok(())
    })
    .unwrap();
    assert!(available(&s));
    let mut last = open();
    assert!(last.questions.text().contains("Earlier question"));
    last.question_key(&mut app, Char('x'));
    assert!(!last.questions.open);
    assert!(!available(last.local.active.as_ref().unwrap()));
}

#[test]
fn installed_ask_previews_the_new_question_without_starting_inference() {
    use rednib_infra::{Demo, sessions::Journal};
    let mut app = rednib_app::App::load(&Demo);
    let _ = app.dispatch(rednib_core::Action::Open);
    let change = &mut app.changes[0];
    let view = app.state.review.as_mut().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let mut db = Journal::shared(dir.path()).unwrap();
    let mut c = crate::Controls::default();
    c.local.active = Some(db.start("demo", change, view).unwrap());
    c.local.db = Some(db);
    c.questions.installed = true;
    c.findings.installed = true;
    c.local_action(change, view, "instruction").unwrap();
    c.local.editor.as_mut().unwrap().paste("Why is this safe?");
    assert!(
        c.modal_actions()
            .iter()
            .any(|a| a.label == "Preview ask" && a.description().contains("context"))
    );
    c.edit_key(KeyCode::F(4).into());
    assert!(c.questions.open && c.questions.text().contains("Why is this safe?"));
    let render = |c: &mut crate::Controls, app: &rednib_app::App| {
        let mut term = ratatui::Terminal::new(ratatui::backend::TestBackend::new(80, 24)).unwrap();
        term.draw(|f| crate::ui::draw(f, app, c, &mut crate::mouse::Hits::default()))
            .unwrap();
        term.backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>()
    };
    assert!(render(&mut c, &app).contains("Ask AI · OpenCode"));
    assert!(c.questions.rows[0].request.is_none());
    assert!(
        c.local
            .active
            .as_ref()
            .unwrap()
            .work
            .investigations
            .is_empty()
    );
    c.question_key(&mut app, KeyCode::Esc);
    assert!(!c.questions.open);
    c.open_setup(&app);
    assert!(render(&mut c, &app).contains("Review guidance"));
    c.configuration.row = 5;
    c.setup_key(&mut app, KeyCode::Enter.into());
    assert!(render(&mut c, &app).contains("Review guidance [Ctrl+S]"));
}

#[test]
fn ask_now_saves_only_the_selected_instruction_and_retains_followups() {
    use KeyCode::*;
    use crossterm::event::{KeyEvent, KeyModifiers};
    use rednib_app::App;
    use rednib_infra::{Demo, sessions::Journal};
    let mut app = App::load(&Demo);
    let _ = app.dispatch(rednib_core::Action::Open);
    let mut change = app.changes[0].clone();
    let mut view = app.state.review.clone().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let mut db = Journal::shared(dir.path()).unwrap();
    let s = db.start("demo", &change, &view).unwrap();
    let id = s.id;
    let mut c = crate::Controls::default();
    c.findings.demo = true;
    c.local.active = Some(s);
    c.local.db = Some(db);
    for (index, text) in ["First question", "Second question"]
        .into_iter()
        .enumerate()
    {
        view.open = index;
        view.line = change.files[index]
            .lines
            .iter()
            .position(|l| l.after.is_some())
            .unwrap();
        c.local_action(&mut change, &mut view, "instruction")
            .unwrap();
        c.local.editor.as_mut().unwrap().paste(text);
        assert!(
            c.modal_actions()
                .iter()
                .any(|a| a.label == "Ask now" && a.description().contains("answer"))
        );
        c.edit_key(if index == 0 {
            KeyEvent::new(Char('s'), KeyModifiers::CONTROL)
        } else {
            F(4).into()
        });
    }
    let later = || Instant::now() + Duration::from_secs(3);
    let p = &mut c.questions;
    assert!(p.text().contains("Second question") && p.text().contains("Investigating"));
    p.key(Left);
    assert!(p.rows[p.cursor].selected_answer.is_none());
    let original = c.local.active.as_ref().unwrap();
    let mut other = original.clone();
    other.id += 1;
    p.show("default", &other);
    assert!(!p.poll(later()) && p.text().contains("Pending"));
    p.show("default", original);
    p.key(Down);
    assert!(p.text().contains("Investigating"));
    assert!(p.poll(later()));
    p.show("default", &other);
    assert!(!p.text().contains("Answer 1"));
    p.show("default", original);
    p.key(Down);
    assert!(p.text().contains("Answer 1") && p.poll(later()));
    assert!(p.save("other", &mut c.local).is_err());
    p.save("default", &mut c.local).unwrap();
    assert!(!p.poll(later()));
    for key in [
        Char('f'),
        Enter,
        Char('x'),
        Backspace,
        Esc,
        Char('f'),
        Char('g'),
        Char('?'),
    ] {
        p.navigate(&mut app, key);
    }
    assert!(p.text().contains("Follow-up: g?"));
    assert!(p.footer().contains("Send follow-up"));
    p.key(Enter);
    assert!(p.poll(later()));
    assert!(p.text().contains("Partial") && p.text().contains("Answer 2"));
    for key in [Char('l'), Char('l'), Char('l'), Up] {
        p.key(key);
    }
    assert!(p.text().contains("Reference:"));
    p.key(Enter);
    assert!(p.poll(later()));
    assert!(p.text().contains("1 additional references"));
    p.save("default", &mut c.local).unwrap();
    let saved = c.local.db.as_ref().unwrap().load(id).unwrap();
    assert_eq!(saved.work.answers.len(), 3);
    assert_eq!(saved.work.answers[1].follow_up.as_deref(), Some("g?"));
    assert_ne!(
        saved.work.answers[2].references[0].path,
        saved.work.items[0].location().path
    );
    *p = Panel::default();
    p.show("default", &saved);
    p.key(Down);
    assert!(p.text().contains("Answer 2") && !p.poll(later()));
    assert!(p.text().contains("> Answer 2"));
    assert!(p.footer().contains("Follow up"));
    assert!(p.text().contains("View source"));
    p.key(Enter);
    assert!(!p.poll(later()));
    c.question_key(&mut app, Char('m'));
    assert!(c.questions.text().contains("Private note"));
    c.question_key(&mut app, Esc);
    assert!(!c.questions.text().contains("Toggle reference"));
    let p = &mut c.questions;
    p.key(Right);
    assert!(p.text().contains("> Answer 1"));
    p.key(Left);
    p.invalid = true;
    c.question_key(&mut app, Char('n'));
    assert!(c.questions.open && c.local.editor.is_none());
    for (key, destination, i) in [('c', Destination::Comment, 1), ('n', Destination::Note, 0)] {
        c.questions.show("default", &saved);
        c.questions.key(Down);
        if i == 0 {
            c.questions.key(Left);
        }
        c.question_key(&mut app, Char(key));
        let editor = c.local.editor.take().unwrap();
        assert!(
            editor.index.is_none()
                && editor.item.link.is_none()
                && editor.item.replacement.is_none()
        );
        assert_eq!(editor.item.destination, destination);
        assert_eq!(editor.item.text, saved.work.answers[i].text);
        assert_eq!(editor.item.original, saved.work.items[1].original);
        assert_eq!(c.local.active.as_ref().unwrap().work, saved.work);
    }
    let p = &mut c.questions;
    p.show("default", &saved);
    p.key(Down);
    p.key(Char('o'));
    assert!(p.poll(later()) && p.text().contains("Independent opinion"));
    p.save("default", &mut c.local).unwrap();
    p.invalid = true;
    p.key(Enter);
    assert!(!p.poll(later()));
    p.ask_saved("default", &saved, 99);
    assert!(!p.poll(later()));
    p.key(Char('J'));
    p.key(Tab);
    assert!(p.text().contains("Group by status") && p.text().contains("First question"));
    c.question_key(&mut app, Char('e'));
    let editor = c.local.editor.take().unwrap();
    assert_eq!(editor.index, Some(0));
    c.questions.show("default", &saved);
    c.local
        .active
        .as_mut()
        .unwrap()
        .work
        .unfinished
        .push((Some(1), editor.item.clone()));
    c.question_key(&mut app, Char('R'));
    assert!(c.notice.contains("existing draft"));
    c.local.active.as_mut().unwrap().work.unfinished.clear();
    for _ in 0..2 {
        c.questions.show("default", &saved);
        c.question_key(&mut app, Char('v'));
        assert!(c.notice.contains("Findings"), "{}", c.notice);
        let report = c.findings.visible("default", &change).unwrap();
        assert_eq!(report.findings.len(), 1);
        assert_eq!(report.findings[0].evidence, saved.work.answers[1].text);
        assert!(c.local.active.as_ref().unwrap().work.records.is_empty());
    }
    c.investigate_answer(&saved.work.answers[2]).unwrap();
    assert_eq!(
        c.findings
            .visible("default", &change)
            .unwrap()
            .findings
            .len(),
        2
    );
    let mut stale = saved.work.answers[2].clone();
    stale.text = "Not a saved answer".into();
    assert!(c.investigate_answer(&stale).is_err());
    c.findings.demo = false;
    assert!(c.investigate_answer(&stale).is_err());
    c.findings.demo = true;
    c.questions.show("default", &saved);
    c.question_key(&mut app, Char('R'));
    assert_eq!(
        c.local.editor.as_ref().unwrap().item.destination,
        Destination::Note
    );
    c.edit_key(KeyEvent::new(Char('s'), KeyModifiers::CONTROL));
    assert_eq!(saved.work.items.len(), 2);
    assert_eq!(
        super::questions::saved(c.local.active.as_ref().unwrap()).count(),
        1
    );
    c.questions.show("default", &saved);
    c.question_key(&mut app, Char('e'));
    assert!(c.notice.contains("changed"));
    let p = &mut c.questions;
    p.show("default", c.local.active.as_ref().unwrap());
    assert!(!p.text().contains("Group by status"));
    p.key(Char('o'));
    c.question_key(&mut app, Char('e'));
    assert!(c.questions.open);
    let p = &mut c.questions;
    p.rows[0].due = Some(Instant::now());
    c.local.active.as_mut().unwrap().id += 1;
    assert!(c.poll_findings(&app));
    assert!(c.notice.contains("another review"));
    c.local.active.as_mut().unwrap().id = id;
    c.local.db.as_mut().unwrap().detach();
    assert!(c.questions.save("default", &mut c.local).is_err());
    assert_eq!(c.questions.pending.len(), 1);
    assert!(c.questions.save("default", &mut Default::default()).is_ok());
}

#[test]
fn explicit_questions_keep_their_own_answers_and_reject_edited_inputs() {
    use crate::{Controls, controls::Command};
    use KeyCode::*;
    use rednib_app::App;
    use rednib_core::{Action, annotation::Location, source::Side};
    use rednib_infra::Demo;
    let mut app = App::load(&Demo);
    let _ = app.dispatch(Action::Open);
    let mut c = Controls::default();
    let _ = c.invoke(&mut app, Command::Questions);
    assert!(!c.questions.open);
    c.findings.demo = true;
    let change = app.changes[0].clone();
    let first = Item {
        destination: Destination::Instruction,
        original: Location {
            path: "src/old.rs".into(),
            revision: Some("old".into()),
            side: Side::Before,
            first: 2,
            last: 2,
            source: "return old;".into(),
        },
        text: "Who called this?".into(),
        link: None,
        placement: None,
        replacement: None,
        copied_from: None,
    };
    let mut second = first.clone();
    second.original.path = "src/new.rs".into();
    second.original.side = Side::After;
    second.text = "What changed?".into();
    let note = Item {
        destination: Destination::Note,
        text: "private".into(),
        ..first.clone()
    };
    let mut s = Session {
        id: 1,
        version: 1,
        source: change,
        work: Default::default(),
    };
    s.work.items = vec![first, second, note];
    c.local.active = Some(s.clone());
    let _ = c.invoke(&mut app, Command::Questions);
    assert!(c.blocks_review_refresh());
    assert!(!c.poll_findings(&app));
    let _ = c.key(&mut app, Down.into());
    let _ = c.key(&mut app, Up.into());
    let mut term = ratatui::Terminal::new(ratatui::backend::TestBackend::new(90, 24)).unwrap();
    term.draw(|f| crate::ui::draw(f, &app, &mut c, &mut crate::mouse::Hits::default()))
        .unwrap();
    let p = &mut c.questions;
    assert!(p.text().contains("Before 2") && p.text().contains("Pending"));
    assert_eq!(p.rows.len(), 2);
    for k in [
        PageDown,
        PageUp,
        Char('J'),
        Char('K'),
        Char(' '),
        Down,
        Up,
        Char('x'),
    ] {
        p.key(k);
    }
    assert!(p.text().contains("Selected for this batch"));
    let later = || Instant::now() + Duration::from_secs(2);
    assert!(!p.poll(later()));
    p.key(Enter);
    assert!(p.text().contains("Investigating"));
    p.key(Enter);
    p.key(Esc);
    assert!(p.poll(later()) && !p.open);
    p.show("default", &s);
    assert!(p.text().contains("Answer 1") && !p.text().contains("Answer 2"));
    p.key(Char(' '));
    p.key(Down);
    assert!(p.text().contains("Pending"));
    p.key(Char(' '));
    assert!(p.footer().contains("Ask 2 selected"));
    p.key(Enter);
    s.work.items[1].text = "Edited question".into();
    p.show("default", &s);
    assert!(p.poll(later()) && p.text().contains("Answer 2"));
    p.key(Down);
    assert!(p.text().contains("Edited question") && p.text().contains("Pending"));
    p.show("another", &s);
    assert!(p.text().contains("Pending"));
    p.navigate(&mut app, Char('g'));
    assert!(p.text().contains("Cannot verify"));
    let original = app.state.review.clone();
    let mut source = original.clone().unwrap();
    source.line += 1;
    s.work.items[0].original = Location::capture(&s.source, &source, "").unwrap();
    p.show("another", &s);
    p.key(Down);
    p.navigate(&mut app, Char('g'));
    assert_eq!(app.state.review.as_ref().unwrap().line, source.line);
    term.draw(|f| crate::ui::draw(f, &app, &mut c, &mut crate::mouse::Hits::default()))
        .unwrap();
    c.questions.navigate(&mut app, Enter);
    assert!(c.questions.origin.is_some());
    assert!(!c.questions.poll(later()));
    c.questions.navigate(&mut app, Esc);
    assert_eq!(app.state.review, original);
    assert!(c.questions.open);
    app.state.review = None;
    c.questions.navigate(&mut app, Char('g'));
    assert!(!c.questions.open);
    assert!(c.submitted.is_none() && !c.findings.running());
}
