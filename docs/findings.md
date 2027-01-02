# Review criteria and findings

[Decision history](https://github.com/jschraub/rednib/issues/10) · [Review sessions](sessions.md) · [Agent permissions](agents.md)

## Choose what to review

Start a review with configured defaults in one action. Offer a detailed preview of the effective criteria, scope, pending questions and context before launch. Preserve [batch confirmation and eligibility checks](inbox.md#start-agent-reviews-from-the-inbox).

Profiles combine four independent choices. For example, investigate thoroughly but report only significant concerns.

| Choice | Options |
| --- | --- |
| Depth | Quick, Standard, Thorough |
| Focus | Correctness, maintainability, architecture, error handling, performance, security, testing, documentation, requirements |
| Finding scope | Changed lines, change-related (default), broader context |
| Reporting selectivity | Critical only, Significant, Balanced (default), Detailed, Exhaustive |

The default Standard review covers correctness, maintainability, error handling and testing. Quick sanity check combines Quick depth with Significant reporting on correctness and error handling. Comprehensive review uses Thorough depth and Detailed reporting across applicable areas. Offer focused presets for architecture, performance, security, test coverage, documentation and requirements. Positive observations are off by default. When enabled, keep specific, evidence-backed praise separate.

## Named review profiles

In **Review setup**, select `standard`, `quick`, `comprehensive`, `architecture`,
`performance`, `security`, `testing`, `documentation`, `requirements` or a custom
name. The source column identifies the winning scope or profile for each choice.
**Built-in profile** temporarily ignores changes in the selected built-in's
profile table for this review. **Review choices** clears individual overrides
and restores configured defaults while keeping the private brief.

Use `depth`, `focus`, `scope`, `reporting` and `positive` in a review or
profile table. Write multiword values in lowercase with hyphens, for example
`error-handling`, `changed-lines`, `change-related`, `broader-context` and
`critical-only`. `rednib config schema` lists all accepted choices.

V1 supports built-in and custom named profiles. Select a profile by name. A custom profile sets only the fields it needs. Other fields keep their ordinary review defaults. Profiles cannot inherit from other profiles. To reuse a profile as a starting point, copy its settings.

```toml
[review]
agent = "opencode"
skills = ["code-review"]

[profiles.backend]
depth = "thorough"
focus = ["correctness", "security"]

[workspace.overrides."sam/api".review]
profile = "backend"
```

Here `backend` keeps the configured agent and skill. Switching to Quick removes the backend-specific depth and focus. Resolve only the selected profile. Apply its values at the scope where it was selected, then apply direct settings at that scope. More specific overrides still win.

Ship built-ins without generating files. `[profiles.standard]` overrides the specified built-in fields. To reset, identify the override and let the reviewer remove it, preserving custom profiles and read-only files. Reference existing Markdown and installed skills [at launch](workspaces.md#authenticate-and-handle-failures). Instructions about writing code cannot authorize tool execution.

Use the [resolved criteria list](workspaces.md#resolve-preferences). Express path-specific guidance in Markdown or skills. For example, ask the agent to check deployment ordering and related Rust callers whenever a migration changes. Show sources so reviewers can resolve ambiguous instructions.

Keep the editable review brief separate from the author's description, line questions and public summary. Add session guidance, one-run instructions and line questions to the selected criteria. For reusable instructions, reference Markdown from configuration.

In **Review setup**, the profile names its source. Individual changes show **Override**. Use **Review choices** to reset them. Before starting, use Page Down to inspect the selected patches, revisions, private inputs and guidance. The batch preview lists skipped changes with reasons. Esc cancels the launch. Configured guidance is read again at launch, so check the preview again if those files change.

## Investigate a question

Accept questions, hypotheses and instructions in ordinary language. Include the pinned selection, surrounding context and relevant diff. Support multiple references across files and explicitly selected conversations. Offer **Ask now** and **Save for later** in the same editor. Let reviewers edit, reorder, remove and run pending questions individually or together. Include them by default in full reviews with individual opt-outs.

During a run, offer a separate investigation, queued follow-up or deferral. Add instructions to the running review only when supported and acknowledged. Preserve unanswered questions. Filter investigations by status, file, agent and revision.

Track each answer independently of run success. An agent can confirm or disprove a concern, explain behavior, answer partially, report inconclusive evidence or identify a blocker. Distinguish these from execution failure. An answer can produce zero or more findings.

Preserve conversation context for follow-ups. Default second opinions to independent assessment. Offer editable prompts to challenge a claim, find contradictory evidence, check callers or tests, compare prior behavior or verify requirements. Open validated references at the pinned revision and preserve navigation history. Flag unverifiable locations. When code changes, retain the old answer and offer explicit reassessment. Turn selected answers into findings, notes, comments or summary material.

## Present evidence

RedNib validates each OpenCode `text` part independently. A complete response
contains `findings` and can include `covered` paths and `limitations`. Coverage
is agent-reported. An omitted path is not evidence that it was reviewed.

Each finding needs an approved patch path, `Before` or `After` side, positive
inclusive `first` and `last` lines, severity, confidence, category, message,
evidence, remedy and a list of limitations. Every line must exist on that
side of the approved patch. Invalid entries remain readable as fragments.
They cannot become actionable findings. Retries start a new response and
retain previous evidence. Only a valid empty response followed by successful
completion can report an empty review.

By default report concerns introduced or worsened by the change, assumptions it invalidates and necessary changes it omits. Explain the triggering conditions, practical consequence, supporting references and possible remedy. Label speculation. Record:

- Severity: Critical, High, Medium, Low or Informational.
- Agent-reported confidence: High, Medium, Low or Unknown. Only the reviewer decides whether an issue blocks approval.
- One primary category and optional tags. Support custom categories alongside the focus areas, concurrency, data integrity, compatibility, accessibility, conventions and Other.

Offer inline indicators, a collapsible panel and compact or full-screen views. Show concise summaries with expandable evidence. Group by severity by default and navigate in source order within a file. Remember grouping, ordering and expansion preferences. Show each validated finding as it arrives without moving focus.

Group likely duplicates conservatively using locations, categories and evidence. Preserve each original. Allow splitting, confirming, selecting evidence and combining feedback. Surface conflicting conclusions where identifiable and allow manual flags. Compare evidence without voting. Keep usable results of interrupted runs clearly labeled. Distinguish no actionable findings from incomplete review. Show limitations, reliable coverage counts and reported omissions. Offer optional severity and count limits with no default hard cap.

## Work through findings

Show **Needs review**, **Investigating** and **Handled**. Keep the detailed dispositions available as filters. A finding's disposition and the state of any proposed wording are independent.

| Primary action | Default behavior |
| --- | --- |
| Accept | Agree with the concern and request wording. Stay on this finding. |
| Dismiss | Move to Handled without requiring a reason. |
| Investigate | Keep the concern open for follow-up. |

Offer secondary actions through **More** and direct shortcuts: write manually, include in summary, accept without comment, save a private note, mark blocking, flag false positive, link duplicate, mark addressed, seek a second opinion or add guidance. Saving a note is independent of disposition.

Support skip, previous, undo and reopen. Allow dismissal for an occurrence, session or change. Surface earlier decisions on likely repeats and offer reassessment when relevant code changes. Broader suppression requires explicit edits to review criteria. If reversing a decision affects an edited draft, offer to keep it independently, convert it to a note or remove it. Published comments require a separate host action.

## Review proposed wording

The writer receives selected evidence, location, reviewer intent and writing guidance only. Give it no independent repository, shell, network lookup or publication tools. The review and writing roles can use the same agent and model or separate approved choices.

Default to generating wording on acceptance. Support manual invocation and optional generation on review completion. Generation runs in the background. Keep focus on the current finding unless the reviewer moves or enables automatic advancement. Show progress without stealing focus or overwriting later edits. Let reviewers work through all findings first and then inspect wording together.

Show the suggestion alongside the evidence and any original text. Support editing, rewriting, changing style and rejection. Preserve meaning, uncertainty, severity and intent. Avoid invented claims, demands or redundant references. Route unresolved technical questions back to investigation. Use separate instructions for summaries and inline feedback. Default to concise, constructive writing. Provide resettable Direct, Collaborative, Question-led, Explanatory and Mentoring styles and references to external styles at global, workspace, repository or review level.

Offer overlap detection with manual drafts. Keep the reviewer's text unless they choose to enrich, combine or replace it. Support bulk dispositions, reassessment, notes and drafting. Combine findings into one comment only on request. **Add to review** approves one generated comment's wording and creates its local draft in a single action. Approve suggested code replacements separately.

Keep readiness advisory: summarize progress, unanswered questions, unresolved concerns and pending wording. Late findings notify the reviewer without changing a prepared submission. Only the reviewer authorizes publication.
