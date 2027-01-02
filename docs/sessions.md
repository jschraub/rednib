# Local review sessions

[Decision history](https://github.com/jschraub/rednib/issues/7) · [Inbox](inbox.md) · [Workspaces](workspaces.md) · [Glossary](../GLOSSARY.md)

## Start, resume and finish

Keep one unfinished session per workspace, reviewer identity and proposed change on this machine. Browsing, searching and expanding context mark a change seen without starting a session. Start explicitly or on the first review marker, draft comment, AI instruction, private note or agent run. Pin the source, target and comparison base.

Opening an unfinished review restores the file, selection, scroll position, layout, expanded context, panels and conversation. Support multiple tabs, keyboard switching and optional tab restoration. Closing a view preserves progress. Pausing deliberately sets work aside. Inbox alerts remain independent.

In Commands, choose **List review tabs**, **Open saved view** in the inbox, or **Jump to file or revision** in a diff. Type to filter, press Enter to open or Esc to cancel. The file picker includes earlier local comparisons and the latest checked revision when available. Opening a file clears the file filter and reveals its directory. In Files, `Open` marks the file still shown in Code while the highlight moves.

In `--demo`, Ctrl+P → Review questions shows unfinished requests after a crash, including the follow-up and selected references. Opening the panel never repeats a request. Press `r` to restart it or `x` to discard the request and keep prior answers. Both actions invalidate any response still pending in another terminal.

If the original instruction changes or becomes a private note, Review questions keeps the unfinished request under **Earlier question**. Read the original wording and saved answers there. Only discard is available. Ask the current question separately to use its new wording.

From an in-progress session, enter **Ready to submit** to preview feedback. **Mark all reviewed and submit** marks all files and hunks in the pinned review and enters this preview at any time. Preserve annotations and show outstanding work separately from the public payload. Only explicit confirmation starts submission.

- A fully confirmed [review submission](submission.md) ends the session. Posting an individual comment or reply immediately leaves the session open. A later review links back to this one.
- Completing locally retains the reviewed revision and history. It leaves the host request outstanding.
- Discarding moves the session to recoverable discarded work. Permanent local deletion requires confirmation. Neither action changes host content.
- If a change closes or merges, retain unfinished work in history. Allow export, local completion and discard. Disable invalid remote actions. Offer to resume against the current revision if reopened.

## Inspect code and annotate

Offer configurable standard and Vim-style keyboard presets, mouse support and help showing active bindings. Preserve position across unified (default), side-by-side and full-file layouts. Allow a workspace default. Navigate by line, range, file, hunk, conversation and finding.

Expand either side by line count, enclosing function where supported or full file. Browse both pinned trees read-only, including unchanged files. Support file, text and symbol search. Restore revision, selection, scroll and view on back/forward navigation. Investigate language server navigation later under repository trust controls.

| Destination | Behavior |
| --- | --- |
| Review comment | Save a local draft for explicit publication. |
| AI instruction | Offer **Ask now** and **Save for later** in the same editor. Preserve the selection. Asking starts a focused investigation. Saving starts no agent. |
| Private note | Keep local and exclude from publication and agent context by default. |

Give each destination distinct indicators, shortcuts, navigation and visibility controls. Support copying or converting with origin history. Require deliberate selection for publication. Anchor to a whole change, file, hunk, line or range, including deleted and unchanged code. When inline posting is unavailable, offer a general draft with a source reference.

Allow the same selection and annotation actions on Before and After. Retain the original pinned revision, side, path and source line numbers for each range across layout changes and revision updates. A question about removed code uses the selected old source. Never substitute the adjacent new lines. Host comment eligibility only constrains [publication](submission.md#host-specific-actions). Keep questions, notes and drafts available even outside host diff context.

Support plain Markdown by default, optional classifications and blocking indicators. The embedded editor supports multiline drafts, undo/redo, fences, paste, previews, mentions and references. External editing uses reviewer preferences, `$VISUAL` or `$EDITOR`. Preview editable replacement suggestions and require acceptance before adding them to a review. Use native suggestions where supported. Leave the checkout unchanged.

Show existing, outdated and unresolved conversations. Support thread navigation, filters, agent investigation, replies, resolution, reopening and editing or deleting one's own comments where allowed. Require authorization for each external action.

Track explicit file and hunk markers. Derive partial progress and changed-line coverage from reviewed hunks. Scrolling alone gives no credit. Show investigation, waiting for AI and changed-since-review indicators separately.

## Run investigations in parallel

Use the [batch workflow](inbox.md#start-agent-reviews-from-the-inbox). Default to three concurrent runs globally, with configurable workspace and agent caps. Show a compact status by default. Reveal reported activity, tool calls and usage on demand. Keep detailed activity transient. Allow queue pause and reorder, individual or batch cancellation, retry and opening results as they arrive without disrupting other tabs.

Follow the [agent permissions and retry rules](agents.md). Preserve partial results and distinguish failed attempts from requests whose outcome is still unknown.

The reviewer owns every review. Agent findings are advice. Preserve the reviewer's questions, the reviewed revision, conversation, findings and status for review and recovery. Do not build a historical audit trail of resolved settings, skill versions, instructions or supplied context. Keep those details out of diagnostic logs.

Queue the reviewer's intent, including scope and explicit selections. Resolve defaults and external references [at launch](workspaces.md#authenticate-and-handle-failures). If a reviewer updates a trusted skill after six of ten reviews have started, the remaining four use the updated skill. Keep each review pinned to its selected code revision.

Combine compatible scopes: the whole change, files, hunks, lines, pending questions, changes since a human or agent review, prior feedback, conversations or findings. Run saved questions together or with a broader review.

Preview context before execution. Default to title, description, diff, relevant source, criteria and directed questions. Require selection for existing discussions, private notes, unpublished comments, earlier findings, linked issues and documents. Allow independent reviews without prior findings and informed reviews with selected findings. Apply [Managed permissions](agents.md) throughout.

Use [Accept, Dismiss and Investigate](findings.md#work-through-findings) to assess findings. By default, accepting a concern requests wording and keeps the current finding in focus. Only the reviewer can add suggested wording to the submission.

Offer an editable summary from explicitly selected material. Surface outstanding findings, pending questions and running agents in preview. They do not block publication. Agent review is optional throughout V1.

## Follow revisions

Announce new commits and comparison changes without replacing the displayed code, moving focus or interrupting text entry. Offer to continue, inspect the delta or update. Distinguish pushes, rewrites, upstream movement and retargeting. Require acknowledgement of a new target branch.

Returning reviewers see a clearly labeled incremental comparison by default, configurable. Allow the full proposed change, changes since the last publication, session start, agent review or local completion, a single commit or a custom range. Switching comparisons preserves progress.

When updating, show affected files, progress, drafts and findings. Preserve unchanged files and reliably matched hunks across moves, renames, rebases and force pushes. Flag new, changed and uncertain matches. Preserve unpublished work even when the prior comparison is unavailable.

Relocate annotations only on reliable matches and retain original anchors. For altered or removed code, offer original context where available, manual relocation, conversion to general feedback, marking addressed or discard. Apply these rules to notes, instructions, findings and suggestions. Revalidate replacement text.

Agents can finish on their pinned revisions. Show uncovered changes and offer cancellation, restart or incremental follow-up. Distinguish current, potentially affected, outdated, reassessment requested and reviewer-confirmed addressed findings. Compare previous feedback with new code and replies, individually or with an agent. Never resolve a host thread automatically. Keep a navigable timeline distinguishing private activity from host events.

## Save and recover work

Store session state in SQLite separately from portable configuration and disposable caches. Save completed actions transactionally. Autosave unfinished text after about 500 ms of inactivity and flush on file, tab or workspace switches and normal exit. Include summary drafts, annotations, editor text, progress, navigation, pending reviewer selections, conversations and dispositions. Cache removal must never destroy unpublished work.

On persistence failure, retain unsaved edits in memory, warn persistently, block destructive actions and offer retry, copy or export. Report success only after saving. After a crash, restore recoverable work automatically and identify interruptions. Recent keystrokes since the last successful save can be lost.

Two terminals connected to the same local review can edit it together. Saved annotations and progress appear while browsing, without moving either cursor. Editors and submission previews keep their original snapshot until the action finishes. If two terminals change the same comment, keep the first save and retain the other version as unfinished text. Use **Resume unfinished text** to inspect it. Unfinished text stays out of submission.

**Unsaved** means the latest edit is still in memory. **Unfinished** means RedNib saved it locally for later. **Unpublished** marks saved local feedback. On **Save failed**, Ctrl+S retries and Ctrl+X rescues the text to a private file. **Read-only** means this terminal cannot edit the review.

For competing edits to a saved annotation, open **Compare edits** in Commands. It shows both versions and their anchors. Press Esc, choose **Resume unfinished text** and enter the draft number. Ctrl+S saves it separately. Ctrl+D discards only the unfinished version. Conflict links are recorded for new conflicts. Older detached drafts remain available through **Resume unfinished text**.

Use **Take over local review** for exclusive editing. Other terminals keep their views and can take ownership back. A live submission blocks takeover.

On exit with active runs, offer to wait, cancel and exit, or return. Persist queued work and interrupted runs. Label partial results incomplete and retain findings, conversation, reviewer questions, revision and the minimum state needed for recovery. Offer inspection, supported resume, restart as a new run or discard. Confirm before restarting interrupted work.

In `--demo`, if RedNib stops while a replacement review is waiting, **Discard interrupted review** removes the waiting request and reveals the previous report. A previous partial report stays incomplete. Starting the replacement supersedes the previous report.

The demo restores the latest result per change, including unassessed findings, selected patch paths and coverage. It checks anchors against the pinned fixture again. A validated empty result stays complete. Startup removes completed demo results 90 days after launch. Starting another review of the same change replaces its checkpoint. The review journal keeps assessments and promoted answers separately.

Immediately before publication, revalidate the comparison. Reconcile stale revisions and repair or explicitly exclude uncertain public anchors. Record each operation as pending, confirmed or uncertain. After interruption, check the host before offering a retry. A timeout leaves the outcome unknown. Never publish automatically on reconnect. If feedback was submitted elsewhere, compare it with local drafts, flag possible overlap and offer to continue or complete locally. Preserve drafts until the reviewer decides.

## Access and local ownership

Distinguish connectivity failures, expired credentials, confirmed revocation and repository deletion when the host provides enough evidence. Report ambiguous failures as unavailable. For confirmed revocation, show that access was revoked and stop operations requiring that access. Keep local source, worktrees, drafts, history, notes and agent results accessible. Loss of remote access never triggers local deletion, locking or accelerated expiry.

Use [stable workspace and connection identities](workspaces.md#select-a-workspace). A new employer's `work` workspace starts empty even if the old one used the same name. Recover retained sessions explicitly under their original identity. Local inspection does not require reauthentication. Verify identity and access before resuming remote actions.

Use restrictive local permissions, OS credential stores and secret redaction. Rely on the machine's disk encryption for protection at rest. RedNib provides no separate encryption layer or remote administrative controls.

## Retention, export and upgrades

Configure retention per workspace. Routine cleanup protects unfinished work and content required by retained annotations. Explicit discard starts the discarded-session retention period.

| Data | Default |
| --- | --- |
| Active sessions, unpublished comments, private notes and published review history | Indefinite |
| Discarded sessions | 30 days |
| Completed agent conversations and findings | 90 days |
| Agent execution logs | 14 days |
| Inactive worktrees | 24 hours |
| Unused repository caches | 30 days |

Support storage limits, eligible cache cleanup and manual maintenance through the UI and CLI. Use `rednib storage status` to show usage, reclaimable space and what keeps data pinned.

Export Markdown, JSON, plain text or annotated unified diffs. Default to summary, draft comments and suggestions. Offer notes, findings, conversations and source excerpts separately. Warn about sensitive content and honor locally configured export restrictions.

Version the SQLite schema. Automatically migrate compatible data, back up before destructive migrations and refuse incompatible writes from older versions. Follow the separate [V1 configuration rules](workspaces.md#inspect-and-validate-configuration) for TOML files.

## Reclaim disk space

`rednib storage clean` removes eligible temporary files, unused managed worktrees and disposable caches. Protect unfinished reviews, retained annotations, explicit offline downloads and the Git objects they require. Support `--dry-run` and the same scopes as purge.

`rednib storage purge` permanently removes RedNib's local review data in an explicit scope. It bypasses the recoverable discard period. Require a workspace plus repository, one workspace, or `--all`. Resolve names to stable identities and reject ambiguous selections. Include retained data from removed workspaces in the global preview.

```sh
rednib storage clean --workspace personal --repo jschraub/rednib --dry-run
rednib storage purge --workspace personal --repo jschraub/rednib
rednib storage purge --workspace personal
rednib storage purge --all --dry-run
rednib storage purge --all
# Unattended cleanup, including modified disposable checkouts
rednib storage purge --workspace personal --yes --discard-modified
```

Before deletion, show the scope, unpublished work, offline downloads and estimated reclaimable space. A dry run changes nothing. Confirm purge interactively or explicitly with `--yes`. Block deletion while affected sessions are being written, agents or external tools are using checkouts, or submissions are in flight. Identify blockers so the reviewer can stop them safely.

By default, preserve modified RedNib-managed worktrees during automatic cleanup. Offer inspection, retention, patch export or explicit discard during interactive cleanup. Let the reviewer remember **Always discard** for eligible disposable checkouts in this workspace. This preference is also configurable in files. It suppresses future modification prompts without authorizing a purge of review data.

`--discard-modified` authorizes discarding local modifications in eligible managed worktrees for this invocation. `--yes` alone confirms only the purge. When confirmation is missing in a noninteractive run, fail before deleting anything and report the blocker. Neither flag overrides active use, scope or ownership checks.

Purge sessions, drafts, notes, local history, agent data, queued work, temporary files and offline copies. Release review pins and remove associated RedNib-owned Git references and worktrees. Remove unneeded managed caches or allow Git to reclaim unreachable objects in retained caches. Report partial failures and actual space reclaimed where measurable. Shared objects may still occupy space.

Preserve configuration, credentials, published feedback, development clones, developer-owned worktrees and all data outside the chosen scope. Review metadata can return on the next sync. Purged unpublished work cannot be recovered from the host.
