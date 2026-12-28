# RedNib

RedNib lets reviewers inspect proposed changes, ask an agent for feedback, and submit reviews from the terminal.

## Language

**Workspace**:
A named collection of connections and repositories with its own review policies and local review sessions. The same repository can belong to multiple workspaces independently.

**Connection**:
A workspace's authenticated relationship with one account on a repository provider. A workspace can have multiple connections to the same provider.

**Active workspace**:
The workspace currently displayed to the reviewer. A running review stays with the workspace where it started.

**Managed repository cache**:
RedNib's local collection of Git objects for one repository in one workspace. Reviews share the cache independently of the developer's own clone.

**Managed worktree**:
A disposable checkout of a pinned revision that RedNib maintains for tools requiring files on disk.

**Offline preparation**:
A reviewer's explicit selection of content to download and retain for use without a connection.

**Workspace policy**:
Limits the reviewer configures locally for a workspace, including which agents, providers and models may receive code. A repository can tighten these limits.

**Review profile**:
A named, reusable set of review criteria that a reviewer can select for a proposed change.

**Execution mode**:
How RedNib limits agent access during a review. Managed restricts the agent to approved review capabilities. Native, planned for a later release, delegates permissions to the installed agent.

**Effective criteria**:
The combined instructions for a specific agent review, including mandatory workspace criteria and any instructions the reviewer adds for that change.

**Proposed change**:
A GitHub pull request or GitLab merge request submitted for review.

**Discovery mode**:
A way to find proposed changes, such as direct requests or team requests. Each mode can include ready changes, drafts or both.

**Discovery rules**:
The combination of sources, modes and filters that determines which changes a workspace monitors.

**Saved view**:
A named, reusable selection of changes already discovered in a workspace.

**Temporary filter**:
A condition that narrows the current view without changing its saved definition.

**Adjusted review size**:
The number of changed lines remaining after the reviewer's configured file exclusions.

**Followed change**:
A proposed change the reviewer explicitly tracks, even when it falls outside the usual discovery rules.

**Attention reason**:
An event or condition that calls for the reviewer's attention. A proposed change can have several at once, such as a direct reply and a new review request.

**Seen**:
The reviewer has opened the proposed change. Opening it alone does not start a review.

**Review session**:
A reviewer's local record of one round of review on a proposed change. Only one session can be unfinished for the same workspace, reviewer and change. A later round links to the previous session.

**Pinned comparison**:
The exact source, target and comparison base revisions selected for review. New commits leave this comparison in place until the reviewer updates it.

**Incremental comparison**:
The differences between a selected earlier revision and a later one, such as the changes since the last published review.

**Annotation anchor**:
The revision and location an annotation refers to. When an annotation moves, its original anchor remains available.

**Reconciliation**:
Checking which review progress and annotations still apply after a revision changes, and deciding what to do about uncertain matches.

**Annotation**:
A reviewer’s comment, instruction or note attached to a proposed change, file, hunk, line or range.

**Draft review comment**:
An annotation the reviewer intends to publish with the review. It remains local until the reviewer submits it.

**AI instruction**:
An annotation directing an agent to investigate a question or check specific code. The reviewer can ask immediately or save the instruction for a later run. It stays out of the published review.

**Private note**:
An annotation for the reviewer alone. The reviewer can explicitly copy or convert it to an AI instruction or draft review comment.

**Agent run**:
One AI investigation within a review session, with its own instructions, model, status and findings. Runs can overlap across proposed changes.

**Local completion**:
Finishing a review session without publishing feedback. Any outstanding review request on the host remains open.

**Published review**:
Feedback the reviewer has submitted to GitHub or GitLab. Anyone with access can read it on the proposed change from another machine.

**Review criteria**:
Instructions the reviewer gives an agent about what to check. They can apply across reviews or to a single proposed change.

**Finding**:
An observation from an agent for the reviewer to evaluate. The reviewer decides whether to turn it into a comment.
