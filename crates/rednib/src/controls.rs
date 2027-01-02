use crate::findings::QueueAction;
use crate::keys::Keymap;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use rednib_app::App;
use rednib_core::{Action, Pane};
use rednib_infra::settings;
use std::ops::ControlFlow;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Task(crate::actions::Task),
    Modal(KeyEvent),
    Explore(&'static str),
    Details,
    Setup,
    Context,
    Questions,
    Feedback,
    Summary,
    Readiness,
    StartAgent,
    StackAgent,
    AgentQueue(QueueAction),
    Findings,
    Overview,
    LeftPane,
    Find,
    FindChange,
    FindRepo,
    Next,
    Previous,
    Fold,
    Split,
    Review(Action),
    Palette,
    Help,
    Reload,
    Inspect,
    Queue,
    TogglePin,
    SearchRepositories,
    ToggleOwner,
    ScrollPreview(i16),
    ScrollCode(i16),
    MarkReview,
    ClearReviews,
    RemoveRecent,
    Startup,
    Skills,
    Stack,
    PinStack,
    StackOverview,
    StackSubmission,
    StackDiff,
    StackOrigin,
    Integration,
    ContinueStack,
    StackStep(bool),
    AnalyzeSkills,
    AnnotationHints,
    Monitored,
    Refresh,
    Mouse,
    Footer,
    Icons,
    DiffSigns,
    Zoom,
    Collapse,
    Grow,
    Shrink,
    Theme,
    Reset,
}

pub struct Binding {
    pub command: Command,
    pub label: &'static str,
    pub aliases: &'static str,
    pub keys: Vec<String>,
}

impl Binding {
    pub fn display_label(&self, c: &Controls) -> &'static str {
        match self.command {
            Command::Explore("instruction") => "Ask AI",
            Command::TogglePin if c.inbox_label == "Repositories" => {
                if c.selected_pin == Some(true) {
                    "Unpin repository"
                } else {
                    "Pin repository"
                }
            }
            Command::Footer if c.prefs.footer => "Hide footer",
            Command::Footer => "Show footer",
            Command::Icons if c.prefs.show_icons() => "Hide icons",
            Command::Icons => "Show icons",
            Command::DiffSigns if c.prefs.diff_signs => "Hide diff signs",
            Command::DiffSigns => "Show diff signs",
            _ => self.label,
        }
    }
    pub fn category(&self) -> &'static str {
        use Command::*;
        match self.command {
            Task(t) => t.category(),
            Modal(_) => "Editing",
            Monitored
            | RemoveRecent
            | SearchRepositories
            | ToggleOwner
            | ScrollPreview(_)
            | MarkReview
            | ClearReviews
            | TogglePin
            | PinStack
            | StackOverview
            | StackSubmission
            | StackDiff
            | ContinueStack
            | Refresh
            | Review(Action::TogglePreview) => "Inbox",
            Questions | Feedback | Summary | Skills | AnalyzeSkills | Stack | StackStep(_) => {
                "Review"
            }
            Find | FindChange | FindRepo | Next | Previous => "Search",
            Fold | Split | DiffSigns | AnnotationHints | StackOrigin | Integration => "Diff",
            Explore("threads") => "Discussions",
            ScrollCode(_) => "Diff",
            Explore("submit" | "mark all and submit") => "Submission",
            Explore(
                "comment" | "comment change" | "note" | "instruction" | "suggest" | "items"
                | "draft",
            ) => "Annotations",
            Explore(
                "repo status" | "repo verify" | "worktree list" | "offline" | "storage status"
                | "tree before" | "tree after",
            ) => "Repository",
            Explore(
                "context" | "function" | "expand all" | "reveal all" | "wrap" | "inspect" | "link"
                | "reading" | "full before" | "full after",
            ) => "Diff",
            Explore(_) | Details | Setup | Context | Readiness | StartAgent | StackAgent
            | Findings | Overview | AgentQueue(_) => "Review",
            Startup | Review(Action::Quit) | Palette | Help | Reload | Inspect | Queue | Mouse => {
                "General"
            }
            Review(_) | LeftPane => "Navigation",
            Footer | Icons | Zoom | Collapse | Grow | Shrink | Theme | Reset => "Layout",
        }
    }
    pub fn description(&self) -> &'static str {
        use Command::*;
        match self.command {
            Task(task) => task.description(),
            Startup => "Choose what opens when you launch RedNib in this workspace.",
            Skills => "Search, edit and decide which personal review guidance to keep.",
            Stack => "Expand or collapse the selected inbox stack or the navigator above Files.",
            PinStack => "Keep this stack at the top of the inbox. Member pins stay independent.",
            StackStep(_) => "Move one position in the stack. Leave review tabs unchanged.",
            StackOverview => "Inspect stack order, dependencies and saved review progress.",
            StackSubmission => {
                "Inspect saved decisions across the stack. Only the open member can be confirmed."
            }
            StackDiff => "Read the combined changes from the stack base to its tip.",
            Integration => {
                "Inspect or run one OpenCode review of the combined patch across all members."
            }
            StackOrigin => {
                "Compare this file with each pinned stack member to identify its changed lines."
            }
            ContinueStack => {
                "Open the first visible member without a completed review at its current revision."
            }
            AnalyzeSkills => {
                "Select your feedback, notes and questions to suggest a repository rule."
            }
            AnnotationHints => "Choose how many preview lines appear below annotated code.",
            Monitored => "Open the combined inbox for monitored repositories and followed changes.",
            Find => "Search the current file.",
            FindChange => "Search across changed files.",
            FindRepo => "Search the cached repository at the pinned revision.",
            Next => "Jump to the next search result.",
            Previous => "Jump to the previous search result.",
            Split => "Switch between unified and side-by-side diffs.",
            Fold => "Hide or reveal the current hunk.",
            LeftPane => "Move focus to the pane on the left.",
            Details => "Inspect the change description, revisions and diff coverage.",
            Context => "Inspect and select material for one Managed investigation.",
            Questions => {
                "Browse saved questions and answers. Review guidance lives in Review setup."
            }
            Summary => {
                "Inspect selected comments. Generate uses the configured writer or a simulation in demo."
            }
            Feedback => {
                "Compare earlier evidence and record a local follow-up without starting an agent."
            }
            Readiness => "Check the selected agent without sending code.",
            StartAgent => "Inspect the selected context before starting a review.",
            StackAgent => "Review each member with the other members’ eligible patches as context.",
            Findings => "Inspect findings as they arrive, including evidence and coverage.",
            AgentQueue(action) => match action {
                QueueAction::Discard => "Remove interrupted results without restarting inference.",
                QueueAction::Pause => "Finish active reviews and hold waiting reviews.",
                QueueAction::Resume => "Recheck waiting reviews and fill available slots.",
                QueueAction::First | QueueAction::Last => {
                    "Change the highlighted PR's position in the waiting queue."
                }
                QueueAction::Cancel => "Stop the highlighted review. Keep partial results.",
                QueueAction::CancelAll => "Stop all agent reviews. Keep partial results.",
            },
            Overview => "See agent activity, patch coverage, omissions and outstanding findings.",
            Setup => "Preview criteria and edit the private brief without starting an agent.",
            Review(Action::Open) => "Open the selected item.",
            Review(Action::TogglePreview) => "Show or hide details for the selected pull request.",
            Review(Action::Back) => "Return to the previous view.",
            Review(Action::Up) => "Select the previous row.",
            Review(Action::Down) => "Select the next row.",
            Review(Action::Left) => "Focus the file list.",
            Review(Action::Right) => "Focus the diff.",
            Review(Action::Quit) => "Close RedNib and restore the terminal.",
            Palette => "Search available actions by name or shortcut.",
            Help => "Look up keyboard shortcuts for this view.",
            Reload => "Read configuration and keyboard bindings again.",
            Inspect => "Inspect the active settings and where they came from.",
            Queue => "Enter a command directly.",
            TogglePin => "Pin or unpin the highlighted repository or pull request.",
            SearchRepositories => "Filter by owner or repository name. Esc clears the filter.",
            ToggleOwner => "Collapse or expand this group. Remember the choice across sessions.",
            ScrollPreview(_) => {
                "Scroll the preview one line without changing the selected proposal."
            }
            ScrollCode(_) => "Scroll horizontally by eight columns without moving the cursor.",
            MarkReview => {
                "Select or deselect the highlighted pull request for an agent review batch."
            }
            ClearReviews => "Clear the selected pull requests without starting a review.",
            RemoveRecent => {
                "Return this repository to its owner group. Opening it again restores the entry."
            }
            Refresh => "Check GitHub for updates.",
            Mouse => "Switch between app controls and terminal text selection.",
            Footer => "Show or hide keyboard hints.",
            Icons => "Switch between icons and text for pins and the header.",
            DiffSigns => "Toggle +/- beside line numbers. Monochrome always shows signs.",
            Zoom => "Expand the focused pane or restore the previous layout.",
            Collapse => "Hide or restore the secondary pane.",
            Grow => "Increase the primary pane width.",
            Shrink => "Decrease the primary pane width.",
            Theme => "Cycle through terminal color themes.",
            Reset => "Restore default pane sizes and visibility.",
            Explore("submit") => "Preview feedback and choose a verdict before publishing.",
            Explore("threads") => "Read comments, replies and review summaries from the host.",
            Explore("comment") => "Draft public feedback locally on the selected lines.",
            Explore("note") => "Keep a private note on the selected lines.",
            Explore("instruction") => {
                "Ask AI about selected code. Save locally or press F4 in an assisted review."
            }
            Explore("suggest") => "Edit a proposed replacement for the selected code.",
            Explore("full before" | "full after") => {
                "Read the entire file at the selected revision."
            }
            Explore("tree before" | "tree after") => "Browse all files at the pinned revision.",
            Explore("context") => "Show source lines around the selection.",
            Explore("function") => "Expand the surrounding function when available.",
            Explore("forward") => "Return to the next saved source position.",
            Explore("revisions") => "Check whether the target or head changed on GitHub.",
            Explore("delta") => "Inspect changes since the pinned revision.",
            Explore("items") => "Browse drafts, private notes and saved questions.",
            Explore("takeover") => "Transfer editing rights from another terminal.",
            Explore("mark all and submit") => {
                "Mark files reviewed and open the submission preview."
            }
            Explore("review file") => "Record local progress for the current file.",
            Explore("review hunk") => "Record local progress for the current hunk.",
            Explore("review next") => "Mark this file reviewed and open the next file.",
            Explore("undo mark") => "Restore the previous review progress.",
            Explore("start") => "Save this comparison as a local review session.",
            Explore("pause") => "Save the review and return to the inbox.",
            Explore("draft") => "Continue writing an unfinished draft.",
            Explore("compare edits") => "Read the saved and unfinished versions together.",
            Explore("reading") => "Show or hide annotations in the diff.",
            Explore("wrap") => "Wrap long lines to the pane width.",
            Explore("link") => "Show the GitHub URL for the selection.",
            Explore("offline") => "Check which review data is available offline.",
            Explore("tab next" | "tab previous" | "tabs" | "tab first" | "tab last") => {
                "Navigate or organize unfinished local reviews."
            }
            Explore(_) => "Inspect the current review and its pinned source.",
            Modal(_) => match self.label {
                "Save draft" | "Retry" => "Save the draft locally.",
                "Save private note" => "Keep this note private.",
                "Save for later" => "Save this question locally without sending it.",
                "Preview draft" => "Inspect private text before saving it as a review draft.",
                "Ask now" => "Save this question and request a simulated answer.",
                "Preview ask" => "Save the question and inspect its context before sending.",
                "External editor" => "Continue editing in the configured editor.",
                "Preview" => "Render Markdown without changing the draft.",
                "Destination" => "Switch between a comment, private note and instruction.",
                "Include" => "Approve this replacement for inclusion in the review.",
                "Exclude" => "Keep the replacement local.",
                "Keep unfinished" => "Close the editor and keep unfinished text.",
                "Undo" => "Revert the last edit.",
                "Redo" => "Reapply the last undone edit.",
                _ => "Apply to the current selection.",
            },
        }
    }
    pub fn disabled(&self, app: &App, controls: &Controls) -> Option<&'static str> {
        use Action::*;
        let pane = app.state.review.as_ref().map(|v| v.focus);
        if self.command == Command::Monitored
            && (controls.inbox_label != "Repositories" || !controls.monitored)
        {
            return Some("Select a workspace with monitored repositories or followed changes");
        }
        if controls.inbox_label == "Repositories" {
            let row = app.state.index(&app.changes).map(|i| &app.changes[i]);
            match self.command {
                Command::RemoveRecent if !row.is_some_and(|r| controls.picker.removable(r)) => {
                    return Some("Select a repository under Recently opened");
                }
                Command::Review(TogglePreview)
                | Command::ScrollPreview(_)
                | Command::Zoom
                | Command::Grow
                | Command::Shrink
                | Command::Collapse => return Some("Repositories use one pane"),
                Command::TogglePin
                    if row.is_some_and(|r| controls.picker.collapsed(r).is_some()) =>
                {
                    return Some("Expand the owner first");
                }
                Command::ToggleOwner if !controls.picker.query.is_empty() || row.is_none() => {
                    return Some("Select a repository group outside search");
                }
                _ => (),
            }
        } else if matches!(
            self.command,
            Command::SearchRepositories | Command::ToggleOwner | Command::RemoveRecent
        ) {
            return Some("Open Repositories first");
        }
        match self.command {
            Command::StackOverview if controls.explorer.can_identify() => None,
            Command::Stack
            | Command::PinStack
            | Command::StackOverview
            | Command::StackSubmission
            | Command::StackDiff
            | Command::ContinueStack
                if membership(app).is_none() =>
            {
                Some("Select a stacked pull request")
            }
            Command::PinStack | Command::ContinueStack if pane.is_some() => {
                Some("Return to the inbox first")
            }
            Command::Stack
                if pane.is_none()
                    && matches!(controls.inbox_label, "Filtered" | "Linked pull request") =>
            {
                Some("Return to the unfiltered inbox first")
            }
            Command::StackStep(next) if neighbor(app, next).is_none() => {
                Some("No adjacent stack member in this view")
            }
            Command::StackDiff if pane.is_none() => Some("Open a stack member first"),
            Command::StackSubmission
                if pane.is_none() || controls.explorer.preview.is_some() || controls.sending() =>
            {
                Some("Open a pinned stack member first")
            }
            Command::Integration if !controls.findings.installed || controls.findings.running() => {
                Some("Requires idle installed OpenCode")
            }
            Command::Integration if controls.local.active.is_none() => {
                Some("Start the original member review first")
            }
            Command::Integration if pane.is_none() || !controls.explorer.can_identify() => {
                Some("Open the current combined stack diff")
            }
            Command::StackOrigin if pane.is_none() || !controls.explorer.can_identify() => {
                Some("Open a current combined stack diff first")
            }
            Command::StackStep(_) | Command::StackDiff
                if controls.sending() || controls.explorer.preview.is_some() =>
            {
                Some("Finish the current operation first")
            }
            Command::AgentQueue(action)
                if !app.state.index(&app.changes).is_some_and(|i| {
                    controls.findings.queue_action_available(
                        action,
                        controls.storage.as_deref().unwrap_or("default"),
                        &app.changes[i],
                    )
                }) =>
            {
                Some("No matching agent review")
            }
            Command::MarkReview | Command::ClearReviews
                if !controls.findings.enabled()
                    || controls.gitlab
                    || pane.is_some()
                    || controls.inbox_label == "Repositories" =>
            {
                Some("Select changes in a supported agent inbox")
            }
            Command::ClearReviews if controls.findings.marks.is_empty() => {
                Some("Select a change first")
            }
            Command::Icons if controls.prefs.theme == settings::Theme::Ascii => {
                Some("Switch from the ASCII theme to use icons")
            }
            Command::Refresh if !controls.connected_inbox => Some("Connect a GitHub account"),
            Command::Task(task) => task.disabled(app, controls),
            Command::Explore(_) if pane.is_none() || app.showing_details() => {
                Some("Open a diff first")
            }
            Command::Summary if !controls.findings.enabled() => {
                Some("Managed assistance disabled / available in demo")
            }
            Command::AnalyzeSkills if !controls.findings.installed => {
                Some("Enable the installed agent preview first")
            }
            Command::Feedback | Command::Summary | Command::AnalyzeSkills
                if pane.is_none() || controls.local.active.is_none() =>
            {
                Some("Open a local review first")
            }
            Command::Questions
                if !controls.findings.enabled()
                    || pane.is_none()
                    || !controls
                        .local
                        .active
                        .as_ref()
                        .is_some_and(crate::questions::available) =>
            {
                Some("Save a question with Ask AI in an assisted review first")
            }
            Command::Details
                if controls.inbox_label == "Repositories"
                    || app.state.index(&app.changes).is_none() =>
            {
                Some("Select a change first")
            }
            Command::Setup | Command::Context | Command::Readiness if pane.is_none() => {
                Some("Open a change first")
            }
            Command::StartAgent | Command::Findings | Command::Overview
                if controls.inbox_label == "Repositories"
                    || app.state.index(&app.changes).is_none() =>
            {
                Some("Select a change first")
            }
            Command::StackAgent
                if pane.is_some()
                    || controls.gitlab
                    || !controls.findings.installed
                    || !controls.connected_inbox
                    || membership(app)
                        .is_none_or(|m| m.origin != rednib_core::inbox::StackOrigin::Native) =>
            {
                Some("Select a native GitHub stack with OpenCode enabled")
            }
            Command::StartAgent if controls.gitlab && pane.is_none() => {
                Some("Open a GitLab diff first")
            }
            Command::StartAgent if !controls.findings.enabled() => {
                Some("Managed assistance disabled / Check agent readiness")
            }
            Command::StartAgent | Command::StackAgent if controls.findings.running() => {
                Some("An agent review is running")
            }
            Command::Setup
            | Command::Feedback
            | Command::Summary
            | Command::Questions
            | Command::Context
            | Command::StartAgent
            | Command::Findings
            | Command::Overview
                if controls.explorer.preview.is_some()
                    || app
                        .state
                        .index(&app.changes)
                        .is_some_and(|i| app.changes[i].tree_revision.is_some()) =>
            {
                Some("Return to the pinned comparison")
            }
            Command::LeftPane if pane != Some(Pane::Code) || app.showing_details() => {
                Some("No pane to the left")
            }
            Command::Split
                if app
                    .state
                    .index(&app.changes)
                    .is_some_and(|i| app.changes[i].tree_revision.is_some()) =>
            {
                Some("Return to the comparison first")
            }
            Command::Find
            | Command::FindChange
            | Command::FindRepo
            | Command::Next
            | Command::Previous
                if pane.is_none() || app.showing_details() =>
            {
                Some("Open a diff first")
            }
            Command::Split | Command::Fold if pane.is_none() || app.showing_details() => {
                Some("Open a diff first")
            }
            Command::Review(Open | Left | Right)
            | Command::Zoom
            | Command::Collapse
            | Command::Grow
            | Command::Shrink
                if app.showing_details() =>
            {
                Some("No diff panes in details")
            }
            Command::Queue if app.showing_details() => Some("Return to the inbox first"),
            Command::TogglePin if pane.is_some() || controls.selected_pin.is_none() => {
                Some("Select a repository or inbox pull request")
            }
            Command::Review(Up | Down) if pane.is_none() && app.changes.is_empty() => {
                Some("No rows to select")
            }
            Command::Review(Open) if app.state.index(&app.changes).is_none() => {
                Some("No change selected")
            }
            Command::Review(Open)
                if pane == Some(Pane::Code)
                    && (controls.local.reading
                        || (controls.local.active.is_none()
                            && !app
                                .state
                                .index(&app.changes)
                                .zip(app.state.review.as_ref())
                                .is_some_and(|(i, v)| {
                                    controls.line_findings(&app.changes[i], v).next().is_some()
                                }))) =>
            {
                Some("Select a file in Files")
            }
            Command::Review(TogglePreview) if pane.is_some() => Some("Available in Inbox"),
            Command::Review(TogglePreview) | Command::Collapse
                if pane.is_none() && app.changes.is_empty() =>
            {
                Some("Select an inbox proposal")
            }
            Command::ScrollPreview(_)
                if pane.is_some() || app.showing_details() || app.state.selected.is_none() =>
            {
                Some("Select an inbox proposal")
            }
            Command::ScrollPreview(_) if controls.zoom || app.state.preview_hidden => {
                Some("Show the inbox preview first")
            }
            Command::ScrollCode(_) if pane != Some(Pane::Code) || app.showing_details() => {
                Some("Focus the code pane")
            }
            Command::Review(Back)
                if pane.is_none()
                    && controls.inbox_back.is_none()
                    && controls.findings.marks.is_empty() =>
            {
                Some("Already at the top level")
            }
            Command::Review(Left | Right) if pane.is_none() => Some("Open a change first"),
            Command::Review(Left) if pane == Some(Pane::Files) => Some("Already in Files"),
            Command::Review(Right)
                if pane == Some(Pane::Code)
                    && !app.state.review.as_ref().is_some_and(|v| v.split) =>
            {
                Some("Already in code")
            }
            _ => None,
        }
    }
}

pub fn bindings(inbox: bool, repositories: bool) -> Vec<Binding> {
    use Action::*;
    use Command::*;
    let mut entries = vec![
        (Stack,"Toggle stack navigator","expand collapse files",""),
        (StackOverview,"Stack overview","dependencies progress discussions findings",""),
        (StackSubmission,"Stack submission preview","submit verdicts blockers receipts members",""),
        (StackDiff,"Combined stack diff","base tip comparison read only",""),
        (StackOrigin,"Identify stack origin","combined file attribution member",""),
        (Integration,"Stack integration review","combined agent OpenCode findings",""),
        (StackAgent,"Agent review with stack context","per member GitHub OpenCode",""),
        (ContinueStack,"Continue stack review","next unfinished resume",""),
        (PinStack,"Pin or unpin stack","group favorite priority",""),
        (StackStep(false),"Previous stack member","parent pull request","{"),
        (StackStep(true),"Next stack member","child pull request","}"),
        (AnalyzeSkills,"Suggest a review skill","preferences analyze feedback comments notes questions",""),
        (Skills,"Review skill recommendations","preferences personal guidance suggestions approve disapprove modify",""),
        (AnnotationHints,"Annotation hints","display markers summaries comments notes asks instructions findings density preview lines",""),
        (
            Startup,
            "Startup preferences",
            "launch default last repository review",
            "",
        ),
        (
            Monitored,
            "Monitored inbox",
            "combined followed repositories",
            "",
        ),
        (
            SearchRepositories,
            "Search repositories",
            "filter owner name",
            "",
        ),
        (
            ToggleOwner,
            "Toggle repository group",
            "collapse expand owner repositories",
            if repositories { "Space" } else { "" },
        ),
        (MarkReview,"Toggle review selection","select deselect agent batch mark",if inbox && !repositories {"Space"}else{""}),
        (ClearReviews,"Clear review selection","agent batch unmark",""),
        (
            RemoveRecent,
            "Remove from Recently opened",
            "forget recent repository history",
            "",
        ),
        (Find, "Find in file", "search symbol line", "Ctrl+F"),
        (FindChange, "Find in change", "search path", "Ctrl+Alt+F"),
        (
            FindRepo,
            "Find in repository",
            "search cached",
            "F Ctrl+Shift+F",
        ),
        (Next, "Next match", "search", "F3"),
        (Previous, "Previous match", "search", "Shift+F3"),
        (Split, "Split diff", "unified before after", "D"),
        (Fold, "Fold or reveal", "hunk collapse expand", "Z"),
        (
            Explore("tree before"),
            "Browse Before tree",
            "repository source",
            "",
        ),
        (
            Explore("tree after"),
            "Browse After tree",
            "repository source",
            "",
        ),
        (
            Explore("full before"),
            "Full file Before",
            "deleted source",
            "",
        ),
        (Explore("full after"), "Full file After", "head source", ""),
        (
            Explore("context"),
            "Nearby context",
            "surrounding lines",
            "",
        ),
        (Explore("function"), "Enclosing function", "context", ""),
        (Explore("forward"), "Forward", "history", ""),
        (
            Explore("revisions"),
            "Check new revisions",
            "push rewrite retarget",
            "",
        ),
        (Explore("delta"), "Compare new commits", "incremental", ""),
        (
            Explore("tab next"),
            "Next review tab",
            "switch session",
            "> Ctrl+N",
        ),
        (
            Explore("tab previous"),
            "Previous review tab",
            "switch session",
            "< Ctrl+B",
        ),
        (Explore("pause"), "Pause review", "session", ""),
        (Explore("suggest"), "Propose replacement", "suggestion", "S"),
        (Explore("items"), "All annotations", "local items", ""),
        (Explore("compare edits"),"Compare edits","conflict versions",""),
        (Explore("tabs"), "List review tabs", "sessions", ""),
        (Explore("tab first"), "Move tab first", "reorder", ""),
        (Explore("tab last"), "Move tab last", "reorder", ""),
        (
            Explore("draft"),
            "Resume unfinished text",
            "recover draft",
            "",
        ),
        (
            Explore("takeover"),
            "Take over local review",
            "ownership",
            "",
        ),
        (
            Explore("impact"),
            "Preview revision impact",
            "progress changes",
            "",
        ),
        (
            Explore("storage status"),
            "Review storage",
            "retention cleanup",
            "",
        ),
        (
            Explore("comment change"),
            "Draft review summary",
            "whole change",
            "",
        ),
        (
            Explore("reading"),
            "Toggle reading mode",
            "hide annotations",
            "",
        ),
        (
            Explore("threads"),
            "Review discussions",
            "threads replies",
            "",
        ),
        (
            Explore("submit"),
            "Submit review",
            "preview publish",
            if inbox { "" } else { "P" },
        ),
        (
            TogglePin,
            "Toggle pin",
            "pin unpin selected inbox item",
            if inbox { "P" } else { "" },
        ),
        (
            Explore("mark all and submit"),
            "Mark all reviewed and submit",
            "preview",
            "",
        ),
        (Explore("comment"), "Draft comment", "annotate", "c"),
        (Explore("note"), "Private note", "annotate", "n"),
        (Explore("instruction"), "Ask AI", "save instruction question", "I"),
        (
            Explore("review file"),
            "Mark file reviewed",
            "progress",
            "R",
        ),
        (Explore("review hunk"), "Mark hunk reviewed", "progress", ""),
        (
            Explore("review next"),
            "Mark reviewed and advance",
            "progress",
            "",
        ),
        (Explore("undo mark"), "Undo marker", "progress", ""),
        (Explore("start"), "Start local review", "resume session", ""),
        (Explore("expand all"), "Expand all hunks", "context", ""),
        (Explore("link"), "Show source link", "permalink", ""),
        (Explore("wrap"), "Toggle wrap", "long lines", ""),
        (
            Explore("inspect"),
            "Inspect collapsed patch",
            "large generated file",
            "",
        ),
        (Explore("reveal all"), "Reveal all folds", "expand", ""),
        (
            Explore("repo status"),
            "Repository status",
            "storage pins",
            "",
        ),
        (Explore("repo verify"), "Verify repository", "cache", ""),
        (Explore("worktree list"), "List worktrees", "checkouts", ""),
        (
            Explore("offline"),
            "Offline coverage",
            "prepare storage",
            "",
        ),
        (Review(Open), "Open", "change file diff", "Enter"),
        (
            Details,
            "Review details",
            "pins metadata description status",
            "i",
        ),
        (
            Setup,
            "Review setup",
            "agent profile criteria depth focus scope reporting private brief review guidance",
            "",
        ),
        (
            Context,
            "Review context",
            "managed agent authorize exclusions guidance attachments",
            "",
        ),
        (
            Readiness,
            "Check agent readiness",
            "managed preflight sign-in skills subscription check opencode readiness claude code",
            "",
        ),
        (
            StartAgent,
            "Start agent review",
            "managed run simulated demo",
            "A",
        ),
        (
            Findings,
            "Review findings",
            "agent progress results coverage",
            "O",
        ),
        (Overview,"Review overview","agent progress coverage omitted statistics status",""),
        (AgentQueue(QueueAction::Pause),"Pause agent queue","batch hold",""),
        (AgentQueue(QueueAction::Resume),"Resume agent queue","batch continue",""),
        (AgentQueue(QueueAction::First),"Move review to front","agent queue prioritize next",""),
        (AgentQueue(QueueAction::Last),"Move review to back","agent queue defer last",""),
        (AgentQueue(QueueAction::Cancel),"Cancel agent review","stop queued running",""),
        (AgentQueue(QueueAction::CancelAll),"Cancel all agent reviews","stop batch queue",""),
        (AgentQueue(QueueAction::Discard),"Discard interrupted review","agent incomplete recovery",""),
        (LeftPane, "Previous pane", "before files", "Left"),
        (Review(Left), "Files", "focus left", "e Tab"),
        (Review(Right), "Code", "focus right diff", "Right"),
        (Questions,"Review questions · Ask AI","saved questions ask now saved instructions pending investigating answered",""),
        (Feedback,"Reassess earlier feedback","revision changed affected questions answers findings addressed follow-up",""),
        (Summary,"Draft summary with AI","generate review summary verdict regenerate writing demo",""),
        (
            Review(TogglePreview),
            "Toggle preview",
            "show hide inbox",
            "p",
        ),
        (Review(Back), "Back", "return inbox repositories", "Esc"),
        (ScrollPreview(-1), "Scroll preview up", "inbox description", if inbox && !repositories {"["} else {""}),
        (ScrollPreview(1), "Scroll preview down", "inbox description", if inbox && !repositories {"]"} else {""}),
        (ScrollCode(-8), "Scroll code left", "horizontal", if inbox {""} else {"["}),
        (ScrollCode(8), "Scroll code right", "horizontal", if inbox {""} else {"]"}),
        (Review(Up), "Move up", "previous", "Up"),
        (Review(Down), "Move down", "next", "Down"),
        (Palette, "Commands", "palette search", "Ctrl+P"),
        (Refresh, "Refresh inbox", "retry sync GitHub reconnect", "r"),
        (Help, "Help", "shortcuts bindings", "?"),
        (Reload, "Reload", "settings bindings", "F5"),
        (
            Queue,
            "Inbox action",
            "pin snooze dismiss follow mark seen search filter",
            ":",
        ),
        (
            Inspect,
            "Configuration",
            "config show effective settings",
            "",
        ),
        (Mouse, "Toggle mouse", "capture selection", "m"),
        (Footer, "Toggle footer", "hide footer show footer", ""),
        (
            Icons,
            "Toggle icons",
            "show hide icons font glyphs text",
            "",
        ),
        (
            DiffSigns,
            "Toggle diff signs",
            "show hide diff signs gutter +/- plus minus markers color",
            "",
        ),
        (Zoom, "Zoom", "restore pane", "z"),
        (Collapse, "Collapse", "restore files preview", "Ctrl+L"),
        (Grow, "Grow pane", "resize wider", "+"),
        (Shrink, "Shrink pane", "resize narrower", "-"),
        (Theme, "Theme", "appearance color", "Ctrl+T"),
        (Reset, "Reset layout", "restore sizes", ""),
        (Review(Quit), "Quit", "exit", "q Ctrl+C"),
    ]
    .into_iter()
    .map(|(command, label, aliases, keys)| Binding {
        command,
        label,
        aliases,
        keys: keys.split_whitespace().map(str::to_owned).collect(),
    })
    .collect();
    crate::actions::register(&mut entries);
    entries
}

pub fn key_name(key: KeyEvent) -> Option<String> {
    if matches!(key.code, KeyCode::Char('f' | 'F')) {
        if key.modifiers == KeyModifiers::CONTROL | KeyModifiers::ALT {
            return Some("Ctrl+Alt+F".into());
        }
        if key.modifiers == KeyModifiers::CONTROL | KeyModifiers::SHIFT {
            return Some("Ctrl+Shift+F".into());
        }
    }
    let mods = key.modifiers;
    match key.code {
        KeyCode::F(3) if mods.is_empty() => Some("F3".into()),
        KeyCode::F(3) if mods == KeyModifiers::SHIFT => Some("Shift+F3".into()),
        KeyCode::F(5) if mods.is_empty() => Some("F5".into()),
        KeyCode::Char(c) if mods == KeyModifiers::CONTROL => {
            Some(format!("Ctrl+{}", c.to_ascii_uppercase()))
        }
        KeyCode::Char(' ') if mods.is_empty() => Some("Space".into()),
        KeyCode::Char(c) if (mods - KeyModifiers::SHIFT).is_empty() => Some(c.to_string()),
        KeyCode::Esc
        | KeyCode::Enter
        | KeyCode::Left
        | KeyCode::Right
        | KeyCode::Up
        | KeyCode::Down
        | KeyCode::Tab
            if mods.is_empty() =>
        {
            Some(format!("{:?}", key.code))
        }
        _ => None,
    }
}

#[derive(Default)]
pub struct Dialog {
    pub(crate) focused: Option<(usize, Command)>,
    pub assigning: Option<&'static str>,
    pub shortcut_notice: String,
    actions: Vec<Binding>,
    pub category: Option<&'static str>,
    pub help: bool,
    pub query: String,
    pub selected: usize,
}

fn fuzzy(query: &str, text: &str) -> bool {
    let mut chars = text.chars().flat_map(char::to_lowercase);
    query
        .chars()
        .flat_map(char::to_lowercase)
        .all(|q| chars.any(|c| c == q))
}

#[derive(Default)]
pub struct Reader {
    pub row: u16,
    pub last: u16,
}

impl Reader {
    pub fn move_by(&mut self, delta: i16) {
        self.row = self.row.saturating_add_signed(delta).min(self.last);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Preference {
    Startup(settings::Startup),
    Hints(settings::AnnotationHints),
}
impl Preference {
    pub fn choices(self) -> &'static [Self] {
        use settings::{AnnotationHints::*, Startup::*};
        match self {
            Self::Startup(_) => &[
                Self::Startup(Repositories),
                Self::Startup(LastRepository),
                Self::Startup(LastReview),
            ],
            Self::Hints(_) => &[
                Self::Hints(MarkersOnly),
                Self::Hints(OneLine),
                Self::Hints(PerType),
                Self::Hints(PerItem),
            ],
        }
    }
    pub fn label(self) -> &'static str {
        use settings::AnnotationHints::*;
        match self {
            Self::Startup(s) => s.label(),
            Self::Hints(MarkersOnly) => "Markers only",
            Self::Hints(OneLine) => "One line total",
            Self::Hints(PerType) => "One line per type",
            Self::Hints(PerItem) => "One line per item",
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Exit {
    Choose,
    Waiting,
    Confirmed,
}
pub fn membership(app: &App) -> Option<&rednib_core::inbox::Membership> {
    app.changes[app.state.index(&app.changes)?]
        .inbox_row
        .as_ref()?
        .stack
        .as_ref()
}
pub fn neighbor(app: &App, next: bool) -> Option<&rednib_core::Change> {
    let current = &app.changes[app.state.index(&app.changes)?];
    let member = membership(app)?;
    let position = if next {
        member.position.checked_add(1)?
    } else {
        member.position.checked_sub(1)?
    };
    app.changes.iter().find(|row| {
        row.project == current.project
            && row
                .inbox_row
                .as_ref()
                .and_then(|r| r.stack.as_ref())
                .is_some_and(|m| {
                    m.id == member.id && m.origin == member.origin && m.position == position
                })
    })
}

pub enum StackRequest {
    Member(Box<rednib_core::Change>),
    Overview,
    Submission,
    Combined,
}
pub struct Controls {
    pub stack_request: Option<StackRequest>,
    pub stack_expanded: bool,
    pub stack_step: Option<bool>,
    pub skills: Option<crate::skills::Panel>,
    pub exit: Option<Exit>,
    pub questions: crate::questions::Panel,
    pub feedback: Option<crate::feedback::Panel>,
    pub summary: Option<crate::summary::Panel>,
    pub findings: crate::findings::Panel,
    pub preference: Option<(Preference, usize)>,
    pub monitored: bool,
    pub picker: crate::picker::Picker,
    pub readiness: Option<String>,
    checking: Option<Checking>,
    pub context: Option<crate::context::Panel>,
    pub setup: Option<crate::setup::Panel>,
    pub board: crate::board::Board,
    pub local: crate::local::Local,
    pub review_info: bool,
    pub stack_info: Option<crate::live::StackPicker>,
    pub continuation: Option<(u64, String)>,
    pub integration: Option<crate::findings::integration::Panel>,
    pub stack_preview: Option<String>,
    pub explorer: crate::explore::Explorer,
    pub diff: rednib_core::presentation::Options,
    pub preview_id: Option<u64>,
    pub preview_offset: u16,
    pub details: Reader,
    pub configuration: Reader,
    pub inbox_back: Option<&'static str>,
    pub inbox_label: &'static str,
    pub storage: Option<String>,
    pub prompt: Option<String>,
    pub argument: Option<crate::actions::Argument>,
    pub submitted: Option<String>,
    pub config: Option<std::path::PathBuf>,
    pub selected: Option<String>,
    pub repository: Option<String>,
    pub resolved: Option<rednib_infra::config::Resolved>,
    pub inspect: bool,
    pub workspace: String,
    pub prefs: settings::Preferences,
    pub zoom: bool,
    pub focused_files: Option<u16>,
    pub rendered_files: u16,
    pub plain: bool,
    pub(crate) map: Keymap,
    pub shortcuts: Option<std::path::PathBuf>,
    pub notice: String,
    confirmation: Option<(String, std::time::Instant)>,
    pub refresh_status: Option<String>,
    pub inbox_read: Option<Result<(), rednib_infra::github::Failure>>,
    pub selected_pin: Option<bool>,
    pub connected_inbox: bool,
    pub demo: bool,
    pub gitlab: bool,
    sequence: String,
    count: usize,
    pub dialog: Option<Dialog>,
    pub modal_key: Option<KeyEvent>,
}

struct Checking {
    result: std::sync::mpsc::Receiver<String>,
    probe: std::sync::Arc<rednib_infra::managed::Probe>,
}
impl Drop for Checking {
    fn drop(&mut self) {
        self.probe.cancel()
    }
}
impl Default for Controls {
    fn default() -> Self {
        Self {
            skills: None,
            stack_expanded: false,
            stack_step: None,
            stack_request: None,
            feedback: None,
            summary: None,
            board: Default::default(),
            questions: Default::default(),
            exit: None,
            explorer: Default::default(),
            local: Default::default(),
            review_info: false,
            stack_info: None,
            continuation: None,
            integration: None,
            stack_preview: None,
            setup: None,
            readiness: None,
            findings: Default::default(),
            checking: None,
            context: None,
            diff: Default::default(),
            preview_id: None,
            preview_offset: 0,
            details: Reader::default(),
            configuration: Reader::default(),
            inbox_back: None,
            inbox_label: "Inbox",
            picker: Default::default(),
            preference: None,
            monitored: false,
            map: Keymap::resolve(&settings::Keyboard::default()).unwrap(),
            shortcuts: None,
            workspace: "Synthetic workspace".into(),
            storage: None,
            prompt: None,
            argument: None,
            submitted: None,
            config: None,
            selected: None,
            repository: None,
            resolved: None,
            inspect: false,
            prefs: Default::default(),
            zoom: false,
            focused_files: None,
            rendered_files: 0,
            plain: false,
            notice: String::new(),
            confirmation: None,
            refresh_status: None,
            inbox_read: None,
            selected_pin: None,
            connected_inbox: false,
            demo: false,
            gitlab: false,
            sequence: String::new(),
            count: 0,
            dialog: None,
            modal_key: None,
        }
    }
}

impl Controls {
    pub fn startup(&self) -> settings::Startup {
        self.prefs.startup.unwrap_or_else(|| {
            if self
                .resolved
                .as_ref()
                .is_some_and(|s| s.workspace.restore_review)
            {
                settings::Startup::LastReview
            } else {
                settings::Startup::Repositories
            }
        })
    }
    pub fn confirm_action(&mut self, message: impl Into<String>) {
        self.confirmation = Some((message.into(), std::time::Instant::now()));
    }
    pub fn expire_confirmation(&mut self) -> bool {
        let seconds = self
            .resolved
            .as_ref()
            .and_then(|s| s.settings.appearance.confirmation_seconds)
            .unwrap_or(2);
        if seconds != 0
            && self.confirmation.as_ref().is_some_and(|(_, start)| {
                start.elapsed() >= std::time::Duration::from_secs(seconds.into())
            })
        {
            self.confirmation = None;
            return true;
        }
        false
    }
    pub fn feedback(&self) -> &str {
        if self.notice.is_empty() {
            self.confirmation.as_ref().map_or("", |(text, _)| text)
        } else {
            &self.notice
        }
    }
    pub fn choose_preference(&mut self, index: usize) {
        let Some((current, _)) = self.preference else {
            return;
        };
        let Some(&choice) = current.choices().get(index) else {
            return;
        };
        match choice {
            Preference::Startup(value) => {
                self.prefs.startup = Some(value);
                self.confirm_action(format!("Startup: {}", choice.label()));
            }
            Preference::Hints(value) => self.prefs.annotation_hints = value,
        }
        self.preference = None;
    }
    pub fn readiness_poll(&mut self) -> bool {
        let Some(rx) = &self.checking else {
            return false;
        };
        self.readiness = Some(match rx.result.try_recv() {
            Ok(text) => text,
            Err(std::sync::mpsc::TryRecvError::Empty) => return false,
            Err(_) => "Checks interrupted / manual review available".into(),
        });
        self.checking = None;
        true
    }
    pub fn overlay(&self) -> bool {
        self.local.groups.is_some() || self.blocks_review_refresh()
    }
    pub fn blocks_review_refresh(&self) -> bool {
        self.exit.is_some()
            || self.skills.is_some()
            || self.board.visible
            || self.questions.open
            || self.feedback.is_some()
            || self.summary.is_some()
            || self.findings.open
            || self.preference.is_some()
            || self.local.tabs.is_some()
            || self.local.editor.is_some()
            || self.dialog.is_some()
            || self.inspect
            || self.prompt.is_some()
    }

    pub fn reload(&mut self) {
        let Some(file) = &self.config else {
            return;
        };
        let result = rednib_infra::config::resolve(
            file,
            self.selected.as_deref(),
            self.repository.as_deref(),
        )
        .and_then(|s| {
            self.configure(&s.settings)?;
            self.resolved = Some(s);
            Ok(())
        });
        self.notice = result.err().unwrap_or_default();
    }
    fn configure(&mut self, s: &settings::Settings) -> Result<(), String> {
        let shortcuts = self
            .shortcuts
            .as_deref()
            .map(settings::shortcuts)
            .transpose()?
            .unwrap_or_default();
        self.map = Keymap::custom(&s.keyboard, &shortcuts)?;
        if let Some(value) = s.mouse {
            self.prefs.mouse = value;
        }
        if let Some(value) = s.footer {
            self.prefs.footer = value;
        }
        if let Some(value) = s.icons {
            self.prefs.icons = value;
        }
        if let Some(value) = s.theme {
            self.prefs.theme = value;
        }
        self.sequence.clear();
        self.count = 0;
        Ok(())
    }
    fn available(&self, app: &App) -> &[Binding] {
        if let Some(dialog) = &self.dialog
            && !dialog.actions.is_empty()
        {
            return &dialog.actions;
        }
        self.map.for_view(app, self.inbox_label == "Repositories")
    }
    pub fn modal_palette(&self, app: &App, key: KeyEvent) -> bool {
        key_name(key).is_some_and(|name| self.palette_keys(app).contains(&name))
    }
    pub fn editing_panel(&self) -> bool {
        self.skills.as_ref().is_some_and(|p| p.editing.is_some())
            || self.summary.as_ref().is_some_and(|p| p.editing.is_some())
            || self.findings.wording.editing
    }
    pub fn palette_keys(&self, app: &App) -> Vec<String> {
        let keys = &self.binding(app, Command::Palette).keys;
        if self.local.groups.is_none() && self.local.editor.is_none() && !self.editing_panel() {
            return keys.clone();
        }
        // Text entry must never consume an ordinary character as a command.
        let mut shortcuts = vec!["Ctrl+P".to_owned()];
        for key in keys {
            if (key.starts_with("Ctrl+") || key == "F5")
                && !key.contains(' ')
                && !shortcuts.contains(key)
                && !matches!(
                    key.as_str(),
                    "Ctrl+A"
                        | "Ctrl+B"
                        | "Ctrl+D"
                        | "Ctrl+E"
                        | "Ctrl+F"
                        | "Ctrl+G"
                        | "Ctrl+N"
                        | "Ctrl+S"
                        | "Ctrl+T"
                        | "Ctrl+U"
                        | "Ctrl+K"
                        | "Ctrl+X"
                        | "Ctrl+Y"
                        | "Ctrl+Z"
                )
            {
                shortcuts.push(key.clone())
            }
        }
        shortcuts
    }
    pub fn modal_actions(&self) -> Vec<Binding> {
        use KeyCode::*;
        let mut actions = vec![];
        let mut add = |code, caption: &'static str, label| {
            let modifiers = if caption.starts_with("Ctrl+") {
                KeyModifiers::CONTROL
            } else {
                KeyModifiers::NONE
            };
            actions.push(Binding {
                command: Command::Modal(KeyEvent::new(code, modifiers)),
                label,
                aliases: "",
                keys: vec![caption.into()],
            });
        };
        if self.editing_panel() {
            add(
                Char('s'),
                "Ctrl+S",
                if self.skills.is_some() {
                    "Save recommendation"
                } else {
                    "Review edits"
                },
            );
            add(
                Esc,
                "Esc",
                if self.skills.is_some() {
                    "Cancel edit"
                } else {
                    "Keep in preview"
                },
            );
            add(Char('z'), "Ctrl+Z", "Undo");
            add(Char('y'), "Ctrl+Y", "Redo");
            add(Char('a'), "Ctrl+A", "Select all");
            add(Char('u'), "Ctrl+U", "Clear");
            if self.skills.is_some() {
                add(Char('k'), "Ctrl+K", "Keep separate revision")
            }
        } else if let Some(e) = &self.local.editor {
            if e.preview {
                add(F(2), "F2", "Return");
                if self.private_conversion() {
                    add(Char('s'), "Ctrl+S", "Save draft");
                }
                if let Some(included) = e.item.replacement
                    && e.item.can_replace()
                {
                    add(Char('a'), "a", if included { "Exclude" } else { "Include" })
                }
            } else if e.normal {
                add(Char('i'), "i", "Insert");
                add(Esc, "Esc", "Leave");
            } else {
                add(
                    Char('s'),
                    "Ctrl+S",
                    if self.local.failed {
                        "Retry"
                    } else if self.private_conversion() {
                        "Preview draft"
                    } else {
                        use rednib_core::annotation::Destination::*;
                        match e.item.destination {
                            Comment => "Save draft",
                            Note => "Save private note",
                            Instruction => "Save for later",
                        }
                    },
                );
                add(
                    Esc,
                    "Esc",
                    if self.map.vim {
                        "Normal"
                    } else {
                        "Keep unfinished"
                    },
                );
                if self.findings.enabled()
                    && e.item.destination == rednib_core::annotation::Destination::Instruction
                    && e.item.can_replace()
                {
                    add(
                        F(4),
                        "F4",
                        if self.findings.demo {
                            "Ask now"
                        } else {
                            "Preview ask"
                        },
                    );
                }
                if e.selectable() {
                    add(Tab, "Tab", "Destination")
                }
            }
            if self.local.failed && !e.preview {
                add(Char('x'), "Ctrl+X", "Rescue")
            }
            if !e.preview {
                add(F(2), "F2", "Preview")
            }
            add(F(3), "F3", if e.expanded { "Shrink" } else { "Expand" });
            if !e.preview {
                if !self.local.failed {
                    add(Char('e'), "Ctrl+E", "External editor")
                }
                add(Char('z'), "Ctrl+Z", "Undo");
                add(Char('y'), "Ctrl+Y", "Redo");
            }
        } else if let Some(g) = &self.local.groups {
            if let Some(f) = g.finding() {
                if let Some(s) = &self.local.active
                    && let Some(report) = self
                        .findings
                        .visible(self.storage.as_deref().unwrap_or("default"), &s.source)
                    && s.work.assessments.at(&report.pins).is_some_and(|d| {
                        d.get(f).decision == rednib_core::assessment::Decision::Accepted
                    })
                    && s.work.wording.draft(&report.pins, f).is_none()
                {
                    add(Char('w'), "w", "Review wording");
                } else {
                    add(Char('a'), "a", "Accept");
                }
                add(Char('d'), "d", "Dismiss");
                add(Char('i'), "i", "Investigate");
                add(Esc, "Esc", "Back");
                add(Char('u'), "u", "Undo decision");
                add(Char('r'), "r", "Reopen");
            } else {
                add(Esc, "Esc", "Back");
                add(Enter, "Enter", "Edit");
            }
            add(Down, "Down", "Next");
            add(Up, "Up", "Previous");
            add(Right, "Right", "Next type");
            add(Left, "Left", "Previous type");
        }
        actions
    }
    pub fn binding(&self, app: &App, command: Command) -> &Binding {
        let bindings = self.map.for_view(app, self.inbox_label == "Repositories");
        bindings
            .iter()
            .find(|b| b.command == command)
            .expect("registered command")
    }

    pub fn cycle_category(&mut self, app: &App, backwards: bool) {
        let Some(dialog) = self.dialog.as_mut() else {
            return;
        };
        let current = dialog.category.take();
        let mut categories = vec![None];
        for binding in self.sorted_results(app, false) {
            let category = Some(binding.category());
            if !categories.contains(&category) {
                categories.push(category)
            }
        }
        let index = categories.iter().position(|c| *c == current).unwrap_or(0);
        let step = if backwards { categories.len() - 1 } else { 1 };
        let dialog = self.dialog.as_mut().unwrap();
        dialog.category = categories[(index + step) % categories.len()];
        dialog.focused = None;
        dialog.selected = 0;
    }

    pub fn results(&self, app: &App) -> Vec<&Binding> {
        self.sorted_results(app, true)
    }

    fn priorities(&self, app: &App) -> Vec<&'static str> {
        if self.board.visible {
            return if self.board.preview {
                vec!["Comment only", "Approve", "Request changes", "Edit summary"]
            } else if self.board.receipts {
                vec![
                    "Check publication status",
                    "Publication receipts",
                    "Enable retry after verification",
                ]
            } else {
                vec!["Reply to thread", "Go to thread in diff"]
            };
        }
        if self.inbox_label == "Repositories" {
            return vec!["Open", "Search repositories", "Toggle pin"];
        }
        let mut labels = vec![];
        if self.explorer.can_identify() {
            labels.extend([
                "Stack overview",
                "Identify stack origin",
                "Save private stack note",
            ]);
        } else if membership(app).is_some() {
            labels.extend([
                "Continue stack review",
                "Stack overview",
                "Combined stack diff",
            ]);
        }
        if let Some(v) = &app.state.review {
            if self
                .local
                .active
                .as_ref()
                .is_some_and(|s| !s.work.unfinished.is_empty())
            {
                labels.push("Resume unfinished text");
            }
            if v.focus == Pane::Code {
                if let Some(i) = app.state.index(&app.changes)
                    && self.line_findings(&app.changes[i], v).next().is_some()
                {
                    labels.push("Review findings");
                }
                labels.extend(["Draft comment", "Private note", "Open", "All annotations"]);
            } else {
                labels.extend(["Open", "Filter files"]);
            }
        } else {
            labels.extend(["Open", "Start agent review", "Filter inbox", "Toggle pin"]);
        }
        labels
    }

    pub fn sync_palette(&mut self, app: &App) {
        let Some(d) = &self.dialog else { return };
        let results = self.results(app);
        let selected = d
            .focused
            .filter(|(index, _)| *index == d.selected)
            .and_then(|(_, cmd)| results.iter().position(|b| b.command == cmd))
            .unwrap_or(d.selected.min(results.len().saturating_sub(1)));
        let focused = results.get(selected).map(|b| (selected, b.command));
        let d = self.dialog.as_mut().unwrap();
        d.selected = selected;
        d.focused = focused;
    }

    fn sorted_results(&self, app: &App, prioritize: bool) -> Vec<&Binding> {
        let Some(dialog) = &self.dialog else {
            return vec![];
        };
        let query = dialog.query.trim().to_lowercase();
        let mut matches: Vec<_> = self
            .available(app)
            .iter()
            .filter(|b| {
                if self.gitlab
                    && let Command::Task(task) = b.command
                    && let Some(d) = &self.board.data
                    && !task.supported(d)
                {
                    return false;
                }
                if matches!(b.command, Command::MarkReview | Command::ClearReviews)
                    && b.disabled(app, self).is_some()
                {
                    return false;
                }
                if matches!(b.command, Command::Monitored | Command::AgentQueue(_))
                    && b.disabled(app, self).is_some()
                {
                    return false;
                }
                if self.inbox_label != "Repositories"
                    && matches!(
                        b.command,
                        Command::SearchRepositories | Command::ToggleOwner | Command::RemoveRecent
                    )
                {
                    return false;
                }
                if b.command == Command::Queue && !dialog.help {
                    return false;
                }
                if self.board.visible && dialog.actions.is_empty() {
                    match b.command {
                        Command::Task(task) if task.available_on_board() => (),
                        Command::Explore("submit" | "threads") => (),
                        _ => return false,
                    }
                }
                if dialog.category.is_some_and(|cat| cat != b.category()) {
                    return false;
                }
                if query.is_empty() {
                    return true;
                }
                let text = format!(
                    "{} {} {} {} {}",
                    b.display_label(self),
                    b.aliases,
                    b.keys.join(" "),
                    b.category(),
                    b.description()
                )
                .to_lowercase();
                query
                    .split_whitespace()
                    .all(|word| text.contains(word) || fuzzy(word, b.display_label(self)))
            })
            .collect();
        let preferred = if self.board.visible {
            if self.board.preview {
                "Submission"
            } else {
                "Discussions"
            }
        } else if app.state.review.is_some() {
            "Search"
        } else {
            "Inbox"
        };
        let priorities = if prioritize
            && query.is_empty()
            && dialog.category.is_none()
            && !dialog.help
            && dialog.actions.is_empty()
        {
            self.priorities(app)
        } else {
            vec![]
        };
        matches.sort_by_cached_key(|b| {
            let category = b.category();
            let label = b.display_label(self).to_lowercase();
            (
                label != query,
                b.disabled(app, self).is_some(),
                priorities
                    .iter()
                    .position(|label| *label == b.label)
                    .unwrap_or(usize::MAX),
                !(query.len() > 1 && b.keys.iter().any(|key| key.eq_ignore_ascii_case(&query))),
                !label.starts_with(&query),
                !query.split_whitespace().all(|word| label.contains(word)),
                if !query.is_empty() && fuzzy(&query, &label) {
                    label.len()
                } else {
                    usize::MAX
                },
                category != preferred,
                category,
            )
        });
        matches
    }

    pub fn invoke(&mut self, app: &mut App, command: Command) -> ControlFlow<()> {
        if let Command::Modal(key) = command {
            self.dialog = None;
            self.modal_key = Some(key);
            return ControlFlow::Continue(());
        }
        if self.binding(app, command).disabled(app, self).is_some() {
            return ControlFlow::Continue(());
        }
        self.dialog = None;
        self.sequence.clear();
        self.count = 0;
        match command {
            Command::Stack if app.state.review.is_none() => {
                self.submitted = Some("toggle stack".into())
            }
            Command::Stack => self.stack_expanded = !self.stack_expanded,
            Command::StackOverview => self.stack_request = Some(StackRequest::Overview),
            Command::StackSubmission => self.stack_request = Some(StackRequest::Submission),
            Command::StackDiff => self.stack_request = Some(StackRequest::Combined),
            Command::Integration => self.open_integration(app),
            Command::StackOrigin => {
                let row = &app.changes[app.state.index(&app.changes).unwrap()];
                self.notice = self
                    .explorer
                    .identify(app.state.review.as_ref().unwrap(), row)
                    .unwrap_or_else(str::to_owned);
            }
            Command::ContinueStack => self.submitted = Some("continue stack".into()),
            Command::Review(Action::Open)
                if app.state.review.is_none()
                    && app.state.index(&app.changes).is_some_and(|i| {
                        app.changes[i].inbox_row.as_ref().is_some_and(|m| m.folded)
                    }) =>
            {
                self.submitted = Some("continue stack".into())
            }
            Command::PinStack => self.submitted = Some("pin stack".into()),
            Command::StackStep(next) => self.stack_step = Some(next),
            Command::Skills => self.open_skills(),
            Command::AnalyzeSkills => self.analyze_skills(),
            Command::Startup | Command::AnnotationHints => {
                let current = if command == Command::Startup {
                    Preference::Startup(self.startup())
                } else {
                    Preference::Hints(self.prefs.annotation_hints)
                };
                self.preference = current
                    .choices()
                    .iter()
                    .position(|v| *v == current)
                    .map(|index| (current, index));
            }
            Command::Monitored => self.submitted = Some("monitored".into()),
            Command::MarkReview => {
                if let Some(i) = app.state.index(&app.changes) {
                    self.findings.toggle(&app.changes[i]);
                }
            }
            Command::ClearReviews => self.findings.marks.clear(),
            Command::SearchRepositories => self.picker.append(app, ""),
            Command::ToggleOwner => {
                if let Some(i) = app.state.index(&app.changes) {
                    self.picker.toggle(app, i)
                }
            }
            Command::Review(Action::Open)
                if self.inbox_label == "Repositories"
                    && app
                        .state
                        .index(&app.changes)
                        .is_some_and(|i| self.picker.collapsed(&app.changes[i]).is_some()) =>
            {
                self.picker
                    .toggle(app, app.state.index(&app.changes).unwrap());
            }
            Command::Task(task) => task.start(self),
            Command::Modal(_) => unreachable!(),
            Command::Explore(action) => self.submitted = Some(action.into()),
            Command::Setup => self.open_setup(app),
            Command::StartAgent => self.prepare_agent(app),
            Command::StackAgent => self.submitted = Some("prepare stack agent".into()),
            Command::AgentQueue(action) => self.queue_action(app, action),
            Command::Findings => self.show_findings(app),
            Command::Summary => self.open_summary(),
            Command::Feedback => {
                self.feedback = Some(crate::feedback::Panel::new(
                    self.local.active.as_ref().unwrap(),
                ))
            }
            Command::Questions => self.questions.show(
                self.storage.as_deref().unwrap_or("default"),
                self.local.active.as_ref().unwrap(),
            ),
            Command::Overview => {
                self.findings.overview = true;
                self.findings.show();
            }
            Command::Readiness => {
                if let (Some(path), Some(i)) = (self.config.clone(), app.state.index(&app.changes))
                {
                    let project = app.changes[i].project.clone();
                    let workspace = self.selected.clone();
                    let setup = self
                        .local
                        .active
                        .as_ref()
                        .map(|s| s.work.setup.clone())
                        .unwrap_or_default();
                    let (tx, rx) = std::sync::mpsc::channel();
                    let probe = std::sync::Arc::new(rednib_infra::managed::Probe::default());
                    self.checking = Some(Checking {
                        result: rx,
                        probe: probe.clone(),
                    });
                    self.configuration = Reader::default();
                    self.inspect = true;
                    self.readiness = Some("Checking local requirements…".into());
                    let installed = self.findings.installed;
                    std::thread::spawn(move || {
                        let status = rednib_infra::config::resolve(
                            &path,
                            workspace.as_deref(),
                            Some(&project),
                        )
                        .and_then(|cfg| {
                            cfg.criteria(&project, &setup)
                                .map(|criteria| (criteria.review, cfg.writing(&project)))
                        })
                        .map(|(review, writing)| {
                            rednib_infra::managed::agents::readiness(
                                &review, &writing, &probe, installed,
                            )
                        })
                        .unwrap_or_else(|_| {
                            "Cannot verify review configuration / check settings".into()
                        });
                        let _ = tx.send(status);
                    });
                }
            }
            Command::Context => self.open_context(app),
            Command::Details => {
                self.inspect = true;
                self.review_info = true;
                self.configuration = Reader::default();
            }
            Command::LeftPane => return app.dispatch(Action::Left),
            Command::Review(Action::Left) => {
                if let Some(v) = &mut app.state.review {
                    v.focus = Pane::Files;
                }
            }
            Command::Find | Command::FindChange | Command::FindRepo => {
                self.argument = Some(crate::actions::Argument::search(command));
                self.prompt = Some(String::new());
            }
            Command::Next => self.submitted = Some("next".into()),
            Command::Previous => self.submitted = Some("previous".into()),
            Command::Fold => self.submitted = Some("fold".into()),
            Command::Split => self.prefs.diff.split = !self.prefs.diff.split,
            Command::Queue => self.prompt = Some(String::new()),
            Command::TogglePin
                if app.state.index(&app.changes).is_some_and(|i| {
                    app.changes[i].inbox_row.as_ref().is_some_and(|m| m.folded)
                }) =>
            {
                self.submitted = Some("pin stack".into())
            }
            Command::TogglePin => self.submitted = Some("toggle pin".into()),
            Command::RemoveRecent => self.submitted = Some("remove recent".into()),
            Command::Refresh => self.submitted = Some("refresh".into()),
            Command::Mouse => self.prefs.mouse = !self.prefs.mouse,
            Command::Footer => self.prefs.footer = !self.prefs.footer,
            Command::Icons => self.prefs.icons = !self.prefs.icons,
            Command::DiffSigns => self.prefs.diff_signs = !self.prefs.diff_signs,
            Command::Zoom => self.zoom = !self.zoom,
            Command::ScrollPreview(delta) => {
                self.preview_offset = self.preview_offset.saturating_add_signed(delta)
            }
            Command::ScrollCode(delta) => {
                let view = app.state.review.as_mut().unwrap();
                view.horizontal = view.horizontal.saturating_add_signed(delta);
            }
            Command::Collapse if app.state.review.is_none() => {
                return app.dispatch(Action::TogglePreview);
            }
            Command::Collapse => self.prefs.collapsed = !self.prefs.collapsed,
            Command::Reset => {
                let defaults = settings::Preferences::default();
                self.prefs.files = defaults.files;
                self.focused_files = None;
                self.prefs.inbox = defaults.inbox;
                self.prefs.collapsed = false;
                self.zoom = false;
                if app.state.preview_hidden {
                    return app.dispatch(Action::TogglePreview);
                }
            }
            Command::Grow | Command::Shrink => {
                let delta = if command == Command::Grow { 5 } else { -5 };
                if app
                    .state
                    .review
                    .as_ref()
                    .is_some_and(|v| v.focus == rednib_core::Pane::Files)
                {
                    self.focused_files = Some(
                        self.rendered_files
                            .saturating_add_signed(delta)
                            .clamp(14, 100),
                    );
                } else if app.state.review.is_some() {
                    self.prefs.files = self.prefs.files.saturating_add_signed(delta).clamp(14, 100);
                } else {
                    self.prefs.inbox = self.prefs.inbox.saturating_add_signed(delta).clamp(25, 75);
                }
            }
            Command::Theme => {
                use settings::Theme::*;
                self.prefs.theme = match self.prefs.theme {
                    Terminal => Dark,
                    Dark => Light,
                    Light => Enhanced,
                    Enhanced => Mono,
                    Mono => Ascii,
                    Ascii => Terminal,
                };
            }
            Command::Reload => self.reload(),
            Command::Inspect => {
                self.review_info = false;
                self.configuration = Reader::default();
                self.inspect = true;
            }
            Command::Review(Action::Up | Action::Down) if app.showing_details() => {
                self.details
                    .move_by(if command == Command::Review(Action::Up) {
                        -1
                    } else {
                        1
                    });
            }
            Command::Review(Action::Back) if app.showing_details() => {
                self.details = Reader::default();
                return app.dispatch(Action::Back);
            }
            Command::Review(Action::Back) if app.state.review.is_none() => {
                if self.findings.marks.is_empty() {
                    self.submitted = self.inbox_back.map(str::to_owned);
                } else {
                    self.findings.marks.clear();
                }
            }
            Command::Review(Action::Back) if self.explorer.back(app) => {
                self.notice = "Returned to pinned view".into()
            }
            Command::Review(Action::Open) if app.state.review.is_some() => {
                if !self.local.reading
                    && self.explorer.preview.is_none()
                    && let Some(i) = app.state.index(&app.changes)
                    && let Some(v) = &app.state.review
                    && v.focus == Pane::Code
                    && let Some(groups) = self.inline_groups(&app.changes[i], v)
                {
                    self.local.groups = Some(groups);
                    return ControlFlow::Continue(());
                }
                if let Some(i) = app.state.index(&app.changes)
                    && let Some(v) = &app.state.review
                    && let Some(note) = self.explorer.open(&app.changes[i], v)
                {
                    self.notice = note;
                } else {
                    return app.dispatch(Action::Open);
                }
            }
            Command::Review(Action::Quit) if self.findings.running() => {
                self.exit = Some(Exit::Choose);
            }
            Command::Review(action @ (Action::Back | Action::Quit)) => {
                if self.save_position(app) {
                    return app.dispatch(action);
                }
            }
            Command::Review(Action::Open)
                if let Some(s) = &self.local.active
                    && app.state.selected == Some(s.source.id) =>
            {
                let (row, view) = s
                    .work
                    .context
                    .as_ref()
                    .map_or((&s.source, &s.work.view), |(c, v)| (c, v));
                if let Some(i) = app.state.index(&app.changes) {
                    app.changes[i] = row.clone();
                    app.state.review = Some(view.clone());
                    self.diff = view.options;
                    if s.work.context.is_some() {
                        self.explorer.origin(s.source.clone(), s.work.view.clone())
                    }
                }
            }
            Command::Review(action) => return app.dispatch(action),
            Command::Palette | Command::Help => {
                self.dialog = Some(Dialog {
                    actions: self.modal_actions(),
                    help: command == Command::Help,
                    ..Dialog::default()
                })
            }
        }
        ControlFlow::Continue(())
    }

    pub fn exit_key(&mut self, app: &App, key: KeyCode) {
        match key {
            KeyCode::Esc => self.exit = None,
            KeyCode::Char('w') if !self.findings.paused => self.exit = Some(Exit::Waiting),
            KeyCode::Char('c') => {
                self.queue_action(app, crate::findings::QueueAction::CancelAll);
                self.exit = Some(Exit::Confirmed);
            }
            _ => (),
        }
    }
    pub fn ready_to_exit(&self) -> bool {
        self.exit == Some(Exit::Confirmed)
            || (self.exit == Some(Exit::Waiting) && !self.findings.running())
    }
    pub fn shortcut_scope(&self, app: &App) -> &'static str {
        match app.state.review.as_ref().map(|v| v.focus) {
            Some(Pane::Files) => "Files",
            Some(Pane::Code) => "Code",
            None if self.inbox_label == "Repositories" => "Repositories",
            None => "Inbox",
        }
    }
    fn assign(&mut self, app: &App, label: &str, key: KeyEvent) -> Result<String, String> {
        let path = self
            .shortcuts
            .as_deref()
            .ok_or("Interface storage unavailable")?;
        let mut shortcuts = settings::shortcuts(path)?;
        let scope = self.shortcut_scope(app);
        let pane = shortcuts.entry(scope.into()).or_default();
        if key.code == KeyCode::Backspace {
            pane.remove(label);
        } else {
            pane.insert(label.into(), key_name(key).ok_or("Unsupported shortcut")?);
        }
        let cfg = self.resolved.as_ref().ok_or("Reload configuration first")?;
        let map = Keymap::custom(&cfg.settings.keyboard, &shortcuts)?;
        settings::save(path, &shortcuts).map_err(|e| format!("Cannot save shortcut: {e}"))?;
        self.map = map;
        Ok(format!("{scope}: {label} updated"))
    }
    pub fn key(&mut self, app: &mut App, key: KeyEvent) -> ControlFlow<()> {
        if self.summary.is_some() && self.dialog.is_none() {
            self.summary_key(key);
            return ControlFlow::Continue(());
        }
        if key.code == KeyCode::Enter && self.feedback.is_some() {
            self.preview_follow_up(app);
            return ControlFlow::Continue(());
        }
        if self.feedback.is_some() {
            self.feedback_key(key.code);
            return ControlFlow::Continue(());
        }
        if self.questions.open {
            self.question_key(app, key.code);
            return ControlFlow::Continue(());
        }
        if let Some((current, i)) = self.preference {
            let n = current.choices().len();
            match key.code {
                KeyCode::Up | KeyCode::Char('k') => {
                    self.preference = Some((current, (i + n - 1) % n))
                }
                KeyCode::Down | KeyCode::Char('j') => {
                    self.preference = Some((current, (i + 1) % n))
                }
                KeyCode::Enter => self.choose_preference(i),
                KeyCode::Esc => self.preference = None,
                _ => (),
            }
            return ControlFlow::Continue(());
        }
        if self.context.is_some() {
            self.context_key(app, key);
            return ControlFlow::Continue(());
        }
        if self.setup.is_some() {
            self.setup_key(app, key);
            return ControlFlow::Continue(());
        }
        if let Some(query) = &mut self.prompt {
            match key.code {
                KeyCode::Tab if let Some(argument) = &mut self.argument => argument.cycle_search(),
                KeyCode::Tab => {
                    if let Some((scope, value)) = query.split_once(' ') {
                        let next = match scope {
                            "find" => "change",
                            "change" => "search",
                            "search" => "find",
                            _ => return ControlFlow::Continue(()),
                        };
                        *query = format!("{next} {value}");
                    }
                }
                KeyCode::Esc => {
                    self.argument = None;
                    self.prompt = None;
                }
                KeyCode::Enter if let Some(argument) = &mut self.argument => {
                    if let Some(action) = argument.accept(query) {
                        self.submitted = Some(action);
                        self.prompt = None;
                        self.argument = None;
                    } else {
                        query.clear();
                    }
                }
                KeyCode::Enter => self.submitted = self.prompt.take(),
                KeyCode::Backspace => {
                    query.pop();
                }
                KeyCode::Char(ch) if (key.modifiers - KeyModifiers::SHIFT).is_empty() => {
                    query.push(ch)
                }
                _ => (),
            }
            return ControlFlow::Continue(());
        }
        if self.inspect {
            if self.integration.is_some() && self.integration_key(app, key.code) {
                return ControlFlow::Continue(());
            }
            match key.code {
                KeyCode::Char('c') if self.stack_info.as_ref().is_some_and(|p| p.combined) => {
                    self.stack_request = Some(StackRequest::Combined);
                    self.inspect = false;
                }
                KeyCode::Enter
                    if let Some(picker) = &self.stack_info
                        && let Some((member, _)) =
                            picker.members.get(self.configuration.row as usize) =>
                {
                    self.stack_request = Some(StackRequest::Member(Box::new(member.clone())));
                    self.inspect = false;
                }
                KeyCode::Esc => self.inspect = false,
                _ if key_name(key).is_some_and(|name| {
                    self.binding(app, Command::Review(Action::Back))
                        .keys
                        .contains(&name)
                }) =>
                {
                    self.inspect = false
                }
                KeyCode::Up | KeyCode::Char('k') => self.configuration.move_by(-1),
                KeyCode::Down | KeyCode::Char('j') => self.configuration.move_by(1),
                _ => (),
            }
            if !self.inspect {
                self.local.comparing = false;
                self.close_integration();
                self.stack_info = None;
                self.readiness = None;
                self.checking = None;
            }
            return ControlFlow::Continue(());
        }
        if self.dialog.is_some() {
            if let Some(label) = self.dialog.as_mut().unwrap().assigning.take() {
                if key.code != KeyCode::Esc {
                    let notice = self.assign(app, label, key).unwrap_or_else(|e| e);
                    self.dialog.as_mut().unwrap().shortcut_notice = notice;
                }
                return ControlFlow::Continue(());
            }
            let results = self.results(app);
            let count = results.len();
            let label = results
                .get(self.dialog.as_ref().unwrap().selected)
                .map(|b| b.label);
            let choice = results
                .get(self.dialog.as_ref().unwrap().selected)
                .map(|b| b.command);
            let dialog = self.dialog.as_mut().unwrap();
            dialog.shortcut_notice.clear();
            dialog.focused = None;
            match key.code {
                KeyCode::F(2) if dialog.actions.is_empty() && !self.board.visible => {
                    dialog.assigning = label
                }
                KeyCode::Tab | KeyCode::BackTab => self.cycle_category(
                    app,
                    key.code == KeyCode::BackTab || key.modifiers.contains(KeyModifiers::SHIFT),
                ),
                KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                    dialog.query.clear();
                    dialog.selected = 0;
                }
                KeyCode::Esc => self.dialog = None,
                KeyCode::Enter => {
                    if let Some(command) = choice {
                        return self.invoke(app, command);
                    }
                }
                KeyCode::Up => dialog.selected = dialog.selected.saturating_sub(1),
                KeyCode::Down => {
                    dialog.selected = (dialog.selected + 1).min(count.saturating_sub(1))
                }
                KeyCode::Backspace => {
                    dialog.query.pop();
                    dialog.selected = 0;
                }
                KeyCode::Char(c) if (key.modifiers - KeyModifiers::SHIFT).is_empty() => {
                    dialog.query.push(c);
                    dialog.selected = 0;
                }
                _ => (),
            }
        } else if let Some(i) = app.state.index(&app.changes)
            && let Some(v) = &mut app.state.review
            && v.focus == Pane::Code
            && let Some(file) = app.changes[i].files.get(v.open)
            && (matches!(key.code, KeyCode::Up | KeyCode::Down)
                && key.modifiers == KeyModifiers::SHIFT
                || matches!(key.code, KeyCode::Char('H' | 'V' | 'v')))
        {
            match key.code {
                KeyCode::Char('v') => {
                    if v.visual {
                        v.clear_range()
                    } else if !file.lines.is_empty() {
                        v.visual = true;
                        v.origin = Some(v.line)
                    }
                }
                KeyCode::Char(ch) => {
                    if let Err(e) = v.region(file, ch == 'V') {
                        self.notice = e.into()
                    }
                }
                _ => v.extend(file, key.code == KeyCode::Up),
            }
        } else if self.inbox_label == "Repositories" && self.repository_key(app, key) {
            return ControlFlow::Continue(());
        } else if let Some(name) = key_name(key) {
            if key.code == KeyCode::Esc && (!self.sequence.is_empty() || self.count > 0) {
                self.sequence.clear();
                self.count = 0;
                return ControlFlow::Continue(());
            }
            if self.map.vim
                && self.sequence.is_empty()
                && let Ok(n) = name.parse::<usize>()
            {
                self.count = (self.count * 10 + n).min(999);
                return ControlFlow::Continue(());
            }
            if !self.sequence.is_empty() {
                self.sequence.push(' ');
            }
            self.sequence.push_str(&name);
            let bindings = self.map.for_view(app, self.inbox_label == "Repositories");
            if let Some(b) = bindings.iter().find(|b| b.keys.contains(&self.sequence)) {
                let command = b.command;
                self.sequence.clear();
                let count = std::mem::take(&mut self.count);
                if matches!(command, Command::Review(Action::Up | Action::Down)) {
                    for _ in 1..count {
                        self.invoke(app, command)?;
                    }
                }
                return self.invoke(app, command);
            }
            let prefix = format!("{} ", self.sequence);
            if !bindings
                .iter()
                .flat_map(|b| &b.keys)
                .any(|k| k.starts_with(&prefix))
            {
                self.sequence.clear();
                self.count = 0;
            }
        }
        ControlFlow::Continue(())
    }
    fn repository_key(&mut self, app: &mut App, key: KeyEvent) -> bool {
        if !(key.modifiers - KeyModifiers::SHIFT).is_empty() {
            return false;
        }
        match key.code {
            KeyCode::Esc | KeyCode::Backspace if self.picker.searching => {
                self.picker.erase(app, key.code == KeyCode::Esc)
            }
            KeyCode::Left | KeyCode::Right => {
                if let Some(i) = app.state.index(&app.changes)
                    && self.picker.collapsed(&app.changes[i]).is_some()
                        == (key.code == KeyCode::Right)
                {
                    self.picker.toggle(app, i);
                }
            }
            KeyCode::Char('/') if !self.picker.searching => self.picker.append(app, ""),
            KeyCode::Char(ch)
                if ch.is_ascii_graphic()
                    && (self.picker.searching
                        || (!matches!(ch, 'q' | 'r' | 'P' | ':' | '?')
                            && !self.map.vim
                            && !self.map.for_view(app, true).iter().any(|b| {
                                b.disabled(app, self).is_none() && b.keys.contains(&ch.to_string())
                            }))) =>
            {
                self.picker.append(app, &ch.to_string())
            }
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rednib_infra::Demo;
    fn press(c: &mut Controls, app: &mut App, code: KeyCode) {
        assert!(c.key(app, KeyEvent::from(code)).is_continue());
    }
    #[test]
    fn closing_readiness_rejects_late_results() {
        let Some(root) = std::env::var_os("REDNIB_CHECK_FIXTURE") else {
            let home = tempfile::tempdir().unwrap();
            let mut child = std::process::Command::new(std::env::current_exe().unwrap());
            child
                .env_clear()
                .env("HOME", home.path())
                .env("PATH", home.path())
                .env("REDNIB_CHECK_FIXTURE", home.path());
            child.envs(std::env::vars_os().filter(|(key, _)| key == "LLVM_PROFILE_FILE"));
            assert!(
                child
                    .args([
                        "--exact",
                        "controls::tests::closing_readiness_rejects_late_results"
                    ])
                    .status()
                    .unwrap()
                    .success()
            );
            return;
        };
        use std::os::unix::fs::PermissionsExt;
        let binary = std::path::Path::new(&root).join("opencode");
        std::fs::write(&binary,r#"#!/bin/sh
case "$*" in
  'auth list --format json --standalone') echo '[{"id":"openai","connections":[{"type":"credential","method":"oauth","label":"private"}]}]' ;;
  'models --standalone') echo openai/review; echo other/private ;;
  *) exit 1 ;;
esac
"#).unwrap();
        std::fs::set_permissions(&binary, std::fs::Permissions::from_mode(0o700)).unwrap();
        let mut app = App::load(&Demo);
        let mut c = Controls::default();
        press(&mut c, &mut app, KeyCode::Enter);
        let home = tempfile::tempdir().unwrap();
        let path = home.path().join("config.toml");
        std::fs::write(&path, "[invalid").unwrap();
        c.config = Some(path);
        let _ = c.invoke(&mut app, Command::Readiness);
        let start = std::time::Instant::now();
        while !c.readiness_poll() {
            assert!(start.elapsed() < std::time::Duration::from_secs(2));
            std::thread::yield_now();
        }
        assert!(c.readiness.as_ref().unwrap().contains("Cannot verify"));
        press(&mut c, &mut app, KeyCode::Esc);
        std::fs::write(home.path().join("valid.md"), "private criteria").unwrap();
        std::fs::write(c.config.as_ref().unwrap(), "[review]\nmodel='openai/review'\ncriteria=['valid.md','private/missing.md']\nskills=['code-review','private/team/SKILL.md','accessibility']").unwrap();
        let _ = c.invoke(&mut app, Command::Readiness);
        while !c.readiness_poll() {
            assert!(start.elapsed() < std::time::Duration::from_secs(4));
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let text = c.readiness.as_ref().unwrap();
        assert!(text.contains("Criteria #2") && !text.contains("Criteria #1"));
        assert!(
            text.contains("openai/review listed / access unverified")
                && text.contains("Managed execution disabled")
        );
        assert!(
            text.contains("Skill #1 · code-review")
                && text.contains("Skill #2 unavailable")
                && text.contains("Skill #3 · accessibility")
        );
        assert!(!text.contains(home.path().to_str().unwrap()));
        assert!(
            text.contains("OAuth found") && !text.contains("private"),
            "{text}"
        );
        let cli = std::path::Path::new(&root).join("claude");
        std::fs::write(
            &cli,
            r#"#!/bin/sh
case "$*" in
  --version) echo '2.1.3 (Claude Code)' ;;
  --help) echo '--print' ;;
  *) exit 1 ;;
esac"#,
        )
        .unwrap();
        std::fs::set_permissions(&cli, std::fs::Permissions::from_mode(0o700)).unwrap();
        std::fs::write(
            c.config.as_ref().unwrap(),
            r#"
[workspace]
github="sam"
gitlab="sam"
[workspace.review]
agent="claude"
model="sonnet"
[workspace.overrides."studio/tools/editor".writing]
model="haiku"
[workspace.overrides."org/bad".writing]
model="private/invalid"
[workspace.overrides."org/api".review]
agent="opencode"
model="openai/review"
[workspace.overrides."org/unknown".review]
agent="unknown"
"#,
        )
        .unwrap();
        for (project, expected) in [
            ("studio/tools/editor", "Writer: haiku"),
            ("org/editor", "Writer: sonnet"),
            ("org/bad", "Writer: invalid Claude model"),
            ("org/api", "OAuth found"),
            ("org/unknown", "Unknown agent"),
        ] {
            press(&mut c, &mut app, KeyCode::Esc);
            let i = app.state.index(&app.changes).unwrap();
            app.changes[i].project = project.into();
            c.gitlab = project.starts_with("studio/");
            let _ = c.invoke(&mut app, Command::Readiness);
            let start = std::time::Instant::now();
            while !c.readiness_poll() {
                assert!(start.elapsed().as_secs() < 4);
                std::thread::yield_now();
            }
            let status = c.readiness.as_ref().unwrap();
            assert!(status.contains(expected), "{status}");
            if expected.starts_with("Writer") {
                assert!(!status.contains("private"));
                let mut term =
                    ratatui::Terminal::new(ratatui::backend::TestBackend::new(120, 36)).unwrap();
                term.draw(|f| crate::ui::draw(f, &app, &mut c, &mut crate::mouse::Hits::default()))
                    .unwrap();
                let rendered = term
                    .backend()
                    .buffer()
                    .content
                    .iter()
                    .map(|s| s.symbol())
                    .collect::<String>();
                assert!(rendered.contains("Agent readiness") && rendered.contains(expected));
                let status = c.readiness.as_ref().unwrap();
                assert!(
                    status.contains("Claude Code 2.1.3 missing --model")
                        && status.contains("Review: sonnet")
                        && !status.contains("OAuth")
                );
            }
        }
        let (tx, rx) = std::sync::mpsc::channel();
        c.checking = Some(Checking {
            result: rx,
            probe: Default::default(),
        });
        assert!(!c.readiness_poll());
        press(&mut c, &mut app, KeyCode::Esc);
        assert!(tx.send("obsolete".into()).is_err());
        assert!(!c.inspect && c.readiness.is_none() && !c.readiness_poll());
        c.checking = Some(Checking {
            result: std::sync::mpsc::channel().1,
            probe: Default::default(),
        });
        assert!(c.readiness_poll() && c.readiness.unwrap().contains("interrupted"));
    }
    #[test]
    fn note_and_search_keys_are_independent() {
        for preset in [settings::Preset::Standard, settings::Preset::Vim] {
            let mut app = App::load(&Demo);
            let mut c = Controls::default();
            let mut settings = settings::Settings::default();
            settings.keyboard.preset = preset;
            c.configure(&settings).unwrap();
            press(&mut c, &mut app, KeyCode::Enter);
            for (code, mods, action) in [
                (KeyCode::Char('a'), KeyModifiers::NONE, "instruction"),
                (KeyCode::Char('n'), KeyModifiers::NONE, "note"),
                (KeyCode::F(3), KeyModifiers::NONE, "next"),
                (KeyCode::F(3), KeyModifiers::SHIFT, "previous"),
            ] {
                let _ = c.key(&mut app, KeyEvent::new(code, mods));
                assert_eq!(c.submitted.take().as_deref(), Some(action));
            }
        }
    }
    #[test]
    fn scoped_sequences_counts_and_rejected_reload() {
        use KeyCode::*;
        let mut app = App::load(&Demo);
        let mut c = Controls::default();
        let mut settings = settings::Settings::default();
        settings.keyboard.preset = settings::Preset::Vim;
        settings
            .keyboard
            .inbox
            .insert("Open".into(), vec!["g o".into()]);
        settings
            .keyboard
            .bindings
            .insert("Toggle preview".into(), vec![]);
        c.configure(&settings).unwrap();
        settings
            .keyboard
            .inbox
            .insert("Quit".into(), vec!["g".into()]);
        assert!(c.configure(&settings).is_err());
        for key in [
            Enter,
            Char('p'),
            Char('2'),
            Char('j'),
            Char('g'),
            Char('o'),
            Char('h'),
        ] {
            press(&mut c, &mut app, key);
        }
        assert_eq!(app.state.selected, Some(395));
        assert!(!app.state.preview_hidden);
        assert_eq!(app.state.review.unwrap().focus, Pane::Files);
    }

    #[test]
    fn task_palette_priorities() {
        let mut app = App::load(&Demo);
        let mut c = Controls {
            connected_inbox: true,
            selected_pin: Some(false),
            ..Default::default()
        };
        c.findings.demo = true;
        let _ = c.invoke(&mut app, Command::Palette);
        let first = |c: &Controls, app: &App, n| {
            c.results(app)
                .iter()
                .take(n)
                .map(|b| b.label)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            first(&c, &app, 4),
            ["Open", "Start agent review", "Filter inbox", "Toggle pin"]
        );
        press(&mut c, &mut app, KeyCode::Down);
        c.sync_palette(&app);
        let member = rednib_core::inbox::Membership {
            origin: Default::default(),
            number: 2,
            id: 2,
            position: 1,
            size: 2,
            base: "main".into(),
            revision: "a".repeat(40).try_into().unwrap(),
        };
        app.changes[0].inbox_row = Some(rednib_core::inbox::Row {
            stack: Some(member),
            ..Default::default()
        });
        c.sync_palette(&app);
        assert_eq!(
            first(&c, &app, 2),
            ["Continue stack review", "Stack overview"]
        );
        assert_eq!(
            c.results(&app)[c.dialog.as_ref().unwrap().selected].command,
            Command::StartAgent
        );
        app.changes[0].inbox_row = None;
        c.inbox_label = "Repositories";
        assert_eq!(first(&c, &app, 2), ["Open", "Search repositories"]);
        c.inbox_label = "Inbox";
        press(&mut c, &mut app, KeyCode::Esc);
        press(&mut c, &mut app, KeyCode::Enter);
        let _ = c.invoke(&mut app, Command::Palette);
        assert_eq!(first(&c, &app, 2), ["Draft comment", "Private note"]);
        app.state.review.as_mut().unwrap().focus = Pane::Files;
        assert_eq!(first(&c, &app, 2), ["Open", "Filter files"]);
        app.state.review.as_mut().unwrap().focus = Pane::Code;
        c.board.visible = true;
        c.board.preview = true;
        assert_eq!(
            first(&c, &app, 4),
            ["Comment only", "Approve", "Request changes", "Edit summary"]
        );
        c.board.preview = false;
        c.board.receipts = true;
        assert!(first(&c, &app, 2).contains(&"Publication receipts"));
        c.board.receipts = false;
        c.board.data = Some(rednib_core::discussion::Discussion {
            threads: vec![rednib_core::discussion::Thread {
                id: "active".into(),
                viewer_can_reply: true,
                ..Default::default()
            }],
            ..Default::default()
        });
        assert_eq!(first(&c, &app, 1), ["Reply to thread"]);
        assert!(c.submitted.is_none() && !c.sending() && !c.findings.running());
    }
    #[test]
    fn gitlab_palette_hides_unsupported_corrections() {
        let mut app = App::load(&Demo);
        let mut c = Controls::default();
        press(&mut c, &mut app, KeyCode::Enter);
        c.gitlab = true;
        c.board.data = Some(Default::default());
        let _ = c.invoke(&mut app, Command::Palette);
        c.dialog.as_mut().unwrap().query = "Withdraw approval".into();
        assert!(c.results(&app).is_empty());
        c.board
            .data
            .as_mut()
            .unwrap()
            .reviews
            .push(Default::default());
        assert_eq!(c.results(&app).len(), 1);
    }
    #[test]
    fn palette_arguments_cancel_and_never_confirm_on_empty_enter() {
        use KeyCode::*;
        let mut app = App::load(&Demo);
        let mut c = Controls::default();
        press(&mut c, &mut app, Enter);
        let choose = |c: &mut Controls, app: &mut App, query: &str| {
            let _ = c.invoke(app, Command::Palette);
            c.dialog.as_mut().unwrap().query = query.into();
            press(c, app, Enter);
        };
        choose(&mut c, &mut app, "Discard local review");
        press(&mut c, &mut app, Enter);
        assert!(c.argument.as_ref().unwrap().confirming());
        press(&mut c, &mut app, Esc);
        assert!(c.submitted.is_none() && !c.overlay());
        choose(&mut c, &mut app, "Convert annotation");
        for key in [Char('2'), Enter, Char('n'), Esc] {
            press(&mut c, &mut app, key);
        }
        assert!(c.submitted.is_none() && !c.overlay());
        choose(&mut c, &mut app, "Find in file");
        for key in [Char('x'), Tab, Enter] {
            press(&mut c, &mut app, key);
        }
        assert_eq!(c.submitted.as_deref(), Some("change x"));
    }

    #[test]
    fn search_filters_by_category_description_and_shortcut() {
        use KeyCode::*;
        let mut app = App::load(&Demo);
        let mut c = Controls::default();
        press(&mut c, &mut app, Enter);
        let _ = c.invoke(&mut app, Command::Palette);
        press(&mut c, &mut app, Tab);
        assert_eq!(c.dialog.as_ref().unwrap().category, Some("Search"));
        assert!(c.results(&app).iter().all(|b| b.category() == "Search"));
        for ch in "pinned repository".chars() {
            press(&mut c, &mut app, Char(ch));
        }
        assert_eq!(c.results(&app)[0].command, Command::FindRepo);
        press(&mut c, &mut app, BackTab);
        assert_eq!(c.dialog.as_ref().unwrap().category, None);
        assert_eq!(c.dialog.as_ref().unwrap().query, "pinned repository");
        let _ = c.key(&mut app, KeyEvent::new(Char('u'), KeyModifiers::CONTROL));
        assert!(c.dialog.as_ref().unwrap().query.is_empty());
        for ch in "ctrl+alt+f".chars() {
            press(&mut c, &mut app, Char(ch));
        }
        assert_eq!(c.results(&app)[0].command, Command::FindChange);
        assert!(c.submitted.is_none());
    }

    #[test]
    fn confirmation_timing_respects_explicit_zero_and_preserves_errors() {
        let mut c = Controls::default();
        c.confirm_action("Saved");
        c.confirmation.as_mut().unwrap().1 -= std::time::Duration::from_secs(3);
        assert!(c.expire_confirmation());
        let home = tempfile::tempdir().unwrap();
        let path = home.path().join("settings.toml");
        std::fs::write(&path, "[appearance]\nconfirmation_seconds=10\n[workspace.overrides.'org/ui'.appearance]\nconfirmation_seconds=0").unwrap();
        c.config = Some(path.clone());
        c.reload();
        c.confirm_action("Saved");
        c.confirmation.as_mut().unwrap().1 -= std::time::Duration::from_secs(4);
        assert!(!c.expire_confirmation());
        c.repository = Some("org/ui".into());
        c.reload();
        c.confirmation.as_mut().unwrap().1 -= std::time::Duration::from_secs(12);
        assert!(!c.expire_confirmation());
        assert_eq!(c.feedback(), "Saved");
        std::fs::write(path, "[appearance]\nconfirmation_seconds=-1").unwrap();
        c.reload();
        assert!(!c.expire_confirmation());
        assert!(!c.notice.is_empty());
        assert_eq!(c.feedback(), c.notice);
    }

    #[test]
    fn enabled_keyboard_actions_are_discoverable_by_display_name() {
        for preset in [settings::Preset::Standard, settings::Preset::Vim] {
            let mut settings = settings::Settings::default();
            settings.keyboard.preset = preset;
            let mut c = Controls::default();
            c.configure(&settings).unwrap();
            let mut app = App::load(&Demo);
            for screen in ["Repositories", "Inbox", "Code", "Files"] {
                c.inbox_label = screen;
                if screen == "Code" {
                    let _ = app.dispatch(Action::Open);
                }
                if screen == "Files" {
                    app.state.review.as_mut().unwrap().focus = Pane::Files;
                }
                let before = app.state.clone();
                let actions: Vec<_> = c
                    .available(&app)
                    .iter()
                    .map(|b| (b.command, b.display_label(&c), b.disabled(&app, &c)))
                    .collect();
                for (command, label, reason) in actions {
                    assert!(!label.trim().is_empty());
                    if let Some(reason) = reason {
                        assert!(!reason.trim().is_empty(), "{screen}: {label}");
                        continue;
                    }
                    c.dialog = Some(Dialog {
                        help: command == Command::Queue,
                        query: label.into(),
                        ..Default::default()
                    });
                    let results = c.results(&app);
                    assert!(
                        results.iter().any(|b| b.command == command),
                        "{screen}: {label}"
                    );
                    assert_eq!(results[0].display_label(&c), label);
                    c.dialog = None;
                }
                assert_eq!(app.state, before);
                assert!(c.submitted.is_none());
            }
        }
    }

    #[test]
    fn command_search_is_inert_until_invocation() {
        use KeyCode::*;
        let mut app = App::load(&Demo);
        let mut c = Controls::default();
        let before = app.state.clone();
        for key in [Char('?'), Char('q'), Esc] {
            press(&mut c, &mut app, key);
        }
        assert_eq!(before, app.state);
        let _ = c.invoke(&mut app, Command::Palette);
        for key in [Char('b'), Char('a'), Char('c'), Char('k'), Enter] {
            press(&mut c, &mut app, key);
        }
        assert!(c.dialog.is_some());
        press(&mut c, &mut app, Esc);
        let _ = c.invoke(&mut app, Command::Palette);
        for key in [Char('o'), Char('p'), Char('n'), Enter] {
            press(&mut c, &mut app, key);
        }
        assert!(app.state.review.is_some());
        assert!(c.dialog.is_none());
    }
}
