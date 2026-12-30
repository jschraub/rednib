// Disposable review experiment: compare tree + bottom details, focused, and right dock with Ctrl+L.
use std::{
    io::{self, Read, Write},
    process::{Command, Stdio},
    time::Instant,
};

const FILES: [&str; 4] = [
    "src/recovery.rs",
    "src/email.rs",
    "tests/recovery.rs",
    "src/account.rs",
];
const CHANGES: [&str; 5] = [
    "#342  Add account recovery",
    "#339  Retry email delivery",
    "#336  Cover expired tokens",
    "#333  Validate recovery IDs",
    "#329  Log email failures",
];
const THEME: [&str; 3] = ["Terminal", "RedNib", "Enhanced"];
const LAYOUT: [&str; 3] = ["Tree + inline", "Focused", "Right dock"];
const VERDICT: [&str; 4] = ["Choose verdict", "Comment", "Approve", "Request changes"];
const THREAD: &str = "Alex · Published: Does delivery failure invalidate the token?";
const ANSWER: &str = "Mira · Author: The cleanup job runs hourly. There is no immediate rollback.";

#[derive(Clone, Default)]
struct Pos {
    file: usize,
    line: usize,
    start: Option<usize>,
    visual: bool,
    expanded: [bool; 2],
}
impl Pos {
    fn range(&self) -> (usize, usize) {
        let a = self.start.unwrap_or(self.line);
        (a.min(self.line), a.max(self.line))
    }
    fn label(&self) -> String {
        let (a, b) = self.range();
        let mut label = format!("{}:{}", FILES[self.file], a + 1);
        if a != b {
            label += &format!("–{}", b + 1)
        }
        label
    }
    fn inline(&self) -> bool {
        let (a, b) = self.range();
        self.file < 3 && a >= 5 && (b < 16 || a >= 24)
    }
    fn clear_selection(&mut self) {
        self.start = None;
        self.visual = false;
    }
    fn section(&self) -> usize {
        GAPS.iter()
            .enumerate()
            .min_by_key(|(_, &(a, b))| self.line.abs_diff(self.line.clamp(a, b - 1)))
            .unwrap()
            .0
    }
    fn toggle_all(&mut self) {
        let expand = self.expanded.contains(&false);
        self.expanded.fill(expand);
        if expand {
            return;
        }
        for (i, (first, end)) in GAPS.iter().copied().enumerate() {
            let (a, b) = self.range();
            if a < end && b >= first {
                if self.start.is_some() {
                    self.expanded[i] = true;
                } else {
                    self.line = first.checked_sub(1).unwrap_or(end);
                }
            }
        }
    }
}
#[derive(Default, Clone)]
struct Draft {
    question_edit: Option<QuestionEdit>,
    finding: Option<usize>,
    pos: Pos,
    text: String,
    kind: usize,
}
#[derive(Default)]
struct Review {
    ai: Assistance,
    pos: Pos,
    back: Vec<Pos>,
    drafts: Vec<Draft>,
    pending: Option<Draft>,
    unfinished: Vec<Draft>,
    summary: String,
    verdict: usize,
    reviewed: [bool; 3],
    done: bool,
    details: bool,
}
impl Review {
    fn save(&mut self) {
        let draft = self.pending.take().unwrap();
        if let Some(index) = draft.finding {
            self.ai.decisions[index] = Decision::Added;
        }
        self.drafts.push(draft);
        self.pos.clear_selection();
    }
}
#[derive(PartialEq, Clone, Copy)]
enum Mode {
    Setup,
    Inbox,
    Code,
    Files,
    Edit,
    Preview,
    Summary,
    Receipt,
    Quit,
}
use Mode::*;

#[derive(Clone, Copy)]
enum Scope {
    Current,
    Review,
    All,
}
impl Scope {
    fn shortcut(key: &str) -> Option<Self> {
        match key {
            "Ctrl+F" => Some(Self::Current),
            "Ctrl+Alt+F" => Some(Self::Review),
            "Ctrl+Shift+F" => Some(Self::All),
            _ => None,
        }
    }
    fn label(self) -> &'static str {
        match self {
            Self::Current => "Current file",
            Self::Review => "Review files",
            Self::All => "All files",
        }
    }
}
struct Find {
    origin: Pos,
    scope: Scope,
    query: String,
    matches: Vec<(usize, usize)>,
    index: usize,
}

impl Find {
    fn update(&mut self, key: &str, pr: usize) -> Pos {
        let count = self.matches.len();
        match key {
            "Down" if count > 0 => self.index = (self.index + 1) % count,
            "Up" if count > 0 => self.index = (self.index + count - 1) % count,
            _ => {
                if let Some(scope) = Scope::shortcut(key) {
                    self.scope = scope;
                } else if key == "Tab" {
                    self.scope = match self.scope {
                        Scope::Current => Scope::Review,
                        Scope::Review => Scope::All,
                        Scope::All => Scope::Current,
                    };
                } else if key == "Back" {
                    self.query.pop();
                } else if let Some(text) = key.strip_prefix("paste:") {
                    self.query.push_str(text);
                } else if key.chars().count() == 1 {
                    self.query.push_str(key);
                } else {
                    return self.position();
                }
                let needle = self.query.to_ascii_lowercase();
                self.matches.clear();
                let files = match self.scope {
                    Scope::Current => self.origin.file..self.origin.file + 1,
                    Scope::Review => 0..3,
                    Scope::All => 0..FILES.len(),
                };
                if !needle.is_empty() {
                    for file in files {
                        self.matches.extend(
                            source(file, pr)
                                .iter()
                                .enumerate()
                                .filter(|(_, s)| s.to_ascii_lowercase().contains(&needle))
                                .map(|(line, _)| (file, line)),
                        );
                    }
                }
                self.index = self
                    .matches
                    .iter()
                    .position(|&hit| hit >= (self.origin.file, self.origin.line))
                    .unwrap_or(0);
            }
        }
        self.position()
    }
    fn position(&self) -> Pos {
        let mut pos = self.origin.clone();
        if let Some(&(file, line)) = self.matches.get(self.index) {
            pos.clear_selection();
            if file != pos.file {
                pos.expanded.fill(false)
            }
            pos.file = file;
            pos.line = line;
            for (j, &(a, b)) in GAPS.iter().enumerate() {
                if (a..b).contains(&line) {
                    pos.expanded[j] = true
                }
            }
        }
        pos
    }
}
struct App {
    edit_saved: Option<usize>,
    item_scroll: usize,
    line_origin: Option<Pos>,
    last_items: std::collections::HashMap<ItemType, (Panel, usize)>,
    follow_up: bool,
    mode: Mode,
    pr: usize,
    reviews: [Review; 5],
    marked: [bool; 5],
    panel: Option<Panel>,
    advance: bool,
    hidden: bool,
    quick: bool,
    theme: usize,
    layout: usize,
    split: bool,
    before_focus: bool,
    columns: usize,
    vim: bool,
    mouse: bool,
    palette: Option<String>,
    find: Option<Find>,
    choice: usize,
    keys: Vec<(String, String)>,
    message: String,
    offset: usize,
    inspect: bool,
}
include!("assisted.rs");
fn source(file: usize, pr: usize) -> Vec<String> {
    let mut lines = vec![
        "use crate::account::Account;",
        "",
        "// Service boundary",
        "pub struct Service;",
        "",
        "impl Service {",
    ]
    .into_iter()
    .map(String::from)
    .collect::<Vec<_>>();
    let body = match file {
        0 => [
            "    pub fn recover(&self, id: Id) -> Result<()> {",
            "        let user = Account::find(id)?;",
            "        let token = generate_token();",
            "        save_token(&token)?;",
            "        send_email(&user, &token)?;",
            "        Ok(())",
            "    }",
        ],
        1 => [
            "    pub fn send(&self, msg: Message) -> Result<()> {",
            "        for attempt in 0..3 {",
            "            if transport(&msg).is_ok() {",
            "                return Ok(());",
            "            }",
            "        }",
            "        Err(Error::Timeout) }",
        ],
        2 => [
            "    #[test]",
            "    fn expired_token() {",
            "        let token = fixture();",
            "        clock.advance(HOUR);",
            "        assert!(token.expired());",
            "        assert!(redeem(token).is_err());",
            "    }",
        ],
        _ => [
            "    pub fn find(id: Id) -> Result<Account> {",
            "        let row = db::fetch(id)?;",
            "        if row.disabled {",
            "            return Err(Error::Disabled);",
            "        }",
            "        Ok(row.into())",
            "    }",
        ],
    };
    lines.extend(body.map(String::from));
    lines.extend(["}", "", "// Regression cases"].map(String::from));
    lines.extend(
        [
            "mod fixtures {",
            "    use super::*;",
            "    const HOUR: u64 = 3600;",
            "    fn expired_after(seconds: u64) -> bool {",
            "        seconds >= HOUR",
            "    }",
            "}",
            "use fixtures::*;",
        ]
        .map(String::from),
    );
    for n in 1..=120 {
        lines.extend([
            format!("#[test] // case {pr}.{file}.{n}"),
            format!("fn rejects_expired_{n}() {{"),
            format!("    assert!(expired_after({n} * HOUR));"),
            "}".into(),
        ]);
    }
    lines
}
const GAPS: [(usize, usize); 2] = [(0, 5), (16, 24)];
const OLD_EMAIL: &str = "        send_email(&user)?;";

// The synthetic hunk inserts lines 9–11, replacing one old call in recovery.rs.
fn before(file: usize, i: usize, text: &str) -> Option<(usize, &str)> {
    match i {
        0..=7 => Some((i + 1, text)),
        10 if file == 0 => Some((9, OLD_EMAIL)),
        11..=23 => Some((i + 1 - 3 + usize::from(file == 0), text)),
        _ => None,
    }
}
// The rest of the synthetic file consists entirely of new tests.
fn before_rows(p: &Pos) -> impl DoubleEndedIterator<Item = usize> + '_ {
    (0..GAPS[1].1).filter(move |&i| visible(p, i) && before(p.file, i, "").is_some())
}
fn before_cursor(p: &Pos) -> usize {
    before_rows(p)
        .min_by_key(|i| i.abs_diff(p.line))
        .expect("the first hunk always has context")
}
fn visible(p: &Pos, i: usize) -> bool {
    p.file == 3
        || GAPS
            .iter()
            .enumerate()
            .all(|(j, &(a, b))| p.expanded[j] || !(a..b).contains(&i))
}
fn size() -> (usize, usize) {
    let out = Command::new("stty")
        .arg("size")
        .stdin(Stdio::inherit())
        .output()
        .unwrap();
    let nums = String::from_utf8_lossy(&out.stdout)
        .split_whitespace()
        .filter_map(|s| s.parse::<usize>().ok())
        .collect::<Vec<_>>();
    match nums[..] {
        [h, w] if h > 0 && w > 0 => (w, h),
        _ => (80, 24),
    }
}
fn clip(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}
fn wrap(s: &str, n: usize) -> Vec<String> {
    let mut out = vec![];
    for line in s.split('\n') {
        let chars = line.chars().collect::<Vec<_>>();
        if chars.is_empty() {
            out.push(String::new())
        }
        for c in chars.chunks(n.max(1)) {
            out.push(c.iter().collect())
        }
    }
    out
}
struct Frame {
    w: usize,
    h: usize,
    buf: String,
    hits: Vec<(usize, usize, usize, String)>,
    mono: bool,
    theme: usize,
}
impl Frame {
    fn put(&mut self, x: usize, y: usize, s: &str, color: &str) {
        if y >= self.h || x >= self.w {
            return;
        }
        let style = match color {
            "red" if self.theme > 0 => "1;38;5;203",
            "blue" if self.theme > 0 => "1;38;5;75",
            "red" => "1;31",
            "blue" => "1;36",
            "dim" => "90",
            "gold" => "33",
            "violet" if self.theme > 0 => "1;38;5;141",
            "violet" => "1;35",
            "mint" if self.theme > 0 => "38;2;126;201;152",
            "mint" => "32",
            "sel" => "7",
            "cursor" if self.mono => "7",
            "cursor" => "1;48;2;66;66;66;97",
            "pointer" => "1;48;2;66;66;66;38;2;255;213;115",
            "accent" | "key" if self.theme > 0 => "1;38;2;255;145;200",
            "accent" | "key" => "1;95",
            "label" => "38;2;165;174;188",
            "syntax" => "38;2;156;175;204",
            "bold" => "1",
            "add" => "38;2;126;201;152",
            "del" => "38;2;235;137;145",
            _ => color,
        };
        let style = if self.mono && !["7", "1"].contains(&style) {
            "0"
        } else {
            style
        };
        self.buf += &format!(
            "\x1b[{};{}H\x1b[{}m{}\x1b[0m",
            y + 1,
            x + 1,
            style,
            clip(s, self.w - x)
        );
    }
    fn hit(&mut self, x: usize, y: usize, len: usize, key: &str) {
        self.hits.push((x, y, x + len, key.into()))
    }
    fn cursor_row(&mut self, x: usize, y: usize, width: usize, text: &str) {
        let row = format!("›{text}");
        self.put(x, y, &clip(&format!("{row:width$}"), width), "cursor");
        if !self.mono {
            self.put(x, y, "▶", "pointer");
        }
    }
    fn file_row(&mut self, i: usize, label: &str, width: usize, selected: bool, style: &str) {
        let y = 4 + i;
        if selected {
            self.cursor_row(0, y, width, &format!(" {label}"));
        } else {
            self.put(0, y, &clip(&format!("  {label}"), width), style);
        }
        self.hit(0, y, width, &format!("file{i}"));
    }
    fn bounded_row(&mut self, y: usize, s: &str, key: &str, current: bool, width: usize) {
        if current {
            self.cursor_row(0, y, width, &format!(" {s}"));
        } else {
            self.put(0, y, &clip(&format!("  {s}"), width), "0");
        }
        self.hit(0, y, width, key)
    }
}
impl App {
    fn split_visible(&self) -> bool {
        self.split && self.columns >= 80 && self.r().pos.file < 3
    }
    fn tree_visible(&self, w: usize) -> bool {
        self.layout != 1 && w >= if self.split { 135 } else { 100 }
    }
    fn r(&self) -> &Review {
        &self.reviews[self.pr]
    }
    fn key(&self, k: &str) -> String {
        match k {
            "Save" => return "^S".into(),
            "General" => return "^G".into(),
            "Confirm" => return "^Y".into(),
            _ if self.mode != Code => return k.into(),
            _ => {}
        }
        self.keys
            .iter()
            .find(|(_, v)| v == k)
            .map(|(x, _)| x.clone())
            .unwrap_or(k.into())
    }
    fn actions(&self) -> Vec<(&'static str, &'static str)> {
        if let Some(panel) = self.panel {
            return self.panel_actions(panel);
        }
        match self.mode {
            Setup => vec![("Enter", "Use demo account and api-service")],
            Inbox => vec![
                ("Enter", "Open"),
                (" ", "Select"),
                ("*", "All"),
                ("R", "Set up AI review"),
                (
                    "i",
                    if self.inspect {
                        "Hide preview"
                    } else {
                        "Preview"
                    },
                ),
                ("q", "Quit"),
            ],
            Files => vec![("Enter", "Open file"), ("Right", "Return to code")],
            Code => vec![
                ("c", "Comment"),
                ("a", "Ask AI"),
                (
                    "R",
                    if self.r().ai.started.is_some() || self.r().ai.count > 0 || self.r().ai.stopped
                    {
                        "Inspect AI review"
                    } else {
                        "Set up AI review"
                    },
                ),
                ("o", "Inspect AI findings"),
                ("Q", "Read answers and saved questions"),
                ("Ctrl+F", "Find"),
                ("n", "Private note"),
                ("ShiftDown", "Select lines"),
                (
                    "Left",
                    if self.split_visible() && !self.before_focus {
                        "Before"
                    } else {
                        "Files"
                    },
                ),
                (
                    "x",
                    if self.r().pos.expanded[self.r().pos.section()] {
                        "Fold nearby"
                    } else {
                        "Expand nearby"
                    },
                ),
                ("d", "Discussion"),
                ("s", "Submit preview"),
                ("b", "Back"),
                ("r", "Toggle file reviewed"),
                ("Esc", "Inbox"),
            ],
            Edit => {
                if self.edit_saved.is_some() {
                    return vec![("Save", "Save changes"), ("Esc", "Cancel")];
                }
                if self.r().pending.as_ref().unwrap().question_edit.is_some() {
                    return vec![
                        ("General", "Ask now"),
                        ("Save", "Save for later"),
                        ("Esc", "Cancel"),
                    ];
                }
                if self
                    .r()
                    .pending
                    .as_ref()
                    .is_some_and(|d| d.finding.is_some())
                {
                    return vec![("Save", "Add to review"), ("Esc", "Restore suggestion")];
                }
                if self.r().pending.as_ref().is_some_and(|d| d.kind == 2) {
                    return vec![
                        ("General", "Ask now"),
                        ("Save", "Save for later"),
                        ("Tab", "Destination"),
                        ("Esc", "Keep unfinished"),
                    ];
                }
                if self
                    .r()
                    .pending
                    .as_ref()
                    .is_some_and(|d| d.kind == 0 && !d.pos.inline())
                {
                    vec![
                        ("General", "Save general"),
                        ("Tab", "Destination"),
                        ("Esc", "Keep unfinished"),
                    ]
                } else {
                    vec![
                        ("Save", "Save draft"),
                        ("Tab", "Destination"),
                        ("Esc", "Keep unfinished"),
                    ]
                }
            }
            Preview => vec![
                ("1", "Comment"),
                ("2", "Approve"),
                ("3", "Request changes"),
                ("m", "Summary"),
                ("Confirm", "Simulate submit"),
                ("Esc", "Back"),
            ],
            Summary => vec![("Esc", "Return to preview")],
            Receipt => vec![("Enter", "Inbox")],
            Quit => vec![("y", "Exit and lose demo work"), ("Esc", "Cancel")],
        }
    }
    fn commands(&self) -> Vec<(String, String)> {
        let q = self.palette.as_deref().unwrap_or("").to_lowercase();
        self.actions()
            .into_iter()
            .filter(|(key, _)| {
                !(self.mode == Code
                    && self.panel.is_none()
                    && self.before_focus
                    && matches!(*key, "a" | "c" | "n"))
            })
            .chain(
                (self.mode == Code && self.panel.is_none() && self.before_focus)
                    .then_some(("Right", "After")),
            )
            .chain((self.mode == Code).then_some((
                "D",
                if self.split {
                    "Show unified diff"
                } else {
                    "Show side-by-side diff"
                },
            )))
            .chain(
                self.line_action()
                    .filter(|_| self.mode == Code && self.panel.is_none() && !self.before_focus)
                    .map(|label| ("Enter", label)),
            )
            .chain(
                (self.mode == Code && self.panel.is_none() && self.r().pos.file != 3).then_some((
                    "Ctrl+X",
                    if self.r().pos.expanded.contains(&false) {
                        "Expand all"
                    } else {
                        "Collapse all"
                    },
                )),
            )
            .chain(
                (self.mode == Code && self.panel.is_none())
                    .then_some(("ShiftUp", "Select lines upward")),
            )
            .chain(
                (self.mode == Code && self.panel.is_none())
                    .then_some(("Ctrl+Alt+F", "Find in review files")),
            )
            .chain(
                (self.mode == Code && self.panel.is_none())
                    .then_some(("Ctrl+Shift+F", "Find in all files (Shift+F)")),
            )
            .chain(
                (self.mode == Code && self.panel.is_none() && self.vim)
                    .then_some(("v", "Visual line selection")),
            )
            .chain([
                (
                    "footer",
                    if self.hidden {
                        "Show footer hints at focus"
                    } else {
                        "Hide footer hints at focus"
                    },
                ),
                (
                    "advance",
                    if self.advance {
                        "Stay after accepting"
                    } else {
                        "Advance after accepting"
                    },
                ),
                ("Ctrl+T", "Cycle theme"),
                ("Ctrl+L", "Cycle layout"),
                ("kmap", "Keyboard preset"),
                ("mouse", "Mouse capture"),
            ])
            .map(|(k, s)| (k.to_string(), format!("{}   {s}", self.key(k))))
            .filter(|(_, s)| s.to_lowercase().contains(&q))
            .collect()
    }
    fn draw(&self, w: usize, h: usize) -> Frame {
        let mut f = Frame {
            w,
            h,
            buf: format!(
                "\x1b[?1002{}\x1b[?1006{}\x1b[2J",
                if self.mouse { "h" } else { "l" },
                if self.mouse { "h" } else { "l" }
            ),
            hits: vec![],
            mono: std::env::var_os("NO_COLOR").is_some(),
            theme: self.theme,
        };
        if w < 38 || h < 12 {
            f.put(0, 0, "Resize to 38×12 · Ctrl+C exits", "bold");
            return f;
        }
        let r = self.r();
        f.put(
            0,
            0,
            if self.theme == 2 {
                " {} RedNib "
            } else {
                " {✎} RedNib │"
            },
            "red",
        );
        f.put(
            14,
            0,
            &format!(
                "DEMO · @sam  {}",
                if self.mode == Inbox {
                    "Inbox"
                } else {
                    CHANGES[self.pr]
                }
            ),
            "bold",
        );
        let pane_footer =
            self.panel.is_none() && !self.hidden && matches!(self.mode, Inbox | Files | Code)
                || matches!(self.mode, Preview | Summary)
                || self.mode == Inbox && self.panel == Some(Panel::Batch);
        let footer_start = if self.find.is_some() {
            h - 3
        } else if pane_footer || !self.message.is_empty() {
            h - 1
        } else {
            h
        };
        // Leave a clear row between every pane and the active controls.
        let end = footer_start - usize::from(footer_start < h);
        let activity = if self.mode == Inbox {
            let selected = self.marked.iter().filter(|m| **m).count();
            let running = self
                .reviews
                .iter()
                .filter(|r| r.ai.started.is_some())
                .count();
            if selected > 0 {
                format!("{selected} selected")
            } else if running > 0 {
                format!("{running} AI reviews running")
            } else {
                String::new()
            }
        } else if self.mode == Code && self.panel.is_none() {
            let mut info = vec![];
            if r.ai.started.is_some() {
                info.push("AI reviewing…".into())
            }
            if r.ai.count > 0 {
                info.push(format!(
                    "{} AI finding{}",
                    r.ai.count,
                    if r.ai.count == 1 { "" } else { "s" }
                ))
            }
            let drafts = r.drafts.iter().filter(|d| d.kind == 0).count();
            if drafts > 0 {
                info.push(format!(
                    "{drafts} local draft{}",
                    if drafts == 1 { "" } else { "s" }
                ))
            }
            info.join("   ")
        } else {
            String::new()
        };
        let command_width = if w >= 76 {
            19
        } else if w >= 64 {
            9
        } else {
            0
        };
        if w > activity.len() + 58 + command_width {
            f.put(
                w - command_width - activity.len() - 2,
                0,
                &activity,
                "label",
            );
        }
        if let Some(panel) = self.panel {
            self.draw_panel(&mut f, end, panel);
        } else {
            match self.mode {
                Setup => {
                    f.put(2, 3, "Manual review · synthetic GitHub", "bold");
                    f.put(2, 5, "Verified demo account: @sam", "0");
                    f.bounded_row(7, "[x] api-service   Enter to open", "Enter", true, w);
                }
                Inbox => {
                    let split = self.inspect && w >= 105;
                    let list_width = if split { 52 } else { w };
                    f.put(2, 2, "api-service  /  Review requests", "accent");
                    for (i, title) in CHANGES.iter().enumerate() {
                        let rr = &self.reviews[i];
                        let status = if rr.done {
                            "Submitted"
                        } else if rr.ai.started.is_some() || rr.ai.count > 0 || rr.ai.stopped {
                            &rr.ai.finding_status()
                        } else if !rr.unfinished.is_empty() || !rr.drafts.is_empty() {
                            "Drafts"
                        } else {
                            "Requested"
                        };
                        f.bounded_row(
                            4 + i,
                            &format!(
                                "{} {:<27} {}",
                                if self.marked[i] { "✓" } else { " " },
                                title,
                                status
                            ),
                            &format!("pr{i}"),
                            self.pr == i,
                            list_width,
                        );
                    }
                    let stacked = self.inspect && !split && end >= 14;
                    let list_bottom = if stacked { 10 } else { h - 1 };
                    if self.message.is_empty() {
                        self.focus_hints(&mut f, 2, list_bottom, list_width);
                    }
                    if self.inspect {
                        let x = if split { list_width + 5 } else { 2 };
                        let mut y = if split {
                            2
                        } else if stacked && !self.hidden {
                            list_bottom + 2
                        } else {
                            10
                        };
                        if split {
                            for row in 2..end {
                                f.put(x - 3, row, "│", "dim")
                            }
                        }
                        let summary=[
                        "Emails a single-use recovery token. Check what happens if delivery fails after the token is saved.",
                        "Retries email delivery up to three times before returning a timeout. Check the retry loop and failure path.",
                        "Adds regression coverage for expired tokens. Verify that redemption fails after the expiry boundary.",
                        "Validates recovery IDs. The simulated review agent is unavailable.",
                        "Adds delivery logs. The simulated required skill is missing.",
                    ][self.pr];
                        let src = source(self.pr % 3, self.pr);
                        let roomy = end >= y + 19;
                        let mut preview = vec![
                            (CHANGES[self.pr].to_string(), "bold"),
                            ("Mira → main · 3 files · checks passed".into(), "gold"),
                        ];
                        if roomy {
                            preview.push((String::new(), "0"));
                        }
                        preview.extend(
                            wrap(summary, (w - x - 2).min(74))
                                .into_iter()
                                .map(|s| (s, "0")),
                        );
                        if roomy {
                            preview.push((String::new(), "0"));
                        }
                        preview.push((format!("{} · a8f3c21", FILES[self.pr % 3]), "accent"));
                        for (i, s) in src.iter().enumerate().take(13).skip(6) {
                            let add = (8..=10).contains(&i);
                            preview.push((
                                format!("{:>3} {} {s}", i + 1, if add { "+" } else { " " }),
                                if add { "add" } else { "0" },
                            ));
                        }
                        if self.pr == 0 {
                            if roomy {
                                preview.push((String::new(), "0"));
                            }
                            preview.extend(
                                wrap(THREAD, w - x - 2)
                                    .into_iter()
                                    .map(|s| (s, ItemType::Discussion.color())),
                            )
                        }
                        for (s, style) in preview {
                            if y >= end {
                                break;
                            }
                            f.put(x, y, &s, style);
                            y += 1
                        }
                    }
                }
                Files if !self.tree_visible(w) => {
                    f.put(2, 2, "Pinned tree · a8f3c21", "accent");
                    for (i, path) in FILES.iter().enumerate() {
                        f.file_row(
                            i,
                            &format!("{path}  {}", if i == 3 { "unchanged" } else { "changed" }),
                            w,
                            self.offset == i,
                            "0",
                        )
                    }
                    if self.message.is_empty() {
                        self.focus_hints(&mut f, 2, h - 1, w);
                    }
                }
                Code | Edit | Files => self.code(&mut f, end),
                Preview | Summary => {
                    f.put(1, 1, "api-service · GitHub · a8f3c21", "accent");
                    f.put(
                        1,
                        2,
                        &format!(
                            "Verdict: {}  ·  {} files left",
                            VERDICT[r.verdict],
                            r.reviewed.iter().filter(|v| !**v).count()
                        ),
                        "gold",
                    );
                    let mut text = vec![if self.mode == Summary {
                        "Edit summary · Esc returns"
                    } else {
                        "Outgoing review · read only"
                    }
                    .into()];
                    text.extend(wrap(
                        &format!(
                            "Summary: {}{}",
                            r.summary,
                            if self.mode == Summary { "▏" } else { "" }
                        ),
                        w - 3,
                    ));
                    if self.mode == Preview {
                        text.push(format!(
                            "Advisory: {} · only public drafts below",
                            r.ai.status()
                        ));
                        for d in r.drafts.iter().filter(|d| d.kind == 0) {
                            text.push(String::new());
                            text.push(format!(
                                "{} · {}",
                                if d.pos.inline() { "Inline" } else { "General" },
                                d.pos.label()
                            ));
                            text.extend(wrap(&d.text, w - 3))
                        }
                        if !r.unfinished.is_empty() {
                            text.push("Unfinished draft excluded".into())
                        }
                    }
                    let first = 4;
                    let count = end - first;
                    let top = if self.mode == Summary {
                        text.len().saturating_sub(count)
                    } else {
                        self.offset.min(text.len().saturating_sub(count))
                    };
                    for (i, s) in text.iter().skip(top).take(count).enumerate() {
                        f.put(1, first + i, s, "0")
                    }
                    if self.message.is_empty() {
                        self.focus_hints(&mut f, 1, h - 1, w);
                    }
                }
                Receipt => {
                    f.put(2, 4, "Simulation complete · no network writes", "accent");
                    f.put(2, 6, VERDICT[r.verdict], "bold");
                    self.focus_hints(&mut f, 2, 8, w);
                }
                Quit => {
                    f.put(1, 4, "Quit? All demo work will be lost.", "gold");
                    self.focus_hints(&mut f, 1, 6, w);
                }
            }
        }
        if !self.message.is_empty() {
            f.put(1, h - 1, &self.message, "gold");
        }
        if command_width > 0 && !self.hidden && self.find.is_none() {
            f.put(
                w - command_width,
                0,
                if command_width == 19 {
                    "[Ctrl+P] Commands"
                } else {
                    "[Ctrl+P]"
                },
                "label",
            );
            f.hit(w - command_width, 0, command_width, "Palette");
        }
        if let Some(find) = &self.find {
            f.hits.clear();
            let count = find.matches.len();
            let label = if find.query.is_empty() {
                "Type to search".into()
            } else if count == 0 {
                "No matches".into()
            } else {
                format!("{} / {count}", find.index + 1)
            };
            let scope = format!(" Tab: {} ", find.scope.label());
            f.put(0, footer_start, &scope, "cursor");
            f.hit(0, footer_start, scope.len(), "Tab");
            f.put(scope.len() + 1, footer_start, &label, "gold");
            let tail = find
                .query
                .chars()
                .skip(find.query.chars().count().saturating_sub(w - 9))
                .collect::<String>();
            f.put(0, footer_start + 1, &format!(" Find: {tail}▏"), "bold");
            f.put(
                0,
                footer_start + 2,
                " ↑ Prev  ↓ Next  Enter Go  Esc Cancel",
                "accent",
            );
            for (x, len, key) in [
                (0, 8, "Up"),
                (8, 8, "Down"),
                (16, 10, "Enter"),
                (26, 11, "Esc"),
            ] {
                f.hit(x, footer_start + 2, len, key)
            }
        }
        if let Some(query) = &self.palette {
            f.hits.clear();
            let width = (w - 6).min(64);
            let count = (h - 8).min(9);
            let x = (w - width) / 2;
            let y = (h - count - 5) / 2;
            let inner = width - 2;
            let edge = "─".repeat(inner);
            f.put(x, y, &format!("╭{edge}╮"), "accent");
            f.put(x + 2, y, " Commands ", "bold");
            for row in 1..=count + 3 {
                f.put(x, y + row, &format!("│{}│", " ".repeat(inner)), "accent")
            }
            let tail = query
                .chars()
                .skip(query.chars().count().saturating_sub(inner - 5))
                .collect::<String>();
            f.put(x + 2, y + 1, &format!("> {tail}▏"), "bold");
            f.put(x, y + 2, &format!("├{edge}┤"), "accent");
            let results = self.commands();
            if results.is_empty() {
                f.put(x + 2, y + 3, "No matching commands", "gold")
            }
            let start = (self.choice + 1).saturating_sub(count);
            for (i, (_, s)) in results.iter().enumerate().skip(start).take(count) {
                let row = y + 3 + i - start;
                if i == self.choice {
                    f.cursor_row(x + 1, row, inner, &format!(" {s}"));
                } else {
                    f.put(x + 1, row, &clip(&format!("  {s}"), inner), "0");
                }
                f.hit(x + 1, row, inner, &format!("pick{i}"))
            }
            f.put(x + 2, y + count + 3, "↑↓ Move  Enter Run  Esc Close", "key");
            f.put(x, y + count + 4, &format!("╰{edge}╯"), "accent")
        }
        f
    }
    fn input(&mut self, mut key: String, command: bool) -> bool {
        self.message.clear();
        if key == "Quit" {
            self.edit_saved = None;
            self.line_origin = None;
            self.follow_up = false;
            self.panel = None;
            if self.mode == Quit {
                return false;
            }
            self.mode = Quit;
            self.palette = None;
            self.find = None;
            return true;
        }
        if let Some(find) = &mut self.find {
            match key.as_str() {
                "Esc" => self.reviews[self.pr].pos = self.find.take().unwrap().origin,
                "Enter" if !find.matches.is_empty() => {
                    let origin = self.find.take().unwrap().origin;
                    let review = &mut self.reviews[self.pr];
                    if (review.pos.file, review.pos.line) != (origin.file, origin.line) {
                        review.back.push(origin);
                    }
                }
                _ => self.reviews[self.pr].pos = find.update(&key, self.pr),
            }
            return true;
        }
        if self.palette.is_some() {
            if let Some(n) = key.strip_prefix("pick") {
                self.choice = n.parse().unwrap();
                key = "Enter".into()
            }
            match key.as_str() {
                "Esc" | "Palette" => self.palette = None,
                "Up" => self.choice = self.choice.saturating_sub(1),
                "Down" => {
                    self.choice = (self.choice + 1).min(self.commands().len().saturating_sub(1))
                }
                "Enter" => {
                    if let Some((k, _)) = self.commands().get(self.choice) {
                        self.palette = None;
                        return self.input(k.clone(), true);
                    }
                }
                _ => {
                    let q = self.palette.as_mut().unwrap();
                    if key == "Back" {
                        q.pop();
                    } else if key.chars().count() == 1 {
                        q.push_str(&key)
                    }
                    self.choice = 0
                }
            }
            return true;
        }
        let editing = matches!(self.mode, Edit | Summary);
        if key == "Palette" || (!editing && key == "?") {
            self.palette = Some(String::new());
            self.choice = 0;
            return true;
        }
        if key == "footer" {
            self.hidden = !self.hidden;
            return true;
        }
        if self.mode == Code && key == "D" {
            self.before_focus = false;
            self.split = !self.split;
            return true;
        }
        if key == "advance" {
            self.advance = !self.advance;
            self.message = format!("Advance after accepting: {}", self.advance);
            return true;
        }
        if let Some(panel) = self
            .panel
            .filter(|_| !matches!(key.as_str(), "Ctrl+T" | "Ctrl+L" | "kmap" | "mouse"))
        {
            self.panel_input(panel, &key);
            return true;
        }
        if matches!(self.mode, Code | Inbox) && key == "R" {
            self.quick = false;
            if self.mode == Code {
                if self.r().ai.count > 0 || self.r().ai.started.is_some() || self.r().ai.stopped {
                    self.open_panel(Panel::Findings);
                    return true;
                }
                if let Some(reason) = self.exception(self.pr) {
                    self.message = reason.into();
                    return true;
                }
                self.reviews[self.pr].details = false;
            }
            self.panel = Some(Panel::Batch);
            return true;
        }
        if editing && !command {
            let r = &mut self.reviews[self.pr];
            let text = if self.mode == Edit {
                &mut r.pending.as_mut().unwrap().text
            } else {
                &mut r.summary
            };
            match key.as_str() {
                "Back" => {
                    text.pop();
                    return true;
                }
                "Enter" => {
                    text.push('\n');
                    return true;
                }
                _ if key.chars().count() == 1 => {
                    text.push_str(&key);
                    return true;
                }
                _ => {}
            }
        }
        if !command && self.mode == Code {
            if let Some((_, v)) = self.keys.iter().find(|(k, _)| *k == key) {
                key = v.clone()
            } else if self.keys.iter().any(|(_, v)| *v == key) {
                return true;
            }
        }
        if self.vim && !editing {
            match key.as_str() {
                "j" => key = "Down".into(),
                "k" => key = "Up".into(),
                _ => {}
            }
        }
        match key.as_str() {
            "Ctrl+T" => {
                self.theme = (self.theme + 1) % 3;
                self.message = format!("Theme: {}", THEME[self.theme]);
                return true;
            }
            "Ctrl+L" => {
                self.layout = (self.layout + 1) % 3;
                self.message = format!("Layout: {}", LAYOUT[self.layout]);
                return true;
            }
            "kmap" => {
                self.vim = !self.vim;
                self.message = if self.vim { "Vim" } else { "Standard" }.into();
                return true;
            }
            "mouse" => {
                self.mouse = !self.mouse;
                self.message = format!("Mouse capture: {}", self.mouse);
                return true;
            }
            _ => {}
        }
        let split = self.split_visible();
        if self.mode == Code && split {
            match key.as_str() {
                "Left" if !self.before_focus => {
                    self.before_focus = true;
                    return true;
                }
                "Right" => {
                    self.before_focus = false;
                    return true;
                }
                "a" | "n" | "c" | "Enter" if self.before_focus => {
                    self.message = "Press Right to annotate After".into();
                    return true;
                }
                _ => {}
            }
        }
        if self.mode == Code && key == "Enter" {
            if let Some(item) = self.line_items().first().copied() {
                self.open_line_item(item);
            }
            return true;
        }
        let r = &mut self.reviews[self.pr];
        let p = &mut r.pos;
        match self.mode {
            Setup => {
                if key == "Enter" {
                    self.mode = Inbox
                }
            }
            Inbox => {
                self.before_focus = false;
                if let Some(n) = key.strip_prefix("pr") {
                    self.pr = n.parse().unwrap();
                    self.mode = if self.r().done { Receipt } else { Code };
                    return true;
                }
                match key.as_str() {
                    "Up" => self.pr = self.pr.saturating_sub(1),
                    "Down" => self.pr = (self.pr + 1).min(4),
                    " " => self.marked[self.pr] = !self.marked[self.pr],
                    "*" => self.marked = [!self.marked.iter().all(|b| *b); 5],
                    "Enter" => self.mode = if r.done { Receipt } else { Code },
                    "i" => self.inspect = !self.inspect,
                    "q" => self.mode = Quit,
                    _ => {}
                }
            }
            Files | Code => {
                if let Some(n) = key.strip_prefix("saved:") {
                    let index: usize = n.parse().unwrap();
                    p.line = r.drafts[index].pos.range().1;
                    p.clear_selection();
                    self.open_line_item((Panel::Saved(index), 0));
                    return true;
                }
                if let Some(n) = key.strip_prefix("unfinished:") {
                    let index: usize = n.parse().unwrap();
                    p.line = r.unfinished[index].pos.range().1;
                    p.clear_selection();
                    self.open_line_item((Panel::Unfinished(index), 0));
                    return true;
                }
                if let Some(n) = key.strip_prefix("question:") {
                    let index = n.parse::<usize>().unwrap() - 1;
                    p.line = r.ai.questions[index].draft.pos.range().1;
                    p.clear_selection();
                    self.open_line_item((Panel::Questions, index));
                    return true;
                }
                if let Some(n) = key.strip_prefix("finding:") {
                    let index: usize = n.parse().unwrap();
                    p.line = ISSUES[self.pr][index].0 - 1;
                    p.clear_selection();
                    self.open_line_item((Panel::Findings, index));
                    return true;
                }
                if let Some(n) = key.strip_prefix("file") {
                    self.before_focus = false;
                    let file = n.parse().unwrap();
                    if p.file != file {
                        r.back.push(p.clone());
                        *p = Pos {
                            file,
                            line: 9,
                            ..Default::default()
                        }
                    }
                    self.mode = Code;
                    return true;
                }
                if self.mode == Files {
                    match key.as_str() {
                        "Up" => self.offset = self.offset.saturating_sub(1),
                        "Down" => self.offset = (self.offset + 1).min(3),
                        "Enter" => return self.input(format!("file{}", self.offset), true),
                        "Right" => {
                            self.before_focus = split;
                            self.mode = Code;
                        }
                        "Esc" | "Tab" => self.mode = Code,
                        _ => {}
                    }
                    return true;
                }
                let low = if visible(p, 0) { 0 } else { 5 };
                let high = source(p.file, self.pr).len() - 1;
                if let Some(n) = key
                    .strip_prefix("before")
                    .or_else(|| key.strip_prefix("line"))
                {
                    self.before_focus = key.starts_with("before");
                    p.line = n.parse().unwrap();
                    p.clear_selection();
                    return true;
                }
                if let Some(n) = key.strip_prefix("drag") {
                    if self.before_focus {
                        return true;
                    }
                    p.start.get_or_insert(p.line);
                    p.line = n.parse().unwrap();
                    return true;
                }
                if matches!(
                    key.as_str(),
                    "Up" | "ShiftUp"
                        | "Down"
                        | "ShiftDown"
                        | "PgUp"
                        | "PgDn"
                        | "g"
                        | "G"
                        | "Home"
                        | "End"
                ) {
                    if self.before_focus {
                        let current = before_cursor(p);
                        let lines: Vec<_> = before_rows(p).collect();
                        let at = lines.iter().position(|&i| i == current).unwrap();
                        let last = lines.len() - 1;
                        let next = match key.as_str() {
                            "Home" | "g" => 0,
                            "End" | "G" => last,
                            "PgUp" => at.saturating_sub(12),
                            "PgDn" => (at + 12).min(last),
                            "Up" | "ShiftUp" => at.saturating_sub(1),
                            _ => (at + 1).min(last),
                        };
                        if next != at {
                            p.clear_selection();
                            p.line = lines[next];
                        }
                        return true;
                    }
                    if matches!(key.as_str(), "ShiftUp" | "ShiftDown") {
                        p.start.get_or_insert(p.line);
                        p.visual = false;
                    } else if !self.vim || !p.visual {
                        p.clear_selection();
                    }
                }
                match key.as_str() {
                    "Up" | "ShiftUp" | "PgUp" => {
                        p.line = p
                            .line
                            .saturating_sub(if key == "PgUp" { 12 } else { 1 })
                            .max(low);
                        while !visible(p, p.line) {
                            p.line -= 1
                        }
                    }
                    "Down" | "ShiftDown" | "PgDn" => {
                        p.line = (p.line + if key == "PgDn" { 12 } else { 1 }).min(high);
                        while !visible(p, p.line) {
                            p.line += 1
                        }
                    }
                    "Home" | "g" => p.line = low,
                    "End" | "G" => p.line = high,
                    "v" if self.vim => {
                        if p.visual {
                            p.clear_selection();
                        } else {
                            p.start = Some(p.line);
                            p.visual = true;
                        }
                    }
                    "Ctrl+F" | "Ctrl+Alt+F" | "Ctrl+Shift+F" | "F" => {
                        self.find = Some(Find {
                            origin: p.clone(),
                            scope: Scope::shortcut(&key).unwrap_or(Scope::All),
                            query: String::new(),
                            matches: vec![],
                            index: 0,
                        })
                    }
                    "x" | "Ctrl+X" if p.file == 3 => {
                        self.message = "Unchanged file · no diff sections".into()
                    }
                    "x" | "gap0" | "gap1" => {
                        let section = match key.as_str() {
                            "gap0" => 0,
                            "gap1" => 1,
                            _ => p.section(),
                        };
                        let (a, b) = GAPS[section];
                        if p.expanded[section] && p.range().0 < b && p.range().1 >= a {
                            self.message = "Move outside this block before folding it".into()
                        } else {
                            p.expanded[section] = !p.expanded[section];
                            self.message = format!(
                                "{} context · lines {}–{}",
                                if p.expanded[section] {
                                    "Expanded"
                                } else {
                                    "Folded"
                                },
                                a + 1,
                                b
                            );
                        }
                    }
                    "Ctrl+X" => {
                        let collapsing = !p.expanded.contains(&false);
                        p.toggle_all();
                        if collapsing && p.expanded.contains(&true) {
                            self.message = "Keeping selected lines visible".into();
                        }
                    }
                    "e" | "Tab" | "Left" => {
                        self.offset = p.file;
                        self.mode = Files
                    }
                    "b" => {
                        if let Some(old) = r.back.pop() {
                            *p = old
                        }
                    }
                    "d" => {
                        r.details = !r.details;
                        if r.details && (p.file != 0 || p.line != 9) {
                            r.back.push(p.clone());
                            *p = Pos {
                                file: 0,
                                line: 9,
                                ..Default::default()
                            };
                        }
                    }
                    "o" if r.ai.count == 0 && r.ai.started.is_none() && !r.ai.stopped => {
                        self.message = "No findings yet. R sets up an AI review.".into()
                    }
                    "o" => self.open_panel(Panel::Findings),
                    "Q" if r.ai.questions.is_empty() => {
                        self.message = "No questions yet. Press a to ask about this line.".into()
                    }
                    "Q" => self.open_panel(Panel::Questions),
                    "deleted" => {
                        self.message = "Removed line · select a surviving line for this demo".into()
                    }
                    "c" | "a" | "n" => {
                        let kind = match key.as_str() {
                            "a" => 2,
                            "n" => 1,
                            _ => 0,
                        };
                        let draft = if let Some(index) = r.unfinished.iter().rposition(|d| {
                            d.kind == kind && d.pos.file == p.file && d.pos.range() == p.range()
                        }) {
                            r.unfinished.remove(index)
                        } else {
                            Draft {
                                question_edit: None,
                                finding: None,
                                pos: p.clone(),
                                kind,
                                text: String::new(),
                            }
                        };
                        r.pending = Some(draft);
                        self.mode = Edit
                    }
                    "r" if p.file < 3 => r.reviewed[p.file] = !r.reviewed[p.file],
                    "s" => {
                        self.mode = Preview;
                        self.offset = 0
                    }
                    "Esc" => {
                        if p.start.is_some() {
                            p.clear_selection()
                        } else {
                            if r.details {
                                r.details = false
                            } else {
                                self.mode = Inbox
                            }
                        }
                    }
                    _ => {}
                }
            }
            Edit => match key.as_str() {
                "Esc" | "Save" if self.edit_saved.is_some() => {
                    let index = self.edit_saved.unwrap();
                    if key == "Save" && r.pending.as_ref().unwrap().text.trim().is_empty() {
                        self.message = "Enter text or press Esc to cancel".into();
                        return true;
                    }
                    let draft = r.pending.take().unwrap();
                    if key == "Save" {
                        r.drafts[index].text = draft.text;
                    }
                    self.edit_saved = None;
                    self.mode = Code;
                    self.open_panel(Panel::Saved(index));
                }
                "Tab" | "General" if self.edit_saved.is_some() => {}
                "Esc" => {
                    self.mode = Code;
                    let draft = r.pending.take().unwrap();
                    if draft.question_edit.is_some() {
                        self.open_panel(Panel::Questions);
                        return true;
                    }
                    if let Some(index) = draft.finding {
                        r.ai.decisions[index] = Decision::Suggested;
                        self.open_panel(Panel::Findings);
                        return true;
                    }
                    if !draft.text.is_empty() {
                        let action = ["Comment", "Private note", "Ask AI"][draft.kind];
                        self.message =
                            format!("Text kept · resume with {action} on this selection");
                        r.unfinished.push(draft);
                    }
                    if self.follow_up {
                        self.follow_up = false;
                        self.open_panel(Panel::Findings);
                    }
                }
                "Tab" => {
                    let d = r.pending.as_mut().unwrap();
                    if d.question_edit.is_some() {
                        return true;
                    }
                    self.line_origin = None;
                    self.follow_up = false;
                    if d.finding.is_some() {
                        self.message = "Ctrl+S adds to review · Esc restores suggestion".into();
                        return true;
                    }
                    d.kind = (d.kind + 1) % 3
                }
                "Save" | "General" if r.pending.as_ref().unwrap().kind == 2 => {
                    if r.pending.as_ref().unwrap().text.trim().is_empty() {
                        self.message = "Enter a question first".into()
                    } else if key == "General" && self.pr >= 3 {
                        self.message = "Agent unavailable · Ctrl+S saves for later".into()
                    } else {
                        let d = r.pending.take().unwrap();
                        let question_edit = d.question_edit.is_some();
                        r.ai.ask(d, key == "General");
                        p.clear_selection();
                        self.mode = Code;
                        if key == "General" || question_edit {
                            self.open_panel(Panel::Questions);
                        } else if self.follow_up {
                            self.follow_up = false;
                            self.open_panel(Panel::Findings);
                        }
                    }
                }
                "Save" => {
                    let d = r.pending.as_ref().unwrap();
                    if d.text.trim().is_empty() {
                        self.message = "Enter feedback first".into()
                    } else if d.kind == 0 && !d.pos.inline() {
                        self.message = "No inline anchor · Ctrl+G to save as general comment".into()
                    } else {
                        r.save();
                        self.line_origin = None;
                        self.mode = Code
                    }
                }
                "General"
                    if r.pending.as_ref().is_some_and(|d| {
                        !d.pos.inline() && d.kind == 0 && !d.text.trim().is_empty()
                    }) =>
                {
                    r.save();
                    self.mode = Code
                }
                _ => {}
            },
            Preview => match key.as_str() {
                "1" | "2" | "3" => r.verdict = key.parse().unwrap(),
                "Esc" => self.mode = Code,
                "m" => self.mode = Summary,
                "Down" => self.offset += 1,
                "Up" => self.offset = self.offset.saturating_sub(1),
                "Confirm" => {
                    if r.verdict == 0 {
                        self.message = "Select a verdict first".into()
                    } else if r.summary.trim().is_empty()
                        && (r.verdict == 3
                            || (r.verdict == 1 && !r.drafts.iter().any(|d| d.kind == 0)))
                    {
                        self.message = "Add a summary with M".into()
                    } else {
                        r.done = true;
                        self.mode = Receipt
                    }
                }
                _ => {}
            },
            Summary => {
                if key == "Esc" {
                    self.mode = Preview
                }
            }
            Receipt => {
                if key == "Enter" || key == "Esc" {
                    self.mode = Inbox
                }
            }
            Quit => match key.as_str() {
                "y" => return false,
                "Esc" => self.mode = Inbox,
                _ => {}
            },
        }
        true
    }
    fn code(&self, f: &mut Frame, end: usize) {
        let r = self.r();
        let finding = self.panel == Some(Panel::Findings) && r.ai.count > 0;
        let p = if let Some(origin) = self.line_origin.as_ref().filter(|_| self.panel.is_some()) {
            origin
        } else if finding {
            &Pos {
                file: self.pr,
                line: ISSUES[self.pr][r.ai.index].0 - 1,
                ..Default::default()
            }
        } else {
            &r.pos
        };
        let w = f.w;
        let tree = if self.tree_visible(w) { 23 } else { 0 };
        let split = self.split && w >= 80 && p.file < 3;
        let before_active = split && self.before_focus && self.mode == Code && self.panel.is_none();
        let side = !split && self.layout == 2 && w >= 110 && r.details && self.mode != Edit;
        let available = w - tree - if side { 36 } else { 0 };
        let left = if split {
            tree + available / 2 + 1
        } else {
            tree
        };
        let width = available - (left - tree);
        if tree > 0 {
            f.put(1, 2, "CHANGES", "label");
            for (i, name) in FILES.iter().enumerate() {
                let mark = if i == 3 {
                    "·"
                } else if r.reviewed[i] {
                    "✓"
                } else {
                    "○"
                };
                f.file_row(
                    i,
                    &format!("{mark} {name}"),
                    tree - 1,
                    self.mode == Files && i == self.offset,
                    if i == p.file { "bold" } else { "label" },
                );
            }
            for y in 2..end {
                f.put(tree - 1, y, "│", "dim")
            }
        }
        if self.panel.is_none() && self.find.is_none() && self.message.is_empty() {
            match self.mode {
                Files if tree > 0 => self.focus_hints(f, 1, f.h - 1, tree - 1),
                Code if before_active => self.focus_hints(f, tree + 1, f.h - 1, left - 1),
                Code => self.focus_hints(f, left + 1, f.h - 1, left + width),
                _ => {}
            }
        }
        let stop = end;
        if side {
            f.put(w - 35, 2, "Discussion · recovery.rs:10", "mint");
            for (i, line) in wrap(&format!("{THREAD}\n{ANSWER}"), 34)
                .iter()
                .take(end - 3)
                .enumerate()
            {
                f.put(w - 35, 3 + i, line, "0");
            }
        }
        if split {
            f.put(tree + 1, 1, &format!("Before   {}", FILES[p.file]), "label");
            f.put(left + 1, 1, &format!("After    {}", p.label()), "accent");
            for y in 1..end {
                f.put(left - 1, y, "│", "dim");
            }
        } else if self.split && w < 80 && p.file < 3 {
            f.put(
                left,
                1,
                &format!("{} · split needs 80 cols", p.label()),
                "label",
            );
        } else {
            f.put(
                left,
                1,
                &format!(
                    "{}  {}  {}",
                    p.label(),
                    if p.file == 3 {
                        "Full"
                    } else if !p.expanded.contains(&false) {
                        "Expanded"
                    } else if p.expanded.contains(&true) {
                        "Context"
                    } else {
                        "Diff"
                    },
                    if p.inline() { "inline" } else { "general only" }
                ),
                "accent",
            );
        }
        let src = source(p.file, self.pr);
        let mut rows = vec![];
        let mut local_hits = Vec::new();
        let mut composer = None;
        let indent = if width >= 55 { 7 } else { 1 };
        let box_width = (width - indent - 1).min(88);
        let mut detail = vec![];
        let mut actions = vec![];
        let mut navigation = false;
        let mut tabs = vec![];
        let line_panel = self
            .panel
            .filter(|panel| self.line_origin.is_some() && *panel != Panel::Batch);
        let attached = if line_panel.is_some() {
            self.line_items()
        } else {
            vec![]
        };
        let mut box_height = 0;
        if let Some(panel) = self.panel {
            let inner = box_width - 3;
            tabs = self.item_tabs(panel);
            let tab_row = usize::from(tabs.len() > 1);
            let limit = if tabs.len() > 1 {
                box_height = (stop - 3).min(9);
                box_height - 2 - tab_row
            } else {
                stop - 4
            };
            detail = self.inline_lines(inner, limit);
            if tab_row > 0 {
                detail.insert(0, (String::new(), "0"));
            }
            if detail.len() < stop - 3 {
                let mut hints = String::new();
                for (key, label) in self.panel_actions(panel) {
                    if matches!(key, "Up" | "Left" | "Esc" | "x" | "R") {
                        break;
                    }
                    let label = if inner < 53 {
                        match key {
                            "i" => "Ask",
                            "a" => "Accept",
                            "d" => "Dismiss",
                            "e" => "Edit",
                            "Tab" => "Scope",
                            _ => label,
                        }
                    } else {
                        label
                    };
                    let hint = format!("[{key}] {label}");
                    let x = hints.chars().count();
                    if x + hint.len() > inner {
                        break;
                    }
                    actions.push((x, hint.len(), key));
                    hints.push_str(&hint);
                    hints.push_str(if inner < 53 { "  " } else { "   " });
                }
                if tabs.len() > 1 {
                    detail.resize(
                        detail.len().max(
                            box_height
                                - usize::from(!actions.is_empty())
                                - usize::from(!self.hidden),
                        ),
                        (String::new(), "0"),
                    );
                }
                if !actions.is_empty() {
                    if tabs.len() <= 1
                        && detail.len() + 2 < stop - 3
                        && detail.last().is_some_and(|(s, _)| !s.is_empty())
                    {
                        detail.push((String::new(), "0"));
                    }
                    detail.push((hints, "0"));
                }
                if !self.hidden && detail.len() + 1 <= stop - 3 {
                    navigation = true;
                    detail.push((String::new(), "0"));
                }
            }
        }
        for i in 0..src.len() {
            if !visible(p, i) {
                if let Some(&(_, end)) = GAPS.iter().find(|&&(start, _)| start == i) {
                    let shortcut =
                        if self.mode == Code && self.panel.is_none() && GAPS[p.section()].0 == i {
                            "[x] Expand"
                        } else {
                            "Expand"
                        };
                    let range = if available >= 50 {
                        format!("  ·  {}–{}", i + 1, end)
                    } else {
                        String::new()
                    };
                    rows.push((
                        i,
                        "…",
                        format!(" ▸ {} lines folded{range}   {shortcut} ", end - i),
                    ))
                }
                continue;
            }
            if !split && i == 8 && p.file == 0 {
                rows.push((i, "-", OLD_EMAIL.into()))
            }
            let start = rows.len();
            rows.push((
                i,
                if p.file < 3 && ((8..=10).contains(&i) || i >= 24) {
                    "+"
                } else {
                    " "
                },
                src[i].clone(),
            ));
            if split && src[i].len() > width - 9 {
                let mut parts = wrap(&src[i], width - 9).into_iter();
                rows[start].2 = parts.next().unwrap();
                rows.extend(parts.map(|part| (i, "↳", part)));
            }
            if self.panel.is_some()
                && i == if line_panel.is_some() {
                    p.line
                } else if matches!(
                    self.panel,
                    Some(Panel::Questions | Panel::Saved(_) | Panel::Unfinished(_))
                ) {
                    p.range().1
                } else {
                    p.line
                }
            {
                rows.extend((0..detail.len()).map(|_| (i, "finding", String::new())));
            }
            if self.mode == Edit && i == p.range().1 {
                let draft = r.pending.as_ref().unwrap();
                let lines = wrap(&format!("{}▏", draft.text), box_width - 4);
                let height = lines.len().clamp(2, (end - 6).min(7)) + 2;
                let start = rows.len();
                composer = Some((start, height, lines));
                rows.extend((0..height).map(|_| (i, "editor", String::new())));
            }
            let active = line_panel.filter(|_| i == p.line);
            let items = if active.is_some() {
                attached.clone()
            } else {
                let mut items = self.items_at(p.file, i, false);
                items.retain(|item| {
                    !attached.contains(item)
                        && match item.0 {
                            Panel::Saved(n) => {
                                self.edit_saved != Some(n) && self.panel != Some(item.0)
                            }
                            Panel::Discussion => self.panel.is_none(),
                            _ => self.panel.is_none() && self.mode == Code,
                        }
                });
                items
            };
            for item in self.grouped_items(items, active) {
                let (summary, key) = self.item_summary(item);
                let color = self.item_type(item.0).color();
                if item.0 == Panel::Discussion && r.details && !side && self.mode == Code {
                    for s in wrap(&format!("{THREAD}\n{ANSWER}"), width - 10) {
                        local_hits.push((rows.len(), key.clone(), color));
                        rows.push((i, "│", s));
                    }
                } else {
                    local_hits.push((rows.len(), key, color));
                    rows.push((i, "│", summary));
                }
            }
        }
        let cursor_line = if before_active {
            before_cursor(p)
        } else {
            p.line
        };
        let cur = rows
            .iter()
            .position(|(i, m, _)| *i == cursor_line && (*m == "+" || *m == " "))
            .unwrap_or(0);
        let count = stop - 2;
        let focus = composer.as_ref().map_or(cur, |(start, _, _)| start - 1);
        let mut top = focus
            .saturating_sub(count / 2)
            .min(rows.len().saturating_sub(count));
        if let Some(panel) = self.panel {
            let anchor = rows
                .iter()
                .position(|(_, m, _)| *m == "finding")
                .unwrap_or(cur + 1)
                - 1;
            let room = count.saturating_sub(1 + detail.len());
            top = anchor.saturating_sub(room.min(count / 3));
            f.hits.clear();
            let x = left + indent;
            let ink = if panel == Panel::Batch {
                "accent"
            } else {
                self.item_type(panel).color()
            };
            for (n, (text, color)) in detail.iter().enumerate() {
                let y = 3 + anchor - top + n;
                f.put(
                    x,
                    y,
                    if n == 0 {
                        "┌"
                    } else if n + 1 == detail.len() {
                        "└"
                    } else {
                        "│"
                    },
                    ink,
                );
                if n == 0 && tabs.len() > 1 {
                    self.draw_tabs(f, x + 2, y, box_width - 3, &tabs, panel);
                } else if n == usize::from(tabs.len() > 1) && finding {
                    let (label, state) = text.split_once("   ").unwrap();
                    f.put(x + 2, y, label, ink);
                    f.put(x + 2 + label.len() + 3, y, state, "label");
                } else {
                    f.put(
                        x + 2,
                        y,
                        &clip(text, box_width - 3),
                        if n == usize::from(tabs.len() > 1) {
                            ink
                        } else {
                            color
                        },
                    );
                }
                if navigation && n + 1 == detail.len() {
                    self.focus_hints(f, x + 2, y, x + box_width - 1);
                }
                if n + 1 + usize::from(navigation) == detail.len() {
                    for &(offset, len, key) in &actions {
                        f.put(x + 2 + offset, y, &format!("[{key}]"), "key");
                        f.hit(x + 2 + offset, y, len, key);
                    }
                }
            }
        }
        if let Some((start, height, lines)) = composer {
            top = top.max((start + height).saturating_sub(count));
            let x = left + indent;
            let y = 2 + start - top;
            let d = r.pending.as_ref().unwrap();
            let ink = ["red", "gold", "blue"][d.kind];
            let title = match d.kind {
                2 if matches!(d.question_edit, Some(QuestionEdit::Revise(_))) => {
                    "Edit saved question"
                }
                2 if matches!(d.question_edit, Some(QuestionEdit::Reply(_))) => {
                    "Follow-up question"
                }
                0 if p.inline() => "Comment",
                0 => "General comment",
                1 => "Private note",
                _ => "AI question · local",
            };
            let (a, b) = p.range();
            let target = if a == b {
                format!("Line {}", a + 1)
            } else {
                format!("Lines {}–{}", a + 1, b + 1)
            };
            let right = x + box_width - 1;
            let heading = clip(&format!("{title} · {target}"), box_width - 6);
            let start = x + 3;
            let tail = start + heading.chars().count() + 1;
            f.put(x, y, "╭─", ink);
            f.put(start, y, &heading, ink);
            f.put(tail, y, &format!("{}╮", "─".repeat(right - tail)), ink);
            for n in 1..height - 1 {
                f.put(x, y + n, "│", ink);
                f.put(x + box_width - 1, y + n, "│", ink);
            }
            for (n, line) in lines
                .iter()
                .skip(lines.len().saturating_sub(height - 2))
                .enumerate()
            {
                f.put(x + 2, y + 1 + n, line, "0");
            }
            let bottom = y + height - 1;
            f.put(x, bottom, "╰─", ink);
            let tail = self.draw_hints(f, start, bottom, right - 2) + 1;
            f.put(tail, bottom, &format!("{}╯", "─".repeat(right - tail)), ink);
        }
        for (j, (i, m, s)) in rows.iter().enumerate().skip(top).take(count) {
            if matches!(*m, "editor" | "finding") {
                continue;
            }
            let y = 2 + j - top;
            if *m == "…" {
                f.put(tree, y, &"─".repeat(available), "dim");
                f.put(
                    tree + if available >= 50 { 6 } else { 3 },
                    y,
                    s,
                    if f.mono { "bold" } else { "key" },
                );
                if self.mode == Code && self.panel.is_none() {
                    f.hit(tree, y, available, if *i == 0 { "gap0" } else { "gap1" });
                }
                continue;
            }
            let (a, b) = p.range();
            let code_row = matches!(*m, "+" | " ");
            if split && (code_row || *m == "↳") {
                if let Some((old, text)) = before(p.file, *i, &src[*i]) {
                    let removed = *m == "+";
                    let selected = before_active && j == cur;
                    let line = if *m == "↳" {
                        format!("       ↳ {s}")
                    } else {
                        format!(" {old:>5} {} {text}", if removed { "-" } else { " " })
                    };
                    if selected {
                        f.cursor_row(tree, y, width, &line[1..]);
                    } else {
                        f.put(
                            tree,
                            y,
                            &clip(&line, width),
                            if removed { "del" } else { "label" },
                        );
                    }
                    if self.mode == Code && self.panel.is_none() {
                        f.hit(tree, y, left - tree - 1, &format!("before{i}"));
                    }
                }
            }
            let active = j == cur && self.mode != Files && !before_active;
            let flag = if code_row && *i >= a && *i <= b {
                "┃"
            } else {
                " "
            };
            let number = if matches!(*m, "│" | "↳") {
                "     ".into()
            } else {
                format!("{:>5}", i + 1)
            };
            let line = format!("{number} {m} {s}");
            let style = match *m {
                "-" => "del",
                "│" => local_hits
                    .iter()
                    .find(|(row, _, _)| *row == j)
                    .map_or("label", |(_, _, ink)| *ink),
                _ => "0",
            };
            if active {
                f.cursor_row(left, y, width, &line);
            } else {
                f.put(left, y, &clip(&format!("{flag}{line}"), width), style);
            }
            if !active && (code_row || *m == "-") {
                f.put(
                    left,
                    y,
                    &format!("{flag}{number}"),
                    if flag == "┃" { "accent" } else { "dim" },
                );
                if *m == "+" {
                    f.put(left + 7, y, "+", "add");
                }
            }
            if code_row && !active {
                let indent = s.len() - s.trim_start().len();
                let word = s.trim().split_whitespace().next().unwrap_or("");
                if ["let", "pub", "fn", "impl", "use", "return", "if", "for"].contains(&word)
                    && 9 + indent + word.len() < width
                {
                    f.put(left + 9 + indent, y, word, "syntax")
                }
            }
            if let Some(find) = &self.find {
                if code_row && !find.query.is_empty() {
                    let needle = find.query.to_ascii_lowercase();
                    for (col, _) in s.to_ascii_lowercase().match_indices(&needle) {
                        let n = width.saturating_sub(9 + col).min(needle.len());
                        if n > 0 {
                            f.put(left + 9 + col, y, &s[col..col + n], "sel")
                        }
                    }
                }
            }
            if self.mode == Code && self.panel.is_none() {
                f.hit(
                    left,
                    y,
                    width,
                    &if let Some((_, key, _)) = local_hits.iter().find(|(row, _, _)| *row == j) {
                        key.clone()
                    } else if *m == "-" {
                        "deleted".into()
                    } else {
                        format!("line{i}")
                    },
                );
            }
        }
    }
}

fn event(bytes: &mut Vec<u8>, frame: &Frame, timeout: bool) -> Option<(String, bool)> {
    let b = *bytes.first()?;
    if b == 27 {
        if bytes.len() == 1 && !timeout {
            return None;
        }
        if bytes.starts_with(b"\x1b\x06") {
            bytes.drain(..2);
            return Some(("Ctrl+Alt+F".into(), false));
        }
        if bytes.starts_with(b"\x1b[") {
            let end = bytes
                .iter()
                .enumerate()
                .skip(2)
                .find(|(_, c)| (64..=126).contains(*c))?
                .0;
            let seq =
                String::from_utf8_lossy(&bytes.drain(..=end).collect::<Vec<_>>()).into_owned();
            if let Some(s) = seq.strip_prefix("\x1b[<") {
                if !s.ends_with('M') {
                    return Some(("Ignore".into(), true));
                }
                let nums = s[..s.len() - 1]
                    .split(';')
                    .filter_map(|v| v.parse::<usize>().ok())
                    .collect::<Vec<_>>();
                if let [button, x, y] = nums[..] {
                    if button == 64 || button == 65 {
                        return Some((if button == 64 { "Up" } else { "Down" }.into(), true));
                    }
                    if let Some((_, _, _, k)) = frame
                        .hits
                        .iter()
                        .rev()
                        .find(|(a, b, c, _)| x > *a && x <= *c && y == *b + 1)
                    {
                        if button == 0 {
                            return Some((k.clone(), true));
                        }
                        if button == 32 && k.starts_with("line") {
                            return Some((k.replace("line", "drag"), true));
                        }
                    }
                }
            }
            return Some((
                match &seq[2..] {
                    "A" => "Up",
                    "B" => "Down",
                    "C" => "Right",
                    "D" => "Left",
                    "1;2A" => "ShiftUp",
                    "1;2B" => "ShiftDown",
                    "102;5u" | "27;5;102~" => "Ctrl+F",
                    "102;6u" | "70;6u" | "27;6;70~" | "27;6;102~" => "Ctrl+Shift+F",
                    "102;7u" | "27;7;102~" => "Ctrl+Alt+F",
                    "99;5u" => "Quit",
                    "112;5u" => "Palette",
                    "116;5u" => "Ctrl+T",
                    "120;5u" => "Ctrl+X",
                    "108;5u" => "Ctrl+L",
                    "115;5u" => "Save",
                    "121;5u" => "Confirm",
                    "103;5u" => "General",
                    "27u" => "Esc",
                    "13u" => "Enter",
                    "9u" => "Tab",
                    "Z" | "9;2u" | "27;2;9~" => "Shift+Tab",
                    "127u" => "Back",
                    "H" => "Home",
                    "F" => "End",
                    "5~" => "PgUp",
                    "6~" => "PgDn",
                    "200~" => "Paste",
                    _ => "Ignore",
                }
                .into(),
                false,
            ));
        }
        bytes.remove(0);
        return Some(("Esc".into(), false));
    }
    if b < 32 || b == 127 {
        bytes.remove(0);
        return Some((
            match b {
                3 => "Quit",
                16 => "Palette",
                20 => "Ctrl+T",
                24 => "Ctrl+X",
                6 => "Ctrl+F",
                12 => "Ctrl+L",
                19 => "Save",
                25 => "Confirm",
                7 => "General",
                9 => "Tab",
                13 | 10 => "Enter",
                127 | 8 => "Back",
                _ => "Ignore",
            }
            .into(),
            false,
        ));
    }
    let len = match b {
        0..=127 => 1,
        192..=223 => 2,
        224..=239 => 3,
        _ => 4,
    };
    if bytes.len() < len {
        return None;
    }
    let text = String::from_utf8_lossy(&bytes.drain(..len).collect::<Vec<_>>()).into_owned();
    Some((text.chars().filter(|c| !c.is_control()).collect(), false))
}
fn main() {
    let args = std::env::args().collect::<Vec<_>>();
    let flag = |s: &str| args.iter().any(|arg| arg == s);
    let keys = include_str!("keys.conf")
        .lines()
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| l.split_once('='))
        .map(|(a, b)| (a.trim().into(), b.trim().into()))
        .collect();
    let mut app = App {
        edit_saved: None,
        item_scroll: 0,
        line_origin: None,
        last_items: Default::default(),
        follow_up: false,
        mode: if flag("--setup") { Setup } else { Inbox },
        pr: 0,
        marked: [false; 5],
        panel: None,
        advance: false,
        hidden: false,
        quick: false,
        reviews: std::array::from_fn(|i| Review {
            pos: Pos {
                file: i % 3,
                line: 9,
                ..Default::default()
            },
            ..Default::default()
        }),
        theme: if flag("--enhanced") {
            2
        } else if flag("--rednib") {
            1
        } else {
            0
        },
        layout: 0,
        split: flag("--split"),
        before_focus: false,
        columns: 0,
        vim: flag("--vim"),
        mouse: !flag("--no-mouse"),
        palette: None,
        find: None,
        choice: 0,
        keys,
        message: String::new(),
        offset: 0,
        inspect: true,
    };
    let mut dims = size();
    app.columns = dims.0;
    let mut last = Instant::now();
    let mut last_input = Instant::now();
    let mut frame = app.draw(dims.0, dims.1);
    let mut dirty = true;
    let mut bytes = vec![];
    let mut paste = false;
    let mut stdin = io::stdin().lock();
    loop {
        if dirty {
            frame = app.draw(dims.0, dims.1);
            print!("{}", frame.buf);
            io::stdout().flush().unwrap();
            dirty = false
        }
        let mut buf = [0; 4096];
        let n = stdin.read(&mut buf).unwrap();
        bytes.extend_from_slice(&buf[..n]);
        loop {
            if paste {
                let Some(end) = bytes.windows(6).position(|w| w == b"\x1b[201~") else {
                    break;
                };
                if app.find.is_some() {
                    let text = String::from_utf8_lossy(&bytes[..end])
                        .chars()
                        .filter(|c| !c.is_control())
                        .collect::<String>();
                    app.input(format!("paste:{text}"), false);
                    dirty = true;
                } else if app.palette.is_none() && matches!(app.mode, Edit | Summary) {
                    for c in String::from_utf8_lossy(&bytes[..end])
                        .replace("\r\n", "\n")
                        .chars()
                    {
                        if c == '\n' || c == '\r' {
                            app.input("Enter".into(), false);
                        } else if !c.is_control() {
                            app.input(c.to_string(), false);
                        }
                    }
                    dirty = true
                }
                bytes.drain(..end + 6);
                paste = false
            }
            let Some((k, cmd)) = event(&mut bytes, &frame, n == 0) else {
                break;
            };
            if k == "Paste" {
                paste = true;
                continue;
            }
            if k != "Ignore" {
                last_input = Instant::now();
                if !app.input(k, cmd) {
                    return;
                }
                dirty = true
            }
        }
        if last.elapsed().as_millis() > 500 {
            if !app.message.is_empty() && last_input.elapsed().as_secs() >= 2 {
                app.message.clear();
                dirty = true;
            }
            for (i, r) in app.reviews.iter_mut().enumerate() {
                dirty |= r.ai.tick(i);
            }
            let next = size();
            dirty |= next != dims;
            dims = next;
            app.columns = dims.0;
            if !app.split_visible() {
                app.before_focus = false;
            }
            last = Instant::now()
        }
    }
}
