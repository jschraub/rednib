# GitHub authentication audit

I traced the M5 paths for [#276](https://github.com/jschraub/rednib/issues/276). The key distinction is between the account that owns local work and the credential GitHub currently accepts. A saved login can identify an inbox. Only a verified connection can fetch new data or publish.

| Workflow | Identity and access checks |
| --- | --- |
| Setup, `doctor`, `doctor --network` | Local checks run offline. The network check verifies the configured login via `/user`. It does not establish access to a particular repository. |
| Inbox, repository selection, open or follow URL | `Live::start` selects a workspace and login. `Source::read` checks the credential and expected numeric ID. `consume_refresh` binds that ID before accepting results, including when no snapshot is saved. |
| Shared refresh | A second window reads the snapshot and account ID from the same workspace and login. Opening the diff still checks its own connection against that ID. |
| Diff, revisions, hosted source, discussions | Each operation resolves the credential. The same login, API origin and token can reuse a verified client. A new credential gets a new client and empty page and comparison caches. A read returning HTTP 401 invalidates reuse. |
| Cached comparison | A matching repository and commit pair opens immediately after the credential check. GitHub access and PR metadata are checked asynchronously. A denial evicts the repository's comparisons. A failed check leaves the pinned view visible with a warning. |
| Git fetch and local inspection | Git uses the user's SSH or HTTPS configuration. Git can authenticate as a different account. A successful Git fetch grants no GitHub API authority. |
| Offline archive, resume, local history and export | Local filesystem access governs retained work. Workspace history can contain multiple reviewers. Offline access cannot create a publication client. |
| Preview, publication and recovery | Confirmation requests a fresh client. `Journal::submit` checks the discussion identity and `reserve` checks the saved reviewer. Each operation rechecks the PR, comparison and discussion before sending. Failed submissions clear read reuse. Recovery checks receipts without replaying writes. |

## Findings and regression coverage

- `Sam` and `sam` could select different credential helpers. The network doctor and connected UI now share case-insensitive lookup. Ambiguous configuration fails validation.
- The inbox supplied its own page cache across credential changes. The verified connection now owns both in-memory caches. The rotation test checks isolation even when the numeric account stays the same.
- Repository discovery and direct URL opens could leave the account unbound until a complete inbox snapshot. A SQLite test now reopens a workspace without a snapshot and rejects a different ID for the same login.
- A second window starting before the first sync could receive rows without their account ID. The shared refresh regression now covers this sequence.
- A failed publication used a separate client and could leave earlier read verification intact. RedNib now drops that verification on any submission error. The loopback publication test switches the numeric ID while keeping the login unchanged and checks for zero writes.

## Limits

The credential source is selected when connecting. Reconnect after editing its configuration. Changing the token returned by that source takes effect on the next operation. Existing local snapshots and drafts remain available after sign-out. Use separate OS accounts to isolate mutually untrusted users.

The automated checks use disposable storage and simulated GitHub responses. Live credential expiry, keychain prompts, organization SSO, Git transport identities and real publication still need separate verification. GitLab and agent sign-in are outside the implemented M5 paths.
