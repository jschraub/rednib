# RedNib

RedNib is a Rust terminal application for reviewing proposed changes on Linux and macOS. The current build supports a read-only GitHub.com inbox and a synthetic diff walkthrough.

Start with a queue of review requests, read the diff, and submit feedback from the terminal. Reviewers can ask an agent to check a change against their usual criteria and instructions specific to that review. The reviewer controls what gets published. Manual review works independently of agent setup.

The first workflow targets GitHub with OpenCode using OpenAI on CachyOS. Next comes GitLab with Claude Code on macOS. Standalone Codex support follows.

## Project status

Run `cargo run --locked -- --demo` to explore with synthetic data. For the GitHub inbox, start `cargo run --locked -- --github LOGIN` and choose a repository. Press `Esc` or `b` to return from pull request details to the inbox, then again to choose another repository. On an unconfigured launch you can also type `:connect LOGIN` and press Enter. No Git checkout of the reviewed repository is needed.

In pull request details, use Up/Down, the wheel or a click to move the highlighted row. Files and Code shortcuts apply only to a diff. In the inbox, scroll over the preview to read more without changing the selected pull request. Back clears the active filter before leaving a view. From Mine, History or Hidden, Back returns to the inbox and restores the previous selection when it still exists.

### Inbox reference

`[workspace.alerts]` defaults to in-app delivery. Set `events = ["direct", "requested_again", "reply", "mention", "wake", "agent_complete", "agent_failed"]` to specify the default list explicitly. Optional events include `team`, `commit`, `ci`, `resolved`, `merged`, `closed`. A repository `alerts` table replaces the workspace policy. `bell = true`, `desktop = true` and `command = ["/absolute/path/to/helper"]` opt into external delivery. The helper receives one additional argument. `detail` is `minimal` by default, `restricted` for workspace and event or `full` for pull details. Conversation and agent signals are currently synthetic.

`[workspace.sync]` sets `inbox = 300`, `review = 120` and `discovery = 3600` in seconds. Instances sharing an account and inbox coordinate through SQLite. `r` requests refresh. The last complete snapshot remains available after an outage. GitHub list pages use conditional requests where an ETag is available.

Use `:mine`, `:history` and `:inbox` to switch local sections. History retains confirmed closures and merges observed during refresh. `filter date:2026-01 outcome:merged revision:abc` matches the last update date, outcome and head prefix. Each section has separate filters.

`rednib open https://github.com/org/api/pull/42 --github sam` opens a temporary selection. Use `follow` instead of `open` to include it in future monitored refreshes. `:unfollow` removes the local association. Use `--workspace NAME` to disambiguate. Enrollment is explicit through the workspace `repositories` list. GitHub subscriptions are unchanged.

In the live inbox press `:` and type an action. `mark` toggles bulk selection. Use `pin`, `seen`, `follow`, `snooze 60`, `commit`, `request`, `passing`, `ready`, `update` or `dismiss`. Toggle `hidden` to inspect hidden rows and `restore` to wake one.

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

Use current stable Rust. Press `q` to quit. With no arguments a configured workspace connects automatically. Use `--demo` to stay offline.

Run `cargo test --locked --workspace` for Rust tests. After `cargo build --locked`, run `python3 checks/terminal.py target/debug/rednib` to check terminal restoration with a disposable home.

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

Click a row to select, double-click to open, or press `m` to release mouse capture. Drag a divider or use `+` and `-` to resize the inbox or Files. Ctrl+L collapses or restores the secondary pane. `z` zooms the focused pane. Click Commands or press Ctrl+P for footer visibility and layout reset. Ctrl+T cycles themes.

Interface choices are saved separately in `$XDG_STATE_HOME/rednib/interface.toml` (default `~/.local/state/rednib/interface.toml`). Top-level `mouse`, `footer` and `theme` in `config.toml` override saved choices on launch and reload. Themes: `terminal`, `dark`, `light`, `enhanced` (Powerline font), `mono`, `ascii`. `NO_COLOR` disables color.

### Verify M1

Run `cargo build --release --locked` and `python3 checks/terminal.py target/release/rednib`. The script uses temporary homes, runs the isolated render-failure test and measures 100 adjacent moves each with the preview visible and hidden at 120×36. Timing ends at the PTY frame marker. It excludes network latency and terminal painting.

For live verification, repeat locally in Ghostty and over SSH, with and without tmux where available:

1. Select the second row. Check contrast and the `>` pointer with and without color.
2. Open it, press `e`, browse to `CHANGELOG.md` and press Enter. Resize below 56 columns and back. Check the active file and selection.
3. Search for Quit in Ctrl+P, cancel with Escape and return with `b`. Check the original inbox row.
4. Click, double-click, scroll over Files and drag a divider. Toggle capture with `m` and try native text selection. Quit and check the shell cursor and input.

- [Reviewer experience and command palette](docs/experience.md)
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
