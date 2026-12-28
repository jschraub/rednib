# RedNib

RedNib lets reviewers inspect proposed changes, ask an agent for feedback, and submit reviews from the terminal.

## Language

**Workspace**:
A named collection of connections and repositories with its own review policies and local review sessions. The same repository can belong to multiple workspaces independently.

**Connection**:
A workspace's authenticated relationship with one account on a repository provider. A workspace can have multiple connections to the same provider.

**Active workspace**:
The workspace currently displayed to the reviewer. A running review stays with the workspace where it started.

**Workspace policy**:
The limits a workspace places on review choices, including which agents, providers and models may receive code. A repository can tighten these limits.

**Review profile**:
A named, reusable set of review criteria that a reviewer can select for a proposed change.

**Effective criteria**:
The combined instructions for a specific agent review, including mandatory workspace criteria and any instructions the reviewer adds for that change.

**Proposed change**:
A GitHub pull request or GitLab merge request submitted for review.

**Review session**:
A reviewer's work in progress on a proposed change. It stays on the machine where the reviewer started it.

**Published review**:
Feedback the reviewer has submitted to GitHub or GitLab. Anyone with access can read it on the proposed change from another machine.

**Review criteria**:
Instructions the reviewer gives an agent about what to check. They can apply across reviews or to a single proposed change.

**Finding**:
An observation from an agent for the reviewer to evaluate. The reviewer decides whether to turn it into a comment.
