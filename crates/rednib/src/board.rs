use crate::Controls;
use crossterm::event::KeyCode;
use rednib_core::publication::Intent;
use rednib_core::{Change, Review, discussion::Discussion};
use std::sync::mpsc::{self, Receiver};
mod preview;
#[derive(Default, PartialEq, Debug)]
pub enum After {
    #[default]
    Inbox,
    Stay,
    Next,
    Host,
}

#[test]
fn local_positions_never_authorize_publication() {
    use rednib_core::comparison::{Comparison, Pins};
    let mut c = Controls::default();
    let mut change = Change::default();
    let mut view = Review::default();
    assert_eq!(
        c.preview_review(&mut change, &mut view, false),
        Err("Open a pinned comparison".into())
    );
    assert!(
        c.board_action(&mut change, &mut view, "positions")
            .unwrap()
            .is_err()
    );
    let rev: rednib_core::comparison::Commit = "a".repeat(40).try_into().unwrap();
    change.comparison = Some(Comparison {
        pins: Pins {
            base: rev.clone(),
            target: rev.clone(),
            head: rev,
        },
        files: vec![],
        truncated: false,
    });
    c.gitlab = true;
    c.local.active = Some(Session {
        id: 1,
        version: 1,
        source: change.clone(),
        work: Default::default(),
    });
    c.board.fresh = true;
    c.board_action(&mut change, &mut view, "positions")
        .unwrap()
        .unwrap();
    assert!(c.board_text("").contains("local preview only"));
    assert!(c.confirm().is_err());
    c.board_action(&mut change, &mut view, "receipts")
        .unwrap()
        .unwrap();
    assert!(c.board_text("").contains("Publication receipts"));
    c.board_action(&mut change, &mut view, "threads")
        .unwrap()
        .unwrap();
    assert!(c.board_text("").contains("No cached discussions"));
    for command in ["revise g1 text", "resolve 1", "retry 1"] {
        assert!(
            c.board_action(&mut change, &mut view, command)
                .unwrap()
                .is_err()
        );
    }
    c.board.data = Some(Discussion::default());
    c.board.preview = true;
    assert!(
        c.board_text("")
            .contains("Refresh the connected merge request")
    );
    assert!(c.confirm().is_err());
}
#[derive(Default)]
pub struct Board {
    focus: usize,
    revisions: bool,
    acknowledged: Option<(i64, i64)>,
    stack: Option<String>,
    peers: Option<Receiver<String>>,
    pub conversation: Conversation,
    gitlab_plan: Option<rednib_infra::gitlab::submission::Plan>,
    positions: bool,
    rendered: Option<(i64, i64, Preview)>,
    pub after: After,
    pub waiting: bool,
    pub completed: Option<(rednib_core::publication::Verdict, usize)>,
    intent: Intent,
    sending: Option<Sending>,
    pub fresh: bool,
    pub(crate) receipts: bool,
    pub visible: bool,
    pub preview: bool,
    pub scroll: u16,
    pub data: Option<Discussion>,
    pub unresolved: bool,
    load: Option<Receiver<Result<Discussion, String>>>,
}
#[derive(Default)]
pub struct Conversation {
    pending: bool,
    pub selected: usize,
    pub inline: bool,
    pub details: bool,
}
impl Board {
    pub fn conversations(&self) -> Option<&Discussion> {
        (self.visible
            && !self.conversation.pending
            && !self.preview
            && !self.positions
            && !self.receipts
            && self.load.is_none()
            && self.sending.is_none())
        .then_some(self.data.as_ref()?)
    }
    pub fn choices(&self) -> Vec<usize> {
        self.conversations()
            .into_iter()
            .flat_map(|d| d.threads.iter().enumerate())
            .filter_map(|(i, t)| (!self.unresolved || !t.is_resolved).then_some(i))
            .collect()
    }
    pub fn current(&self) -> Option<usize> {
        self.choices().get(self.conversation.selected).copied()
    }
    pub fn anchor_open(&self) -> bool {
        self.conversation.inline && !self.conversation.details && self.current().is_some()
    }
}
impl Board {
    pub(crate) fn load_stack(
        &mut self,
        workspace: String,
        reviewer: String,
        peers: Vec<rednib_core::inbox::Pull>,
        label: String,
        gitlab: bool,
    ) {
        let (tx, rx) = mpsc::channel();
        self.stack = Some(format!("{label}\nReading local decisions…"));
        self.peers = Some(rx);
        std::thread::spawn(move || {
            let mut text =
                format!("{label}\nOther members / local snapshot / Esc then {{ or }} to switch");
            let db = crate::local::journal(&workspace);
            for p in peers {
                let status = db
                    .as_ref()
                    .ok()
                    .and_then(|db| db.submission_status(&reviewer, &p).ok())
                    .unwrap_or_else(|| "Local status unavailable".into());
                text.push_str(&format!(
                    "\n{}{}  {status}",
                    if gitlab { "!" } else { "#" },
                    p.number
                ));
            }
            let _ = tx.send(text);
        });
    }
}
impl Controls {
    pub fn board_action(
        &mut self,
        c: &mut Change,
        v: &mut Review,
        action: &str,
    ) -> Option<Result<String, String>> {
        if action == "conversation-details" {
            self.board.conversation.details = true;
            self.board.scroll = 0;
            return Some(Ok("Discussion details".into()));
        }
        if matches!(action, "thread" | "reply") {
            let result = (|| {
                let index = self.board.current().ok_or("Select a discussion first")?;
                let n = (index + 1).to_string();
                if action == "reply"
                    && self.board.data.as_ref().unwrap().threads[index]
                        .line
                        .is_none()
                {
                    return self.reply(c, v, &n);
                }
                let note = self.jump_thread(c, v, &n)?;
                self.board.visible = true;
                self.board.conversation.inline = true;
                self.board.conversation.details = false;
                self.board.scroll = 0;
                if action == "reply" {
                    self.reply(c, v, &n)
                } else {
                    Ok(note)
                }
            })();
            return Some(result);
        }
        if let Some(arg) = action.strip_prefix("after ") {
            match arg {
                "stay" => self.board.after = After::Stay,
                "inbox" => self.board.after = After::Inbox,
                "next" => self.board.after = After::Next,
                "host" => self.board.after = After::Host,
                "waiting" => self.board.waiting = true,
                "reviewed" => self.board.waiting = false,
                _ => {
                    return Some(Err(
                        "Use after inbox, stay, next, host, waiting or reviewed".into(),
                    ));
                }
            }
            return Some(Ok(format!(
                "After submission: {:?} / waiting {}",
                self.board.after, self.board.waiting
            )));
        }
        if let Some(arg) = action.strip_prefix("retry ") {
            return Some(self.retry_record(arg));
        }
        if action == "check-publication" {
            return Some(self.check_publication());
        }
        if action == "receipts" {
            self.board.positions = false;
            self.board.visible = true;
            self.board.preview = false;
            self.board.receipts = true;
            self.board.scroll = 0;
            return Some(Ok("Local publication history".into()));
        }
        if let Some(n) = action.strip_prefix("reply ") {
            return Some(self.reply(c, v, n));
        }
        if let Some(n) = action.strip_prefix("thread ") {
            return Some(self.jump_thread(c, v, n));
        }
        if let Some(n) = action.strip_prefix("import ") {
            return Some(self.import_pending(c, v, n));
        }
        let (name, arg) = action.split_once(' ').unwrap_or((action, ""));
        if matches!(name, "revise" | "withdraw" | "delete") {
            return Some(self.correction(c, v, name, arg));
        }
        if matches!(
            name,
            "post" | "reply-now" | "reply-resolve" | "resolve" | "reopen"
        ) {
            return Some(self.single(c, v, name, arg));
        }
        if matches!(
            name,
            "approve"
                | "comment-only"
                | "changes"
                | "acknowledge"
                | "block"
                | "unblock"
                | "summary"
                | "template"
        ) {
            return Some(self.readiness(name, arg));
        }
        if matches!(name, "exclude" | "include" | "fallback") {
            return Some(self.select_item(name, arg));
        }
        if action == "positions" {
            if !self.gitlab || self.local.active.is_none() || c.comparison.is_none() {
                return Some(Err("Open a local GitLab review first".into()));
            }
            self.board.load = None;
            self.board.fresh = false;
            self.board.rendered = None;
            self.board.visible = true;
            self.board.preview = true;
            self.board.positions = true;
            self.board.receipts = false;
            self.board.scroll = 0;
            return Some(Ok("Local positions / no host request".into()));
        }
        if matches!(action, "submit" | "preview" | "mark all and submit") {
            return Some(self.preview_review(c, v, action.starts_with("mark")));
        }
        match action {
            "pending" | "threads" | "unresolved" => {
                let result = self.threads(c, action == "unresolved");
                self.board.conversation.pending = action == "pending";
                Some(result)
            }
            _ => None,
        }
    }
    fn correction(
        &mut self,
        c: &mut Change,
        v: &mut Review,
        name: &str,
        args: &str,
    ) -> Result<String, String> {
        use rednib_core::publication::{ChangeRequest, Correction, Kind};
        let d = self.board.data.as_ref().ok_or("Open discussions first")?;
        let (reference, body) = args.split_once(' ').unwrap_or((args, ""));
        let index = |s: &str| {
            s.parse::<usize>()
                .ok()
                .and_then(|n| n.checked_sub(1))
                .ok_or("Use gN, rN or THREAD.MESSAGE")
        };
        let (kind, m) = if let Some(n) = reference.strip_prefix('g') {
            (Kind::General, d.general.get(index(n)?))
        } else if let Some(n) = reference.strip_prefix('r') {
            (Kind::Summary, d.reviews.get(index(n)?))
        } else {
            let (i, j) = reference
                .split_once('.')
                .ok_or("Use gN, rN or THREAD.MESSAGE")?;
            let j = index(j)?;
            (
                Kind::Inline,
                d.threads.get(index(i)?).and_then(|t| t.messages.get(j)),
            )
        };
        let m = m.ok_or("Unknown comment")?;
        let action = match name {
            "revise" => Correction::Edit(body.into()),
            "withdraw" => Correction::Withdraw(body.into()),
            _ if body.is_empty() => Correction::Delete,
            _ => return Err("Use :delete gN or :delete THREAD.MESSAGE".into()),
        };
        let request = ChangeRequest {
            kind,
            id: m.id.clone(),
            before: m.body.clone(),
            updated: m.updated_at.clone(),
            action,
        };
        if !request.allowed(d) {
            return Err("Check ownership, permission and replacement text".into());
        }
        let note = self.preview_review(c, v, false)?;
        self.board.intent = Intent::Correct(request);
        Ok(note)
    }
    fn single(
        &mut self,
        c: &mut Change,
        v: &mut Review,
        name: &str,
        arg: &str,
    ) -> Result<String, String> {
        let n = arg
            .parse::<usize>()
            .ok()
            .filter(|&n| n > 0)
            .ok_or("Choose a number")?;
        let intent = if matches!(name, "resolve" | "reopen") {
            let thread = self
                .board
                .data
                .as_ref()
                .and_then(|d| d.threads.get(n - 1))
                .ok_or("Open discussions first")?;
            Intent::Resolution {
                thread: thread.id.clone(),
                resolve: name == "resolve",
            }
        } else {
            Intent::One {
                item: n,
                resolve: name == "reply-resolve",
            }
        };
        let note = self.preview_review(c, v, false)?;
        self.board.intent = intent;
        Ok(note)
    }
    fn retry_record(&mut self, arg: &str) -> Result<String, String> {
        let (n, warning) = arg.split_once(' ').unwrap_or((arg, ""));
        if warning != "--risk-duplicate" || !self.board.fresh {
            return Err("Refresh discussions before enabling retry. Duplicate risk.".into());
        }
        let i = n
            .parse::<usize>()
            .ok()
            .and_then(|n| n.checked_sub(1))
            .ok_or("Choose a receipt")?;
        let s = self.local.active.as_mut().ok_or("No review")?;
        let mut w = s.work.clone();
        let r = w.records.get_mut(i).ok_or("Unknown receipt")?;
        let data = self.board.data.as_ref().ok_or("Check publication first")?;
        if s.work.discussion.as_ref() != Some(data)
            || r.node != data.node
            || r.reviewer != data.reviewer
            || r.head != data.head
        {
            return Err("Check the original account and revision before retrying".into());
        }
        if !r.needs_check() || !r.candidates(data).is_empty() {
            return Err("Inspect matching published feedback first".into());
        }
        r.outcome = rednib_core::publication::Outcome::Cancelled;
        self.local
            .db
            .as_mut()
            .unwrap()
            .save_work(s, w)
            .map_err(|e| e.to_string())?;
        Ok("Retry enabled / choose Submit review to preview again".into())
    }
    pub fn recover_publication(&mut self, c: &Change) {
        if self.local.active.as_ref().is_some_and(|s| {
            s.work.confirmed_review().is_some() || s.work.records.iter().any(|r| r.needs_check())
        }) {
            self.notice = self.threads(c, false).unwrap_or_else(|e| e);
            self.board.receipts = true;
        }
    }
    fn readiness(&mut self, name: &str, arg: &str) -> Result<String, String> {
        use rednib_core::publication::Verdict;
        let s = self
            .local
            .active
            .as_mut()
            .ok_or("Open Submit review first")?;
        let mut w = s.work.clone();
        let sel = &mut w.selection;
        sel.acknowledged = false;
        match name {
            "approve" => sel.verdict = Some(Verdict::Approve),
            "comment-only" => sel.verdict = Some(Verdict::Comment),
            "changes" => sel.verdict = Some(Verdict::Changes),
            "acknowledge" => sel.acknowledged = true,
            "summary" => {
                sel.summary = arg.into();
                sel.generated_for = None;
            }
            "template" => {
                use rednib_core::publication::summary;
                sel.generated_for = None;
                sel.summary = match arg {
                    "review" => summary::REVIEW.into(),
                    "changes" => summary::CHANGES.into(),
                    _ => return Err("Use :template review or :template changes".into()),
                }
            }
            _ => {
                let n = arg
                    .parse::<usize>()
                    .ok()
                    .filter(|&n| n > 0 && n <= w.items.len())
                    .ok_or("Specify an item number")?;
                if name == "block" {
                    sel.blocking.insert(n);
                } else {
                    sel.blocking.remove(&n);
                }
            }
        }
        let outdated = sel.outdated();
        self.local
            .db
            .as_mut()
            .unwrap()
            .save_work(s, w)
            .map_err(|e| e.to_string())?;
        self.board.acknowledged =
            (name == "acknowledge" && self.board.preview && self.board.visible)
                .then_some((s.id, s.version));
        Ok(if outdated {
            "Verdict changed / edit or regenerate the summary"
        } else {
            "Local selection saved"
        }
        .into())
    }
    fn select_item(&mut self, name: &str, arg: &str) -> Result<String, String> {
        let s = self.local.active.as_mut().ok_or("Start a review")?;
        let n = arg
            .parse::<usize>()
            .ok()
            .filter(|&n| n > 0 && n <= s.work.items.len())
            .ok_or("Choose an item number")?;
        let mut w = s.work.clone();
        w.selection.acknowledged = false;
        match name {
            "exclude" => {
                w.selection.excluded.insert(n);
            }
            "fallback" => {
                if w.items[n - 1].replacement != Some(true) {
                    return Err("Approve replacement first".into());
                }
                w.selection.fallback.insert(n);
            }
            _ => {
                w.selection.excluded.remove(&n);
            }
        }
        self.local
            .db
            .as_mut()
            .unwrap()
            .save_work(s, w)
            .map_err(|e| e.to_string())?;
        Ok("Updated local selection".into())
    }
    fn preview_review(
        &mut self,
        c: &mut Change,
        v: &mut Review,
        mark: bool,
    ) -> Result<String, String> {
        if c.tree_revision.is_some() || c.comparison.is_none() {
            return Err("Open a pinned comparison".into());
        }
        self.local_action(c, v, "start")?;
        if mark {
            let s = self.local.active.as_mut().unwrap();
            let mut w = s.work.clone();
            for f in &c.files {
                if !f.lines.is_empty() {
                    w.progress
                        .marks
                        .entry(f.path.clone())
                        .or_default()
                        .insert(0);
                }
            }
            self.local
                .db
                .as_mut()
                .unwrap()
                .save_work(s, w)
                .map_err(|e| e.to_string())?;
        }
        let result = self.threads(c, false);
        self.board.intent = Intent::Review;
        self.board.focus = 0;
        self.board.revisions = false;
        self.board.acknowledged = None;
        self.board.preview = true;
        result
    }
    fn import_pending(
        &mut self,
        c: &mut Change,
        v: &mut Review,
        n: &str,
    ) -> Result<String, String> {
        use rednib_core::{annotation::*, discussion::Link};
        let i = n
            .parse::<usize>()
            .ok()
            .and_then(|i| i.checked_sub(1))
            .ok_or("Choose a pending item number")?;
        let m = self
            .board
            .data
            .as_ref()
            .and_then(|d| d.pending.get(i))
            .ok_or("Inspect pending drafts first")?
            .clone();
        if !m.viewer_did_author || m.body.trim().is_empty() {
            return Err("Select your own nonempty draft".into());
        }
        self.local_action(c, v, "start")?;
        let s = self.local.active.as_mut().unwrap();
        let mut next = s.work.clone();
        let link = Some(Link::Imported(m.id));
        if next.items.iter().any(|item| item.link == link) {
            return Err("Already imported".into());
        }
        next.items.push(Item {
            link,
            text: m.body,
            destination: Destination::Comment,
            original: Location::capture(c, v, "change")?,
            replacement: None,
            copied_from: None,
            placement: Some(rednib_core::reconcile::Placement::Uncertain),
        });
        self.local
            .db
            .as_mut()
            .unwrap()
            .save_work(s, next)
            .map_err(|e| e.to_string())?;
        Ok(format!(
            "Imported item {} / host original preserved / excluded",
            s.work.items.len()
        ))
    }
    fn jump_thread(&mut self, c: &Change, v: &mut Review, n: &str) -> Result<String, String> {
        use rednib_core::{Pane, source::Side};
        let d = self.board.data.as_ref().ok_or("Open discussions first")?;
        let t = n
            .parse::<usize>()
            .ok()
            .and_then(|i| i.checked_sub(1))
            .and_then(|i| d.threads.get(i))
            .ok_or("Choose a thread number")?;
        let diff = c.comparison.as_ref().ok_or("Open a pinned diff")?;
        if t.is_outdated
            || d.proposal != c.id
            || d.head != diff.pins.head.id()
            || d.base != diff.pins.target.id()
            || c.tree_revision.is_some()
        {
            return Err("Thread outside this revision / open the original note link".into());
        }
        let side = if t.diff_side == "LEFT" {
            Side::Before
        } else {
            Side::After
        };
        let line = t.line.ok_or("No inline position")?;
        let file = diff
            .files
            .iter()
            .find(|f| {
                if self.gitlab && side == Side::Before {
                    f.previous_filename.as_ref().unwrap_or(&f.filename) == &t.path
                } else {
                    f.filename == t.path
                }
            })
            .ok_or("File unavailable")?;
        let index = c
            .files
            .iter()
            .position(|f| f.path == file.filename)
            .ok_or("Open the hosted diff")?;
        let row = c.files[index]
            .lines
            .iter()
            .position(|r| r.number(side) == Some(line))
            .ok_or("Line unavailable")?;
        v.tree.positions.insert(v.open, v.line);
        v.open = index;
        v.highlighted = index;
        v.tree.query.clear();
        v.tree.collapsed.clear();
        v.folds.retain(|f| f.file != index);
        v.focus = Pane::Code;
        v.horizontal = 0;
        v.select(&c.files[index], row, false);
        v.side = side;
        self.board.visible = false;
        Ok(format!("Thread {n} / {} messages", t.messages.len()))
    }
    fn reply(&mut self, c: &mut Change, v: &mut Review, n: &str) -> Result<String, String> {
        let i = n
            .parse::<usize>()
            .ok()
            .and_then(|n| n.checked_sub(1))
            .ok_or("Choose a thread number")?;
        let d = self.board.data.as_ref().ok_or("Open discussions first")?;
        let item = d.threads.get(i).ok_or("Unknown thread")?.reply(&d.head)?;
        self.local_action(c, v, "start")?;
        let s = self.local.active.as_mut().unwrap();
        let mut next = s.work.clone();
        next.discussion = self.board.data.clone();
        self.local
            .db
            .as_mut()
            .unwrap()
            .save_work(s, next)
            .map_err(|e| e.to_string())?;
        self.local.editor = Some(crate::editor::Editor::new(item, None));
        Ok(format!("Reply to thread {} / Add to review only", i + 1))
    }
    fn threads(&mut self, c: &Change, unresolved: bool) -> Result<String, String> {
        self.board.conversation = Conversation::default();
        self.board.stack = None;
        self.board.peers = None;
        if c.comparison.is_none() {
            return Err("Open a pinned comparison first".into());
        }
        self.board.visible = true;
        self.board.preview = false;
        self.board.scroll = 0;
        self.board.unresolved = unresolved;
        self.board.positions = false;
        self.board.fresh = false;
        self.board.receipts = false;
        if let Some(a) = self.explorer.access.clone()
            && a.archive.is_none()
        {
            let (tx, rx) = mpsc::channel();
            self.board.load = Some(rx);
            std::thread::spawn(move || {
                let result = a.discussions(Default::default());
                let _ = tx.send(result);
            });
            return Ok("Reading discussions / Esc Back".into());
        }
        self.board.data = self
            .local
            .active
            .as_ref()
            .and_then(|s| s.work.discussion.clone())
            .or_else(|| {
                self.explorer
                    .access
                    .as_ref()?
                    .archive
                    .as_ref()?
                    .discussion
                    .clone()
            });
        Ok("Offline / cached discussions".into())
    }
    pub fn board_poll(&mut self) -> bool {
        if let Some(rx) = &self.board.peers
            && let Ok(snapshot) = rx.try_recv()
        {
            self.board.stack = Some(snapshot);
            self.board.peers = None;
            return true;
        }
        if self.sending() {
            return self.poll_send();
        }
        let Some(rx) = &self.board.load else {
            return false;
        };
        let result = match rx.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return false,
            Err(_) => Err("Read interrupted".into()),
            Ok(r) => r,
        };
        self.board.load = None;
        match result {
            Ok(data) => {
                self.board.fresh = true;
                self.notice = "Discussions updated".into();
                if let Some(s) = &mut self.local.active
                    && let Some(db) = &mut self.local.db
                    && db.writable(s.id)
                {
                    let mut next = s.work.clone();
                    rednib_core::publication::verify(&mut next.records, &data);
                    next.discussion = Some(data.clone());
                    if db.save_work(s, next).is_err() {
                        self.notice = "Discussions loaded / cache save failed".into()
                    } else if let Some(done) = s.work.confirmed_review() {
                        if db.finish(s, false).is_ok() {
                            self.board.completed = Some(done);
                        } else {
                            self.notice = "Verified / local completion failed".into();
                        }
                    }
                }
                self.board.data = Some(data)
            }
            Err(e) => self.notice = format!("Refresh failed / {e}"),
        }
        true
    }
    pub fn board_text(&mut self, divider: &str) -> String {
        let text = self.member_text(divider);
        if self.board.preview
            && !self.sending()
            && let Some(snapshot) = &self.board.stack
        {
            return format!("{snapshot}\n\n{text}");
        }
        text
    }
    fn member_text(&mut self, divider: &str) -> String {
        self.board.gitlab_plan = None;
        self.board.rendered = None;
        if self.board.positions
            && let Some(s) = &self.local.active
            && let Some(diff) = &s.source.comparison
        {
            return rednib_infra::gitlab::positions::preview(diff, &s.work);
        }
        if self.sending() {
            return "Submitting / Esc stops subsequent operations. Published feedback stays public."
                .into();
        }
        if self.board.receipts {
            return self.receipt_text();
        }
        if self.board.preview
            && let (Some(s), Some(d)) = (&self.local.active, &self.board.data)
        {
            let ready = self.board.fresh
                && self.board.load.is_none()
                && self.prompt.is_none()
                && self.board.peers.is_none()
                && !(self.board.stack.is_some() && self.explorer.stack_changed)
                && self
                    .explorer
                    .access
                    .as_ref()
                    .is_some_and(|a| a.archive.is_none() && a.store.is_gitlab() == self.gitlab)
                && self.local.db.as_ref().is_some_and(|db| db.writable(s.id));
            let acknowledged = self.board.acknowledged == Some((s.id, s.version));
            let needs_ack = self.board.intent == Intent::Review
                && s.work.selection.verdict == Some(rednib_core::publication::Verdict::Approve)
                && !s.work.selection.blocking.is_empty()
                && !acknowledged;
            if self.gitlab {
                let plan =
                    rednib_infra::gitlab::submission::Plan::prepare(s, d, &self.board.intent);
                let text = self.preview_body(s, d, &plan.problems, plan.outgoing(), needs_ack);
                if ready && !needs_ack && !plan.requests.is_empty() && plan.problems.is_empty() {
                    self.board.gitlab_plan = Some(plan);
                }
                return text;
            }
            let plan = Preview::prepare(s, d, &self.board.intent);
            let text = self.preview_body(s, d, &plan.problems, plan.outgoing(), needs_ack);
            if ready && !needs_ack && !plan.actions.is_empty() && plan.problems.is_empty() {
                self.board.rendered = Some((s.id, s.version, plan));
            }
            return text;
        }
        if !self.board.preview && self.board.load.is_some() {
            return "Reading discussions".into();
        }
        if self.board.conversation.details
            && let Some(index) = self.board.current()
        {
            let d = self.board.data.as_ref().unwrap();
            let t = &d.threads[index];
            let mut out = format!("Thread {} / {} / {}\n", index + 1, t.id, t.path);
            for (i, m) in t.messages.iter().enumerate() {
                out += &m.text(&format!("{}.{} / {}", index + 1, i + 1, m.id));
            }
            out += &d.other_feedback(self.board.unresolved);
            return out;
        }
        self.board.data.as_ref().map_or_else(
            || "No cached discussions".into(),
            |d| {
                d.with_dividers(
                    self.board.unresolved,
                    self.local.active.as_ref().map(|s| &s.work),
                    divider,
                ) + "\nChoose Reply to thread in Commands to draft a reply."
            },
        )
    }
    pub fn board_key(&mut self, key: KeyCode) {
        use KeyCode::*;
        if self.board.current().is_some() {
            let count = self.board.choices().len();
            let view = &mut self.board.conversation;
            match key {
                Esc if view.details => view.details = false,
                Esc if view.inline => view.inline = false,
                Up if !view.inline && !view.details => {
                    view.selected = view.selected.saturating_sub(1)
                }
                Down if !view.inline && !view.details => {
                    view.selected = (view.selected + 1).min(count - 1)
                }
                Char('i') => view.details = true,
                Enter if !view.details => self.submitted = Some("thread".into()),
                Char('r') if !view.details => self.submitted = Some("reply".into()),
                _ => return self.scroll_board(key),
            }
            self.board.scroll = 0;
            return;
        }
        self.scroll_board(key)
    }
    fn scroll_board(&mut self, key: KeyCode) {
        use KeyCode::*;
        if let Some(job) = &self.board.sending {
            if key == Esc {
                job.stop.store(true, Ordering::Relaxed);
                self.notice = "Stopping after the current request".into()
            }
            return;
        }
        if self.preview_key(key) {
            return;
        }
        match key {
            F(8) if self.board.preview => self.notice = self.confirm().unwrap_or_else(|e| e),
            Esc => {
                self.board.visible = false;
                self.board.load = None
            }
            Char('v') if self.board.receipts => {
                self.notice = self.check_publication().unwrap_or_else(|e| e)
            }
            Char(':') => self.prompt = Some(String::new()),
            Down | PageDown => {
                self.board.scroll =
                    self.board
                        .scroll
                        .saturating_add(if key == Down { 1 } else { 8 })
            }
            Up | PageUp => {
                self.board.scroll = self
                    .board
                    .scroll
                    .saturating_sub(if key == Up { 1 } else { 8 })
            }
            Home => self.board.scroll = 0,
            End => self.board.scroll = u16::MAX,
            _ => (),
        }
    }
}
mod receipts;
pub(crate) use receipts::completion;
use rednib_core::{publication::Preview, session::Session};
use rednib_infra::sessions::Journal;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
struct Sending {
    stop: Arc<AtomicBool>,
    rx: Receiver<(Journal, Session, Result<(), String>)>,
}
impl Controls {
    fn confirm(&mut self) -> Result<String, String> {
        if self.board.stack.is_some() && (self.explorer.stack_changed || self.board.peers.is_some())
        {
            return Err("Wait for current stack data or reopen after refresh".into());
        }
        if !self.board.preview || !self.board.fresh || self.board.load.is_some() {
            return Err("Open a fresh connected preview first".into());
        }
        let access = self
            .explorer
            .access
            .clone()
            .filter(|a| a.archive.is_none())
            .ok_or("Connect first")?;
        let data = self.board.data.clone().ok_or("Read discussions first")?;
        let session = self.local.active.clone().ok_or("No review")?;
        let gitlab = self.gitlab;
        let lab = self.board.gitlab_plan.take();
        let hub = self.board.rendered.take();
        let id = session.id;
        let version = session.version;
        if gitlab {
            let plan = lab
                .as_ref()
                .ok_or("Inspect the refreshed GitLab preview first")?;
            if !access.store.is_gitlab() || !plan.for_intent(&self.board.intent) {
                return Err("GitLab action changed".into());
            }
            plan.confirm(&session, &data)?;
        } else {
            let (shown, revision, plan) =
                hub.as_ref().ok_or("Inspect the refreshed preview first")?;
            if access.store.is_gitlab()
                || (*shown, *revision) != (id, version)
                || plan.intent != self.board.intent
            {
                return Err("Review changed / inspect the refreshed preview".into());
            }
            plan.confirm(&session, &data)?;
        }
        if self.local.db.as_ref().and_then(|db| db.revision(id).ok()) != Some(version) {
            self.board.fresh = false;
            return Err("Review changed / preview expired / Esc then reopen Submit review".into());
        }
        let mut db = self.local.db.take().ok_or("No review writer")?;
        let stop = Arc::<AtomicBool>::default();
        let flag = stop.clone();
        let (tx, rx) = mpsc::channel();
        self.board.fresh = false;
        self.board.sending = Some(Sending { stop, rx });
        std::thread::spawn(move || {
            let mut s = session;
            let result = if gitlab {
                rednib_infra::gitlab::submission::Client {
                    login: &access.login,
                    uid: access.uid,
                    pull: &access.pull,
                    token: access.gitlab_token_env.as_deref(),
                }
                .submit(&mut db, &mut s, &lab.unwrap(), &flag)
            } else {
                access
                    .publication_client()
                    .and_then(|api| db.submit(&mut s, &data, &hub.unwrap().2, &api, &flag))
            };
            // Submission errors include credential rejection on an independent client.
            if result.is_err() {
                access.reads.invalidate();
            }
            let _ = tx.send((db, s, result));
        });
        Ok("Submitting / Esc stops future writes only".into())
    }
    pub fn sending(&self) -> bool {
        self.board.sending.is_some()
    }
    pub fn gitlab_ready(&self) -> bool {
        self.board.gitlab_plan.is_some()
    }
    fn poll_send(&mut self) -> bool {
        let Some(job) = &self.board.sending else {
            return false;
        };
        match job.rx.try_recv() {
            Ok((db, s, result)) => {
                if result.is_ok()
                    && self.board.intent == Intent::Review
                    && let Some(done) = s.work.confirmed_review()
                {
                    self.board.completed = Some(done)
                }

                self.local.db = Some(db);
                self.local.active = Some(s);
                self.notice = result
                    .err()
                    .unwrap_or_else(|| "Published / inspect receipts".into());
            }
            Err(mpsc::TryRecvError::Empty) => return false,
            Err(_) => self.notice = "Interrupted / reconnect to verify".into(),
        }
        self.board.sending = None;
        self.board.preview = false;
        self.board.scroll = 0;
        self.board.receipts = true;
        true
    }
}

#[cfg(all(test, target_os = "linux"))]
#[test]
fn shared_submission_keeps_github_confirmation_bound_to_the_rendered_version() {
    use rednib_core::publication::Verdict;
    use rednib_infra::{github::ReadSession, repository::Store};
    let Ok(port) = std::env::var("REDNIB_BOARD_LOOPBACK") else {
        let ok=std::process::Command::new("python3")
            .current_dir(concat!(env!("CARGO_MANIFEST_DIR"),"/../../checks"))
            .args(["-B","-c",r#"
from publication import recording_host
import os,subprocess,sys,tempfile
with recording_host("success") as service,tempfile.TemporaryDirectory() as home:
    env=dict(HOME=home,PATH=home,REDNIB_BOARD_LOOPBACK=str(service.server_port),
             REDNIB_TEST_PORT=str(service.server_port),LLVM_PROFILE_FILE=os.getenv("LLVM_PROFILE_FILE",os.devnull))
    subprocess.run([sys.argv[1],"--exact","board::shared_submission_keeps_github_confirmation_bound_to_the_rendered_version"],env=env,timeout=10,check=True)
    assert len(service.writes)==1
"#]).arg(std::env::current_exe().unwrap()).status().unwrap();
        assert!(ok.success());
        return;
    };
    assert_eq!(std::env::var("REDNIB_TEST_PORT").unwrap(), port);
    let dir = tempfile::tempdir().unwrap();
    let reads = ReadSession::default();
    let api = reads.simulated(port.parse().unwrap()).unwrap();
    let pull = api.pull("org/ui", 9).unwrap();
    let diff = api.comparison(&pull).unwrap();
    let change = Change {
        id: pull.id,
        number: Some(9),
        project: pull.repo.clone(),
        target: pull.target.clone(),
        files: diff.files.iter().map(|p| p.diff()).collect(),
        comparison: Some(diff),
        ..Default::default()
    };
    let mut c = Controls::default();
    let mut db = Journal::shared(dir.path()).unwrap();
    let mut s = db.start("github:7", &change, &Review::default()).unwrap();
    let mut work = s.work.clone();
    work.selection.verdict = Some(Verdict::Comment);
    work.selection.summary = "Reviewed".into();
    db.save_work(&mut s, work).unwrap();
    c.local.active = Some(s);
    c.local.db = Some(db);
    c.explorer.access = Some(crate::explore::Access {
        gitlab_token_env: None,
        reads,
        archive: None,
        pull,
        store: Store::new(dir.path(), "work", "sam", "org/ui").unwrap(),
        policy: Default::default(),
        login: "sam".into(),
        uid: 7,
        credential: Default::default(),
        repo: "org/ui".into(),
    });
    c.board.data = Some(api.discussion("org/ui", 9, 91).unwrap());
    c.board.fresh = true;
    assert_eq!(c.board_title().trim(), "GitHub / [Esc] Back");
    assert!(c.preview_header().is_empty());
    c.board.preview = true;
    c.board.visible = true;
    preview::exercise_selection(&mut c);
    c.board_text("");
    c.board.intent = Intent::One {
        item: 1,
        resolve: false,
    };
    assert!(c.confirm().is_err());
    c.board.intent = Intent::Review;
    c.gitlab = true;
    c.board.gitlab_plan = Some(rednib_infra::gitlab::submission::Plan::prepare(
        c.local.active.as_ref().unwrap(),
        c.board.data.as_ref().unwrap(),
        &c.board.intent,
    ));
    assert_eq!(c.confirm(), Err("GitLab action changed".into()));
    c.gitlab = false;
    c.board_text("");
    c.confirm().unwrap();
    let start = std::time::Instant::now();
    while c.sending() {
        c.board_poll();
        assert!(start.elapsed().as_secs() < 5);
        std::thread::yield_now();
    }
    assert_eq!(c.board.completed, Some((Verdict::Comment, 0)));
    c.local.active.as_mut().unwrap().work.records[0].outcome =
        rednib_core::publication::Outcome::Uncertain;
    let text = c.board_text("");
    assert!(text.contains("duplicate risk") && text.contains("[v] Check GitHub"));
    c.board_key(KeyCode::Char('v'));
    assert!(c.board.receipts && c.board.load.is_some());
    c.board_action(
        &mut Change::default(),
        &mut Review::default(),
        "check-publication",
    )
    .unwrap()
    .unwrap();
    while c.board.load.is_some() {
        c.board_poll();
        assert!(start.elapsed().as_secs() < 5);
    }
    assert!(c.board.fresh && !c.sending());
}
