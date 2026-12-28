# RedNib

RedNib lets reviewers inspect proposed changes, ask an agent for feedback, and submit reviews from the terminal.

## Language

**Workspace**:
A named collection of repositories with its own credentials, review criteria, and permitted agents. A reviewer can keep work and personal reviews in separate workspaces.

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
