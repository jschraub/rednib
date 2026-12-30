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
const CHANGES: [&str; 3] = [
    "#342  Add account recovery",
    "#339  Retry email delivery",
    "#336  Cover expired tokens",
];
const THEME: [&str; 3] = ["Terminal", "RedNib", "Enhanced"];
const LAYOUT: [&str; 3] = ["Tree + bottom", "Focused", "Right dock"];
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
    pos: Pos,
    text: String,
    kind: usize,
}
#[derive(Default)]
struct Review {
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
    mode: Mode,
    pr: usize,
    reviews: [Review; 3],
    theme: usize,
    layout: usize,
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
            "sel" => "7",
            "cursor" if self.mono => "7",
            "cursor" => "48;5;24;97",
            "cursor-add" if self.mono => "7",
            "cursor-add" => "48;5;30;97",
            "bold" => "1",
            "add" => "48;5;22",
            "del" => "48;5;52",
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
    fn row(&mut self, y: usize, s: &str, key: &str, current: bool) {
        self.put(
            0,
            y,
            &format!("{} {s}", if current { "›" } else { " " }),
            if current { "sel" } else { "0" },
        );
        self.hit(0, y, self.w, key)
    }
}
impl App {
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
        match self.mode {
            Setup => vec![("Enter", "Use demo account and api-service")],
            Inbox => vec![
                ("Enter", "Open"),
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
                ("Ctrl+F", "Find"),
                ("a", "Ask AI"),
                ("n", "Private note"),
                ("ShiftDown", "Select lines"),
                ("Left", "Files"),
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
                ("r", "Reviewed"),
                ("Esc", "Inbox"),
            ],
            Edit => {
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
            .chain((self.mode == Code && self.r().pos.file != 3).then_some((
                "Ctrl+X",
                if self.r().pos.expanded.contains(&false) {
                    "Expand all"
                } else {
                    "Collapse all"
                },
            )))
            .chain((self.mode == Code).then_some(("ShiftUp", "Select lines upward")))
            .chain((self.mode == Code).then_some(("Ctrl+Alt+F", "Find in review files")))
            .chain((self.mode == Code).then_some(("Ctrl+Shift+F", "Find in all files (Shift+F)")))
            .chain((self.mode == Code && self.vim).then_some(("v", "Visual line selection")))
            .chain([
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
        let end = h - 3;
        match self.mode {
            Setup => {
                f.put(2, 3, "Manual review · synthetic GitHub", "bold");
                f.put(2, 5, "Verified demo account: @sam", "0");
                f.row(7, "[x] api-service   Enter to open", "Enter", true);
            }
            Inbox => {
                f.put(2, 2, "api-service  /  Review requests", "blue");
                for (i, title) in CHANGES.iter().enumerate() {
                    let rr = &self.reviews[i];
                    let status = if rr.done {
                        "Submitted"
                    } else if !rr.unfinished.is_empty() || !rr.drafts.is_empty() {
                        "Drafts"
                    } else {
                        "Requested"
                    };
                    f.row(
                        4 + i,
                        &format!("{:<28} {}", title, status),
                        &format!("pr{i}"),
                        self.pr == i,
                    )
                }
                if self.inspect {
                    let x = if w >= 105 { 46 } else { 2 };
                    let mut y = if x == 46 { 2 } else { 8 };
                    if x == 46 {
                        for row in 2..end {
                            f.put(x - 3, row, "│", "dim")
                        }
                    }
                    let summary=[
                        "Emails a single-use recovery token. Check what happens if delivery fails after the token is saved.",
                        "Retries email delivery up to three times before returning a timeout. Check the retry loop and failure path.",
                        "Adds regression coverage for expired tokens. Verify that redemption fails after the expiry boundary.",
                    ][self.pr];
                    let src = source(self.pr, self.pr);
                    let mut preview = vec![
                        (CHANGES[self.pr].to_string(), "bold"),
                        ("Mira → main · 3 files · checks passed".into(), "gold"),
                    ];
                    preview.extend(
                        wrap(summary, (w - x - 2).min(74))
                            .into_iter()
                            .map(|s| (s, "0")),
                    );
                    preview.push((format!("{} · a8f3c21", FILES[self.pr]), "blue"));
                    for (i, s) in src.iter().enumerate().take(13).skip(6) {
                        let add = (8..=10).contains(&i);
                        preview.push((
                            format!("{:>3} {} {s}", i + 1, if add { "+" } else { " " }),
                            if add { "add" } else { "0" },
                        ));
                    }
                    if self.pr == 0 {
                        preview.extend(wrap(THREAD, w - x - 2).into_iter().map(|s| (s, "gold")))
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
            Files if w < 100 || self.layout == 1 => {
                f.put(2, 2, "Pinned tree · a8f3c21", "blue");
                for (i, path) in FILES.iter().enumerate() {
                    f.row(
                        4 + i,
                        &format!("{path}  {}", if i == 3 { "unchanged" } else { "changed" }),
                        &format!("file{i}"),
                        self.offset == i,
                    )
                }
            }
            Code | Edit | Files => self.code(&mut f, end),
            Preview | Summary => {
                f.put(1, 1, "api-service · GitHub · a8f3c21", "blue");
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
                    for d in r.drafts.iter().filter(|d| d.kind == 0) {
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
                let count = end - 4;
                let top = if self.mode == Summary {
                    text.len().saturating_sub(count)
                } else {
                    self.offset.min(text.len().saturating_sub(count))
                };
                for (i, s) in text.iter().skip(top).take(count).enumerate() {
                    f.put(1, 4 + i, s, "0")
                }
            }
            Receipt => {
                f.put(2, 4, "Simulation complete · no network writes", "blue");
                f.put(2, 6, VERDICT[r.verdict], "bold")
            }
            Quit => f.put(1, 4, "Quit? All demo work will be lost.", "gold"),
        }
        let status = format!(
            "{} of 3 files reviewed · {} review drafts",
            r.reviewed.iter().filter(|v| **v).count(),
            r.drafts.iter().filter(|d| d.kind == 0).count()
        );
        f.put(
            0,
            end,
            if self.message.is_empty() {
                &status
            } else {
                &self.message
            },
            "gold",
        );
        let mut x = 0;
        for (k, s) in self.actions() {
            let key = if k == "ShiftDown" && self.key(k) == k {
                "Shift+↑/↓".into()
            } else {
                self.key(k)
            };
            let hint = format!(" {key} {s} ");
            let n = hint.chars().count();
            if x + n > w {
                break;
            }
            f.put(x, end + 1, &hint, "sel");
            f.hit(x, end + 1, n, k);
            x += n + 1
        }
        f.put(
            0,
            end + 2,
            match self.mode {
                Edit => " ^P Commands   Enter New line",
                Preview => " ^P Commands   M Summary   ^Y Confirm",
                _ => " ^P Commands / help   ↑↓ Move   ^C Quit",
            },
            "blue",
        );
        f.hit(0, end + 2, 13, "Palette");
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
            for y in end..h {
                f.put(0, y, &" ".repeat(w), "0")
            }
            let scope = format!(" Tab: {} ", find.scope.label());
            f.put(0, end, &scope, "sel");
            f.hit(0, end, scope.len(), "Tab");
            f.put(scope.len() + 1, end, &label, "gold");
            let tail = find
                .query
                .chars()
                .skip(find.query.chars().count().saturating_sub(w - 9))
                .collect::<String>();
            f.put(0, end + 1, &format!(" Find: {tail}▏"), "bold");
            f.put(0, end + 2, " ↑ Prev  ↓ Next  Enter Go  Esc Cancel", "blue");
            for (x, len, key) in [
                (0, 8, "Up"),
                (8, 8, "Down"),
                (16, 10, "Enter"),
                (26, 11, "Esc"),
            ] {
                f.hit(x, end + 2, len, key)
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
            f.put(x, y, &format!("╭{edge}╮"), "blue");
            f.put(x + 2, y, " Commands ", "bold");
            for row in 1..=count + 3 {
                f.put(x, y + row, &format!("│{}│", " ".repeat(inner)), "blue")
            }
            let tail = query
                .chars()
                .skip(query.chars().count().saturating_sub(inner - 5))
                .collect::<String>();
            f.put(x + 2, y + 1, &format!("> {tail}▏"), "bold");
            f.put(x, y + 2, &format!("├{edge}┤"), "blue");
            let results = self.commands();
            if results.is_empty() {
                f.put(x + 2, y + 3, "No matching commands", "gold")
            }
            let start = (self.choice + 1).saturating_sub(count);
            for (i, (_, s)) in results.iter().enumerate().skip(start).take(count) {
                let row = y + 3 + i - start;
                let label = clip(
                    &format!(" {} {s}", if i == self.choice { "›" } else { " " }),
                    inner,
                );
                f.put(
                    x + 1,
                    row,
                    &format!("{label:inner$}"),
                    if i == self.choice { "sel" } else { "0" },
                );
                f.hit(x + 1, row, inner, &format!("pick{i}"))
            }
            f.put(
                x + 2,
                y + count + 3,
                "↑↓ Move  Enter Run  Esc Close",
                "gold",
            );
            f.put(x, y + count + 4, &format!("╰{edge}╯"), "blue")
        }
        f
    }
    fn input(&mut self, mut key: String, command: bool) -> bool {
        self.message.clear();
        if key == "Quit" {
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
        let r = &mut self.reviews[self.pr];
        let p = &mut r.pos;
        match self.mode {
            Setup => {
                if key == "Enter" {
                    self.mode = Inbox
                }
            }
            Inbox => {
                if let Some(n) = key.strip_prefix("pr") {
                    self.pr = n.parse().unwrap();
                    self.mode = if self.r().done { Receipt } else { Code };
                    return true;
                }
                match key.as_str() {
                    "Up" => self.pr = self.pr.saturating_sub(1),
                    "Down" => self.pr = (self.pr + 1).min(2),
                    "Enter" => self.mode = if r.done { Receipt } else { Code },
                    "i" => self.inspect = !self.inspect,
                    "q" => self.mode = Quit,
                    _ => {}
                }
            }
            Files | Code => {
                if let Some(n) = key.strip_prefix("file") {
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
                        "Right" | "Esc" | "Tab" => self.mode = Code,
                        _ => {}
                    }
                    return true;
                }
                let low = if visible(p, 0) { 0 } else { 5 };
                let high = source(p.file, self.pr).len() - 1;
                if let Some(n) = key.strip_prefix("line") {
                    p.line = n.parse().unwrap();
                    p.clear_selection();
                    return true;
                }
                if let Some(n) = key.strip_prefix("drag") {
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
                    "d" => r.details = !r.details,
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
                "Esc" => {
                    self.mode = Code;
                    let draft = r.pending.take().unwrap();
                    if !draft.text.is_empty() {
                        let action = ["Comment", "Private note", "Ask AI"][draft.kind];
                        self.message =
                            format!("Text kept · resume with {action} on this selection");
                        r.unfinished.push(draft);
                    }
                }
                "Tab" => {
                    let d = r.pending.as_mut().unwrap();
                    d.kind = (d.kind + 1) % 3
                }
                "Save" => {
                    let d = r.pending.as_ref().unwrap();
                    if d.text.trim().is_empty() {
                        self.message = "Enter feedback first".into()
                    } else if d.kind == 0 && !d.pos.inline() {
                        self.message = "No inline anchor · Ctrl+G to save as general comment".into()
                    } else {
                        r.save();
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
        let p = &r.pos;
        let w = f.w;
        let left = if w >= 100 && self.layout != 1 { 23 } else { 0 };
        let side = self.layout == 2 && w >= 110 && r.details && self.mode != Edit;
        let width = w - left - if side { 36 } else { 0 };
        if left > 0 {
            f.put(
                1,
                2,
                if self.mode == Files {
                    "CHANGES · Enter opens"
                } else {
                    "CHANGES"
                },
                "blue",
            );
            for (i, name) in FILES.iter().enumerate() {
                let mark = if i == 3 {
                    "·"
                } else if r.reviewed[i] {
                    "✓"
                } else {
                    "○"
                };
                f.put(
                    0,
                    4 + i,
                    &format!("{} {mark} {name}", if p.file == i { "›" } else { " " }),
                    if self.mode == Files && i == self.offset {
                        "sel"
                    } else if i == p.file {
                        "blue"
                    } else {
                        "0"
                    },
                );
                f.hit(0, 4 + i, left, &format!("file{i}"))
            }
            for y in 2..end {
                f.put(left - 1, y, "│", "dim")
            }
        }
        let mut stop = end;
        if self.mode != Edit && r.details {
            let x = if side { w - 35 } else { left };
            let n = if side { end - 2 } else { (end - 6).min(6) };
            if !side {
                stop = end - n
            }
            f.put(x, end - n, "Discussion · recovery.rs:10", "blue");
            for (i, line) in wrap(&format!("{THREAD}\n{ANSWER}"), w - x - 1)
                .iter()
                .take(n - 1)
                .enumerate()
            {
                f.put(x, end - n + 1 + i, line, "0")
            }
        }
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
            "blue",
        );
        let src = source(p.file, self.pr);
        let mut rows = vec![];
        let mut composer = None;
        let indent = if width >= 55 { 7 } else { 1 };
        let box_width = (width - indent - 1).min(88);
        for i in 0..src.len() {
            if !visible(p, i) {
                if let Some(&(_, end)) = GAPS.iter().find(|&&(start, _)| start == i) {
                    rows.push((i, "…", format!("{} unchanged lines · expand", end - i)))
                }
                continue;
            }
            if i == 8 && p.file == 0 {
                rows.push((i, "-", "        send_email(&user)?;".into()))
            }
            rows.push((
                i,
                if p.file < 3 && ((8..=10).contains(&i) || i >= 24) {
                    "+"
                } else {
                    " "
                },
                src[i].clone(),
            ));
            if self.mode == Edit && i == p.range().1 {
                let draft = r.pending.as_ref().unwrap();
                let lines = wrap(&format!("{}▏", draft.text), box_width - 4);
                let height = lines.len().clamp(2, (end - 6).min(7)) + 2;
                let start = rows.len();
                composer = Some((start, height, lines));
                rows.extend((0..height).map(|_| (i, "editor", String::new())));
            }
            if i == 9 && p.file == 0 {
                rows.push((i, "│", THREAD.into()))
            }
            for d in &r.drafts {
                if d.pos.file == p.file && d.pos.range().1 == i {
                    rows.push((
                        i,
                        "│",
                        format!(
                            "{}: {}",
                            ["You · Draft", "Private", "Question"][d.kind],
                            d.text.lines().next().unwrap_or("")
                        ),
                    ))
                }
            }
        }
        let cur = rows
            .iter()
            .position(|(i, m, _)| *i == p.line && (*m == "+" || *m == " "))
            .unwrap_or(0);
        let count = stop - 2;
        let focus = composer.as_ref().map_or(cur, |(start, _, _)| start - 1);
        let mut top = focus
            .saturating_sub(count / 2)
            .min(rows.len().saturating_sub(count));
        if let Some((start, height, lines)) = composer {
            top = top.max((start + height).saturating_sub(count));
            let x = left + indent;
            let y = 2 + start - top;
            let d = r.pending.as_ref().unwrap();
            let ink = if d.kind == 1 { "gold" } else { "red" };
            let title = match d.kind {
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
            let edge = "─".repeat(box_width - 2);
            f.put(x, y, &format!("╭{edge}╮"), ink);
            f.put(
                x + 2,
                y,
                &clip(&format!(" {title} · {target} "), box_width - 4),
                ink,
            );
            for n in 1..height - 1 {
                f.put(x, y + n, "│", ink);
                f.put(x + box_width - 1, y + n, "│", ink);
                if let Some(line) = lines.get(lines.len().saturating_sub(height - 2) + n - 1) {
                    f.put(x + 2, y + n, line, "0");
                }
            }
            let bottom = y + height - 1;
            f.put(x, bottom, &format!("╰{edge}╯"), ink);
            let general = d.kind == 0 && !p.inline();
            let action = if general {
                " ^G Save general "
            } else {
                " ^S Save "
            };
            f.put(x + 2, bottom, action, ink);
            f.hit(
                x + 2,
                bottom,
                action.len(),
                if general { "General" } else { "Save" },
            );
            if box_width >= 44 {
                f.put(x + 22, bottom, " Tab Destination ", ink);
                f.hit(x + 22, bottom, 17, "Tab");
            }
        }
        for (j, (i, m, s)) in rows.iter().enumerate().skip(top).take(count) {
            if *m == "editor" {
                continue;
            }
            let y = 2 + j - top;
            let (a, b) = p.range();
            let code_row = matches!(*m, "+" | " ");
            let active = j == cur && self.mode != Files;
            let flag = if active {
                "›"
            } else if code_row && *i >= a && *i <= b {
                "┃"
            } else {
                " "
            };
            let number = if matches!(*m, "│" | "…") {
                "     ".into()
            } else {
                format!("{:>5}", i + 1)
            };
            let line = format!("{flag}{number} {m} {s}");
            let style = match *m {
                "+" if active => "cursor-add",
                _ if active => "cursor",
                "+" => "add",
                "-" => "del",
                "│" if s.starts_with("You") => "red",
                "│" => "gold",
                _ => "0",
            };
            f.put(left, y, &clip(&format!("{line:width$}"), width), style);
            if code_row && !active {
                let indent = s.len() - s.trim_start().len();
                let word = s.trim().split_whitespace().next().unwrap_or("");
                if ["let", "pub", "fn", "impl", "use", "return", "if", "for"].contains(&word)
                    && 9 + indent + word.len() < width
                {
                    f.put(
                        left + 9 + indent,
                        y,
                        word,
                        if *m == "+" { "1;36;48;5;22" } else { "blue" },
                    )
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
            if self.mode == Code {
                f.hit(
                    left,
                    y,
                    width,
                    &if *m == "│" {
                        "d".into()
                    } else if *m == "…" {
                        if *i == 0 {
                            "gap0".into()
                        } else {
                            "gap1".into()
                        }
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
        mode: if flag("--setup") { Setup } else { Inbox },
        pr: 0,
        reviews: std::array::from_fn(|i| Review {
            pos: Pos {
                file: i,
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
    let mut last = Instant::now();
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
                if !app.input(k, cmd) {
                    return;
                }
                dirty = true
            }
        }
        if last.elapsed().as_millis() > 500 {
            let next = size();
            dirty |= next != dims;
            dims = next;
            last = Instant::now()
        }
    }
}
