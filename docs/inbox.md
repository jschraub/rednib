# Review inbox

[Decision history](https://github.com/jschraub/rednib/issues/6) · [Workspace boundaries](workspaces.md) · [Glossary](../GLOSSARY.md)

This specification describes planned behavior. Discovery rules control what RedNib monitors. Saved views and temporary filters operate on the active workspace's local data. Switching views never starts a repository sync.

**No proposed changes** follows a successful host read. If a refresh fails, existing rows remain available with a stale cache age. Check the account or connection shown in the status line and press `r` to retry. Esc clears an empty filter without refreshing.

## Discover changes

The preview starts with the reason for attention. Press `i` for **Review details** to inspect the full revision, permissions and discovery reasons without opening the diff. GitHub fork branches include the source repository when the host supplies it.

Monitor individual repositories, GitHub organizations and GitLab groups. Discover new repositories within monitored collections automatically and honor exclusions. A workspace can also discover direct review requests across a connected account. For an unmonitored repository, offer a temporary review or permanent enrollment.

Combine discovery modes per repository. Enable direct requests, team requests and active reviews by default. Other modes include all open changes, assignments, code ownership, previous participation and authorship. Each mode independently selects **ready only**, **draft only** or **ready and draft** for both PRs and MRs. By default, direct requests include drafts and other modes select ready changes. Mark drafts visibly.

For example, a reviewer can select ready and draft for direct requests and ready only for team requests. A draft requested from both appears once, with the matching reason visible. Show why every entry was included.

Filter by repository, author, labels, source and target branches, changed paths, review status, draft status, CI and change size. Direct requests bypass ordinary filters. Explicit discovery exclusions still apply. Reviewers can manually follow an accessible change outside ordinary discovery rules using `rednib follow <url>`.

Group bot-authored changes by default. Also support normal inclusion, lower priority and exclusion. Give authored changes a separate **My changes** view for feedback, replies, approval and CI status, and optional AI review.

## Decide what needs attention

Track review progress separately from attention reasons. A review can be in progress, have new commits and need a reply at the same time.

| Event | Inbox behavior |
| --- | --- |
| First discovery | Show as new until opened. Opening marks it seen. |
| Explicit start, draft comment, AI-directed instruction, agent run or marking a file reviewed | Start or resume an in-progress review. |
| Approval submitted | Move to Reviewed and clear the completed request from attention. |
| Changes requested | Move to Waiting. |
| Comment-only review submitted | Move to Reviewed by default, or Waiting if the reviewer selected **I'm waiting for a response**. |
| New commits after review | By default, return to attention. Show commits, files and line changes since the reviewed revision. |
| Direct reply, mention or reopened conversation involving the reviewer | Return to attention by default. Distinguish other thread participation, resolutions and general discussion. |
| Merge or closure | Retain in searchable history. |

Alternatives to resurfacing on every commit are changes affecting reviewed files, explicit re-requests, dismissal of approval, or no automatic resurfacing for updates.

Default priority, highest first: pins, direct replies and mentions, explicit re-requests, unfinished reviews, direct requests, updates to reviewed changes, team requests, other monitored changes, then automation. Within a level, show the oldest outstanding request first. Explain priority and allow sorting by age, recent activity, repository, size or author.

Show pending and failed CI by default. Support deprioritizing either, hiding changes until CI passes and notifying when it finishes. CI status does not prevent review.

## Manage the queue locally

- Pins survive refreshes, restarts and updates independently of review progress.
- Snooze for an hour, until this afternoon, tomorrow, the next business day or a custom time. Event triggers include CI passing, new commits, a draft becoming ready or another explicit request. Preserve review progress.
- Dismiss until an update, until another explicit request or permanently for the change. Leave the host request intact.
- Bulk operations cover marking seen, pinning, snoozing, dismissing and following, including unpin and unfollow.
- Search history, including merged and closed changes, by date, outcome, repository, author, reviewed revisions, published comments, local notes and retained AI findings.

## Start agent reviews from the inbox

In `--demo`, select rows with Space and press `A`. Press `d` to cycle
through shared depths and repository defaults. Press `p` to start paused.
Enter confirms eligible rows. Search Ctrl+P for **agent queue** to pause,
resume or move the highlighted review to the front or back. Search for
**cancel** to stop one review or the entire batch. Completed findings stay
readable with `O`.

The demo uses `demo/PROJECT` for repository overrides. Set `max_reviews`
at the top level (default 3), `workspace.max_reviews` and
`agent_limits.opencode` to positive integers. The lowest applicable limit
wins within this process. Each launch rechecks configuration, required
guidance and the pinned comparison. Skipped rows need fresh confirmation.

Select multiple changes and use each repository's defaults or apply shared overrides. Before confirmation, show eligible changes and explain exclusions such as missing authentication or unavailable agents. Start only the confirmed runs. Review results as they arrive and publish each review individually.

## Search and customize views

Support fuzzy text and combined structured terms such as `repo:api-service draft:false ci:passed lines:<200`. Include author, labels, age, file count, review status, unresolved conversations and AI findings. Save searches as named views through files or the UI. Temporary filters leave configuration unchanged.

Persist grouping, sorting and column preferences per workspace. Hide columns responsively on narrow terminals. Offer provider, repository, number, title, author, request age, last activity, changed files, additions, deletions, CI, approvals, unresolved discussions, agent status, local progress and labels.

Show raw and adjusted size. Allow generated files, vendored dependencies and lockfiles to be excluded from the adjusted count. For example, a 20-line change plus a 4,000-line lockfile shows 4,020 raw lines and 20 adjusted lines when lockfiles are excluded. Default configurable bands:

| Size | Changed lines |
| --- | ---: |
| XS | 1–25 |
| S | 26–100 |
| M | 101–300 |
| L | 301–750 |
| XL | 751–1,500 |
| XXL | 1,501+ |

## Synchronize and recover

The first release syncs only while RedNib is running. An optional background service is future work. Refresh at startup and on demand. Default configurable intervals are five minutes for the active inbox, two minutes for an open review and one hour for repository discovery. Pause inactive workspaces.

Use incremental updates where supported. Respect rate limits and back off after failures. Isolate failures by repository or connection, continue healthy syncs and show last successful refresh, errors and retry guidance. A failed fetch must never erase cached reviews.

Offline, mark stale data clearly. Allow browsing cached changes, diffs and code, resuming reviews, drafting comments, preparing submissions and reading previous findings. Revalidate against the host before publishing. Reconnecting never publishes a prepared review automatically.

## Notify the reviewer

Enable in-app notifications by default. Terminal bell, native desktop notifications and user-defined external commands are opt-in. Configure events per workspace with repository overrides.

- **Enabled by default:** direct requests, explicit re-requests, direct replies, mentions, agent completion or failure, and snoozed changes becoming actionable.
- **Optional:** team requests, commits, CI completion, conversation resolution, merges and closures.
- **Off by default:** newly discovered monitored changes alone.

Set desktop detail per workspace. Full shows workspace, actor and change details. Restricted shows workspace and event type. Minimal shows only that RedNib needs attention.
