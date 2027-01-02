# Reviewer experience and command palette

These requirements apply from the initial release. Use progressive disclosure: put the common action beside the work, and keep advanced options discoverable without requiring setup.

## Everyday workflows

| Task | Common path | Available on demand |
| --- | --- | --- |
| First use | Connect an account, choose repositories, start reviewing. | Import settings, manage workspaces, change discovery rules or configure agents. |
| Triage | Show Inbox, My changes and History. Show the primary reason each change needs attention. | Other reasons, saved views, filters, columns and sorting. |
| Resume | Open a change, work, close it and return to the same place. Save automatically. | Pause, complete locally, export, discard or inspect history. |
| Annotate | Write in one editor. Choose Add to review, Ask AI or Private note without losing text. Keep the destination visible. | Classification, suggested code, rewriting and direct destination shortcuts. |
| Start an AI review | Show the configured defaults compactly. Start in one deliberate action when access and context are already approved. | Inspect instructions, change profile, add guidance or customize scope. |
| Review a batch | Select changes, confirm eligible runs once, then open results from the inbox as they arrive. | Exclusion details, overrides, scheduling and queue controls. |
| Ask a question | Offer Ask now and Save for later. Group questions into Pending, Investigating and Answered. Keep unanswered work visible. | Detailed outcomes, attachments, steering, scheduling and second opinions. |
| Assess findings | Accept, Dismiss or Investigate. Stay on the current finding by default. Add to review approves wording and creates a draft. | Secondary dispositions, evidence, writing styles and automatic advancement. |
| Explore code | Fetch context as needed. Announce new commits with Review changes while preserving focus. | Comparisons, local storage, offline preparation and reassessment. |
| Submit feedback | Show the target, publishing identity, outgoing feedback, selected verdict and exceptions together. Require explicit confirmation. | Detailed progress, full readiness report and comment navigation. |

Keep configuration available through files and share effective settings across the CLI, TUI and future GUI. Reviewers can [assign shortcuts in Commands](interaction.md#keyboard-and-editing) and edit bindings in files. Use consistent names and behavior across entry points. Preserve focus, selections and unfinished text when background work completes. Surface blockers at the affected action. Keep sensitive access, large downloads, uncertain comment placement, stale revisions, destructive operations and publication subject to their existing safeguards.

## Searchable command palette

With an empty search, Commands puts the next actions for the current pane first. Code starts with local annotations, a matching finding or unfinished text. Submission starts with the verdict and summary. Publication receipts prioritize verification. Typing a query searches all available categories. Tab cycles categories.

Make every supported reviewer action discoverable by name from anywhere in the TUI. Show how to open the palette in help and expose a configurable shortcut in both keyboard presets. Show active bindings alongside results when assigned. Prioritize commands relevant to the current selection. Explain why an unavailable command cannot run.

Opening, searching and highlighting commands have no side effects. Dismissing the palette restores the prior focus, selection and editor contents. Invoking a command follows the same permissions, confirmation and recovery rules as its direct action. For example, choosing **Submit review** opens the submission preview. It cannot publish immediately.

## Prototype checks

- With the standard keyboard preset and no agent installed, connect a verified account, open a diff, comment and preview the review without naming a workspace or managing session state.
- From an unfinished comment, find an advanced command without knowing its shortcut. Cancel and verify the text, selection and focus are intact.
- Start a batch with one ineligible change. Confirm the remaining changes together. Open a completed result without visiting queue management. Verify later results leave the current finding in focus.
- Accept a finding, inspect the wording and choose **Add to review** once. Verify the draft stays local until final confirmation. Repeat with automatic advancement enabled.
