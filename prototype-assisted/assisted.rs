#[derive(Clone, Copy, PartialEq)]
enum Panel {
    Batch,
    Findings,
    Questions,
    Saved(usize),
    Unfinished(usize),
    Discussion,
}

#[derive(Default)]
struct Assistance {
    started: Option<Instant>,
    stopped: bool,
    quick: bool,
    count: usize,
    index: usize,
    decisions: [Decision; 2],
    questions: Vec<Question>,
    question: usize,
}

#[derive(Default, Clone, Copy)]
enum Decision {
    #[default]
    New,
    Investigating,
    Dismissed,
    Writing(Instant),
    Suggested,
    Added,
}

struct Question {
    draft: Draft,
    parent: Option<usize>,
    asked: Option<Instant>,
    answered: bool,
}
#[derive(Clone, Copy)]
enum QuestionEdit {
    Revise(usize),
    Reply(usize),
}

// Line, evidence, proposed comment. Both entries are anchored in the pinned diff.
const ISSUES: [[(usize, &str, &str); 2]; 3] = [
    [
        (10,"A saved token survives delivery failure. Cleanup only runs hourly.",
         "Could we invalidate the token if delivery fails? It stays valid until cleanup."),
        (11,"A new recovery request can create another active token after an email failure.",
         "Can we test that retrying a failed delivery leaves only one valid recovery token?"),
    ],
    [
        (9,"The loop retries every transport error, including permanent rejections.",
         "Could we stop on permanent rejections? Retrying an invalid address makes two extra calls."),
        (13,"The final error always says Timeout, even after a permanent rejection.",
         "Could we return the last transport error so callers can distinguish rejection from timeout?"),
    ],
    [
        (12,"Any redemption error passes this assertion, including a storage failure.",
         "Could we assert the expired-token error here? A database failure would also pass is_err()."),
        (10,"The test checks expiry at one hour but never verifies validity just before the boundary.",
         "Can we add a case one second before expiry to catch tokens expiring early?"),
    ],
];

impl Assistance {
    fn finding_status(&self) -> String {
        let state = if self.stopped {
            "Stopped"
        } else if self.started.is_some() {
            "Running"
        } else if self.count > 0 {
            "Ready"
        } else {
            "AI idle"
        };
        let noun = if self.count == 1 {
            "finding"
        } else {
            "findings"
        };
        format!("{state} · {} {noun}", self.count)
    }
    fn status(&self) -> String {
        let status = self.finding_status();
        if self.questions.is_empty() {
            status
        } else {
            let answered = self.questions.iter().filter(|q| q.answered).count();
            format!("{status} · {answered}/{} answered", self.questions.len())
        }
    }
    fn ask(&mut self, draft: Draft, now: bool) {
        let parent = match draft.question_edit {
            Some(QuestionEdit::Revise(i)) => {
                self.questions[i].draft.text = draft.text;
                self.questions[i].asked = now.then(Instant::now);
                return;
            }
            Some(QuestionEdit::Reply(i)) => Some(i),
            None => None,
        };
        self.question = self.questions.len();
        self.questions.push(Question {
            draft,
            parent,
            asked: now.then(Instant::now),
            answered: false,
        });
    }
    fn run_saved(&mut self) {
        for q in &mut self.questions {
            q.asked.get_or_insert_with(Instant::now);
        }
    }
    fn tick(&mut self, pr: usize) -> bool {
        let mut changed = false;
        if let Some(start) = self.started {
            let elapsed = start.elapsed().as_secs();
            let duration = [24, 4, 36][pr];
            let before = self.count;
            if elapsed >= duration / 2 {
                self.count = 1;
            }
            if elapsed >= duration {
                self.started = None;
                self.count = if self.quick { 1 } else { 2 };
                changed = true;
            }
            changed |= before != self.count;
        }
        for q in &mut self.questions {
            if !q.answered && q.asked.is_some_and(|t| t.elapsed().as_secs() >= 2) {
                q.answered = true;
                changed = true;
            }
        }
        for d in &mut self.decisions {
            if matches!(d,Decision::Writing(t) if t.elapsed().as_millis()>=900) {
                *d = Decision::Suggested;
                changed = true;
            }
        }
        changed
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum ItemType {
    Note,
    Draft,
    Question,
    Finding,
    Discussion,
}
impl ItemType {
    fn color(self) -> &'static str {
        match self {
            Self::Note => "gold",
            Self::Draft => "red",
            Self::Question => "blue",
            Self::Finding => "violet",
            Self::Discussion => "mint",
        }
    }
    fn label(self, compact: usize) -> &'static str {
        (match self {
            Self::Note => ["Notes", "Notes", "N"],
            Self::Draft => ["Drafts", "Drafts", "D"],
            Self::Question => ["Questions", "Qs", "Q"],
            Self::Finding => ["Findings", "AI", "F"],
            Self::Discussion => ["Discussion", "Thread", "T"],
        })[compact]
    }
}

impl App {
    fn item_type(&self, panel: Panel) -> ItemType {
        let kind = match panel {
            Panel::Saved(i) => self.r().drafts[i].kind,
            Panel::Unfinished(i) => self.r().unfinished[i].kind,
            Panel::Questions => return ItemType::Question,
            Panel::Findings => return ItemType::Finding,
            Panel::Discussion => return ItemType::Discussion,
            Panel::Batch => unreachable!(),
        };
        match kind {
            0 => ItemType::Draft,
            1 => ItemType::Note,
            _ => ItemType::Question,
        }
    }
    fn current_item(&self, panel: Panel) -> (Panel, usize) {
        let ai = &self.r().ai;
        (
            panel,
            match panel {
                Panel::Questions => ai.question,
                Panel::Findings => ai.index,
                _ => 0,
            },
        )
    }
    fn peers(&self, panel: Panel) -> Vec<(Panel, usize)> {
        let kind = self.item_type(panel);
        self.line_items()
            .into_iter()
            .filter(|(p, _)| self.item_type(*p) == kind)
            .collect()
    }
    fn item_tabs(&self, panel: Panel) -> Vec<(Panel, usize)> {
        if self.line_origin.is_none() || panel == Panel::Batch {
            return vec![];
        }
        let mut items = self.line_items();
        let current = self.current_item(panel);
        if !items.contains(&current) {
            items.push(current);
        }
        let mut tabs = vec![];
        let mut types = vec![];
        for &item in &items {
            let kind = self.item_type(item.0);
            if !types.contains(&kind) {
                types.push(kind);
                tabs.push(
                    self.last_items
                        .get(&kind)
                        .copied()
                        .filter(|saved| items.contains(saved))
                        .unwrap_or(item),
                );
            }
        }
        tabs
    }
    fn draw_tabs(
        &self,
        f: &mut Frame,
        mut x: usize,
        y: usize,
        width: usize,
        tabs: &[(Panel, usize)],
        active: Panel,
    ) {
        let compact = (0..=2)
            .find(|&level| {
                tabs.iter()
                    .map(|(p, _)| self.item_type(*p).label(level).len() + 3)
                    .sum::<usize>()
                    <= width + 1
            })
            .unwrap_or(2);
        for (i, &(p, _)) in tabs.iter().enumerate() {
            let kind = self.item_type(p);
            let label = kind.label(compact);
            let selected = kind == self.item_type(active);
            let text = if selected {
                format!("[{label}]")
            } else {
                format!(" {label} ")
            };
            f.put(
                x,
                y,
                &text,
                if selected && f.mono {
                    "sel"
                } else {
                    kind.color()
                },
            );
            f.hit(x, y, text.len(), &format!("item-tab:{i}"));
            x += text.len() + 1;
        }
    }
    fn line_items(&self) -> Vec<(Panel, usize)> {
        let r = self.r();
        let pos = self.line_origin.as_ref().unwrap_or(&r.pos);
        self.items_at(pos.file, pos.line, true)
    }
    fn items_at(&self, file: usize, line: usize, include_ranges: bool) -> Vec<(Panel, usize)> {
        let r = self.r();
        let mut items = vec![];
        let covers = |d: &Draft| {
            let (a, b) = d.pos.range();
            d.pos.file == file && (b == line || include_ranges && (a..=b).contains(&line))
        };
        for (i, d) in r.unfinished.iter().enumerate().rev() {
            if covers(d) {
                items.push((Panel::Unfinished(i), 0));
            }
        }
        for (i, d) in r.drafts.iter().enumerate().rev() {
            if covers(d) {
                items.push((Panel::Saved(i), 0));
            }
        }
        if self.pr == file && self.pr < 3 {
            for i in 0..r.ai.count {
                if ISSUES[self.pr][i].0 == line + 1
                    && !matches!(r.ai.decisions[i], Decision::Dismissed | Decision::Added)
                {
                    items.push((Panel::Findings, i));
                }
            }
        }
        for (i, q) in r.ai.questions.iter().enumerate() {
            if covers(&q.draft) {
                items.push((Panel::Questions, i));
            }
        }
        if file == 0 && line == 9 {
            items.push((Panel::Discussion, 0));
        }
        items
    }
    fn grouped_items(
        &self,
        mut items: Vec<(Panel, usize)>,
        active: Option<Panel>,
    ) -> Vec<(Panel, usize)> {
        let mut types = vec![];
        for &(panel, _) in &items {
            let kind = self.item_type(panel);
            if !types.contains(&kind) {
                types.push(kind);
            }
        }
        if let Some(panel) = active {
            if let Some(at) = types.iter().position(|&kind| kind == self.item_type(panel)) {
                types.rotate_left(at);
            }
            let current = self.current_item(panel);
            items.retain(|item| *item != current);
        }
        items.sort_by_key(|(p, _)| types.iter().position(|&kind| kind == self.item_type(*p)));
        items
    }
    fn item_summary(&self, (panel, i): (Panel, usize)) -> (String, String) {
        let r = self.r();
        match panel {
            Panel::Saved(n) => {
                let d = &r.drafts[n];
                let label = ["You · Draft", "Private", "Question"][d.kind];
                (
                    format!("{label}: {}", d.text.lines().next().unwrap_or("")),
                    format!("saved:{n}"),
                )
            }
            Panel::Unfinished(n) => {
                let d = &r.unfinished[n];
                let label = ["comment", "private note", "question"][d.kind];
                (
                    format!(
                        "Unfinished {label}: {}",
                        d.text.lines().next().unwrap_or("")
                    ),
                    format!("unfinished:{n}"),
                )
            }
            Panel::Questions => {
                let q = &r.ai.questions[i];
                let state = if q.answered {
                    "Answered"
                } else if q.asked.is_some() {
                    "Answering…"
                } else {
                    "Saved"
                };
                (
                    format!(
                        "Q{}  {state} · {}",
                        i + 1,
                        q.draft.text.lines().next().unwrap_or("")
                    ),
                    format!("question:{}", i + 1),
                )
            }
            Panel::Findings => (
                format!("AI {} · {}", i + 1, ISSUES[self.pr][i].1),
                format!("finding:{i}"),
            ),
            Panel::Discussion => (THREAD.into(), "d".into()),
            Panel::Batch => unreachable!(),
        }
    }
    fn line_action(&self) -> Option<&'static str> {
        match self.line_items().as_slice() {
            [] => None,
            [(Panel::Findings, _)] => Some("View finding"),
            [(Panel::Questions, _)] => Some("View question"),
            [(Panel::Saved(i), _)] => Some(if self.r().drafts[*i].kind == 1 {
                "View note"
            } else {
                "View draft"
            }),
            [(Panel::Unfinished(_), _)] => Some("View unfinished"),
            [(Panel::Discussion, _)] => Some("View discussion"),
            _ => Some("View items"),
        }
    }
    fn open_line_item(&mut self, (panel, i): (Panel, usize)) {
        if self.line_origin.is_none() {
            self.last_items.clear();
        }
        let r = &mut self.reviews[self.pr];
        self.line_origin.get_or_insert_with(|| r.pos.clone());
        if panel == Panel::Findings {
            r.ai.index = i
        } else if panel == Panel::Questions {
            r.ai.question = i
        }
        self.open_panel(panel);
    }
    fn line_navigation(&self, panel: Panel) -> Vec<(&'static str, &'static str)> {
        let mut hints = vec![];
        let peers = self.peers(panel);
        if self.item_tabs(panel).len() > 1 {
            hints.push(("←→", "Type"));
        }
        if peers.len() > 1 {
            hints.push(("↑↓", "Item"));
        }
        hints.push(("Esc", "Back"));
        hints
    }
    fn focus_hints(&self, f: &mut Frame, start: usize, y: usize, right: usize) {
        self.draw_hints(f, start, y, right);
    }
    fn draw_hints(&self, f: &mut Frame, start: usize, y: usize, right: usize) -> usize {
        if self.hidden
            && self.panel != Some(Panel::Batch)
            && matches!(self.mode, Inbox | Files | Code)
        {
            return start;
        }
        let r = self.r();
        let compact = right.saturating_sub(start) < 55;
        let hints = match (self.panel, self.mode) {
            (Some(panel), _) if self.line_origin.is_some() && panel != Panel::Batch => {
                self.line_navigation(panel)
            }
            (Some(Panel::Saved(_) | Panel::Unfinished(_) | Panel::Discussion), _) => {
                vec![("Esc", "Return to code")]
            }
            (Some(Panel::Findings), _) => {
                let mut v = vec![];
                if r.ai.count > 1 {
                    v.push(("↑↓", "Switch finding"))
                }
                if r.ai.started.is_some() {
                    v.push(("x", "Stop AI review"))
                }
                if r.ai.stopped {
                    v.push(("R", "Resume AI review"))
                }
                v.push(("Esc", "Return to code"));
                v
            }
            (Some(Panel::Questions), _) => {
                let mut v = vec![];
                if r.ai.questions.len() > 1 {
                    v.push(("↑↓", "Switch question"))
                }
                v.push((
                    "Esc",
                    if self.follow_up {
                        "Back to finding"
                    } else {
                        "Return to code"
                    },
                ));
                v
            }
            (Some(Panel::Batch), Inbox) => vec![
                ("Enter", "Start AI reviews"),
                ("Tab", "Change scope"),
                ("Esc", "Cancel"),
            ],
            (Some(Panel::Batch), _) => vec![("Esc", "Cancel")],
            (_, Files) => vec![("Enter", "Open"), ("Right", "Back")],
            (_, Inbox) => vec![
                (
                    "Enter",
                    if right - start < 52 {
                        "Open"
                    } else {
                        "Open change"
                    },
                ),
                (
                    " ",
                    if self.marked[self.pr] {
                        "Clear"
                    } else {
                        "Select"
                    },
                ),
                (
                    "R",
                    if compact {
                        "AI review…"
                    } else {
                        "Set up AI review"
                    },
                ),
            ],
            (_, Code) if self.before_focus => vec![("Left", "Files"), ("Right", "After")],
            (_, Code) => {
                let mut v = vec![("c", "Comment"), ("a", "Ask AI")];
                if let Some(label) = self.line_action() {
                    v.insert(0, ("Enter", label))
                } else if r.drafts.iter().any(|d| d.kind == 0) {
                    v.push(("s", "Preview submission"))
                } else if !r.ai.questions.is_empty() {
                    v.push(("Q", "View questions"))
                } else if r.ai.count > 0 || r.ai.stopped {
                    v.push(("o", "Inspect findings"))
                } else if r.ai.started.is_none() && self.pr < 3 {
                    v.push((
                        "R",
                        if compact {
                            "AI review…"
                        } else {
                            "Set up AI review"
                        },
                    ))
                } else {
                    v.push(("n", "Private note"))
                }
                v
            }
            (_, Edit) => self
                .actions()
                .into_iter()
                .filter(|(key, _)| *key != "Esc" || !self.hidden)
                .map(|(key, label)| match (key, label) {
                    ("Save", "Save draft") => (key, "Save"),
                    ("Save", "Save for later") if right - start < 34 => (key, "Save"),
                    _ => (key, label),
                })
                .collect(),
            (_, Preview) if r.verdict != 0 => vec![
                ("Confirm", "Submit demo"),
                ("m", "Edit summary"),
                ("Esc", "Back"),
            ],
            (_, Preview) => vec![("1", "Comment"), ("2", "Approve"), ("3", "Request changes")],
            _ => self.actions(),
        };
        let mut x = start;
        let mut end = start;
        for (action, label) in hints {
            let key = match action {
                " " => "Space".to_string(),
                "Right" => "→".to_string(),
                "Left" => "←".to_string(),
                "Confirm" => "Ctrl+Y".into(),
                "Save" if !compact => "Ctrl+S".into(),
                "General" if !compact => "Ctrl+G".into(),
                _ => self.key(action),
            };
            let key = format!("[{key}]");
            let n = key.chars().count() + 1 + label.chars().count();
            if x + n > right {
                continue;
            }
            f.put(x, y, &key, "key");
            f.put(x + key.chars().count() + 1, y, label, "label");
            if matches!(action, "↑↓" | "←→") {
                let (prev, next) = if action == "↑↓" {
                    ("Up", "Down")
                } else {
                    ("Left", "Right")
                };
                f.hit(x, y, 2, prev);
                f.hit(x + 2, y, n - 2, next);
            } else {
                f.hit(x, y, n, action);
            }
            end = x + n;
            x = end
                + if right - start < 41 {
                    1
                } else if compact {
                    2
                } else {
                    3
                };
        }
        end
    }
    fn selected(&self, i: usize) -> bool {
        if self.mode == Inbox && self.marked.contains(&true) {
            self.marked[i]
        } else {
            i == self.pr
        }
    }
    fn exception(&self, i: usize) -> Option<&'static str> {
        let r = &self.reviews[i];
        if r.done {
            Some("Submitted")
        } else if i == 3 {
            Some("Agent unavailable")
        } else if i == 4 {
            Some("Missing skill")
        } else if r.ai.started.is_some() {
            Some("Already running")
        } else if r.ai.count > 0 && !r.ai.stopped {
            Some("Completed")
        } else {
            None
        }
    }
    fn panel_actions(&self, panel: Panel) -> Vec<(&'static str, &'static str)> {
        let ai = &self.r().ai;
        let mut items = match panel {
            Panel::Saved(i) => vec![(
                "e",
                if self.r().drafts[i].kind == 1 {
                    "Edit note"
                } else {
                    "Edit draft"
                },
            )],
            Panel::Unfinished(_) => vec![("e", "Resume writing")],
            Panel::Discussion => vec![("c", "Draft comment"), ("n", "Private note")],
            Panel::Batch => vec![
                (
                    "Enter",
                    if self.mode == Code {
                        "Start AI review"
                    } else {
                        "Start eligible reviews"
                    },
                ),
                ("Tab", "Change scope"),
            ],
            Panel::Questions => {
                let mut v = vec![];
                if ai.questions[ai.question].asked.is_none() {
                    v.push(("e", "Edit question"));
                    if self.line_origin.is_some() {
                        v.push(("Enter", "Ask now"));
                    }
                } else {
                    v.push(("i", "Ask follow-up"));
                }
                if self.line_origin.is_none() && ai.questions.iter().any(|q| q.asked.is_none()) {
                    v.push(("Enter", "Ask saved questions"))
                }
                v.extend([("Up", "Previous question"), ("Down", "Next question")]);
                v
            }
            Panel::Findings if ai.count == 0 => vec![],
            Panel::Findings => {
                let mut actions = match ai.decisions[ai.index] {
                    Decision::New => {
                        vec![("a", "Accept"), ("d", "Dismiss"), ("i", "Ask follow-up")]
                    }
                    Decision::Investigating => vec![
                        ("i", "Ask follow-up"),
                        ("a", "Accept"),
                        ("d", "Dismiss"),
                        ("u", "Reopen"),
                    ],
                    Decision::Suggested => vec![
                        ("Enter", "Add to review"),
                        ("e", "Edit wording"),
                        ("u", "Reopen"),
                    ],
                    Decision::Writing(_) | Decision::Dismissed => vec![("u", "Reopen")],
                    Decision::Added => vec![],
                };
                actions.extend([("Up", "Previous"), ("Down", "Next")]);
                actions
            }
        };
        if panel == Panel::Findings && ai.started.is_some() {
            items.push(("x", "Interrupt run"))
        }
        if panel == Panel::Findings && ai.stopped {
            items.push(("R", "Resume"))
        }
        if self.line_origin.is_some() && panel != Panel::Batch {
            items.retain(|(key, _)| !matches!(*key, "Up" | "Down"));
            let peers = self.peers(panel);
            if peers.len() > 1 {
                items.extend([
                    ("Up", "Previous of this type"),
                    ("Down", "Next of this type"),
                ]);
            }
            if self.item_tabs(panel).len() > 1 {
                items.push(("Left", "Previous type on this line"));
                items.push(("Right", "Next type on this line"));
            }
        }
        items.push(("Esc", "Back"));
        items
    }
    fn open_panel(&mut self, panel: Panel) {
        self.before_focus = false;
        self.panel = Some(panel);
        self.item_scroll = 0;
        let r = &mut self.reviews[self.pr];
        r.details = false;
        let ai = &r.ai;
        let target = match panel {
            Panel::Saved(i) => Some(r.drafts[i].pos.clone()),
            Panel::Unfinished(i) => Some(r.unfinished[i].pos.clone()),
            Panel::Discussion => Some(Pos {
                file: 0,
                line: 9,
                ..Default::default()
            }),
            Panel::Findings if ai.count > 0 => Some(Pos {
                file: self.pr,
                line: ISSUES[self.pr][ai.index].0 - 1,
                ..Default::default()
            }),
            Panel::Questions => ai.questions.get(ai.question).map(|q| q.draft.pos.clone()),
            _ => None,
        };
        if let Some(pos) = target {
            if self.line_origin.is_none()
                && (r.pos.file != pos.file || r.pos.range() != pos.range())
            {
                r.back.push(r.pos.clone());
            }
            r.pos = pos;
        }
    }
    fn inline_lines(&self, width: usize, limit: usize) -> Vec<(String, &'static str)> {
        let ai = &self.r().ai;
        if let Some(panel @ (Panel::Saved(_) | Panel::Unfinished(_) | Panel::Discussion)) =
            self.panel
        {
            let (title, body, color) = match panel {
                Panel::Saved(i) => {
                    let d = &self.r().drafts[i];
                    if d.kind == 1 {
                        ("Private note", d.text.clone(), "gold")
                    } else {
                        ("Review draft", d.text.clone(), "red")
                    }
                }
                Panel::Unfinished(i) => {
                    let d = &self.r().unfinished[i];
                    (
                        [
                            "Unfinished comment",
                            "Unfinished private note",
                            "Unfinished question",
                        ][d.kind],
                        d.text.clone(),
                        ["red", "gold", "blue"][d.kind],
                    )
                }
                _ => (
                    "Published discussion",
                    format!("{THREAD}\n{ANSWER}"),
                    "label",
                ),
            };
            let text = wrap(&body, width);
            let count = limit - 1;
            let start = self.item_scroll.min(text.len().saturating_sub(count));
            let mut heading = title.to_owned();
            let peers = self.peers(panel);
            if peers.len() > 1 {
                if let Some(i) = peers.iter().position(|(p, _)| *p == panel) {
                    heading.push_str(&format!("  {}/{}", i + 1, peers.len()));
                }
            }
            if text.len() > count {
                heading.push_str("  PgUp/PgDn Scroll");
            }
            let mut rows = vec![(heading, color)];
            rows.extend(text.into_iter().skip(start).take(count).map(|s| (s, "0")));
            return rows;
        }
        if self.panel == Some(Panel::Batch) {
            let n = ai.questions.iter().filter(|q| q.asked.is_none()).count();
            return vec![
                ("Start AI review?".into(), "bold"),
                ("OpenCode · simulated".into(), "label"),
                (
                    if self.quick {
                        "Quick · changed lines"
                    } else {
                        "Standard · change-related"
                    }
                    .into(),
                    "accent",
                ),
                (format!("Pinned diff + {n} saved questions"), "0"),
                ("Drafts and private notes stay local.".into(), "label"),
            ];
        }
        if self.panel == Some(Panel::Questions) {
            let q = &ai.questions[ai.question];
            let label = q
                .parent
                .map(|i| format!("Follow-up to Q{}", i + 1))
                .unwrap_or_else(|| "Your question".into());
            let peers = self.peers(Panel::Questions);
            let (number, total) = if self.line_origin.is_some() {
                (
                    peers
                        .iter()
                        .position(|item| *item == (Panel::Questions, ai.question))
                        .unwrap_or(0)
                        + 1,
                    peers.len(),
                )
            } else {
                (ai.question + 1, ai.questions.len())
            };
            let mut rows = vec![(
                format!("{label}  {}/{}   ·   a8f3c21", number, total),
                "blue",
            )];
            let reply = if q.answered {
                [
                    "Delivery follows token storage. No rollback is shown.",
                    "The loop tries three times without classifying transport errors.",
                    "The assertion accepts any error from redeem.",
                    "Disabled accounts return an error.",
                ][q.draft.pos.file]
            } else if q.asked.is_some() {
                "Answering…"
            } else {
                "Saved for later"
            };
            let answer = wrap(reply, width);
            let max = limit.saturating_sub(answer.len() + 2);
            rows.extend(
                wrap(&q.draft.text, width)
                    .into_iter()
                    .take(max)
                    .map(|s| (s, "bold")),
            );
            if q.answered {
                rows.push(("Simulated answer".into(), "blue"))
            }
            rows.extend(answer.into_iter().map(|s| (s, "0")));
            return rows;
        }
        if ai.count == 0 {
            return vec![(
                if ai.stopped {
                    "AI review stopped"
                } else {
                    "Inspecting pinned changes…"
                }
                .into(),
                "blue",
            )];
        }
        let (_, evidence, wording) = ISSUES[self.pr][ai.index];
        let decision = ai.decisions[ai.index];
        let state = match decision {
            Decision::New => "Needs review",
            Decision::Dismissed => "Dismissed",
            Decision::Investigating => "Investigating",
            Decision::Writing(_) => "Preparing wording…",
            Decision::Suggested => "Check wording",
            Decision::Added => "Added to local review",
        };
        let title = format!("Finding {}/{}   {state}", ai.index + 1, ai.count);
        let mut rows = vec![(title, "blue")];
        let heading = [
            [
                "Token survives failed delivery",
                "Retry may leave two valid tokens",
            ],
            [
                "Permanent failures are retried",
                "All failures become timeouts",
            ],
            ["Any error passes this test", "Missing expiry boundary case"],
        ][self.pr][ai.index];
        let paragraph = |text: &str, color: &'static str| {
            let mut lines = Vec::new();
            let mut line = String::new();
            for word in text.split_whitespace() {
                if line.chars().count() + 1 + word.chars().count() > width {
                    lines.push((std::mem::take(&mut line), color));
                }
                if !line.is_empty() {
                    line.push(' ');
                }
                line.push_str(word);
            }
            lines.push((line, color));
            lines
        };
        let evidence = paragraph(evidence, "0");
        let suggestion = if matches!(decision, Decision::Suggested) {
            let mut lines = vec![("Suggested comment".to_owned(), "blue")];
            lines.extend(paragraph(wording, "0"));
            lines
        } else {
            vec![]
        };
        let spare = limit.saturating_sub(1 + evidence.len() + suggestion.len());
        if spare >= 2 {
            rows.push((heading.to_owned(), "bold"));
        }
        if rows.len() + evidence.len() + suggestion.len() <= limit {
            rows.extend(evidence);
        }
        if spare >= 4 && !suggestion.is_empty() {
            rows.push((String::new(), "0"));
        }
        rows.extend(suggestion);
        if rows.len() + 2 < limit {
            rows.push((String::new(), "0"));
        }
        rows
    }
    fn draw_panel(&self, f: &mut Frame, end: usize, panel: Panel) {
        if self.mode == Code {
            self.code(f, end);
            return;
        }
        if panel == Panel::Batch {
            let scope = if self.quick {
                "Quick · changed lines"
            } else {
                "Standard · change-related"
            };
            f.put(1, 1, &format!("Simulated review · {scope}"), "accent");
            let mut row = 3;
            for (i, title) in CHANGES
                .iter()
                .enumerate()
                .filter(|(i, _)| self.selected(*i))
            {
                let saved = self.reviews[i]
                    .ai
                    .questions
                    .iter()
                    .filter(|q| q.asked.is_none())
                    .count();
                let info = self
                    .exception(i)
                    .map(|s| format!("Skip: {s}"))
                    .unwrap_or_else(|| format!("Start · {saved} saved questions"));
                f.put(
                    1,
                    row,
                    &format!("{info:<27} {}", if f.w < 60 { &title[..4] } else { title }),
                    if self.exception(i).is_some() {
                        "gold"
                    } else {
                        "bold"
                    },
                );
                row += 1;
            }
            let info_y = row + usize::from(row + 3 < end);
            f.put(
                1,
                info_y,
                "OpenCode · pinned diff + saved questions · no private notes or drafts",
                "dim",
            );
            self.focus_hints(f, 1, f.h - 1, f.w);
            return;
        }
    }
    fn panel_input(&mut self, panel: Panel, key: &str) {
        if key == "Esc" {
            if self.follow_up {
                self.follow_up = false;
                self.open_panel(Panel::Findings);
                return;
            }
            self.panel = None;
            if let Some(origin) = self.line_origin.take() {
                self.reviews[self.pr].pos = origin;
            }
            return;
        }
        if self.line_origin.is_some()
            && panel != Panel::Batch
            && (matches!(key, "Left" | "Right" | "Up" | "Down") || key.starts_with("item-tab:"))
        {
            let current = self.current_item(panel);
            let changing_type = !matches!(key, "Up" | "Down");
            let choices = if changing_type {
                self.item_tabs(panel)
            } else {
                self.peers(panel)
            };
            let index = choices.iter().position(|item| {
                if changing_type {
                    self.item_type(item.0) == self.item_type(panel)
                } else {
                    *item == current
                }
            });
            if !choices.is_empty() && (choices.len() > 1 || index.is_none()) {
                let last = choices.len() - 1;
                let next = if let Some(tab) = key.strip_prefix("item-tab:") {
                    let Ok(i) = tab.parse::<usize>() else { return };
                    if i >= choices.len() || Some(i) == index {
                        return;
                    }
                    i
                } else if matches!(key, "Left" | "Up") {
                    index.and_then(|i| i.checked_sub(1)).unwrap_or(last)
                } else {
                    index.map_or(0, |i| (i + 1) % choices.len())
                };
                if changing_type {
                    self.last_items.insert(self.item_type(panel), current);
                }
                self.open_line_item(choices[next]);
            }
            return;
        }
        if matches!(
            panel,
            Panel::Saved(_) | Panel::Unfinished(_) | Panel::Discussion
        ) {
            let r = &mut self.reviews[self.pr];
            match (panel, key) {
                (_, "Up" | "PgUp") => self.item_scroll = self.item_scroll.saturating_sub(1),
                (_, "Down" | "PgDn") => self.item_scroll += 1,
                (Panel::Saved(i), "e") => {
                    self.edit_saved = Some(i);
                    r.pending = Some(r.drafts[i].clone());
                    self.panel = None;
                    self.mode = Edit;
                }
                (Panel::Unfinished(i), "e") => {
                    r.pending = Some(r.unfinished.remove(i));
                    self.line_origin = None;
                    self.panel = None;
                    self.mode = Edit;
                }
                (Panel::Discussion, "c" | "n") => {
                    self.line_origin = None;
                    self.panel = None;
                    self.input(key.into(), true);
                }
                _ => {}
            }
            return;
        }
        if panel == Panel::Batch {
            if key == "Tab" {
                self.quick = !self.quick;
            }
            if key == "Enter" {
                let mut n = 0;
                for i in 0..5 {
                    if !self.selected(i) || self.exception(i).is_some() {
                        continue;
                    }
                    let ai = &mut self.reviews[i].ai;
                    if !ai.stopped {
                        ai.quick = self.quick;
                    }
                    ai.stopped = false;
                    ai.started = Some(Instant::now());
                    ai.run_saved();
                    n += 1;
                }
                if self.mode == Inbox {
                    self.marked = [false; 5];
                }
                self.panel = None;
                self.message = match n {
                    0 => "No eligible changes".into(),
                    1 => "AI review started".into(),
                    _ => format!("Started {n} simulated reviews"),
                };
            }
            return;
        }
        let r = &mut self.reviews[self.pr];
        let ai = &mut r.ai;
        if panel == Panel::Questions {
            let q = &ai.questions[ai.question];
            match key {
                "e" if q.asked.is_none() => {
                    let mut draft = q.draft.clone();
                    draft.question_edit = Some(QuestionEdit::Revise(ai.question));
                    r.pending = Some(draft);
                    self.panel = None;
                    self.mode = Edit;
                    return;
                }
                "i" if q.asked.is_some() => {
                    r.pending = Some(Draft {
                        pos: q.draft.pos.clone(),
                        kind: 2,
                        question_edit: Some(QuestionEdit::Reply(ai.question)),
                        ..Default::default()
                    });
                    self.panel = None;
                    self.mode = Edit;
                    return;
                }
                "Enter" if self.line_origin.is_some() && self.pr < 3 => {
                    ai.questions[ai.question]
                        .asked
                        .get_or_insert_with(Instant::now);
                }
                "Enter" if self.pr < 3 => ai.run_saved(),
                "Enter" => self.message = "Agent unavailable · questions kept".into(),
                "Up" => ai.question = ai.question.saturating_sub(1),
                "Down" => ai.question = (ai.question + 1).min(ai.questions.len().saturating_sub(1)),
                _ => return,
            }
            self.open_panel(panel);
            return;
        }
        if key == "x" && ai.started.take().is_some() {
            ai.stopped = true;
            return;
        }
        if key == "R" && ai.stopped {
            ai.started = Some(Instant::now());
            ai.stopped = false;
            return;
        }
        if ai.count == 0 {
            return;
        }
        let decision = &mut ai.decisions[ai.index];
        match key {
            "Up" | "Down" => {
                ai.index = if key == "Up" {
                    ai.index.saturating_sub(1)
                } else {
                    (ai.index + 1).min(ai.count - 1)
                };
                self.open_panel(panel);
            }
            "i" if matches!(decision, Decision::New | Decision::Investigating) => {
                *decision = Decision::Investigating;
                r.pos = Pos {
                    file: self.pr,
                    line: ISSUES[self.pr][ai.index].0 - 1,
                    ..Default::default()
                };
                self.panel = None;
                self.follow_up = true;
                self.input("a".into(), true);
            }
            "a" | "d" if matches!(decision, Decision::New | Decision::Investigating) => {
                *decision = match key {
                    "a" => Decision::Writing(Instant::now()),
                    _ => Decision::Dismissed,
                };
                if key == "a" && self.advance && ai.index + 1 < ai.count {
                    self.line_origin = None;
                    ai.index += 1;
                    self.open_panel(panel);
                }
            }
            "u" if !matches!(decision, Decision::Added) => *decision = Decision::New,
            "Enter" | "e" if matches!(decision, Decision::Suggested) => {
                let (line, _, text) = ISSUES[self.pr][ai.index];
                let d = Draft {
                    question_edit: None,
                    pos: Pos {
                        file: self.pr,
                        line: line - 1,
                        ..Default::default()
                    },
                    text: text.into(),
                    kind: 0,
                    finding: Some(ai.index),
                };
                if key == "Enter" {
                    r.drafts.push(d);
                    *decision = Decision::Added;
                } else {
                    r.pos = d.pos.clone();
                    r.pending = Some(d);
                    self.panel = None;
                    self.mode = Edit;
                }
            }
            _ => {}
        }
    }
}
