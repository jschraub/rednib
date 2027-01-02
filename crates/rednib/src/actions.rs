use crate::controls::{Binding, Command, Controls};
use rednib_app::App;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Scope {
    Inbox,
    Review,
    Feedback,
    Discussion,
    Submission,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Input {
    Run,
    Value(&'static str),
    Pair(&'static str, &'static str),
    Confirm(&'static str),
    Retry,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Task {
    scope: Scope,
    pub label: &'static str,
    pub(crate) action: &'static str,
    input: Input,
}
#[test]
fn positions_need_a_gitlab_review() {
    let task = Task {
        scope: Scope::Feedback,
        label: "Preview GitLab positions",
        action: "positions",
        input: Input::Run,
    };
    let mut app = App::load(&rednib_infra::Demo);
    let _ = app.dispatch(rednib_core::Action::Open);
    let mut c = Controls::default();
    assert_eq!(task.disabled(&app, &c), Some("Open a GitLab merge request"));
    c.gitlab = true;
    assert_eq!(task.disabled(&app, &c), None);
    assert!(task.description().contains("paths"));
    let mut data = rednib_core::discussion::Discussion::default();
    for action in [
        "resolve",
        "reopen",
        "reply-resolve",
        "withdraw",
        "revise",
        "delete",
    ] {
        assert!(!Task { action, ..task }.supported(&data));
    }
    data.threads.push(rednib_core::discussion::Thread {
        viewer_can_resolve: true,
        viewer_can_reply: true,
        messages: vec![rednib_core::discussion::Message {
            viewer_can_delete: true,
            viewer_can_update: true,
            ..Default::default()
        }],
        ..Default::default()
    });
    data.reviews.push(Default::default());
    for action in [
        "resolve",
        "reply-resolve",
        "withdraw",
        "revise",
        "delete",
        "positions",
    ] {
        assert!(Task { action, ..task }.supported(&data));
    }
    data.threads[0].viewer_can_unresolve = true;
    assert!(
        Task {
            action: "reopen",
            ..task
        }
        .supported(&data)
    );
    assert!(
        Task {
            action: "changes",
            ..task
        }
        .disabled(&app, &c)
        .unwrap()
        .contains("Comment only")
    );
}

impl Task {
    pub fn supported(self, d: &rednib_core::discussion::Discussion) -> bool {
        let mut messages = d
            .general
            .iter()
            .chain(d.threads.iter().flat_map(|t| &t.messages));
        match self.action {
            "resolve" | "reply-resolve" => d.threads.iter().any(|t| {
                !t.is_outdated
                    && t.viewer_can_resolve
                    && (self.action == "resolve" || t.viewer_can_reply)
            }),
            "reopen" => d
                .threads
                .iter()
                .any(|t| !t.is_outdated && t.viewer_can_unresolve),
            "withdraw" => !d.reviews.is_empty(),
            "revise" => messages.any(|m| m.viewer_can_update),
            "delete" => messages.any(|m| m.viewer_can_delete),
            _ => true,
        }
    }
    pub fn description(self) -> &'static str {
        match self.action {
            "connect" => "Use an existing GitHub sign-in.",
            "since completed" => {
                "Compare the last completed local round with this pinned GitHub head."
            }
            "stack-note" => {
                "Keep feedback privately in the original review. Choose a member and use Place stack note."
            }
            "stack-place" => {
                "Copy a private stack note into a new draft on this member at the selected line."
            }
            "mark" => "Add or remove this row from the bulk selection.",
            "pin" => "Keep marked pull requests at the top of the priority list.",
            "unpin" => "Return marked pull requests to their normal priority.",
            "seen" => "Clear the new activity indicator without marking a review complete.",
            "follow" => "Keep this pull request in the local inbox.",
            "unfollow" => "Stop tracking this pull request manually.",
            "snooze" => "Hide selected items for a number of minutes.",
            "commit" if self.scope == Scope::Inbox => "Hide until a new commit arrives.",
            "ready" => "Hide the draft until it is ready for review.",
            "passing" => "Hide until the required checks pass.",
            "request" => "Hide until another direct review request.",
            "update" if self.scope == Scope::Inbox => "Hide until the pull request changes.",
            "dismiss" => "Hide the selection until you restore it.",
            "restore" => "Return selected items to the inbox.",
            "hidden" => "Switch between visible and hidden pull requests.",
            "inbox" => "Return to your review queue.",
            "mine" => "Show changes you authored.",
            "history" => "Browse closed and merged changes.",
            "filter" if self.input == Input::Run => "Show the entire current view.",
            "filter" => "Narrow the current view by text or filters.",
            "save" if self.scope == Scope::Inbox => {
                "Name and save the current filters and sorting."
            }
            "view" => "Load a named set of filters and sorting options.",
            "columns" => "Switch between compact and detailed rows.",
            "group" if self.scope == Scope::Inbox => {
                "Keep pull requests from the same repository together."
            }
            "approve" | "comment-only" | "changes" => {
                "Set the verdict in the preview without publishing."
            }
            "summary" => "Change the public text at the top of the review.",
            "exclude" => "Leave this draft out of the submission.",
            "positions" => {
                "Inspect GitLab paths, version, line ranges and rendered suggestions locally."
            }
            "include" => "Add an eligible draft back to the submission.",
            "reply" => "Write a local reply to the selected conversation.",
            "thread" => "Jump to the selected discussion in the pinned diff.",
            "conversation-details" => "Inspect exact dates, links and message identifiers.",
            "receipts" => "Inspect confirmed and interrupted actions.",
            "check-publication" => {
                "Read current host discussions and verify receipts without sending feedback."
            }
            "pending" => "Check for private drafts already staged on the host.",
            "retry" => "Review duplicate risk before allowing another attempt.",
            "edit" => "Open a saved annotation in the editor.",
            "post" | "reply-now" | "reply-resolve" | "resolve" | "reopen" | "revise" | "delete"
            | "withdraw" => "Preview the selected action before confirming it.",
            _ => match self.input {
                Input::Confirm(warning) => warning,
                Input::Value(hint) => hint,
                Input::Pair(first, _) => first,
                _ if self.action.starts_with("sort ") => {
                    "Change the order of the current inbox view."
                }
                _ if self.action.starts_with("after ") => {
                    "Set what happens after successful submission."
                }
                _ if self.scope == Scope::Submission => {
                    "Update the review preview without publishing."
                }
                _ => "Apply to the current review.",
            },
        }
    }
    pub fn disabled(self, app: &App, c: &Controls) -> Option<&'static str> {
        let board = c.board.visible;
        match self.scope {
            _ if self.action == "changes" && c.gitlab => {
                Some("Formal change requests unavailable / choose Comment only explicitly")
            }
            _ if self.action == "positions" && !c.gitlab => Some("Open a GitLab merge request"),
            _ if self.action == "since completed"
                && (c.gitlab
                    || c.explorer
                        .access
                        .as_ref()
                        .is_none_or(|a| a.archive.is_some())) =>
            {
                Some("Open a connected GitHub review")
            }
            Scope::Inbox if app.state.review.is_some() => Some("Return to the inbox"),
            Scope::Inbox if self.action != "connect" && !c.connected_inbox => {
                Some("Connect a GitHub account")
            }
            Scope::Inbox
                if c.inbox_label == "Linked pull request"
                    && matches!(self.action, "follow" | "unfollow") =>
            {
                None
            }
            Scope::Inbox
                if self.action != "connect"
                    && matches!(c.inbox_label, "Repositories" | "Linked pull request") =>
            {
                Some("Open a repository inbox")
            }
            Scope::Inbox => None,
            _ if app.state.review.is_none() || app.showing_details() => Some("Open a diff first"),
            _ if self.action == "stack-note" && !c.explorer.can_identify() => {
                Some("Open a current combined stack diff first")
            }
            _ if self.action == "stack-place"
                && (c.explorer.preview.is_some()
                    || c.explorer.stack_changed
                    || crate::controls::membership(app).is_none()) =>
            {
                Some("Select a line in a current stack member")
            }
            Scope::Discussion
                if matches!(self.action, "thread" | "reply" | "conversation-details")
                    && c.board.current().is_none() =>
            {
                Some("Select a discussion first")
            }
            Scope::Discussion if c.board.data.is_none() => Some("Open review discussions"),
            Scope::Submission
                if c.findings.demo
                    && c.local.active.is_some()
                    && matches!(
                        self.action,
                        "approve"
                            | "changes"
                            | "comment-only"
                            | "template review"
                            | "template changes"
                            | "summary"
                    ) =>
            {
                None
            }
            Scope::Submission if !board || !c.board.preview => Some("Open Submit review first"),
            _ => None,
        }
    }

    pub fn available_on_board(self) -> bool {
        matches!(
            self.scope,
            Scope::Discussion | Scope::Submission | Scope::Feedback
        )
    }
    pub fn category(self) -> &'static str {
        match self.scope {
            Scope::Inbox
                if self.action.starts_with("sort ")
                    || matches!(
                        self.action,
                        "filter"
                            | "view"
                            | "save"
                            | "group"
                            | "columns"
                            | "history"
                            | "mine"
                            | "hidden"
                            | "inbox"
                    ) =>
            {
                "Views"
            }
            Scope::Inbox => "Inbox",
            Scope::Submission => "Submission",
            Scope::Discussion => "Discussions",
            Scope::Feedback if matches!(self.action, "pending" | "unresolved") => "Discussions",
            Scope::Feedback
                if matches!(
                    self.action,
                    "receipts" | "retry" | "post" | "reply-now" | "reply-resolve"
                ) =>
            {
                "Submission"
            }
            Scope::Feedback => "Annotations",
            Scope::Review => match self.action.split_whitespace().next().unwrap_or_default() {
                "worktree" | "repo" | "offline" | "storage" => "Repository",
                "comment" | "note" | "instruction" | "covered" | "draft" | "copy" | "convert"
                | "relocate" => "Annotations",
                "files" | "directory" | "group" | "context" | "fold" | "continuous" | "words"
                | "renames" | "whitespace" | "trailing" | "blank" | "remember" => "Diff",
                _ => "Review",
            },
        }
    }

    pub fn start(self, c: &mut Controls) {
        if self.input == Input::Run {
            c.submitted = Some(self.action.into());
        } else {
            c.argument = Some(Argument {
                task: self,
                first: None,
            });
            c.prompt = Some(String::new());
        }
    }
}

pub struct Argument {
    pub task: Task,
    first: Option<String>,
}

impl Argument {
    pub fn search(command: Command) -> Self {
        let (action, label) = match command {
            Command::Find => ("find", "Find in file"),
            Command::FindChange => ("change", "Find in change"),
            Command::FindRepo => ("search", "Find in repository"),
            _ => unreachable!(),
        };
        Self {
            task: Task {
                scope: Scope::Review,
                label,
                action,
                input: Input::Value("Search text  [Tab] Change scope"),
            },
            first: None,
        }
    }
    pub fn cycle_search(&mut self) {
        let next = match self.task.action {
            "find" => Command::FindChange,
            "change" => Command::FindRepo,
            "search" => Command::Find,
            _ => return,
        };
        *self = Self::search(next);
    }
    pub fn confirming(&self) -> bool {
        matches!(self.task.input, Input::Confirm(_))
            || (self.task.input == Input::Retry && self.first.is_some())
    }
    pub fn hint(&self) -> &'static str {
        match self.task.input {
            Input::Value(label) => label,
            Input::Pair(first, second) => {
                if self.first.is_some() {
                    second
                } else {
                    first
                }
            }
            Input::Confirm(warning) => warning,
            Input::Retry if self.first.is_some() => {
                "Retrying may duplicate published feedback. Enable retry?"
            }
            Input::Retry => "Receipt number",
            Input::Run => unreachable!(),
        }
    }

    pub fn accept(&mut self, value: &str) -> Option<String> {
        let action = self.task.action;
        if self.confirming() {
            return value
                .eq_ignore_ascii_case("yes")
                .then(|| match self.first.as_ref() {
                    Some(n) => format!("retry {n} --risk-duplicate"),
                    None => action.to_owned(),
                });
        }
        if self.task.input == Input::Retry {
            self.first = value.parse::<usize>().ok().map(|n| n.to_string());
            return None;
        }
        if value.trim().is_empty() {
            return None;
        }
        if let Input::Pair(..) = self.task.input {
            if let Some(first) = &self.first {
                return Some(format!("{action} {first} {value}"));
            }
            if !value.contains(char::is_whitespace) {
                self.first = Some(value.into());
            }
            return None;
        }
        Some(format!("{action} {value}"))
    }
}

pub fn register(entries: &mut Vec<Binding>) {
    use Input::*;
    use Scope::*;
    let item = Value("Item number");
    let thread = Value("Thread number");
    let checkout = Value("Worktree ID");
    let reference = "Comment reference: g1 for general, r1 for review, 1.2 for thread message";
    let destination = Pair("Item number", "Destination: comment, note or instruction");
    let mut add = |scope, label, action, input| {
        entries.push(Binding {
            command: Command::Task(Task {
                scope,
                label,
                action,
                input,
            }),
            label,
            aliases: action,
            keys: Vec::new(),
        });
    };
    add(Review, "Save private stack note", "stack-note", Run);
    add(
        Review,
        "Place stack note",
        "stack-place",
        Pair("Source local review ID", "Stack note item number"),
    );
    add(
        Inbox,
        "Connect GitHub account",
        "connect",
        Value("GitHub login"),
    );
    add(Inbox, "Mark for bulk actions", "mark", Run);
    add(Inbox, "Pin selection", "pin", Run);
    add(Inbox, "Unpin selection", "unpin", Run);
    add(Inbox, "Mark as seen", "seen", Run);
    add(Inbox, "Follow pull request", "follow", Run);
    add(Inbox, "Unfollow pull request", "unfollow", Run);
    add(Inbox, "Snooze", "snooze", Value("Minutes"));
    add(Inbox, "Snooze until next commit", "commit", Run);
    add(Inbox, "Snooze until ready", "ready", Run);
    add(Inbox, "Snooze until checks pass", "passing", Run);
    add(Inbox, "Snooze until requested", "request", Run);
    add(Inbox, "Snooze until next update", "update", Run);
    add(Inbox, "Dismiss from inbox", "dismiss", Run);
    add(Inbox, "Restore hidden item", "restore", Run);
    add(Inbox, "Toggle hidden items", "hidden", Run);
    add(Inbox, "Show inbox", "inbox", Run);
    add(Inbox, "My changes", "mine", Run);
    add(Inbox, "Review history", "history", Run);
    add(
        Inbox,
        "Filter inbox",
        "filter",
        Value("Search text or filter, e.g. author:ren"),
    );
    add(Inbox, "Clear inbox filter", "filter", Run);
    add(Inbox, "Save current view", "save", Value("View name"));
    add(Inbox, "Open saved view", "browse-views", Run);
    add(Inbox, "Group by repository", "group", Run);
    add(Inbox, "Toggle compact columns", "columns", Run);
    add(Inbox, "Sort by priority", "sort priority", Run);
    add(Inbox, "Sort by repository", "sort repo", Run);
    add(Inbox, "Sort by author", "sort author", Run);
    add(Inbox, "Sort by age", "sort age", Run);
    add(Inbox, "Sort by size", "sort size", Run);
    add(Inbox, "Sort by recent activity", "sort recent", Run);

    add(Review, "Jump to file or revision", "destinations", Run);
    add(Review, "Filter files", "files", Value("Part of the path"));
    add(Review, "Clear file filter", "files", Run);
    add(Review, "Toggle directory", "directory", Run);
    add(Review, "Group files", "group", Run);
    add(Review, "Set context lines", "context", Value("Line count"));
    add(Review, "Fold unchanged lines", "fold unchanged", Run);
    add(Review, "Fold function", "fold function", Run);
    add(Review, "Toggle continuous diff", "continuous", Run);
    add(Review, "Toggle word highlights", "words", Run);
    add(Review, "Toggle rename detection", "renames", Run);
    add(Review, "Toggle whitespace changes", "whitespace", Run);
    add(Review, "Toggle trailing spaces", "trailing", Run);
    add(Review, "Toggle blank lines", "blank", Run);
    add(Review, "Remember diff settings", "remember", Run);
    add(Review, "Changes since review start", "since start", Run);
    add(
        Review,
        "Changes since last completed review",
        "since completed",
        Run,
    );
    add(Review, "Inspect commit", "commit", Value("Full commit ID"));
    add(
        Review,
        "Compare revisions",
        "compare",
        Pair("Base commit ID", "Head commit ID"),
    );
    add(Review, "Preview latest revision", "latest", Run);
    add(Review, "Preview prior revision", "prior", Run);
    add(Review, "Update review revision", "update", Run);
    add(
        Review,
        "Retarget review",
        "update --retarget",
        Confirm("Change the review target?"),
    );
    add(Review, "Save local review", "save", Run);
    add(Review, "Draft file comment", "comment file", Run);
    add(Review, "Draft hunk comment", "comment hunk", Run);
    add(Review, "Private file note", "note file", Run);
    add(Review, "Private hunk note", "note hunk", Run);
    add(Review, "Private review note", "note change", Run);
    add(Review, "Save file instruction", "instruction file", Run);
    add(Review, "Save hunk instruction", "instruction hunk", Run);
    add(Review, "Save review instruction", "instruction change", Run);
    add(Review, "Annotations at selection", "covered", Run);
    add(
        Review,
        "Preview storage cleanup",
        "storage clean --dry-run",
        Run,
    );
    add(
        Review,
        "Save offline history",
        "offline save history --confirm",
        Confirm("Include local revision history in this snapshot?"),
    );
    add(Review, "Go to review tab", "tab", Value("Review ID"));
    add(Review, "Filter review tabs", "tabs", Value("Search text"));
    add(
        Review,
        "Resume draft by number",
        "draft",
        Value("Draft number"),
    );
    add(Review, "Copy annotation", "copy", destination);
    add(Review, "Convert annotation", "convert", destination);
    add(Review, "Relocate item here", "relocate", item);
    add(
        Review,
        "Complete local review",
        "complete --confirm",
        Confirm("Finish locally without publishing?"),
    );
    add(
        Review,
        "Discard local review",
        "discard --confirm",
        Confirm("Discard this review? Recoverable for 30 days."),
    );
    add(Review, "Discover local clones", "repo discover", Run);
    add(Review, "Fetch repository", "repo fetch", Run);
    add(
        Review,
        "Confirm repository download",
        "repo fetch --confirm",
        Confirm("Download repository data of unknown size?"),
    );
    add(Review, "Repair repository cache", "repo repair", Run);
    add(
        Review,
        "Rebuild repository cache",
        "repo rebuild --confirm",
        Confirm("Rebuild with a download of unknown size?"),
    );
    add(Review, "Create worktree", "worktree create", Run);
    add(Review, "Inspect worktree", "worktree inspect", checkout);
    add(Review, "Keep worktree", "worktree keep", checkout);
    add(
        Review,
        "Expand sparse worktree",
        "worktree expand",
        Pair("Worktree ID", "Directory path"),
    );
    add(
        Review,
        "Clean inactive worktrees",
        "worktree clean",
        Confirm("Remove eligible inactive worktrees?"),
    );
    add(
        Review,
        "Create sparse worktree",
        "worktree create",
        Value("Directory path"),
    );
    add(
        Review,
        "Open worktree in editor",
        "worktree editor",
        checkout,
    );
    add(
        Review,
        "Open worktree terminal",
        "worktree terminal",
        checkout,
    );
    add(Review, "Release worktree", "worktree release", checkout);
    add(Review, "Remove clean worktree", "worktree remove", checkout);
    add(Review, "Choose offline content", "offline choices", Run);
    add(Review, "Save offline snapshot", "offline save", Run);
    add(
        Review,
        "Save changed files offline",
        "offline save changed --confirm",
        Confirm("Download changed files at both pinned revisions?"),
    );
    add(
        Review,
        "Save offline discussions",
        "offline save threads",
        Confirm("Download discussions for this revision?"),
    );
    add(
        Review,
        "Save offline source",
        "offline save changed before after threads --confirm",
        Confirm("Download changed source, trees and discussions?"),
    );

    add(Feedback, "Edit item", "edit", item);
    add(Feedback, "Preview GitLab positions", "positions", Run);
    add(Feedback, "Discard item", "discard-item", item);
    add(Feedback, "Mark item addressed", "addressed", item);
    add(Feedback, "Convert to general comment", "general", item);
    add(Feedback, "Unresolved discussions", "unresolved", Run);
    add(Feedback, "Pending review drafts", "pending", Run);
    add(Feedback, "Publication receipts", "receipts", Run);
    add(
        Feedback,
        "Check publication status",
        "check-publication",
        Run,
    );
    add(Feedback, "Enable retry after verification", "retry", Retry);
    add(
        Discussion,
        "Import pending draft",
        "import",
        Value("Pending item number"),
    );
    add(Discussion, "Reply to thread", "reply", Run);
    add(Discussion, "Go to thread in diff", "thread", Run);
    add(
        Discussion,
        "Discussion details",
        "conversation-details",
        Run,
    );
    add(Feedback, "Post item now", "post", item);
    add(Feedback, "Reply now", "reply-now", item);
    add(Feedback, "Reply and resolve", "reply-resolve", item);
    add(Discussion, "Resolve thread", "resolve", thread);
    add(Discussion, "Reopen thread", "reopen", thread);
    add(
        Discussion,
        "Revise published feedback",
        "revise",
        Pair(reference, "Replacement text"),
    );
    add(
        Discussion,
        "Delete published comment",
        "delete",
        Value(reference),
    );
    add(
        Discussion,
        "Withdraw approval",
        "withdraw",
        Pair("Review reference, e.g. r1", "Reason"),
    );
    add(Submission, "Approve", "approve", Run);
    add(Submission, "Comment only", "comment-only", Run);
    add(Submission, "Request changes", "changes", Run);
    add(
        Submission,
        "Edit summary",
        "summary",
        Value("Review summary"),
    );
    add(Submission, "Clear summary", "summary", Run);
    add(Submission, "Use review template", "template review", Run);
    add(Submission, "Use changes template", "template changes", Run);
    add(Submission, "Exclude item", "exclude", item);
    add(Submission, "Include item", "include", item);
    add(Submission, "Use code block fallback", "fallback", item);
    add(Submission, "Mark blocking concern", "block", item);
    add(Submission, "Remove blocking flag", "unblock", item);
    add(
        Submission,
        "Acknowledge blocking concerns",
        "acknowledge",
        Run,
    );
    add(
        Submission,
        "After review: return to inbox",
        "after inbox",
        Run,
    );
    add(Submission, "After review: stay here", "after stay", Run);
    add(
        Submission,
        "After review: advance to next",
        "after next",
        Run,
    );
    add(Submission, "After review: open GitHub", "after host", Run);
    add(
        Submission,
        "After review: wait for response",
        "after waiting",
        Run,
    );
    add(
        Submission,
        "After review: mark reviewed",
        "after reviewed",
        Run,
    );
}
