# Review submission and recovery

[Decision history](https://github.com/jschraub/rednib/issues/11) · [Review sessions](sessions.md) · [Inbox](inbox.md)

## Check a connected review before sending

Press `P` in the diff to open **Submit review**. Use Ctrl+P inside the preview to choose a verdict or edit the summary. **Esc** returns to the diff. **F8** confirms the displayed operations. For a practice run, [walk through a first review](first-review.md#check-the-outgoing-review) and stop at Esc.

| If the preview stops you | What to check |
| --- | --- |
| Reviewing your own GitHub PR | Choose **Comment only**. Include a summary, inline comment or reply. |
| Requesting changes on GitHub | Add a summary explaining what needs to change. |
| Approving with a marked blocker | Revisit the concern and explicitly acknowledge it if you still intend to approve. |
| Looking for a formal change request on GitLab | Choose **Comment only** explicitly if a comment meets your intent. |
| Reviewing a stack | **Stack submission preview** shows saved decisions for other members. F8 applies only to the open member. Switch members to prepare another submission. |

Publication is experimental. Automated tests exercise simulated hosts. A connected review uses the real host and its permissions.

## Preview and confirm

The sections below describe the submission design, including work still under verification. See the [current workflow](#check-a-connected-review-before-sending) for the controls available in a connected review.

Open one preview from the review workspace, comments, findings, keyboard shortcut or command palette. **Mark all reviewed and submit** also opens this preview. Neither action publishes. Show the host, repository, change, revision, authenticated reviewer, outgoing comments, summary, verdict and exceptions together. Use provider terminology on individual reviews.

Include eligible authored drafts, individually approved generated comments, approved code suggestions and intended replies by default. Exclude private notes, agent conversations, questions, findings and unapproved wording. Never add attribution or internal metadata automatically. Late agent results can notify the reviewer but cannot change a prepared submission.

Expand comments to inspect code or evidence, edit, rewrite, exclude, delete, convert to notes or change suggestions. Render the complete outgoing Markdown read-only, including original and replacement code. Return to the relevant editor for changes and restore the preview selection. Retain excluded drafts locally for later reviews unless explicitly discarded or converted.

Start with no verdict. Require an explicit choice of Approve, Comment or Request changes where supported. Preserve it across navigation. Never infer it from previous decisions, agent recommendations or comment counts. Require acknowledgement to approve despite concerns the reviewer marked blocking. Unreviewed files, unanswered questions and pending agent work are advisory by default. Keep detailed readiness available on demand.

Start with an empty summary unless the reviewer selects a Markdown template or configures a workspace or repository default. Require text only when the host does. **Draft with AI** uses approved outgoing feedback, the selected verdict, template and writing style. Require explicit selection for any extra material. Summarize concerns without repeating every comment. Allow editing. If the verdict changes, flag previously generated wording and offer regeneration without overwriting edits.

In `--demo`, save a draft, choose **Comment only**, **Approve** or **Request changes** in Commands, then open **Draft summary with AI**. Inspect the selected comments. Paste extra context explicitly or press `x` to remove it. `g` simulates a response. `e` edits the text and cancels an outstanding response. Esc finishes editing. When existing wording is present, `Tab` swaps it with the generated alternative and `d` drops the alternative. `Ctrl+S` approves the displayed summary locally. Esc outside the editor discards the proposal. A changed verdict requires a fresh decision before publication.

Support configurable shortcuts throughout. Activating **Submit review** inside the preview is final confirmation. Keep it distinct from typing and navigation. Do not ask again for an unchanged, valid submission. Bind confirmation to the exact outgoing content, target, comparison, identity and actions shown.

## Host-specific actions

Determine available actions from host support, project settings, account permissions and authorship. Hide unsupported actions and explain disabled ones. Keep manual and assisted self-review available. Show approvals, outstanding reviewers, code owners, discussions, checks and conflicts where available. Distinguish unknown requirements from unmet ones.

- Keep ordinary drafts local. Detect existing GitHub pending reviews and GitLab draft notes where supported. Offer inspection, explicit import or separate work. Import preserves the original. Block any operation that could publish unrelated drafts or duplicate an imported item.
- Default new comments and replies to **Add to review**. **Post now** and **Reply now** explicitly publish just that item and leave the session open. Resolve or reopen threads only by request. For **Reply and resolve**, confirm the reply succeeded before resolving.
- Offer a formal change request only when the integration can perform it. Explain its effect on merging where known. If unavailable, offer a regular comment only with the reviewer's explicit consent. Never report that a comment blocked a merge.
- Format native suggestions for the selected range. When unavailable, offer a code-block comment for explicit approval. Defer applying suggestions and general repository management.
- Support permitted edits to published comments and summaries. Check for intervening remote edits before writing. Confirm deletion and approval withdrawal explicitly. New commits never withdraw approval on the reviewer's behalf.
- Offer browser links for changes, commits, files and ranges, comments, threads, issues, checks, pipelines and profiles where addressable.

### Inline comment placement

Show the selected revision, side, path and range in the preview. Translate source positions against the pinned host diff. Check the complete range and both endpoints before submission.

| Host | Removal | Addition | Unchanged diff context | Range |
| --- | --- | --- | --- | --- |
| [GitHub](https://docs.github.com/en/rest/pulls/comments#create-a-review-comment-for-a-pull-request) | `LEFT`, old line | `RIGHT`, new line | `RIGHT`, corresponding new line | `start_side`, `start_line`, `side`, `line` |
| [GitLab](https://docs.gitlab.com/api/discussions/#create-a-new-thread-in-the-merge-request-diff) | `old_line` only | `new_line` only | Both line numbers | `position[line_range]` with start and end positions |

For GitLab include both paths and the matching diff version's base, start and head SHAs. Preserve original local anchors when mapping unchanged context. If the host cannot represent the selection, keep the draft and explain why. Offer relocation, exclusion or conversion to a general comment with a source reference. Require the reviewer to choose and preview the result. Never silently move a comment to another line.

### GitLab publication

`P` refreshes the comparison metadata, discussions, approval state and private draft count. Choose **Comment only** or **Approve** in Commands. A comment does not block merging. RedNib cannot issue a formal change request through this adapter. `F8` sends the displayed actions through `glab`, one note or reply at a time, then the SHA-bound approval. No operation publishes the GitLab draft queue.

Esc stops subsequent actions. A change in identity, permissions, version or discussion state interrupts the sequence. Reopen **Publication receipts** and refresh discussions before retrying. A lost response can mean the server already accepted the request. Reconnecting never sends a request again. GitLab does not offer a single atomic check and write across these endpoints. A change after the final read can still race a note.

Linux coverage uses a disposable `glab` and simulated responses. Live validation requires separate authorization.

Run `cargo build --locked --bin rednib` and `python3 checks/terminal.py target/debug/rednib` to exercise both hosts without installed agents. The GitLab walkthrough opens `studio/tools/editor!42`, saves feedback, resumes locally with `glab` absent, reconnects and confirms a deleted-line comment and a reply. It checks both receipts, private and excluded text, the next push and reopening the merged change from History. The test uses a temporary home with simulated credentials. Installed GitLab and Claude Team verification on Apple Silicon remains in [M10 #145](https://github.com/jschraub/rednib/issues/145).

## Validate and publish

1. Take exclusive submission ownership across application instances. Prevent repeated activation. Persist the selected operations before sending requests. Track pending, in-flight, remotely staged, published, failed and uncertain outcomes separately.
2. Revalidate identity, repository access, change status, source, target and comparison base, comment anchors, conflicting host drafts, required fields and verdict permissions. Report actionable exceptions. A review prepared offline remains local until the reviewer validates, previews and confirms online.
3. If the comparison changed, preserve drafts, summary and verdict. Show affected files and comments. Offer inspection or explicit update and continuation when anchors remain valid. Repair, relocate, convert or exclude uncertain anchors. Reconfirm the updated comparison before sending.
4. Prefer native batching when it can publish exactly the approved selection. Otherwise send feedback before the verdict wherever possible. Use host revision checks where supported and revalidate before a separate verdict. If a change arrives mid-submission, stop further writes when detected and require reconciliation and renewed confirmation. Hosts cannot always prevent concurrent updates.
5. Show compact progress with expandable operation details. Retain publication receipts for confirmed items. A staged draft is still unpublished. Mark the review submitted only after every selected operation is confirmed, including any separate replies.

## Recover without duplicating feedback

| Status | Reviewer experience |
| --- | --- |
| Prepared | Inspect or edit the selection before confirmation. |
| Submitting | Show progress. Allow stopping future operations where possible. |
| Partially submitted | Show confirmed and remaining items, including whether the verdict took effect. |
| Verification required | Resolve uncertain outcomes before retrying affected operations. |
| Submitted | Confirm success once all selected operations are verified. |
| Canceled | Keep confirmed results and remaining drafts. Identify unresolved requests separately. |

After a timeout, crash or interruption, treat unacknowledged requests as uncertain. Automatically check remote state when access returns. Never replay a write on startup or reconnect. Match provider IDs first. Use review association, author, location, content and time to identify possible matches. Let the reviewer inspect ambiguous matches, confirm publication or explicitly retry after a duplicate warning. Apply the same checks to matching feedback posted elsewhere.

Preserve published items and never delete them as a rollback. On authentication failure, restore the connection and verify the original account. Allow editing remaining drafts, preview only remaining actions and require deliberate resumption. Keep published edits separate. Show the problem and recovery choices first. Offer sanitized request IDs, status codes and errors under Details. Keep credentials and sensitive payloads out of logs.

Before stopping, explain what has already been published. Stop new operations and check any in-flight requests. Identify pending remote drafts and require explicit action to manage them. The reviewer can keep outstanding drafts, complete locally with drafts retained or explicitly discard unpublished feedback.

## After success

Confirm the published verdict and comment count. Return to the inbox by default, restoring selection context and applying [inbox transitions](inbox.md#decide-what-needs-attention). Offer preferences to remain on the review, advance to the next pending or AI-ready change, or open the published review in a browser.

## Recovery scenarios to validate

- A host accepts a comment before the connection drops. On restart, match the published comment and omit it from the remaining submission.
- Three comments succeed before a push changes the revision. Preserve those receipts, withhold the pending approval and show what changed.
- A user has an unrelated pending draft in the browser. Prevent bulk publication from including it.
- Two instances attempt submission while an agent returns a new suggestion. Only one instance can publish, and its confirmed selection stays unchanged.
