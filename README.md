# RedNib

RedNib is a Rust terminal application for reviewing proposed changes on Linux and macOS. It supports a GitHub.com inbox, pinned comparisons, repository exploration and local review sessions. GitHub publication is experimental. The automated tests use a simulated host. Live publication remains unverified.

Start with a queue of review requests, read the diff, and submit feedback from the terminal. Reviewers can ask an agent to check a change against their usual criteria and instructions specific to that review. The reviewer controls what gets published. Manual review works independently of agent setup.

The first workflow targets GitHub with OpenCode using OpenAI on CachyOS. Next comes GitLab with Claude Code on macOS. Direct standalone Codex support is deferred beyond V1.

## Project status

Run `cargo run --locked` to choose **Connect GitHub**, **Connect GitLab** or **Explore demo** in an unconfigured workspace. Enter your login and, for GitLab, a project path. Check the verified account and press Enter to open it. Esc backs out. The chooser uses your existing sign-in and leaves configuration unchanged.

Run `cargo run --locked -- --demo` to explore with synthetic data. For the GitHub inbox, start `cargo run --locked -- --github LOGIN` and choose a repository. Press `Esc` to return from pull request details to the inbox, then again to choose another repository. The Vim preset also accepts `b` for Back. No Git checkout of the reviewed repository is needed.

**Ctrl+P → Startup preferences** selects the starting screen for this workspace. Use Up/Down and Enter to save, or Esc to cancel.

- **Repositories** (default) opens the picker. Choose **Monitored inbox** in Commands for the combined queue.
- **Last repository** opens the last repository inbox for this account.
- **Last review** resumes the most recently opened active review locally. Paused, completed and discarded reviews stay closed.

Connected launches fall back to Repositories when there is nothing to restore. Explicit repositories, pull request URLs, `resume`, `offline` and `--demo` take precedence.

**Repositories** shows pins first, then up to five recently opened repositories, then the rest by owner. Each repository appears once. Press **Shift+P** or choose **Pin repository** in Commands to pin or unpin. Pins and recent selections stay local to this workspace and account. Repository pins leave pull request priorities unchanged.

Type to filter by owner or repository. Use `/` to start with a shortcut character or in Vim mode. Esc restores your selection. Press **Space** to toggle the current group, including Pinned and Recently opened. Left collapses, Right expands. You can also click the heading or choose **Toggle repository group** in Commands. RedNib remembers each choice per workspace and account. Search includes collapsed groups without changing those choices.

To remove an accidental visit, select the repository under **Recently opened** and choose **Ctrl+P → Remove from Recently opened**. It returns to its owner group until you open it again. Your startup choice and reviews stay unchanged.

**Cached PRs** counts open pull requests at the last saved repository refresh. **Pushed** shows time since the last push reported by GitHub. Missing data and zero counts leave blank cells. Neither column makes additional requests.

**Pushed** and PR **Age** use minutes (`m`), hours (`h`), days (`d`), weeks (`w`) and years (`y`). At 365 days, ages switch to years rounded to the nearest tenth. Age filters always use days.

In the PR inbox, **✎** between the number and title marks a draft. With icons disabled, the column shows **D**.

GitHub reports native stack order. Click the stack label or choose **Toggle stack navigator** in Commands to fold the group. Filtering reveals matching members. **Pin or unpin stack** moves the group as a unit. `P` pins the whole collapsed group or just the highlighted PR when expanded.

To group open changes yourself, list their numbers in review order under the host and repository. RedNib labels these stacks **Local**. Native GitHub membership takes priority. Missing members and overlapping lists leave accessible changes available individually.

```toml
[workspace.stacks]
"github.com/studio/editor" = [[9, 10, 11], [20, 21]]
"gitlab.com/studio/tools/editor" = [[42, 45]]
```

**Inferred** stacks require matching source and target branch names and the same parent commit in one project. RedNib drops ambiguous chains on refresh. Local and inferred groups are navigation aids. They grant no additional access and cannot authorize a combined comparison.

The selected collapsed stack shows where Enter will continue. RedNib checks completion against the current head, target commit and parent branch for each visible member. Use **Stack overview** to inspect dependencies and progress. Click a member or use Up/Down and Enter to open it. Esc returns without starting a review. Refresh the inbox after a restack.

In a diff, **Toggle stack navigator** shows adjacent members above Files. Use `{` and `}` for the previous and next member. These shortcuts stop at gaps in the current inbox. `<` and `>` still switch local review tabs. Each PR keeps its own feedback and verdict.

Choose **Stack submission preview** inside a pinned member to inspect the visible stack’s saved selections, verdicts, blockers and receipt counts alongside the current submission. Peer rows are local snapshots. Reopen the preview to refresh them. Only the open member loads discussions and accepts edits or F8 confirmation. Esc returns to the diff. Switch members and confirm each separately. Earlier receipts survive a later refusal or cancellation.

Choose **Changes since last completed review** on a connected GitHub PR to compare your last completed local round with the current pinned head. RedNib looks up that PR in the same workspace and account. It refuses the comparison if the previous head is no longer an ancestor. Esc returns to the pinned member. **Changes since review start** uses the start of the current round.

Choose **Combined stack diff** inside a member to inspect the changes from the stack base to the tip. RedNib checks the complete GitHub stack before and after fetching the diff. All members must be visible, open and linked by matching branches and commits in one repository. If a parent changes, refresh the inbox. Press Esc to return to the member and leave feedback there. The combined comparison is read-only.

In a pinned member, **Stack overview** offers `c` for the combined comparison when the complete chain is available. In the combined diff, choose **Identify stack origin** to compare the open file against each pinned member. RedNib identifies a PR only when its patch matches exactly and no other member touched either filename. **Stack overview** selects that PR. Enter opens it and checks the patch again before jumping to the line. Otherwise, choose the member and line yourself. Esc cancels the lookup.

To keep feedback while you decide where it belongs, select the combined lines and choose **Save private stack note**. RedNib returns to the original member. Ctrl+S saves the note privately with its combined location. Find the local review ID in the header and the note’s item number in the annotations list.

Open the destination member, select a line or range and choose **Place stack note**. Enter the source local review ID and item number. Both reviews must belong to the same reviewer, workspace, repository and native stack. The source review must still be open or paused. Check the wording before saving the new comment with Ctrl+S. The original note stays private. Publication still needs a separate preview and confirmation.

For a complete native GitHub stack, choose **Agent review with stack context** from the inbox. Inspect every revision and patch list before pressing Enter. Each OpenCode review receives the other members’ listed patches as background. Only the primary PR supplies its title, description and findings locations. RedNib checks stack membership again before each request. The limit is 16 members and 512 KiB of patch text and paths in total. Use `A` for independent reviews.

For one review of the cumulative changes, choose **Start local review** on a member, then **Combined stack diff** and **Stack integration review**. Inspect the model, member revisions, guidance and eligible patches before pressing Enter. This review sees the final combined patch. It cannot see intermediate code removed before the tip. The patch and path limit is 512 KiB. Esc cancels local work. The provider may still finish.

Reopen **Stack integration review** from the same member to inspect the saved report. Left and Right select findings. `N` copies the message to a private stack note for placement. `R` previews a replacement run. The report stays separate from individual member findings. RedNib never restarts an interrupted request automatically.

Press **Ctrl+P** or click **Commands** at the top right, beside the agent status. Narrow screens show just the clickable shortcut. Type words in any order to search names, descriptions, categories and shortcuts. Use **Tab** and **Shift+Tab** to cycle through matching categories, or click the category beside the search field. **Ctrl+U** clears the search. **Esc** cancels.

Choose **Filter inbox** and enter the search text, or choose **Snooze** and enter the number of minutes. The palette also works inside GitHub discussions and the submission preview. The `:` forms below remain available as shortcuts.

In pull request details, use Up/Down, the wheel or a click to move the highlighted row. Files and Code shortcuts apply only to a diff. In the inbox, press `[` or `]` or scroll over the preview to read more without changing the selected pull request. Back clears the active filter before leaving a view. From Mine, History or Hidden, Back returns to the inbox and restores the previous selection when it still exists.

### Read a comparison

Long lines wrap by default. To scroll sideways instead, choose **Toggle wrap** in Commands. **Remember diff settings** saves your choice. Existing reviews and saved preferences retain their wrap setting.

In Code, `c` drafts a comment, `n` adds a private note and `a` or `I` opens **Ask AI** on the selected lines. **Ctrl+S** saves the question locally. With live assistance enabled, **F4** saves it and opens a preview. Check the question and code, then press **Enter** to send or **Esc** to leave it pending. In the demo, **F4** starts a simulated answer. Capital `A` still previews a whole review.

Files shows activity beside each path. `2F 1N 3C 1A` means two findings, one private note, three comments and one ask. Comments include local drafts and messages in loaded, current threads. The counts omit general feedback and edits to existing items count once. Only nonzero counts appear.

Press Enter on a GitHub pull request. Press `i` for the description, coverage and exact base, target and head commits. GitHub can omit patches and caps the comparison at 300 files. A missing patch leaves the path visible. Use `:full before` or `:full after` to request the source.

| Task | Controls |
| --- | --- |
| Choose a file | `e` or Tab, Up/Down, Enter. `:files PATH` filters, `:files` clears. `:directory` toggles a directory. |
| Compare sides | `D` switches unified and split views and remembers the choice across launches. Left/Right moves between panes. Below 80 columns RedNib temporarily uses unified layout. |
| Select lines | Shift+Up/Down, `v` then move, or drag. `H` selects a hunk and `V` selects a visible function when recognized. Esc clears the range. |
| Read nearby code | `:context 10`, `:function` or `:full` opens a pinned source view. `:expand all` merges overlapping five-line windows around all hunks on the selected side. Esc returns. `:forward` revisits it. |
| Explore | `:tree before` or `:tree after`, then Enter on a path. `:link` shows the selected source URL. |
| Reduce clutter | `Z` folds or reveals a hunk. Try `:fold unchanged`, `:fold function`, `:reveal all`. `:inspect` parses a collapsed patch. |
| Adjust display | `[` and `]` scroll horizontally. `:wrap`, `:continuous`, `:words`, `:renames`, `:whitespace`, `:trailing` and `:blank` toggle options. `:remember` saves them. |
| Search | Ctrl+F starts in the file. Tab cycles file, change and repository scopes. Enter runs the search. F3 moves to the next match, Shift+F3 to the previous one. Esc returns. |

RedNib keeps up to 32 complete GitHub comparisons in memory per verified connection, with a 16 MiB patch budget. Reopening the same repository, target commit and head commit displays the cached diff while RedNib checks the pull request. A push or retarget leaves the open review pinned. Use **Check new revisions** to inspect changes. If verification fails, RedNib labels the cached view unverified.

`:find line:42`, `:change symbol:parse` and `:change path:src/` search loaded lines. `:search TEXT` searches the cached head or retained offline head files. Results are partial and capped at 10,000 lines. Open `:full` from a result to see its surroundings.

### Preview review criteria

Open a diff and choose **Ctrl+P → Review setup**. Move with Up/Down and use
Left/Right to change a [profile](docs/findings.md#named-review-profiles) or
individual setting. Enter toggles a focus area or opens the private brief.
Ctrl+S applies the brief to the preview. Ctrl+S in setup saves the choices
to this local review. Esc cancels the current edit. Opening setup starts
neither a session nor an agent. Live assistance is off until you configure it.

**Review context** previews one investigation. Space includes or excludes a
row. Enter inspects it. Review target guidance before opting in for this run.
Paste a document, issue or prior finding as an excerpt, then press Space to
include it. RedNib never reads the clipboard automatically. Related changes
are limited to available inbox data for configured workspace repositories.
Ctrl+S approves a snapshot in memory. Reopening the picker clears approval.
Esc cancels. No context goes to a provider at this stage.

### Enable OpenCode on Linux

The standard Linux build includes experimental OpenCode assistance. Add both
settings to `~/.config/rednib/config.toml` or a file selected with `--config`.
Use a model available through your OpenAI subscription in OpenCode:

```toml
[review]
agent = "opencode"
model = "openai/gpt-6.3-astra"
```

Start RedNib with your existing OpenCode v2 service running. Open a connected
diff and choose **Ctrl+P → Check agent readiness**. This checks the active
service, OAuth connection and model without sending the patch. Press `A` to
preview a review, `c` to inspect context and Esc to cancel. Enter confirms
the request. Press `O` to read findings.

No Cargo feature or environment variable is needed. Existing settings with
both fields also opt in. Remove `agent` and reopen RedNib to disable live
assistance. `--demo` always simulates reviews. See [account and workspace
limits](docs/agents.md#opencode-launch-decision).

V1 relies on the installed agent's permission controls.
The [first post-V1 follow-up](https://github.com/jschraub/rednib/issues/386)
adds OS sandboxing. Existing Linux sandbox tests remain available.

### Try simulated findings

In `--demo`, highlight a PR in the inbox or open its diff. Press **A**
or choose **Ctrl+P → Start agent review**.
Press `c` to inspect context or Enter to confirm. The demo replays two
delayed responses against selected patches without starting OpenCode.

For multiple PRs, press **Space** or Ctrl+click each inbox row. Click a
checkbox to toggle it. Press **A** to inspect the selected reviews, then
**Enter** to start the eligible ones. Esc cancels the preview and keeps the
selection. Esc in the inbox clears it. Up to three simulated reviews run at
once. Each row shows its own queue status, progress or result. Press **O**
on a PR to read its results while the others continue.

Keep browsing or editing while it runs. In an open PR, click the header’s review indicator
or choose **Ctrl+P → Review overview** to see patch coverage, omissions and
unassessed findings. Enter opens findings, and Esc returns to the overview.

Findings appear beneath the affected lines as they arrive.
Press **Enter** on a flagged line or click the summary to inspect
the inline **Findings** tab. Left/Right switches between drafts, notes,
instructions and findings. Up/Down cycles through items in a tab.
Esc returns to the same line. In the diff, **O**
opens the nearest finding in the current file. **Ctrl+P → Review findings**
also opens the results.
Up/Down moves between findings, Tab shows coverage, F3 changes size and
Esc returns to the diff. Demo results last until another run for that PR or exit.

In either view, press `a` to accept the concern, `d` to dismiss it or `i` to
investigate it. The remaining count includes investigations. The position counts
every finding in the report. Decisions keep the current finding selected unless
you toggle automatic advancement with `n` in Review findings.

After accepting, press `w` to review the wording. **Add to review** appears
when the text is ready. Enter saves one local draft. Blocking is a separate
decision (`b` in Review findings). Esc returns from wording to the finding.

### Write a local review

Open a comparison and press `c` on a line or range. The editor opens just below the last selected line, in the corresponding pane of a split diff. Press F3 to expand it or return to the code. This starts a local review. Browsing alone leaves progress untouched. Use **Start local review** to pin the current comparison before writing.

| Task | Controls |
| --- | --- |
| Record progress | `R` marks a file. `:review hunk`, `:review next` and `:undo mark` adjust coverage. Files shows ✓ for reviewed, ◐ for partial and a blank for unreviewed. With icons off, the markers are `[x]` and `[-]`. |
| Write | `c` or Alt-click for a public draft, `n` for a private note, `I` for a saved instruction. `:comment change` writes a summary. Tab changes destination. |
| Discuss | Open discussions. Use Up/Down or click a thread. Enter jumps to its line, `r` drafts a local reply, `i` shows identifiers, timestamps and links. Esc returns to the list. Use PgUp/PgDn for long messages. Inspect **Pending review drafts** before choosing **Import pending draft** to keep an excluded copy. |
| Preview | Press `P` inside a diff or select **Submit review**. Use **Edit summary**, **Exclude item** or **Include item**. Choose **Approve**, **Comment only** or **Request changes**. Approval requires acknowledging any concerns you marked as blocking. |
| Publish | **F8 sends the displayed actions.** GitLab sends notes and replies individually before approval. Formal change requests are unavailable on GitLab. Esc stops future requests. **Publication receipts** shows outcomes. Reopen the connected review to verify an interrupted submission. |
| Single action | `:post N`, `:reply-now N` and `:reply-resolve N` take a local item number. `:resolve N` and `:reopen N` take a thread number. Each opens a confirmation preview. |
| Correct feedback | `:revise g1 TEXT` edits general comment 1. Use `r1` for a review summary or `1.2` for the second message in thread 1. `:delete g1` and `:withdraw r1 REASON` also require confirmation. |
| After submission | `:after inbox` (default), `:after stay`, `:after next` or `:after host`. `:after waiting` flags a comment-only review for follow-up. |
| Edit | Ctrl+S saves locally. Esc keeps unfinished text, Ctrl+D cancels the edit. Ctrl+Z/Y undo and redo. F2 previews, F3 expands, Ctrl+E opens the configured editor. |
| Suggest a replacement | `S` starts from selected source. In F2 preview, `a` toggles inclusion. Return with F2 and save. Editing clears approval. |
| Inspect | Click a summary or press Enter on a covered line. Left/Right switches tabs, Up/Down cycles items and PgUp/PgDn scrolls. Enter edits, Esc returns to the code. Use **All annotations** for the whole review or **Toggle reading mode** to hide summaries. |
| Switch reviews | `<` or Ctrl+B opens the previous review. `>` or Ctrl+N opens the next. **Ctrl+P → List review tabs** opens a searchable list. Type to filter, use Up/Down and Enter or click a review. Esc cancels. |
| Finish | `:complete --confirm` ends a local round. `:discard --confirm` makes it eligible for cleanup after 30 days. Neither changes the host. |

Diff gutters show `+` and `-` by default. Use **Ctrl+P → Hide diff signs** to rely on red and green line numbers in both layouts. RedNib remembers the choice. Monochrome and ASCII modes always show the signs.

A gutter dot (`*` with icons off) marks annotated lines. Red indicates a review draft, amber a private note, blue an instruction, magenta a finding and the accent color a mix.

**Ctrl+P → Annotation hints** controls the space below annotated code. Choose with Up/Down and press Enter to save for this workspace. Esc cancels.

| Setting | What appears under the code |
| --- | --- |
| Markers only | No extra rows. Press Enter on the marked line to read the items. |
| One line total (default) | One italic preview or a single row of counts by type. |
| One line per type | One preview for each type with a single item, a count for each type with several. |
| One line per item | The first nonblank line of each item in italics. |

Click a count to open that tab or a preview to open the item.

Ctrl+P searches the actions available in the editor or annotation groups. Esc dismisses the palette without changing your text. `:edit N` resumes any unfinished edit of that item. Save or cancel it before converting or relocating the item.

Open a review in two terminals on the same machine to edit from either. Saved annotations and progress refresh while browsing. Each terminal keeps its own position. When edits conflict, use **Ctrl+P → Resume unfinished text** to inspect the other version. **Take over local review** switches to exclusive editing.

The editor saves unfinished text after about half a second of inactivity. If a save fails, retry with Ctrl+S or rescue the text to a private file with Ctrl+X. If RedNib receives a termination or hangup signal and cannot save, it tries to write `$HOME/rednib-rescue-*.txt` with owner-only permissions. These files are outside workspace storage. Delete them separately after recovering your text.

In a connected review, `:revisions` checks GitHub. Inspect `:delta`, `:since start`, `:commit SHA` or `:compare BASE HEAD` with full commit IDs. GitHub comparisons use the merge base. Esc returns to the pinned review. Use `:impact` before `:update`. A changed target requires `:update --retarget`. Inspect unresolved items with `:items`, then use `:relocate N` on a selection, `:general N`, `:addressed N` or `:discard-item N`.

`:latest` previews the full comparison fetched by `:revisions`. After an update, `:prior` shows the previous comparison with its earlier progress. `:prior 1` shows the first retained comparison.

### Personal review guidance

In a connected review, open **Suggest a review skill**. Space selects one saved item. `R` moves to another local review by the same reviewer in this repository. `W` switches the proposed destination between this repository and this workspace. Every item starts deselected. Include a note or feedback alongside questions. Enter previews the selected text, agent and destination. Ctrl+G sends that selection.

Open **Review skill recommendations** from Commands, including at the repository picker. Use `/` to search, Tab to switch available accounts, `a` to approve, `d` to disapprove and `e` to edit. Editing removes active guidance and requires fresh approval. Approval alone leaves the suggestion inactive.

`p` previews the exact local rule. `l` links the rule to an existing instruction-only OpenCode skill by name. Linked guidance applies only when that skill is configured. The skill file stays unchanged. `x` disables guidance and `u` removes it while retaining the recommendation. Ctrl+S applies the displayed change. Esc cancels. If another terminal changed the list, use `r` to reload before deciding again.

The next Agent review confirmation lists active wording. RedNib stores these rules in the workspace review database. It keeps reasons, source references and supporting notes separate. Overlap detection catches direct wording conflicts such as “Always check empty inputs” and “Never check empty inputs”. Review the wording yourself for conflicts expressed in different terms.

If another terminal saves while you edit, Ctrl+K keeps your text as a separate pending revision. Both versions remain available after restart. Compare them and disapprove the unwanted version before applying its replacement.

### Recover and export offline

Use `rednib sessions` to find an ID. Add `--workspace NAME` for a named workspace. Existing `restore_review = true` settings select **Last review** until you save a local startup preference.

```sh
rednib resume 1
rednib recover 1                    # restore a discarded review
rednib export 1                     # preview Markdown
rednib export 1 --format json --output review.json
rednib database doctor
rednib database backup reviews.backup
rednib database restore reviews.backup --confirm
rednib storage status
rednib storage clean --repo org/ui --dry-run
rednib storage purge --workspace default --repo org/ui --dry-run
```

Export includes public drafts and included suggestions. `--notes`, `--instructions` and `--excerpts` add sensitive material independently. `--format text` produces plain text. `--format diff` requires `--excerpts`. A workspace can set `restrict_export = true` to block these additions. Backups contain the entire review database, including private work. Store them accordingly.

Close active reviews before maintenance. Cleanup preserves pinned caches and modified worktrees. Purge permanently deletes scoped local data when repeated with `--yes` in place of `--dry-run`. Workspace and global purge include managed recovery copies. Repository purge stops if a recovery database could contain unrelated work. `--all` includes removed workspaces. Modified managed worktrees require separate `--discard-modified` approval. Keep backups outside the managed storage directory.

After an interrupted database restore, run `rednib database recover-restore --confirm`. RedNib rolls back a partial file move or validates the installed database and retains the original. Normal review writes stay blocked until recovery completes.

### Keep a local copy

Open the comparison first. `:repo status` inspects the cache. `:repo fetch` uses a configured matching local clone if available. Git network transfers have unknown size and require `:repo fetch --confirm`, including permission for a full download if filtering fails. `:repo verify` checks objects. `:repo repair` looks for another verified generation with the same pins. `:repo rebuild --confirm` stages a replacement and retains older generations.

The CLI uses the last opened pins for fetch. For example, `rednib repo status org/ui --github sam`. Omit the repository to operate on configured repositories. A repository fetch table replaces the workspace fetch policy.

```toml
[workspace.fetch]
strategy = "on-demand" # remote, on-demand, prefetch, full
transport = "https" # auto uses HTTPS, ssh uses the installed SSH client
threshold_mb = 500
prefetch = ["direct", "pinned"]
# seed = "/absolute/path/to/ui"
# editor = ["/absolute/path/to/editor", "--goto"]
# terminal = ["/absolute/path/to/terminal"]
```

`remote` keeps hosted reads available and disables Git transfers. Prefetch runs when an eligible comparison opens and can only transfer from a configured local seed without confirmation. The threshold is a warning for Git downloads. It does not cap a confirmed transfer.

Use `:offline` to inspect the patch size, then `:offline save` for metadata and hosted patches. `:offline save changed before after history --confirm` also requests changed source, both trees and local history. Choose only the components you need. History requires a fetched cache. Source preparation is limited to 5 MB per blob and the smaller of 128 MB or the configured threshold in total. Check omissions with `i`. Discussions, agent results, LFS payloads and nested submodule contents are unavailable. Reopen with `rednib offline sam org/ui 42 HEAD`, replacing `HEAD` with the full commit ID from `i`.

For a separate detached checkout, use `:worktree create` or `:worktree create src` for sparse coverage. Missing blobs can require a full fetch. Use `:worktree list`, `:worktree inspect ID`, `:worktree expand ID`, `:worktree editor ID` or `:worktree terminal ID`. Configure trusted external tools with absolute paths. An editor receives the selected After path and line as `path:line`. External tools run under your account and mark the checkout kept. After closing them, use `:worktree release ID`. `:worktree remove ID` refuses kept or modified checkouts. `:worktree clean` considers unkept checkouts after 24 hours. CLI example: `rednib worktree inspect org/ui ID --github sam`.

### Inbox reference

`[workspace.alerts]` defaults to in-app delivery. Set `events = ["direct", "requested_again", "reply", "mention", "wake", "agent_complete", "agent_failed"]` to specify the default list explicitly. Optional events include `team`, `commit`, `ci`, `resolved`, `merged`, `closed`. A repository `alerts` table replaces the workspace policy. `bell = true`, `desktop = true` and `command = ["/absolute/path/to/helper"]` opt into external delivery. The helper receives one additional argument. `detail` is `minimal` by default, `restricted` for workspace and event or `full` for pull details. Conversation and agent signals are currently synthetic.

`[workspace.sync]` sets `inbox = 300`, `review = 120` and `discovery = 3600` in seconds. Instances sharing an account and inbox coordinate through SQLite. `r` requests refresh. The last complete snapshot remains available after an outage. GitHub list pages use conditional requests where an ETag is available.

Use `:mine`, `:history` and `:inbox` to switch local sections. History retains confirmed closures and merges observed during refresh. `filter date:2026-01 outcome:merged revision:abc` matches the last update date, outcome and head prefix. Each section has separate filters.

`rednib open https://github.com/org/api/pull/42 --github sam` opens a temporary selection. Use `follow` instead of `open` to include it in future monitored refreshes. `:unfollow` removes the local association. Use `--workspace NAME` to disambiguate. Enrollment is explicit through the workspace `repositories` list. GitHub subscriptions are unchanged.

In the live inbox, press `P` (Shift+P) to pin or unpin the highlighted pull request. Lowercase `p` toggles the preview. For bulk actions, choose **Mark for bulk actions** on each row, then **Pin selection**, **Follow pull request**, **Snooze** or **Dismiss from inbox**. Choose **Toggle hidden items** to inspect hidden rows and **Restore hidden item** to wake one.

Try `filter repo:api draft:false lines:<200`, `sort recent`, `group` (by repository), `columns` (compact), `save small` and `view small`. `filter` alone clears the search. Other terms: `author`, `label`, `status`, `age` (days), `files`, `ci`, `discussions`, `findings`. Unknown counts never match zero. File-defined views use `[workspace.views]` with entries like `ready = "draft:false"`.

Set `[workspace.priority]` with `metadata = true` to fetch file counts, commit status and review summaries for monitored pulls. This costs extra API requests. Unknown metadata stays unknown. `bots` accepts `group`, `normal`, `last`, `exclude`. `ci` accepts `show`, `last`, `passing`. `bands` supplies five ascending thresholds. `exclude` replaces ignored path prefixes and filenames.

Monitored inboxes default to direct requests (including drafts), ready team requests and active reviews. Explicit repository browsing shows all open pulls. Set `[workspace.discovery]` or `[workspace.overrides."org/api".discovery]` with `modes = { direct = "both", team = "ready", all = "draft" }`. Other modes: `assigned`, `active`, `participated`, `owner`, `authored`. Missing metadata cannot satisfy a filter. Code-owner and active session signals require later integrations.

Combine `repositories = ["org/api"]`, `organizations = ["org"]`, `exclude = ["org/archive"]` and `account_requests = true` inside a workspace. Direct requests outside the monitored set are marked. Add a repository to `repositories` to enroll it. An incomplete refresh keeps the last complete snapshot on disk.

Choose `--workspace NAME` with multiple named workspaces. Press `w` to cycle. Set a unique, stable `id` under each `[workspaces.NAME]` to retain its local data across renames. Use a new ID when reusing a name. Restore the old ID explicitly to reconnect. Without an ID RedNib assigns a local directory and retires the association when it sees the name removed from that configuration. It cannot detect removal and reuse between launches. Use `doctor` for local checks and `doctor --network` to verify an account.

`github = "sam"` defaults to `gh`. To override it set `credentials.sam = { environment = "SAM_GITHUB_TOKEN" }`, `{ keyring = "rednib" }` (macOS Keychain or Linux `secret-tool`) or `{ command = ["/absolute/path/to/helper"] }` inside the workspace. Only use trusted settings. Credential commands execute locally and must return the token on stdout.

`rednib init` creates a minimal file without replacing an existing one. `config validate`, `config show [OWNER/REPO]` and `config schema` work offline. Use `--config PATH` or `--workspace NAME`. See [workspace examples](docs/workspaces.md). The Configuration palette action shows effective interface settings and review defaults. Start with `--demo` to suppress configured GitHub access.

Select a repository with Enter or use `rednib --github LOGIN OWNER/REPO`. Enter opens pull request metadata. Escape cancels pending results or returns to the list. Full hosted diffs follow in M3.

Use `rednib --github LOGIN` to connect the default workspace through an existing `gh` sign-in. RedNib asks for that user's token, checks `/user` on GitHub.com and leaves the active CLI account unchanged. Press `r` to reconnect. `--demo` runs the offline walkthrough.

RedNib is in early development. Follow the [V1 roadmap](https://github.com/jschraub/rednib/issues/24) and [Wayfinder map](https://github.com/jschraub/rednib/issues/1).

### Local development

For repeatable demo screenshots, run `python3 checks/screenshots.py --verify`
after building. The [capture guide](.opencode/skills/rednib-screenshots/SKILL.md)
lists font and Python requirements and shows how to compare PR revisions.

Use current stable Rust. Press `q` to quit. With no arguments a configured workspace connects automatically. Use `--demo` to stay offline.

Complete automated testing is a project goal. Cover new behavior, failures and
boundaries. Reproduce each bug in a regression test. Run `cargo test --locked
--workspace` for Rust tests. After `cargo build --locked`, run `python3
checks/terminal.py target/debug/rednib` to check terminal restoration with a
disposable home.

CI runs the Linux and macOS checks on pull requests and pushes to `main`.
New revisions cancel older runs for the same PR. Only `main` populates the
shared dependency caches. Coverage keeps instrumented dependencies in a
separate PR cache. To reproduce the CI build settings locally, prefix Cargo
commands and the terminal check with
`env CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0`.

Run `python3 checks/coverage.py origin/main` from the workspace root, replacing
`origin/main` with the PR base for a stack. This requires `llvm-tools-preview`
or `llvm-cov` and `llvm-profdata` matching rustc. The Linux PR check fails
when a changed executable Rust line has zero hits in the regular unit suite.
It counts LLVM-mapped lines, including test assertions, and reports ignored
fixture lines separately. Platform-specific code outside the Linux build,
unmapped lines, decision outcomes and external workflows need separate tests.
Run the [isolated agent checks](docs/agents.md#required-validation-before-enabling-an-integration)
separately on supported Linux systems.

Use arrows to browse, Enter to open, `e` to focus Files, Right to return to code without opening, and Escape to go back. Search commands with Ctrl+P or bindings with `?`. Press F5 to reload optional settings from `$XDG_CONFIG_HOME/rednib/config.toml` (default `~/.config/rednib/config.toml`). Invalid edits leave the active map intact.

```toml
[keyboard]
preset = "vim" # standard by default; Vim adds h/j/k/l and counts

[keyboard.bindings]
"Move down" = ["j", "Down"]

[keyboard.inbox]
Open = ["Enter", "g o"]
"Toggle preview" = []
```

Use command labels from help. Lists replace earlier bindings, `[]` unbinds, and removing an entry restores its default. `inbox`, `files` and `code` override `bindings`. Separate strokes with spaces. Supported keys include printable ASCII, arrows, Enter, Esc, Tab, F5 and Ctrl+letter except ambiguous Ctrl+H/I/J/M. Keep a shortcut for Commands.

To add a shortcut, open **Ctrl+P** in Repositories, Inbox, Files or Code. Select a command, press **F2**, then press the new key. RedNib checks conflicts and shows the new shortcut first. **F2** then **Backspace** restores that command’s configured keys. **Esc** cancels assignment. Each pane keeps its own bindings in `shortcuts.toml` beside `interface.toml`. Editing and confirmation dialogs keep their fixed keys.

Click a row to select, double-click to open, or press `m` to release mouse capture. Files expands on focus and returns to its saved width when you return to code. Long paths keep the filename visible. Wider sidebars show aligned addition and deletion counts. Drag a divider or use `+` and `-` to resize the inbox or Files. Resizing while Files has focus adjusts its expanded width for this session. Ctrl+L collapses or restores the secondary pane. `z` zooms the focused pane. Press Ctrl+P for footer visibility and layout reset. Ctrl+T cycles themes.

Choose **Hide icons** in Commands if your font lacks the pin or header glyphs. Pinned rows show `Pin` at the right edge instead of 📌. **Show icons** restores the glyphs. The ASCII theme always uses text.

Hotkeys, the cursor arrow and the multi-line selection marker use dark rose (`#991C58`) in the light theme and pink (`#FF91C8`) in other color themes. Set a six-digit RGB color in `config.toml` to override both defaults:

```toml
[appearance]
accent = "#72D6C9"
```

Interface choices are saved separately in `$XDG_STATE_HOME/rednib/interface.toml` (default `~/.local/state/rednib/interface.toml`). Top-level `mouse`, `footer`, `icons` and `theme` in `config.toml` override saved choices on launch and reload. Themes: `terminal`, `dark`, `light`, `enhanced` (Powerline font), `mono`, `ascii`. `NO_COLOR` disables color.

### Verify M1

Run `cargo build --release --locked` and `python3 checks/terminal.py target/release/rednib`. The script uses temporary homes, runs the isolated render-failure test and measures 100 adjacent moves each with the preview visible and hidden at 120×36. Timing ends at the PTY frame marker. It excludes network latency and terminal painting.

For live verification, repeat locally in Ghostty and over SSH, with and without tmux where available:

1. Select the second row. Check contrast and the `>` pointer with and without color.
2. Open it, press `e`, browse to `CHANGELOG.md` and press Enter. Resize below 56 columns and back. Check the active file and selection.
3. Search for Quit in Ctrl+P. Press Esc to close the palette, then Esc again to return to the original inbox row.
4. Click, double-click, scroll over Files and drag a divider. Toggle capture with `m` and try native text selection. Quit and check the shell cursor and input.

- [Reviewer experience and command palette](docs/experience.md)
- [V1 scope and implementation milestones](docs/roadmap.md)
- [Visual design and terminal interaction](docs/interaction.md)
- [Rust architecture and functional programming principles](docs/architecture.md)
- [Performance budgets and investigation](docs/performance.md)
- [Workspaces and defaults](docs/workspaces.md)
- [Review inbox](docs/inbox.md)
- [Review sessions](docs/sessions.md)
- [Repository access](docs/repositories.md)
- [Agent permissions](docs/agents.md)
- [Review criteria and findings](docs/findings.md)
- [Review submission and recovery](docs/submission.md)
- [Glossary](GLOSSARY.md)

Licensed under the [MIT License](LICENSE).
